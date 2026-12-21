import { HostCursor } from "./hostCursor"
import { RemoteMenu, validMenu, validWindows } from "./menu"
import { blockedReporter, captureKeyboard } from "./keyboard"
import { capturePointer, type SendInput } from "./pointer"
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

  private tip?: HTMLElement
  private tipTimer?: number
  private reportBlocked = blockedReporter(message => this.show(message))
  private show(message: string, persistent = false) {
    this.clearTip()
    const tip = document.createElement("div")
    tip.className = "remote-tip"
    tip.setAttribute("role", "status")
    tip.textContent = message
    this.video.after(tip)
    this.tip = tip
    if (!persistent) this.tipTimer = window.setTimeout(() => this.clearTip(), 3000)
  }
  private clearTip() {
    window.clearTimeout(this.tipTimer)
    this.tip?.remove()
    this.tip = undefined
  }

  private input?: RTCDataChannel
  private allowed = false
  private suspended = false
  private iceDown = false
  private pendingEpoch?: number
  private negotiation = Promise.resolve()
  private tracking?: AbortController
  private capture?: AbortController
  private keyboard?: ReturnType<typeof captureKeyboard>
  private menu = new RemoteMenu()
  private resetPointer?: () => void

  readonly cursor: HostCursor

  constructor(private video: HTMLVideoElement, private send: Command, private status: (active: boolean) => void,
    private toolbar: HTMLElement, private speaker: HTMLButtonElement, private audio: HTMLAudioElement) {
    this.cursor = new HostCursor(video)
    speaker.onclick = () => void this.playAudio()
  }

  private async playAudio() {
    const stream = this.audio.srcObject
    if (!stream) return
    try {
      await this.audio.play()
      if (this.audio.srcObject === stream) this.speaker.hidden = true
    } catch {
      if (this.audio.srcObject === stream) this.speaker.hidden = false
    }
  }

  private clearAudio() {
    this.audio.srcObject = null
    this.speaker.hidden = true
  }

  get controlling() { return !!this.capture }

  private syncInput() {
    const channel = this.input
    if (this.pendingEpoch !== undefined && !this.iceDown && channel?.readyState === "open") {
      // The ordered channel must carry the marker before any newly captured input.
      channel.send(JSON.stringify({ t: "resync", epoch: this.pendingEpoch }))
      this.pendingEpoch = undefined
      this.suspended = false
      this.clearTip()
    }
    const tracking = !this.suspended && channel?.readyState === "open"
    this.video.style.pointerEvents = tracking ? "auto" : "none"
    if (tracking && !this.tracking) {
      this.tracking = new AbortController()
      const { signal } = this.tracking
      this.resetPointer = capturePointer(this.video, message => {
        if ((!this.menu.active || message.hidden) && !signal.aborted && channel.readyState === "open")
          channel.send(JSON.stringify({ v: 1, ...message }))
      }, signal, () => this.controlling)
    } else if (!tracking) {
      this.tracking?.abort()
      this.tracking = undefined
      this.resetPointer = undefined
    }
    if (this.allowed && tracking) {
      if (this.capture) return
      this.resetPointer?.()
      this.capture = new AbortController()
      const { signal } = this.capture
      const send: SendInput = message => {
        if (!this.menu.active && !signal.aborted && channel.readyState === "open") channel.send(JSON.stringify({ v: 1, ...message }))
      }
      this.toolbar.hidden = false
      this.toolbar.addEventListener("click", event => {
        if (!(event.target instanceof HTMLButtonElement)) return
        const code = event.target.dataset.code
        if (code === "F11") {
          for (const down of [true, false]) send({ t: "key", code, down })
        } else if (code === "F4" || code === "Space") {
          send({ t: "combo", code, ctrl: false, alt: true, shift: false })
        } else if (event.target.id === "windows") {
          send({ t: "windows" })
        }
        this.video.parentElement?.querySelector<HTMLElement>(".remote-keyboard")?.focus({ preventScroll: true })
      }, { signal })
      this.keyboard = captureKeyboard(this.video, send, message => this.show(message), signal, () => this.menu.active)
    } else {
      this.clearTip()
      this.menu.close()
      this.toolbar.hidden = true
      this.keyboard = undefined
      if (this.capture) this.resetPointer?.()
      this.capture?.abort()
      this.capture = undefined
      if (this.suspended) this.show("重新連線中，暫時無法操作", true)
    }
    this.status(this.controlling)
  }

  start(servers: string[]) {
    this.close()
    this.reportBlocked = blockedReporter(message => this.show(message))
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
    const pc = this.pc ?? this.createPeer()
    // Tauri delivers successive offers independently, including queued retries.
    const answer = this.negotiation.then(async () => {
      if (pc !== this.pc) return
      await pc.setRemoteDescription({ type: "offer", sdp: signal.sdp })
      if (pc !== this.pc) return
      for (const candidate of this.queued.splice(0)) await pc.addIceCandidate(candidate)
      const local = await pc.createAnswer()
      await pc.setLocalDescription(local)
      if (pc === this.pc) await this.send("send_local_sdp", { sdp: local.sdp })
    })
    this.negotiation = answer.catch(() => {})
    return answer
  }

  private createPeer() {
    const pc = new RTCPeerConnection({
      iceServers: this.servers.length ? [{ urls: this.servers }] : [],
    })
    this.pc = pc
    const report = (status: string) => {
      if (pc === this.pc) void this.send("report_ice", { status })
    }
    pc.oniceconnectionstatechange = () => {
      if (pc !== this.pc) return
      const state = pc.iceConnectionState
      if (state === "disconnected" || state === "failed") {
        if (!this.iceDown) this.pendingEpoch = undefined
        this.cursor.hide()
        this.iceDown = this.suspended = true
        this.syncInput()
      } else if (state === "connected" || state === "completed") {
        this.iceDown = false
        this.syncInput()
      } else return
      report(state)
    }
    pc.onicecandidate = ({ candidate }) => {
      if (candidate && pc === this.pc)
        void this.send("send_local_candidate", { payload: { kind: "candidate", ...candidate.toJSON() } })
    }
    pc.ontrack = event => {
      if (pc !== this.pc) return
      if (event.track.kind === "audio") {
        this.audio.srcObject = new MediaStream([event.track])
        void this.playAudio()
        return
      }
      if (event.track.kind !== "video") return
      const receiver = event.receiver as RTCRtpReceiver & { playoutDelayHint?: number }
      try {
        if ("jitterBufferTarget" in event.receiver) receiver.jitterBufferTarget = 0
        else receiver.playoutDelayHint = 0
      } catch { receiver.playoutDelayHint = 0 }
      this.video.srcObject = event.streams[0] ?? new MediaStream([event.track])
    }
    pc.ondatachannel = ({ channel }) => {
      if (pc !== this.pc) return channel.close()
      if (channel.label === "input" && !this.input) {
        this.input = channel
        channel.onopen = channel.onclose = () => { if (pc === this.pc) this.syncInput() }
        this.syncInput()
        return
      }
      if (channel.label !== "control" || this.channel) return channel.close()
      this.channel = channel
      this.heartbeat = window.setInterval(() => {
        if (channel.readyState === "open") channel.send('{"t":"ping"}')
      }, 2000)
      const ended = () => {
        if (pc !== this.pc) return
        channel.onmessage = null
        this.clearAudio()
        this.cursor.hide()
        this.allowed = false
        this.input = undefined
        this.syncInput()
        report("bye")
      }
      channel.onmessage = e => {
        if (pc !== this.pc || typeof e.data !== "string") return
        let notice
        try { notice = JSON.parse(e.data) } catch { return }
        if (notice?.t === "bye") return ended()
        if (notice?.t === "cursor" && !this.suspended) this.cursor.notice(notice)
        if (notice?.t === "resync" && Number.isInteger(notice.epoch)
          && notice.epoch >= 0 && notice.epoch <= 0xffffffff) {
          this.pendingEpoch = notice.epoch
          this.syncInput()
        }
        if (notice?.t === "windows" && this.controlling && validWindows(notice)) {
          this.resetPointer?.()
          this.menu.openWindows(this.toolbar.querySelector("#windows")!, notice.items, id => {
            if (!this.controlling || this.input?.readyState !== "open") return
            this.input.send(JSON.stringify({ v: 1, t: "window.raise", token: notice.token, id }))
            this.keyboard?.targetChanged()
          })
        }
        if (notice?.t === "menu.open" && this.controlling && validMenu(notice)) {
          this.resetPointer?.()
          this.menu.open(this.video, notice, id => {
            if (this.controlling && this.input?.readyState === "open")
              this.input.send(JSON.stringify({ v: 1, t: "menu", token: notice.token, id }))
          })
        }
        if (notice?.t === "combo.unverified") this.keyboard?.unverified()
        if (notice?.t === "input.blocked" && this.controlling) this.reportBlocked(notice.reason)
        if (notice?.t === "control" && typeof notice.enabled === "boolean") {
          this.allowed = notice.enabled
          this.syncInput()
        }
      }
      channel.onclose = ended
    }
    pc.addTransceiver("video", { direction: "recvonly" })
    return pc
  }

  close() {
    this.cursor.hide()
    const pc = this.pc
    this.pc = undefined
    this.negotiation = Promise.resolve()
    this.pendingEpoch = undefined
    this.iceDown = this.suspended = false
    this.allowed = false
    this.input = undefined
    this.syncInput()
    window.clearInterval(this.heartbeat)
    if (this.channel?.readyState === "open") this.channel.send('{"t":"bye"}')
    this.channel = undefined
    this.queued = []
    pc?.close()
    this.clearAudio()
    this.video.srcObject = null
  }
}
