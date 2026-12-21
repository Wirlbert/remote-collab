import { afterEach, expect, test, vi } from "vitest"
import { mount } from "./app"

afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

test("Host switch follows backend authorization and resets between sessions", () => {
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  const panel = document.getElementById("permissions")!
  const toggle = document.querySelector<HTMLInputElement>("#control")!
  expect(panel.hidden).toBe(true)
  ui.update({ status: "Connecting" })
  expect(panel.hidden).toBe(true)
  ui.shortcut(false)
  const connected = { status: "Connected" as const, peer: { host: true, name: "B" } }
  ui.update(connected)
  expect(panel.hidden).toBe(false)
  expect(panel.textContent).toContain("收回快捷鍵無法使用")
  expect(toggle.checked).toBe(false)
  toggle.click()
  expect(invoke).toHaveBeenCalledWith("set_control", { enabled: true })
  ui.control(true)
  ui.update({ ...connected, encoder: "軟體編碼" })
  expect(toggle.checked).toBe(true)
  expect(document.getElementById("status")!.textContent).toContain("對方可以操作")
  toggle.click()
  expect(invoke).toHaveBeenLastCalledWith("set_control", { enabled: false })
  ui.control(false)
  expect(toggle.checked).toBe(false)
  ui.control(true)
  ui.update({ status: "Ended" })
  expect(panel.hidden).toBe(true)
  ui.update(connected)
  expect(toggle.checked).toBe(false)
  expect(panel.textContent).toContain("隨時按 Ctrl+Alt+F12 收回")
})

test("Host states, name, encoding and disconnection", () => {
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  const action = document.querySelector<HTMLButtonElement>("#action")!
  const text = (id: string) => document.getElementById(id)!.textContent
  expect(text("status")).toBe("尚未連線")
  action.click()
  expect(invoke).toHaveBeenCalledWith("start_sharing", undefined)
  ui.update({ status: "Registering" })
  expect(text("title")).toBe("正在取得配對碼")
  ui.update({ status: "WaitingForGuest", code: "021345" })
  expect(text("code")).toBe("021345")
  expect(text("title")).toBe("等待連線")
  ui.update({ status: "Connecting" })
  expect(text("status")).toBe("連線中")
  expect(text("code")).toBe("")
  ui.update({ status: "Connected", peer: { name: "B", host: true }, encoder: "軟體編碼" })
  expect(text("hint")).toBe("B")
  expect(text("encoder")).toBe("軟體編碼")
  expect(document.getElementById("sharing")!.hidden).toBe(false)
  action.click()
  expect(invoke).toHaveBeenLastCalledWith("stop_sharing", undefined)
  ui.update({ status: "Ended", reason: "PeerLeft" })
  expect(text("hint")).toBe("對方已中斷連線")
  expect(document.getElementById("sharing")!.hidden).toBe(true)
  ui.update({ status: "Ended", reason: "SignalingUnreachable", signaling_url: "ws://test" })
  expect(text("hint")).toContain("無法連線信令伺服器 ws://test")
})

test.each([true, false, null])("consent choice %s is sent once", choice => {
  vi.useFakeTimers()
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  ui.update({ status: "AwaitingConsent", request_id: "id", guest_name: "<B>" })
  expect(document.querySelector("#guest-name")?.textContent).toBe("<B>")
  vi.advanceTimersByTime(29_000)
  expect(document.querySelector("#remaining")?.textContent).toBe("1 秒後自動拒絕")
  expect(invoke).not.toHaveBeenCalled()
  if (choice !== null) document.getElementById(choice ? "allow" : "deny")!.click()
  vi.advanceTimersByTime(2_000)
  expect(invoke).toHaveBeenCalledExactlyOnceWith("respond_consent", { requestId: "id", accept: choice ?? false })
  expect(document.querySelector("dialog")!.open).toBe(false)
})

test("a cancelled request closes the prompt and stops its countdown", () => {
  vi.useFakeTimers()
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  const dialog = document.querySelector("dialog")!
  ui.update({ status: "AwaitingConsent", request_id: "old", guest_name: "B" })
  expect(dialog.open).toBe(true)
  vi.advanceTimersByTime(29_000)
  ui.update({ status: "WaitingForGuest", code: "021345" })
  expect(dialog.open).toBe(false)
  expect(document.querySelector("#code")?.textContent).toBe("021345")
  expect(vi.getTimerCount()).toBe(0)
  ui.update({ status: "AwaitingConsent", request_id: "next", guest_name: "C" })
  vi.advanceTimersByTime(2_000)
  expect(dialog.open).toBe(true)
  expect(invoke).not.toHaveBeenCalled()
  document.getElementById("allow")!.click()
  expect(invoke).toHaveBeenCalledExactlyOnceWith("respond_consent", { requestId: "next", accept: true })
})

test.each([true, false])("recovery status preserves the session and permissions (host=%s)", host => {
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  if (!host) document.getElementById("watch")!.click()
  const connected = { status: "Connected" as const, peer: { host, name: "Peer" } }
  ui.update(connected)
  if (host) ui.control(true)
  const toggle = document.querySelector<HTMLInputElement>("#control")!
  const status = document.getElementById("status")!
  const previous = status.textContent
  ui.update({ ...connected, interrupted: true })
  if (host) {
    expect(toggle.checked).toBe(true)
    expect(toggle.disabled).toBe(true)
    toggle.click()
    expect(invoke).not.toHaveBeenCalledWith("set_control", expect.anything())
    expect(document.getElementById("sharing")!.hidden).toBe(false)
    ui.control(true)
  } else {
    expect(document.querySelector("video")!.hidden).toBe(false)
  }
  expect(status.textContent).toBe("連線不穩，正在重新連線…")
  ui.update({ ...connected, interrupted: false })
  expect(status.textContent).toBe(previous)
  expect(toggle.disabled).toBe(false)
  if (host) expect(toggle.checked).toBe(true)
  ui.update({ ...connected, interrupted: true })
  ui.update({ status: "Ended", reason: "NetworkLost" })
  expect(document.getElementById(host ? "hint" : "viewer-hint")!.textContent).toBe("網路中斷")
  expect(status.textContent).toBe("已中斷")
})

test("Host cursor switch saves independently of control and restores on failure", async () => {
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  const connected = { status: "Connected" as const, peer: { host: true, name: "B" } }
  ui.update(connected)
  const toggle = document.querySelector<HTMLInputElement>("#peer-cursor")!
  expect(toggle.checked).toBe(true)
  expect(toggle.parentElement?.textContent).toBe("顯示對方游標")
  toggle.click()
  expect(invoke).toHaveBeenCalledExactlyOnceWith("set_peer_cursor", { enabled: false })
  await Promise.resolve()
  expect(toggle.checked).toBe(false)
  ui.control(true)
  ui.update({ ...connected, encoder: "硬體編碼" })
  expect(toggle.checked).toBe(false)
  ui.update({ status: "Ended" })
  ui.update({ ...connected, show_peer_cursor: false })
  expect(toggle.checked).toBe(false)
  invoke.mockRejectedValueOnce("設定寫入失敗")
  toggle.click()
  await Promise.resolve()
  expect(invoke).toHaveBeenLastCalledWith("set_peer_cursor", { enabled: true })
  expect(toggle.checked).toBe(false)
  expect(document.querySelector("#error")?.textContent).toBe("設定寫入失敗")
})

test.each([true, false])("Host audio consent and live switch (enabled=%s)", async enabled => {
  vi.useFakeTimers()
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  ui.update({ status: "AwaitingConsent", request_id: "a", guest_name: "B", share_audio: enabled })
  const notice = document.getElementById("consent-audio")!
  expect(notice.hidden).toBe(!enabled)
  expect(notice.textContent).toBe("對方也會聽到這台電腦播放的聲音")
  const connected = { status: "Connected" as const, peer: { host: true, name: "B" }, share_audio: enabled }
  ui.update(connected)
  const toggle = document.querySelector<HTMLInputElement>("#share-audio")!
  expect(toggle.checked).toBe(enabled)
  expect(document.getElementById("audio-info")?.textContent).toBe("對方會聽到這台電腦播放的所有聲音")
  ui.update({ ...connected, audio_unavailable: true })
  expect(document.getElementById("audio-error")?.textContent).toBe(enabled ? "無法擷取這台電腦的聲音" : "")
  expect(toggle.disabled).toBe(false)
  toggle.click()
  await Promise.resolve()
  expect(invoke).toHaveBeenCalledExactlyOnceWith("set_share_audio", { enabled: !enabled })
  expect(toggle.checked).toBe(!enabled)
  expect(document.getElementById("audio-error")?.textContent).toBe("")
  ui.update({ status: "Ended" })
})
