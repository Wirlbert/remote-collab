import { expect, test, vi } from "vitest"
import { mount } from "./app"

test("offline settings save an empty STUN list", async () => {
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
  const config = { share_audio: false, show_peer_cursor: false, device_name: "Alice", signaling_url: "ws://host/ws", stun_servers: ["stun:example.org"] }
  const invoke = vi.fn().mockResolvedValue(config)
  mount(document.body, invoke)
  document.getElementById("settings")!.click()
  await Promise.resolve()
  const audio = document.querySelector<HTMLInputElement>('#settings-form input[name="audio"]')!
  expect(audio.checked).toBe(false)
  audio.click()
  const url = document.querySelector<HTMLInputElement>('#settings-form input[name="url"]')!
  expect(url.placeholder).toBe("預設使用公開伺服器")
  expect(url.value).toBe(config.signaling_url)
  expect(document.querySelector("#settings-form small")!.textContent).toBe(
    "預設使用公開伺服器；區網離線時改填區網信令位址並清空 STUN。",
  )
  expect(document.querySelector("textarea")!.value).toBe("stun:example.org")
  document.querySelector("textarea")!.value = ""
  document.querySelector<HTMLFormElement>("#settings-form")!.requestSubmit()
  expect(invoke).toHaveBeenLastCalledWith("save_config", { settings: { ...config, share_audio: true, stun_servers: [] } })
})
