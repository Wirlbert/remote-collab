import { afterEach, expect, test, vi } from "vitest"
import { mount } from "./app"

afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers() })

function mockPeerConnection() {
  const pc = {
    addTransceiver: vi.fn(), addIceCandidate: vi.fn(), close: vi.fn(),
    setRemoteDescription: vi.fn(), setLocalDescription: vi.fn(),
    createAnswer: vi.fn().mockResolvedValue({ type: "answer", sdp: "local" }),
    onicecandidate: vi.fn(), ontrack: vi.fn(), ondatachannel: vi.fn(),
  }
  vi.stubGlobal("RTCPeerConnection", class { constructor() { return pc } })
  return pc
}

test("queues early candidates, answers recvonly and reports local ICE", async () => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const send = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, send)
  document.getElementById("watch")!.click()
  const input = document.querySelector<HTMLInputElement>("#pair")!
  input.value = "001234"
  document.querySelector("form")!.requestSubmit()
  expect(send).toHaveBeenCalledWith("join", { code: "001234" })
  ui.update({ status: "AwaitingHostApproval" })
  expect(document.querySelector("#viewer-title")?.textContent).toBe("等待對方同意")
  ui.update({ status: "Connecting", stun_servers: [] })
  const candidate = { kind: "candidate" as const, candidate: "candidate:1" }
  await ui.remote(candidate)
  await ui.remote({ kind: "offer", sdp: "remote" })
  expect(pc.addTransceiver).toHaveBeenCalledWith("video", { direction: "recvonly" })
  expect(pc.setRemoteDescription).toHaveBeenCalledBefore(pc.addIceCandidate)
  expect(pc.addIceCandidate).toHaveBeenCalledWith(candidate)
  expect(send).toHaveBeenCalledWith("send_local_sdp", { sdp: "local" })
  pc.onicecandidate({ candidate: { toJSON: () => ({ candidate: "here" }) } })
  expect(send).toHaveBeenCalledWith("send_local_candidate", { payload: { kind: "candidate", candidate: "here" } })
  const receiver = { jitterBufferTarget: 100 }
  const stream = {}
  pc.ontrack({ track: { kind: "video" }, streams: [stream], receiver })
  expect(receiver.jitterBufferTarget).toBe(0)
  const video = document.querySelector("video")!
  expect(video.srcObject).toBe(stream)
  const channel = { label: "control", readyState: "open", send: vi.fn() }
  pc.ondatachannel({ channel })
  ui.update({ status: "Connected" })
  video.click()
  video.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }))
  expect(channel.send).not.toHaveBeenCalled()
  vi.advanceTimersByTime(2000)
  expect(channel.send).toHaveBeenCalledWith('{"t":"ping"}')
  ui.update({ status: "Ended", reason: "PeerLeft" })
  expect(document.getElementById("viewer-hint")?.textContent).toBe("對方已中斷連線")
  expect(pc.close).toHaveBeenCalled()
  expect(video.srcObject).toBeNull()
})

test("Guest waits for UserLeft before sending bye and closing the connection", async () => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const send = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, send)
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  const channel = { label: "control", readyState: "open", send: vi.fn() }
  pc.ondatachannel({ channel })
  ui.update({ status: "Connected" })

  document.getElementById("leave")!.click()
  expect(send).toHaveBeenLastCalledWith("leave", undefined)
  // The command only queues Leave. Early teardown can trigger peer.left from the Host.
  await vi.advanceTimersByTimeAsync(0)
  expect(channel.send).not.toHaveBeenCalled()
  expect(pc.close).not.toHaveBeenCalled()

  ui.update({ status: "Ended", reason: "UserLeft" })
  expect(document.getElementById("viewer-hint")?.textContent).toBe("您已中斷連線")
  expect(channel.send).toHaveBeenCalledExactlyOnceWith('{"t":"bye"}')
  expect(pc.close).toHaveBeenCalled()
  expect(vi.getTimerCount()).toBe(0)
})

test("only an open input channel with an active grant sends input", async () => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected" })
  const input = { label: "input", readyState: "open", send: vi.fn() }
  const channel = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel: input })
  pc.ondatachannel({ channel })
  const status = document.getElementById("status")!
  const video = document.querySelector("video")!
  expect(status.textContent).toContain("僅觀看")
  window.dispatchEvent(new Event("blur"))
  expect(input.send).not.toHaveBeenCalled()
  const grant = (enabled: boolean) => channel.onmessage({ data: JSON.stringify({ t: "control", enabled }) })
  grant(true)
  expect(status.textContent).toContain("可以操作")
  expect(video.style.pointerEvents).toBe("auto")
  channel.onmessage({ data: '{"t":"input.blocked","reason":"own-window"}' })
  expect(document.querySelector(".remote-tip")?.textContent).toBe("無法操作遠端協作程式本身")
  expect(document.querySelector(".remote-keyboard")).not.toBeNull()
  window.dispatchEvent(new Event("blur"))
  expect(input.send).toHaveBeenCalledExactlyOnceWith('{"v":1,"t":"release"}')
  grant(false)
  expect(document.querySelector(".remote-tip")).toBeNull()
  expect(document.querySelector(".remote-keyboard")).toBeNull()
  expect(video.style.pointerEvents).toBe("none")
  expect(status.textContent).toContain("僅觀看")
  window.dispatchEvent(new Event("blur"))
  expect(input.send).toHaveBeenCalledOnce()
  ui.update({ status: "Ended" })
})

test("Guest failure messages", () => {
  const ui = mount(document.body, vi.fn())
  document.getElementById("watch")!.click()
  for (const [reason, text] of Object.entries({
    InvalidCode: "配對碼無效或已過期", Timeout: "對方未回應", Rejected: "對方拒絕連線",
    IceFailed: "無法建立直接連線（網路限制）", NetworkLost: "網路中斷",
  })) {
    ui.update({ status: "Ended", reason })
    expect(document.getElementById("viewer-hint")?.textContent).toBe(text)
  }
})
