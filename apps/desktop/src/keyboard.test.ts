import { onTestFinished, afterEach, expect, test, vi } from "vitest"
import { blockedReporter, captureKeyboard } from "./keyboard"

afterEach(() => { vi.useRealTimers(); document.body.replaceChildren() })

function setup() {
  const video = document.createElement("video")
  document.body.append(video)
  const send = vi.fn(), show = vi.fn()
  const controller = new AbortController()
  onTestFinished(() => controller.abort())
  const keyboard = captureKeyboard(video, send, show, controller.signal)
  const area = document.querySelector("textarea")!
  const key = (code: string, options = {}, type = "keydown") => {
    const event = new KeyboardEvent(type, { code, cancelable: true, ...options })
    area.dispatchEvent(event)
    return event
  }
  return { area, key, send, show, controller, keyboard }
}

test("commits Chinese composition once, ignoring intermediate events and the final echo", () => {
  const { area, key, send } = setup()
  area.dispatchEvent(new CompositionEvent("compositionstart"))
  key("Enter", { key: "Process" })
  area.dispatchEvent(new InputEvent("input", { data: "ㄋ", isComposing: true }))
  expect(send).not.toHaveBeenCalled()
  area.dispatchEvent(new CompositionEvent("compositionend", { data: "你好" }))
  area.dispatchEvent(new InputEvent("input", { data: "你好" }))
  expect(send).toHaveBeenCalledExactlyOnceWith({ t: "text", text: "你好" })
  expect(area.value).toBe("")
})

test("prevents local editing, forwards press and release, and sends printable text only once", () => {
  const { area, key, send, controller } = setup()
  expect(key("Backspace").defaultPrevented).toBe(true)
  key("Backspace", {}, "keyup")
  expect(key("KeyA").defaultPrevented).toBe(false)
  area.value = "a"
  area.dispatchEvent(new InputEvent("input"))
  key("KeyA", {}, "keyup")
  expect(send.mock.calls).toEqual([
    [{ t: "key", code: "Backspace", down: true }],
    [{ t: "key", code: "Backspace", down: false }],
    [{ t: "text", text: "a" }],
  ])
  controller.abort()
  expect(area.isConnected).toBe(false)
})

test("routes modified keys, editing, text and function keys without local defaults", () => {
  const { area, key, send, show } = setup()
  expect(key("KeyS", { ctrlKey: true }).defaultPrevented).toBe(true)
  expect(key("KeyC", { ctrlKey: true }).defaultPrevented).toBe(true)
  key("KeyC", { ctrlKey: true, shiftKey: true })
  expect(key("KeyA", { shiftKey: true }).defaultPrevented).toBe(false)
  area.dispatchEvent(new InputEvent("input", { data: "A" }))
  expect(key("F5").defaultPrevented).toBe(true)
  key("F5", {}, "keyup")
  expect(key("AltLeft", { key: "Alt" }).defaultPrevented).toBe(true)
  key("F4", { altKey: true })
  key("MetaLeft", { ctrlKey: true })
  key("KeyA", { metaKey: true })
  key("Delete", { ctrlKey: true, altKey: true })
  key("Tab", { altKey: true })
  expect(send.mock.calls.map(([msg]) => msg)).toEqual([
    { t: "combo", code: "KeyS", ctrl: true, alt: false, shift: false },
    { t: "shortcut", name: "copy" },
    { t: "combo", code: "KeyC", ctrl: true, alt: false, shift: true },
    { t: "text", text: "A" },
    { t: "key", code: "F5", down: true },
    { t: "key", code: "F5", down: false },
    { t: "combo", code: "F4", ctrl: false, alt: true, shift: false },
  ])
  expect(show).not.toHaveBeenCalled()
})

test("unverified warnings are per combo for ten seconds and reset on target change", () => {
  vi.useFakeTimers()
  const { key, show, keyboard } = setup()
  const report = (code: string) => {
    key(code, { ctrlKey: true })
    keyboard.unverified()
  }
  report("KeyT")
  expect(show).toHaveBeenCalledWith("這個快捷鍵可能沒有作用")
  report("KeyS")
  vi.advanceTimersByTime(9999)
  report("KeyT")
  expect(show).toHaveBeenCalledTimes(2)
  vi.advanceTimersByTime(1)
  report("KeyT")
  keyboard.targetChanged()
  report("KeyT")
  expect(show).toHaveBeenCalledTimes(4)
})

test("blocked messages are throttled separately for three seconds", () => {
  vi.useFakeTimers()
  const show = vi.fn(), report = blockedReporter(show)
  for (const reason of ["elevated", "uwp", "nonclient", "menu", "own-window", "no-target"]) report(reason)
  expect(show).toHaveBeenCalledWith("這個視窗不允許遠端移動或調整大小")
  expect(show).toHaveBeenCalledWith("這個選單無法遠端開啟，請改用鍵盤操作")
  vi.advanceTimersByTime(2999)
  report("uwp")
  expect(show).toHaveBeenCalledTimes(6)
  vi.advanceTimersByTime(1)
  report("uwp")
  expect(show).toHaveBeenCalledTimes(7)
  expect(show).toHaveBeenLastCalledWith("此類型的視窗（市集/新式 App）目前無法遠端操作")
})
