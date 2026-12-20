import { afterEach, expect, test, vi } from "vitest"
import { blockedReporter, captureKeyboard } from "./keyboard"

afterEach(() => { localStorage.clear(); vi.useRealTimers(); document.body.replaceChildren() })

function setup() {
  const video = document.createElement("video")
  document.body.append(video)
  const send = vi.fn(), show = vi.fn()
  const controller = new AbortController()
  captureKeyboard(video, send, show, controller.signal)
  const area = document.querySelector("textarea")!
  const key = (code: string, options = {}, type = "keydown") => {
    const event = new KeyboardEvent(type, { code, cancelable: true, ...options })
    area.dispatchEvent(event)
    return event
  }
  return { area, key, send, show, controller }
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

test("Ctrl and Meta editing commands use one persistent hint", () => {
  const { key, send, show } = setup()
  expect(key("KeyC", { ctrlKey: true }).defaultPrevented).toBe(true)
  expect(send).toHaveBeenLastCalledWith({ t: "shortcut", name: "copy" })
  key("KeyA", { metaKey: true })
  expect(send).toHaveBeenLastCalledWith({ t: "shortcut", name: "selectAll" })
  expect(show).toHaveBeenCalledExactlyOnceWith("部分快捷鍵可能無效")
})

test("blocked messages are throttled separately for three seconds", () => {
  vi.useFakeTimers()
  const show = vi.fn(), report = blockedReporter(show)
  for (const reason of ["elevated", "uwp", "nonclient", "own-window", "no-target"]) report(reason)
  expect(show).toHaveBeenCalledWith("目前不支援視窗框線上的操作（移動、調整大小、捲軸、選單列），請改用滾輪或鍵盤")
  vi.advanceTimersByTime(2999)
  report("uwp")
  expect(show).toHaveBeenCalledTimes(5)
  vi.advanceTimersByTime(1)
  report("uwp")
  expect(show).toHaveBeenCalledTimes(6)
  expect(show).toHaveBeenLastCalledWith("此類型的視窗（市集/新式 App）目前無法遠端操作")
})
