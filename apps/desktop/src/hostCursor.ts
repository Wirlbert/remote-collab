import { imageRect } from "./pointer"

export class HostCursor {
  private element = document.createElement("div")
  private label = document.createElement("span")
  private point?: { x: number; y: number }
  private timeout?: number
  private observer?: ResizeObserver
  private interrupted = false

  constructor(private video: HTMLVideoElement) {
    this.element.className = "host-cursor"
    this.element.style.pointerEvents = "none"
    this.element.setAttribute("aria-hidden", "true")
    this.element.innerHTML = `<svg width="20" height="28" viewBox="0 0 20 28">
      <path d="M1 1 L19 16 H11 L16 25 L11 27 L6 18 L1 23 Z"
        fill="#2563EB" stroke="white" stroke-width="1.5" stroke-linejoin="round"/>
    </svg>`
    this.element.append(this.label)
  }

  session(name: string, interrupted: boolean) {
    const chars = Array.from(name)
    this.label.textContent = chars.slice(0, 24).join("") + (chars.length > 24 ? "…" : "")
    this.interrupted = interrupted
    if (interrupted) this.hide()
    else this.layout()
  }

  notice(message: { hidden?: unknown; x?: unknown; y?: unknown }) {
    if (this.interrupted || message.hidden === true) return this.hide()
    const { x, y } = message
    if ("hidden" in message || typeof x !== "number" || typeof y !== "number"
      || !(x >= 0 && x <= 1 && y >= 0 && y <= 1)) return
    if (!this.point) {
      this.video.after(this.element)
      window.addEventListener("resize", this.layout)
      this.video.addEventListener("resize", this.layout)
      if (typeof ResizeObserver !== "undefined") {
        this.observer = new ResizeObserver(this.layout)
        this.observer.observe(this.video)
      }
    }
    this.point = { x, y }
    this.layout()
    window.clearTimeout(this.timeout)
    this.timeout = window.setTimeout(() => this.hide(), 5000)
  }

  layout = () => {
    if (!this.point) return
    const rect = imageRect(this.video)
    this.element.hidden = !rect || this.video.hidden
    if (!rect) return
    const x = rect.left + this.point.x * rect.width
    const y = rect.top + this.point.y * rect.height
    this.element.style.left = x + "px"
    this.element.style.top = y + "px"
    this.element.classList.toggle("flip-x", x + 20 > rect.left + rect.width)
    this.element.classList.toggle("flip-y", y + 28 > rect.top + rect.height)
    this.label.classList.toggle("left", x + 22 + this.label.offsetWidth > window.innerWidth)
    this.label.classList.toggle("above", y + 20 + this.label.offsetHeight > window.innerHeight)
  }

  hide() {
    this.point = undefined
    window.clearTimeout(this.timeout)
    this.observer?.disconnect()
    this.observer = undefined
    window.removeEventListener("resize", this.layout)
    this.video.removeEventListener("resize", this.layout)
    this.element.remove()
  }
}
