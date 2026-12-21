import { afterEach, expect, test, vi } from "vitest"
import { capturePointer, position } from "./pointer"

const scope = new AbortController()
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })
function surface() {
  const video = document.createElement("video")
  Object.defineProperties(video, { videoWidth: { value: 1920 }, videoHeight: { value: 1080 } })
  video.getBoundingClientRect = () => new DOMRect(10, 20, 800, 600)
  video.setPointerCapture = vi.fn()
  return video
}
const point = (type: string, clientX = 410, clientY = 320) =>
  new MouseEvent(type, { clientX, clientY, cancelable: true })

test("16:9 video centered in a 4:3 viewport excludes both black bars", () => {
  const video = surface()
  expect(position(video, point("pointerdown", 10, 95))).toEqual({ x: 0, y: 0 })
  expect(position(video, point("pointerdown", 810, 545))).toEqual({ x: 1, y: 1 })
  for (const y of [94, 546]) expect(position(video, point("pointerdown", 50, y))).toBeUndefined()
})

test("coalesces movement, captures valid clicks, releases on blur and cancels on revoke", () => {
  const video = surface(), send = vi.fn()
  const raf = vi.fn().mockReturnValue(1)
  vi.stubGlobal("requestAnimationFrame", raf)
  vi.stubGlobal("cancelAnimationFrame", vi.fn())
  capturePointer(video, send, scope.signal)
  video.dispatchEvent(point("pointerdown", 410, 40))
  expect(send).not.toHaveBeenCalled()
  video.dispatchEvent(point("pointerdown"))
  expect(video.setPointerCapture).toHaveBeenCalledOnce()
  expect(send).toHaveBeenCalledWith({ t: "button", x: 0.5, y: 0.5, button: "left", down: true })
  video.dispatchEvent(point("pointermove", 110))
  video.dispatchEvent(point("pointermove", 210))
  expect(raf).toHaveBeenCalledOnce()
  raf.mock.calls[0][0]()
  expect(send).toHaveBeenLastCalledWith({ t: "move", x: 0.25, y: 0.5 })
  video.dispatchEvent(point("pointerup"))
  expect(send).toHaveBeenLastCalledWith(expect.objectContaining({ down: false }))
  window.dispatchEvent(new Event("blur"))
  expect(send).toHaveBeenLastCalledWith({ t: "release" })
  scope.abort()
  video.dispatchEvent(point("pointerdown"))
  expect(send).toHaveBeenNthCalledWith(4, { t: "presence", hidden: true })
  expect(send).toHaveBeenCalledTimes(5)
})

test.each([[0, 100], [1, 3], [2, 1]])("wheel mode %s", (deltaMode, distance) => {
  const video = surface(), send = vi.fn(), controller = new AbortController()
  capturePointer(video, send, controller.signal)
  const event = new WheelEvent("wheel", { deltaMode, deltaX: distance, deltaY: distance,
    clientX: 410, clientY: 320, cancelable: true })
  video.dispatchEvent(event)
  expect(event.defaultPrevented).toBe(true)
  expect(send).toHaveBeenCalledWith({ t: "wheel", x: 0.5, y: 0.5, dx: 120, dy: -120 })
  controller.abort()
})

test("hiding the document immediately hides viewer presence and cancels pending movement", () => {
  vi.useFakeTimers()
  const video = surface(), send = vi.fn(), controller = new AbortController()
  capturePointer(video, send, controller.signal, () => false)
  video.dispatchEvent(point("pointermove"))
  vi.advanceTimersByTime(20)
  video.dispatchEvent(point("pointermove", 210))
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true)
  try {
    document.dispatchEvent(new Event("visibilitychange"))
    expect(send).toHaveBeenNthCalledWith(2, { t: "presence", hidden: true })
    window.dispatchEvent(new Event("blur"))
    vi.advanceTimersByTime(20)
    expect(send).toHaveBeenCalledTimes(2)
  } finally {
    hidden.mockRestore()
    controller.abort()
  }
})

test("captured drag follows the image edge in the letterbox and hides only after release", () => {
  vi.useFakeTimers()
  const video = surface(), send = vi.fn(), controller = new AbortController()
  capturePointer(video, send, controller.signal)
  video.dispatchEvent(point("pointerdown"))
  video.dispatchEvent(point("pointermove", 410, 60))
  video.dispatchEvent(point("pointermove", 210, 40))
  vi.advanceTimersByTime(20)
  expect(send).toHaveBeenCalledTimes(2)
  expect(send).toHaveBeenLastCalledWith({ t: "move", x: 0.25, y: 0 })
  video.dispatchEvent(point("pointerup", 210, 40))
  expect(send).toHaveBeenNthCalledWith(3, { t: "button", x: 0.25, y: 0, button: "left", down: false })
  expect(send).toHaveBeenNthCalledWith(4, { t: "presence", hidden: true })
  controller.abort()
})

test("captured frame drag released in the letterbox ends at the image edge", () => {
  const video = surface(), send = vi.fn(), controller = new AbortController()
  capturePointer(video, send, controller.signal)
  video.dispatchEvent(point("pointerdown"))
  video.dispatchEvent(point("pointerup", 410, 40))
  expect(send).toHaveBeenNthCalledWith(2, { t: "button", x: 0.5, y: 0, button: "left", down: false })
  expect(send).toHaveBeenLastCalledWith({ t: "presence", hidden: true })
  controller.abort()
})
