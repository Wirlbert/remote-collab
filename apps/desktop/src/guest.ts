import type { Command } from "./app"

type Offer = { kind: "offer"; sdp: string }
type Candidate = RTCIceCandidateInit & { kind: "candidate" }
export type Signal = Offer | Candidate

export class Viewer {
  private pc?: RTCPeerConnection
  private channel?: RTCDataChannel
  private queued: Candidate[] = []
  private heartbeat?: number
  private servers: string[] = []

  constructor(private video: HTMLVideoElement, private send: Command) {}

  start(servers: string[]) {
    this.close()
    this.servers = servers
  }

  async receive(signal: Signal) {
    if (signal.kind === "candidate") {
      if (!this.pc?.remoteDescription) {
        if (this.queued.length >= 256) throw Error("ICE 候選過多")
        this.queued.push(signal)
      } else await this.pc.addIceCandidate(signal)
      return
    }
    if (this.pc) throw Error("重複的連線請求")
    const pc = new RTCPeerConnection({
      iceServers: this.servers.length ? [{ urls: this.servers }] : [],
    })
    this.pc = pc
    const report = (status: string) => {
      if (pc === this.pc) void this.send("report_ice", { status })
    }
    pc.oniceconnectionstatechange = () => {
      if (["connected", "completed", "disconnected", "failed"].includes(pc.iceConnectionState))
        report(pc.iceConnectionState)
    }
    pc.onicecandidate = ({ candidate }) => {
      if (candidate && pc === this.pc)
        void this.send("send_local_candidate", { payload: { kind: "candidate", ...candidate.toJSON() } })
    }
    pc.ontrack = event => {
      if (pc !== this.pc || event.track.kind !== "video") return
      const receiver = event.receiver as RTCRtpReceiver & { playoutDelayHint?: number }
      try {
        if ("jitterBufferTarget" in event.receiver) receiver.jitterBufferTarget = 0
        else receiver.playoutDelayHint = 0
      } catch { receiver.playoutDelayHint = 0 }
      this.video.srcObject = event.streams[0] ?? new MediaStream([event.track])
    }
    pc.ondatachannel = ({ channel }) => {
      if (pc !== this.pc || channel.label !== "control") return channel.close()
      this.channel = channel
      this.heartbeat = window.setInterval(() => {
        if (channel.readyState === "open") channel.send('{"t":"ping"}')
      }, 2000)
      channel.onmessage = e => { if (e.data === '{"t":"bye"}') report("bye") }
      channel.onclose = () => report("bye")
    }
    pc.addTransceiver("video", { direction: "recvonly" })
    await pc.setRemoteDescription({ type: "offer", sdp: signal.sdp })
    if (pc !== this.pc) return
    for (const candidate of this.queued.splice(0)) await pc.addIceCandidate(candidate)
    const answer = await pc.createAnswer()
    await pc.setLocalDescription(answer)
    if (pc === this.pc) await this.send("send_local_sdp", { sdp: answer.sdp })
  }

  close() {
    const pc = this.pc
    this.pc = undefined
    window.clearInterval(this.heartbeat)
    if (this.channel?.readyState === "open") this.channel.send('{"t":"bye"}')
    this.channel = undefined
    this.queued = []
    pc?.close()
    this.video.srcObject = null
  }
}
