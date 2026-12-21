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
  // Finish a captured drag at the nearest image edge, even over the letterbox.
  if (captured) return { x: Math.max(0, Math.min(1, x)), y: Math.max(0, Math.min(1, y)) }
  if (x >= 0 && x <= 1 && y >= 0 && y <= 1) return { x, y }
}

export function capturePointer(video: HTMLVideoElement, send: SendInput, signal: AbortSignal) {
  const buttons = ["left", "middle", "right"]
  const pressed = new Set<number>()
  let frame: number | undefined
  let pending: ReturnType<typeof position>
  let horizontal = 0, vertical = 0
  function cancel() {
    if (frame !== undefined) cancelAnimationFrame(frame)
    frame = undefined
    pending = undefined
  }
  function flush() {
    if (pending) send({ t: "move", ...pending })
    cancel()
  }
  function reset() {
    pressed.clear()
    horizontal = vertical = 0
    cancel()
  }
  function release() {
    reset()
    send({ t: "release" })
  }
  function button(event: PointerEvent) {
    const down = event.type === "pointerdown"
    const point = position(video, event, !down && pressed.has(event.button))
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
  }
  video.addEventListener("pointerdown", button, { signal })
  video.addEventListener("pointerup", button, { signal })
  video.addEventListener("pointermove", event => {
    const point = position(video, event, pressed.size > 0)
    if (!point) return
    pending = point
    frame ??= requestAnimationFrame(flush)
  }, { signal })
  video.addEventListener("lostpointercapture", () => { if (pressed.size) release() }, { signal })
  video.addEventListener("contextmenu", event => event.preventDefault(), { signal })
  video.addEventListener("wheel", event => {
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
    }
  }, { passive: false, signal })
  window.addEventListener("blur", release, { signal })
  document.addEventListener("visibilitychange", () => { if (document.hidden) release() }, { signal })
  signal.addEventListener("abort", reset, { once: true })
  return reset
}
