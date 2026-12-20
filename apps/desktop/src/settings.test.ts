import { expect, test, vi } from "vitest"
import { mount } from "./app"

test("offline settings save an empty STUN list", async () => {
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
  const config = { device_name: "Alice", signaling_url: "ws://host/ws", stun_servers: ["stun:example.org"] }
  const invoke = vi.fn().mockResolvedValue(config)
  mount(document.body, invoke)
  document.getElementById("settings")!.click()
  await Promise.resolve()
  expect(document.querySelector("textarea")!.value).toBe("stun:example.org")
  document.querySelector("textarea")!.value = ""
  document.querySelector<HTMLFormElement>("#settings-form")!.requestSubmit()
  expect(invoke).toHaveBeenLastCalledWith("save_config", { settings: { ...config, stun_servers: [] } })
})
