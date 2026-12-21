export type SendInput = (message: Record<string, unknown>) => void

export function imageRect(video: HTMLVideoElement) {
  const rect = video.getBoundingClientRect()
  if (!video.videoWidth || !video.videoHeight || !rect.width || !rect.height) return
  const scale = Math.min(rect.width / video.videoWidth, rect.height / video.videoHeight)
  const width = video.videoWidth * scale, height = video.videoHeight * scale
  return { left: rect.left + (rect.width - width) / 2, top: rect.top + (rect.height - height) / 2, width, height }
}

export function position(video: HTMLVideoElement, event: MouseEvent, captured = false) {
  const rect = imageRect(video)
  if (!rect) return
  const x = (event.clientX - rect.left) / rect.width
  const y = (event.clientY - rect.top) / rect.height
  // Clamp a captured drag to the nearest image edge, even over the letterbox.
  if (captured) return { x: Math.max(0, Math.min(1, x)), y: Math.max(0, Math.min(1, y)) }
  if (x >= 0 && x <= 1 && y >= 0 && y <= 1) return { x, y }
}

export function capturePointer(video: HTMLVideoElement, send: SendInput, signal: AbortSignal, controlling = () => true) {
  const buttons = ["left", "middle", "right"]
  const pressed = new Set<number>()
  let frame: number | undefined
  let pending: ReturnType<typeof position>
  let last: ReturnType<typeof position>
  let horizontal = 0, vertical = 0
  function cancel() {
    if (frame !== undefined) cancelAnimationFrame(frame)
    frame = undefined
    pending = undefined
  }
  function flush() {
    if (pending && (!last || Math.max(Math.abs(last.x - pending.x), Math.abs(last.y - pending.y)) >= 1 / 4000)) {
      send({ t: controlling() ? "move" : "presence", ...pending })
      last = pending
    }
    cancel()
  }
  function hide() {
    cancel()
    if (last) send({ t: "presence", hidden: true })
    last = undefined
  }
  function reset() {
    pressed.clear()
    horizontal = vertical = 0
    cancel()
  }
  function release() {
    hide()
    reset()
    if (controlling()) send({ t: "release" })
  }
  function button(event: PointerEvent) {
    if (!controlling()) return
    const down = event.type === "pointerdown"
    const inside = position(video, event)
    const point = inside ?? (!down && pressed.has(event.button) ? position(video, event, true) : undefined)
    if (!buttons[event.button] || (!down && !pressed.has(event.button))) return
    if (!point) {
      if (!down) release()
      return
    }
    event.preventDefault()
    flush()
    if (down) {
      video.setPointerCapture(event.pointerId)
      pressed.add(event.button)
    } else pressed.delete(event.button)
    send({ t: "button", ...point, button: buttons[event.button], down })
    last = point
    if (!inside) hide()
  }
  video.addEventListener("pointerdown", button, { signal })
  video.addEventListener("pointerup", button, { signal })
  video.addEventListener("pointermove", event => {
    const point = position(video, event, pressed.size > 0 && controlling())
    if (!point || document.hidden) return hide()
    pending = point
    frame ??= requestAnimationFrame(flush)
  }, { signal })
  video.addEventListener("pointerleave", hide, { signal })
  video.addEventListener("lostpointercapture", () => { if (pressed.size) release() }, { signal })
  video.addEventListener("contextmenu", event => { if (controlling()) event.preventDefault() }, { signal })
  video.addEventListener("wheel", event => {
    if (!controlling()) return
    event.preventDefault()
    const point = position(video, event)
    if (!point) return
    const factor = event.deltaMode === 1 ? 40 : event.deltaMode === 2 ? 120 : 1.2
    horizontal += event.deltaX * factor
    vertical -= event.deltaY * factor
    const clamp = (delta: number) => Math.max(-1200, Math.min(1200, Math.trunc(delta)))
    const dx = clamp(horizontal), dy = clamp(vertical)
    horizontal %= 1
    vertical %= 1
    if (dx || dy) {
      flush()
      send({ t: "wheel", ...point, dx, dy })
      last = point
    }
  }, { passive: false, signal })
  window.addEventListener("blur", release, { signal })
  document.addEventListener("visibilitychange", () => { if (document.hidden) release() }, { signal })
  signal.addEventListener("abort", reset, { once: true })
  return reset
}
