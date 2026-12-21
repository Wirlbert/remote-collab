const key = "remote-collab.audio"
const unavailable = {
  off: "對方已關閉聲音分享",
  unavailable: "對方電腦的聲音無法分享",
  legacy: "對方未分享聲音",
}

type State = "on" | keyof typeof unavailable

function preferences() {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null")
    if (typeof saved?.muted === "boolean" && typeof saved.volume === "number"
      && saved.volume >= 0 && saved.volume <= 1)
      return { muted: saved.muted as boolean, volume: saved.volume as number }
  } catch { /* Storage may be blocked or corrupt. */ }
  return { muted: false, volume: 1 }
}

export class GuestAudio {
  private state?: State
  private blocked = false
  private connected = false
  private hasAudio = false
  private timeout?: number
  private speaker: HTMLButtonElement
  private volume: HTMLInputElement

  constructor(private audio: HTMLAudioElement, bar: HTMLElement) {
    this.speaker = bar.querySelector("#speaker")!
    this.volume = bar.querySelector("#volume")!
    this.speaker.onclick = () => {
      if (this.blocked) return void this.play()
      this.audio.muted = !this.audio.muted
      this.save()
    }
    this.volume.oninput = () => {
      this.audio.volume = this.volume.valueAsNumber / 100
      this.save()
    }
    this.reset()
  }

  reset() {
    window.clearTimeout(this.timeout)
    this.audio.srcObject = null
    this.state = undefined
    this.connected = this.hasAudio = this.blocked = false
    const { muted, volume } = preferences()
    this.audio.muted = muted
    this.audio.volume = volume
    this.render()
  }

  offer(sdp: string) {
    this.hasAudio = /^m=audio\s/m.test(sdp)
    if (this.hasAudio && this.state === "legacy") {
      this.state = undefined
      this.render()
    }
  }

  ready() {
    if (this.connected) return
    this.connected = true
    this.render()
    if (!this.state && !this.hasAudio) {
      this.timeout = window.setTimeout(() => {
        if (!this.state && !this.hasAudio) {
          this.state = "legacy"
          this.render()
        }
      }, 3000)
    }
  }

  notice(state: unknown) {
    if (state !== "on" && state !== "off" && state !== "unavailable") return
    window.clearTimeout(this.timeout)
    this.state = state
    this.render()
  }

  attach(track: MediaStreamTrack) {
    this.audio.srcObject = new MediaStream([track])
    this.blocked = false
    void this.play()
  }

  private async play() {
    const stream = this.audio.srcObject
    if (!stream) return
    try {
      await this.audio.play()
      if (this.audio.srcObject === stream) this.blocked = false
    } catch {
      if (this.audio.srcObject === stream) this.blocked = true
    }
    this.render()
  }

  private save() {
    const { muted, volume } = this.audio
    try { localStorage.setItem(key, JSON.stringify({ muted, volume })) } catch { /* Use session values. */ }
    this.render()
  }

  private render() {
    const reason = this.state && this.state !== "on" ? unavailable[this.state] : ""
    this.speaker.hidden = this.volume.hidden = !this.connected
    this.speaker.disabled = this.volume.disabled = !!reason
    this.speaker.textContent = reason || (this.blocked ? "點一下開啟聲音" :
      this.audio.muted ? "🔇 取消靜音" : "🔊 靜音")
    this.speaker.setAttribute("aria-pressed", String(this.audio.muted))
    const percent = Math.round(this.audio.volume * 100)
    this.volume.value = String(percent)
    this.volume.title = "音量 " + percent + "%"
    this.volume.setAttribute("aria-valuetext", percent + "%")
  }
}
