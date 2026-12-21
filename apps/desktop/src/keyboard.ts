import { position, type SendInput } from "./pointer"

const keys = new Set([
  "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Enter", "NumpadEnter", "Backspace",
  "Delete", "Tab", "Escape", "Home", "End", "PageUp", "PageDown", "Insert",
  ...Array.from({ length: 12 }, (_, i) => "F" + (i + 1)),
])
const shortcuts = new Map([
  ["KeyC", "copy"], ["KeyX", "cut"], ["KeyV", "paste"], ["KeyA", "selectAll"], ["KeyZ", "undo"],
])
const reasons = new Map([
  ["elevated", "此視窗以較高權限執行，無法遠端操作"],
  ["uwp", "此類型的視窗（市集/新式 App）目前無法遠端操作"],
  ["nonclient", "這個視窗不允許遠端移動或調整大小"],
  ["menu", "這個選單無法遠端開啟，請改用鍵盤操作"],
  ["own-window", "無法操作遠端協作程式本身"],
  ["no-target", "請先點擊要輸入的視窗"],
])

export function blockedReporter(show: (message: string) => void) {
  const last = new Map<string, number>()
  return (reason: string) => {
    const message = reasons.get(reason)
    const now = performance.now()
    if (!message || now - (last.get(reason) ?? -Infinity) < 3000) return
    last.set(reason, now)
    show(message)
  }
}

export function captureKeyboard(video: HTMLVideoElement, send: SendInput,
  show: (message: string) => void, signal: AbortSignal) {
  const area = document.createElement("textarea")
  area.className = "remote-keyboard"
  area.setAttribute("aria-label", "輸入至遠端視窗")
  area.autocomplete = "off"
  area.spellcheck = false
  area.tabIndex = -1
  video.after(area)
  let composing = false
  let committed = ""
  const held = new Set<string>()
  const hint = "remoteCollab.shortcutHint"
  let warned = false
  function text(value: string) {
    area.value = ""
    const chars = Array.from(value)
    for (let i = 0; i < chars.length; i += 256)
      send({ t: "text", text: chars.slice(i, i + 256).join("") })
  }
  video.addEventListener("pointerdown", event => {
    if (position(video, event)) area.focus({ preventScroll: true })
  }, { signal })
  area.addEventListener("compositionstart", () => { composing = true; committed = "" })
  area.addEventListener("compositionend", event => {
    composing = false
    committed = event.data
    text(committed)
  })
  area.addEventListener("input", event => {
    const input = event as InputEvent
    if (composing || input.isComposing) return
    // Some IMEs issue one more input event after compositionend.
    const value = area.value || input.data || ""
    if (value !== committed) text(value)
    committed = ""
    area.value = ""
  })
  area.addEventListener("keydown", event => {
    if (composing || event.isComposing || event.key === "Process") return
    committed = ""
    if (event.ctrlKey || event.metaKey) {
      const name = shortcuts.get(event.code)
      event.preventDefault()
      if (name) {
        send({ t: "shortcut", name })
        if (!warned) {
          warned = true
          try {
            if (localStorage.getItem(hint)) return
            localStorage.setItem(hint, "1")
          } catch { /* Keep the per-session hint if storage is unavailable. */ }
          show("部分快捷鍵可能無效")
        }
        return
      }
    }
    if (keys.has(event.code)) {
      event.preventDefault()
      held.add(event.code)
      send({ t: "key", code: event.code, down: true })
    }
  })
  area.addEventListener("keyup", event => {
    if (held.delete(event.code)) {
      event.preventDefault()
      send({ t: "key", code: event.code, down: false })
    }
  })
  area.addEventListener("blur", () => {
    if (held.size && document.hasFocus()) send({ t: "release" })
    held.clear()
    committed = ""
    composing = false
    area.value = ""
  })
  signal.addEventListener("abort", () => area.remove(), { once: true })
}
