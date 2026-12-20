import { afterEach, expect, test, vi } from "vitest"
import { mount } from "./app"

afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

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
