import { afterEach, expect, test, vi } from "vitest"
import { mount } from "./app"

afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers() })

function mockPeerConnection() {
  const pc = {
    iceConnectionState: "new", oniceconnectionstatechange: vi.fn(), created: vi.fn(),
    addTransceiver: vi.fn(), addIceCandidate: vi.fn(), close: vi.fn(),
    setRemoteDescription: vi.fn(), setLocalDescription: vi.fn(),
    createAnswer: vi.fn().mockResolvedValue({ type: "answer", sdp: "local" }),
    onicecandidate: vi.fn(), ontrack: vi.fn(), ondatachannel: vi.fn(),
  }
  vi.stubGlobal("RTCPeerConnection", class { constructor() { pc.created(); return pc } })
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
  const save = () => window.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyS", ctrlKey: true, cancelable: true }))
  expect(save()).toBe(true)
  expect(input.send).not.toHaveBeenCalled()
  grant(true)
  expect(save()).toBe(false)
  expect(JSON.parse(input.send.mock.calls[0][0])).toMatchObject({ t: "combo", code: "KeyS" })
  channel.onmessage({ data: '{"t":"combo.unverified"}' })
  expect(document.querySelector(".remote-tip")?.textContent).toBe("這個快捷鍵可能沒有作用")
  input.send.mockClear()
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
  expect(video.style.pointerEvents).toBe("auto")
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

test("answers a restart offer on the original PeerConnection", async () => {
  const pc = mockPeerConnection()
  const send = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, send)
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "first" })
  ui.update({ status: "Connected" })
  pc.createAnswer.mockResolvedValue({ type: "answer", sdp: "second answer" })
  await ui.remote({ kind: "offer", sdp: "second" })
  expect(pc.created).toHaveBeenCalledOnce()
  expect(pc.addTransceiver).toHaveBeenCalledOnce()
  expect(pc.setRemoteDescription).toHaveBeenLastCalledWith({ type: "offer", sdp: "second" })
  expect(pc.setLocalDescription).toHaveBeenCalledTimes(2)
  expect(send).toHaveBeenLastCalledWith("send_local_sdp", { sdp: "second answer" })
  expect(pc.close).not.toHaveBeenCalled()
  ui.update({ status: "Ended" })
})

test.each(["disconnected", "failed"])("blocks all input during %s until ordered resync", async state => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected" })
  const input = { label: "input", readyState: "open", send: vi.fn() }
  const control = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel: input })
  pc.ondatachannel({ channel: control })
  const notice = (data: string) => control.onmessage({ data })
  notice('{"t":"control","enabled":true}')
  const video = document.querySelector("video")!
  Object.defineProperties(video, { videoWidth: { value: 800 }, videoHeight: { value: 600 } })
  video.getBoundingClientRect = () => new DOMRect(0, 0, 800, 600)
  video.setPointerCapture = vi.fn()
  const click = () => video.dispatchEvent(new MouseEvent("pointerdown", { clientX: 400, clientY: 300 }))
  const type = (area: HTMLTextAreaElement) => area.dispatchEvent(new InputEvent("input", { data: "字" }))
  const oldArea = document.querySelector<HTMLTextAreaElement>("textarea.remote-keyboard")!
  pc.iceConnectionState = state
  pc.oniceconnectionstatechange()
  vi.advanceTimersByTime(4000)
  expect(document.querySelector(".remote-tip")?.textContent).toBe("重新連線中，暫時無法操作")
  click()
  type(oldArea)
  window.dispatchEvent(new Event("blur"))
  notice('{"t":"resync","epoch":-1}')
  notice('{"t":"control","enabled":true}')
  pc.iceConnectionState = "connected"
  pc.oniceconnectionstatechange()
  click()
  expect(input.send).not.toHaveBeenCalled()
  notice('{"t":"resync","epoch":9}')
  expect(document.querySelector(".remote-tip")).toBeNull()
  click()
  type(document.querySelector<HTMLTextAreaElement>("textarea.remote-keyboard")!)
  expect(input.send.mock.calls.map(([s]) => JSON.parse(s))).toEqual([
    { t: "resync", epoch: 9 },
    { v: 1, t: "button", x: 0.5, y: 0.5, button: "left", down: true },
    { v: 1, t: "text", text: "字" },
  ])
  pc.iceConnectionState = "disconnected"
  pc.oniceconnectionstatechange()
  notice('{"t":"control","enabled":false}')
  notice('{"t":"resync","epoch":10}')
  expect(input.send).toHaveBeenCalledTimes(3)
  pc.iceConnectionState = "completed"
  pc.oniceconnectionstatechange()
  click()
  expect(input.send).toHaveBeenCalledTimes(4)
  expect(input.send).toHaveBeenLastCalledWith('{"t":"resync","epoch":10}')
  expect(document.getElementById("status")?.textContent).toContain("僅觀看")
  ui.update({ status: "Ended" })
})

async function menuFixture(openInitially = true) {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected" })
  const input = { label: "input", readyState: "open", send: vi.fn() }
  const control = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel: input })
  pc.ondatachannel({ channel: control })
  const notice = (data: object) => control.onmessage({ data: JSON.stringify(data) })
  const video = document.querySelector("video")!
  Object.defineProperties(video, { videoWidth: { value: 1920 }, videoHeight: { value: 1080 } })
  video.getBoundingClientRect = () => new DOMRect(10, 20, 800, 600)
  video.setPointerCapture = vi.fn()
  notice({ t: "control", enabled: true })
  const open = () => notice({ t: "menu.open", token: 7, x: 0.25, y: 0.2, items: [
    { label: "停用", id: 1, enabled: false, checked: false },
    { label: "儲存(&S)\tCtrl+S", id: 100, enabled: true, checked: true },
    { separator: true },
    { label: "A && B", enabled: true, items: [{ label: "文件", id: 102, enabled: true }] },
  ] })
  const key = (key: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key, code: key }))
  if (openInitially) open()
  return { input, video, notice, pc, open, key, end: () => ui.update({ status: "Ended" }) }
}

test("menu uses the contained image and Enter selects the first enabled command", async () => {
  const { input, key, end } = await menuFixture()
  const panel = document.querySelector<HTMLElement>(".remote-menu")!
  expect([panel.style.left, panel.style.top]).toEqual(["210px", "185px"])
  const rows = panel.querySelectorAll("button")
  expect(rows[0].disabled).toBe(true)
  rows[0].click()
  expect(input.send).not.toHaveBeenCalled()
  expect(rows[1].querySelector("span")?.textContent).toBe("儲存(S)")
  expect(rows[1].querySelector("kbd")?.textContent).toBe("Ctrl+S")
  expect(rows[1].getAttribute("aria-checked")).toBe("true")
  expect(rows[2].textContent).toBe("A & B")
  expect(panel.querySelector("hr")).not.toBeNull()
  key("Enter")
  expect(input.send).toHaveBeenCalledExactlyOnceWith('{"v":1,"t":"menu","token":7,"id":100}')
  expect(panel.isConnected).toBe(false)
  end()
})

test("local menu isolates remote keys, text, wheel and outside clicks, and closes on Esc", async () => {
  const { input, video, key, open, end } = await menuFixture()
  const area = document.querySelector("textarea.remote-keyboard")!
  area.dispatchEvent(new KeyboardEvent("keydown", { code: "F2", bubbles: true }))
  area.dispatchEvent(new InputEvent("input", { data: "字" }))
  video.dispatchEvent(new WheelEvent("wheel", { clientX: 200, clientY: 200, deltaY: 20 }))
  key("Escape")
  expect(document.querySelector(".remote-menu")).toBeNull()
  open()
  for (const type of ["pointerdown", "pointerup"]) video.dispatchEvent(new MouseEvent(type, {
    bubbles: true, cancelable: true, clientX: 200, clientY: 200,
  }))
  expect(document.querySelector(".remote-menu")).toBeNull()
  expect(input.send).not.toHaveBeenCalled()
  end()
})

test("arrows navigate submenus and a mouse command sends the leaf id", async () => {
  const { input, key, end } = await menuFixture()
  key("ArrowDown")
  key("ArrowRight")
  expect(document.querySelectorAll(".remote-menu")).toHaveLength(2)
  key("ArrowLeft")
  expect(document.querySelectorAll(".remote-menu")).toHaveLength(1)
  key("ArrowUp")
  expect(document.activeElement?.textContent).toContain("儲存")
  document.querySelector<HTMLButtonElement>(".remote-menu [aria-haspopup=menu]")!.click()
  document.querySelectorAll<HTMLButtonElement>(".remote-menu button")[3].click()
  expect(input.send).toHaveBeenCalledExactlyOnceWith('{"v":1,"t":"menu","token":7,"id":102}')
  end()
})

test.each(["revoke", "disconnect", "end"])("menu closes on %s without sending a command", async action => {
  const { input, pc, notice, open, end } = await menuFixture()
  expect(document.querySelector(".remote-menu")).not.toBeNull()
  if (action === "revoke") notice({ t: "control", enabled: false })
  if (action === "disconnect") {
    pc.iceConnectionState = "disconnected"
    pc.oniceconnectionstatechange()
  }
  if (action === "end") end()
  open()
  expect(document.querySelector(".remote-menu")).toBeNull()
  expect(input.send).not.toHaveBeenCalled()
  end()
})

test("menu moves inside the viewport and rejects an invalid command", async () => {
  const { notice, open, end } = await menuFixture()
  const width = vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(240)
  const height = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(200)
  try {
    vi.stubGlobal("innerWidth", 400)
    vi.stubGlobal("innerHeight", 300)
    open()
    notice({ t: "menu.open", token: -1, x: 0, y: 0, items: [{ id: -2, label: "invalid", enabled: true }] })
    const panel = document.querySelector<HTMLElement>(".remote-menu")!
    expect([panel.style.left, panel.style.top]).toEqual(["160px", "100px"])
  } finally {
    width.mockRestore()
    height.mockRestore()
    end()
  }
})

test("F11 stays local, preserves contained video coordinates and exits on Ended", async () => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const invoke = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, invoke)
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected" })
  const input = { label: "input", readyState: "open", send: vi.fn() }
  const control = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel: input })
  pc.ondatachannel({ channel: control })
  const f11 = () => {
    const e = new KeyboardEvent("keydown", { code: "F11", bubbles: true, cancelable: true })
    ;(document.querySelector(".remote-keyboard") ?? window).dispatchEvent(e)
    expect(e.defaultPrevented).toBe(true)
  }
  f11()
  expect(invoke).toHaveBeenLastCalledWith("set_fullscreen", { on: true })
  const bar = document.getElementById("fullscreen-bar")!
  const move = (clientY: number) => window.dispatchEvent(new MouseEvent("pointermove", { clientY }))
  move(6)
  expect(bar.classList.contains("revealed")).toBe(false)
  move(5)
  move(80)
  vi.advanceTimersByTime(1999)
  expect(bar.classList.contains("revealed")).toBe(true)
  vi.advanceTimersByTime(1)
  expect(bar.classList.contains("revealed")).toBe(false)
  control.onmessage({ data: '{"t":"control","enabled":true}' })
  f11()
  expect(invoke).toHaveBeenLastCalledWith("set_fullscreen", { on: false })
  expect(input.send).not.toHaveBeenCalled()
  const video = document.querySelector("video")!
  Object.defineProperties(video, { videoWidth: { value: 1920 }, videoHeight: { value: 1080 } })
  video.setPointerCapture = vi.fn()
  const click = (width: number, height: number) => {
    video.getBoundingClientRect = () => new DOMRect(0, 0, width, height)
    for (const type of ["pointerdown", "pointerup"])
      video.dispatchEvent(new MouseEvent(type, { clientX: width / 4, clientY: height / 2 }))
  }
  click(800, 600)
  f11()
  click(1920, 1080)
  expect(input.send.mock.calls[0]).toEqual(input.send.mock.calls[2])
  expect(input.send).toHaveBeenCalledTimes(4)
  ui.fullscreen(false)
  expect(document.body.classList.contains("fullscreen")).toBe(false)
  f11()
  bar.querySelector("button")!.click()
  expect(invoke).toHaveBeenLastCalledWith("set_fullscreen", { on: false })
  f11()
  ui.update({ status: "Ended", reason: "PeerLeft" })
  expect(invoke).toHaveBeenLastCalledWith("set_fullscreen", { on: false })
  expect(document.body.classList.contains("fullscreen")).toBe(false)
  expect(document.getElementById("viewer-hint")?.textContent).toBe("對方已中斷連線")
})

test("system keys and the window picker require control and work in the fullscreen bar", async () => {
  const { input, key, notice, end } = await menuFixture(false)
  const toolbar = document.getElementById("system-keys")!
  const click = (name: string) => Array.from(toolbar.querySelectorAll("button"))
    .find(button => button.textContent === name)!.click()
  expect(toolbar.hidden).toBe(false)
  expect(toolbar.textContent).toContain("Win 與 Ctrl+Alt+Del 會影響對方整個桌面，因此不提供")
  key("F11")
  expect(document.body.classList.contains("fullscreen")).toBe(true)
  expect(document.querySelector("#fullscreen-bar")?.contains(toolbar)).toBe(true)
  click("送出 F11")
  expect(document.body.classList.contains("fullscreen")).toBe(true)
  click("Alt+F4")
  click("Alt+Space")
  click("切換視窗")
  notice({ t: "windows", token: -1, items: [] })
  expect(document.querySelector(".remote-menu")).toBeNull()
  const list = { t: "windows", token: 9, items: [{ id: 0, title: "編輯器" }, { id: 1, title: "<b>A & B</b>" }] }
  notice(list)
  const rows = document.querySelectorAll<HTMLButtonElement>(".remote-menu button")
  expect(rows[1].textContent).toBe("<b>A & B</b>")
  rows[1].click()
  expect(document.activeElement).toBe(document.querySelector(".remote-keyboard"))
  expect(input.send.mock.calls.map(([s]) => JSON.parse(s))).toEqual([
    { v: 1, t: "key", code: "F11", down: true },
    { v: 1, t: "key", code: "F11", down: false },
    { v: 1, t: "combo", code: "F4", ctrl: false, alt: true, shift: false },
    { v: 1, t: "combo", code: "Space", ctrl: false, alt: true, shift: false },
    { v: 1, t: "windows" },
    { v: 1, t: "window.raise", token: 9, id: 1 },
  ])
  notice(list)
  notice({ t: "control", enabled: false })
  expect(toolbar.hidden).toBe(true)
  expect(document.querySelector(".remote-menu")).toBeNull()
  click("Alt+F4")
  expect(input.send).toHaveBeenCalledTimes(6)
  end()
})

test("viewers point without injecting, grants reuse move and recovery waits for resync", async () => {
  const { input, video, pc, notice, end } = await menuFixture(false)
  notice({ t: "control", enabled: false })
  const dispatch = (type: string, x = 410, y = 320) => video.dispatchEvent(
    new MouseEvent(type, { clientX: x, clientY: y, cancelable: true }),
  )
  const frame = () => vi.advanceTimersByTime(20)
  const messages = () => input.send.mock.calls.map(([s]) => JSON.parse(s))
  const hidden = { v: 1, t: "presence", hidden: true }
  const point = { v: 1, t: "presence", x: 0.5, y: 0.5 }
  expect(video.style.pointerEvents).toBe("auto")
  for (const type of ["pointerdown", "pointerup", "contextmenu", "wheel"]) expect(dispatch(type)).toBe(true)
  expect(dispatch("pointermove", 110)).toBe(true)
  expect(dispatch("pointermove")).toBe(true)
  frame()
  dispatch("pointermove", 410.1)
  frame()
  expect(messages()).toEqual([point])
  dispatch("pointermove", 210)
  dispatch("pointermove", 410, 40)
  dispatch("pointerleave")
  frame()
  expect(messages()).toEqual([point, hidden])
  for (const leave of [() => dispatch("pointerleave"), () => window.dispatchEvent(new Event("blur"))]) {
    input.send.mockClear()
    dispatch("pointermove")
    frame()
    leave()
    expect(messages()).toEqual([point, hidden])
  }
  notice({ t: "control", enabled: true })
  input.send.mockClear()
  dispatch("pointermove")
  frame()
  expect(messages()).toEqual([{ ...point, t: "move" }])
  input.send.mockClear()
  dispatch("pointermove", 100)
  pc.iceConnectionState = "disconnected"
  pc.oniceconnectionstatechange()
  notice({ t: "control", enabled: false })
  dispatch("pointermove")
  frame()
  pc.iceConnectionState = "connected"
  pc.oniceconnectionstatechange()
  dispatch("pointermove")
  frame()
  expect(messages()).toEqual([])
  notice({ t: "resync", epoch: 2 })
  dispatch("pointermove")
  frame()
  expect(messages()).toEqual([{ t: "resync", epoch: 2 }, point])
  end()
  expect(video.style.pointerEvents).toBe("none")
})

test("Host cursor follows contained video, fullscreen and stream size until hidden or stale", async () => {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  const name = "主機🦀".repeat(8)
  const peer = { host: false, name: name + "<long>" }
  ui.update({ status: "Connecting", peer })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected", peer })
  const control = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel: control })
  const video = document.querySelector("video")!
  let width = 1920
  Object.defineProperties(video, { videoWidth: { get: () => width }, videoHeight: { value: 1080 } })
  video.getBoundingClientRect = () => document.body.classList.contains("fullscreen")
    ? new DOMRect(0, 0, 1600, 900) : new DOMRect(10, 20, 800, 600)
  const cursor = () => document.querySelector<HTMLElement>(".host-cursor")
  const point = () => control.onmessage({ data: '{"t":"cursor","x":0.25,"y":0.2}' })
  const coords = () => [cursor()?.style.left, cursor()?.style.top]
  point()
  expect(coords()).toEqual(["210px", "185px"])
  expect(cursor()?.style.pointerEvents).toBe("none")
  expect(cursor()?.querySelector("path")?.getAttribute("fill")).toBe("#2563EB")
  expect(cursor()?.textContent?.trim()).toBe(name + "…")
  expect(video.style.cursor).toBe("")
  ui.fullscreen(true)
  expect(coords()).toEqual(["400px", "180px"])
  width = 1080
  video.dispatchEvent(new Event("resize"))
  expect(coords()).toEqual(["575px", "180px"])
  ui.fullscreen(false)
  expect(coords()).toEqual(["260px", "140px"])
  control.onmessage({ data: '{"t":"cursor","hidden":true}' })
  expect(cursor()).toBeNull()
  control.onmessage({ data: '{"t":"cursor","x":-1,"y":0}' })
  expect(cursor()).toBeNull()
  point()
  vi.advanceTimersByTime(4000)
  point()
  vi.advanceTimersByTime(4999)
  expect(cursor()).not.toBeNull()
  vi.advanceTimersByTime(1)
  expect(cursor()).toBeNull()
  point()
  ui.update({ status: "Connected", peer, interrupted: true })
  point()
  expect(cursor()).toBeNull()
  ui.update({ status: "Connected", peer })
  point()
  expect(cursor()).not.toBeNull()
  pc.iceConnectionState = "disconnected"
  pc.oniceconnectionstatechange()
  point()
  expect(cursor()).toBeNull()
  ui.update({ status: "Ended" })
  expect(vi.getTimerCount()).toBe(0)
})

test("unknown control messages do not interrupt the session or later grants", async () => {
  const pc = mockPeerConnection()
  const send = vi.fn().mockResolvedValue(undefined)
  const ui = mount(document.body, send)
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "remote" })
  ui.update({ status: "Connected" })
  const channel = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel })
  pc.ondatachannel({ channel: { label: "input", readyState: "open", send: vi.fn() } })
  channel.onmessage({ data: '{"t":"future","state":"off"}' })
  channel.onmessage({ data: '{"t":"control","enabled":true}' })
  expect(document.getElementById("status")?.textContent).toContain("可以操作")
  expect(pc.close).not.toHaveBeenCalled()
  expect(send).not.toHaveBeenCalledWith("report_ice", { status: "bye" })
  ui.update({ status: "Ended" })
})

test("audio has its own stream, retries blocked playback and clears on disconnect", async () => {
  vi.stubGlobal("MediaStream", class { constructor(readonly tracks: unknown[]) {} })
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp: "m=audio 9 UDP/TLS/RTP/SAVPF 111" })
  ui.update({ status: "Connected" })
  const audio = document.querySelector("audio")!
  audio.play = vi.fn().mockRejectedValueOnce(new DOMException("blocked", "NotAllowedError")).mockResolvedValue(undefined)
  const videoStream = {}
  pc.ontrack({ track: { kind: "video" }, streams: [videoStream], receiver: {} })
  const track = { kind: "audio" }
  pc.ontrack({ track, streams: [videoStream] })
  await Promise.resolve()
  expect(audio.srcObject).toMatchObject({ tracks: [track] })
  expect(document.querySelector("video")!.srcObject).toBe(videoStream)
  const speaker = document.getElementById("speaker")!
  expect(speaker.hidden).toBe(false)
  expect(speaker.textContent).toBe("點一下開啟聲音")
  speaker.click()
  await Promise.resolve()
  expect(audio.play).toHaveBeenCalledTimes(2)
  expect(speaker.textContent).toContain("靜音")
  ui.update({ status: "Ended" })
  expect(audio.srcObject).toBeNull()
})

async function soundFixture(sdp = "m=audio 9 UDP/TLS/RTP/SAVPF 111") {
  vi.useFakeTimers()
  const pc = mockPeerConnection()
  const ui = mount(document.body, vi.fn().mockResolvedValue(undefined))
  document.getElementById("watch")!.click()
  ui.update({ status: "Connecting" })
  await ui.remote({ kind: "offer", sdp })
  ui.update({ status: "Connected" })
  const channel = { label: "control", readyState: "open", send: vi.fn(), onmessage: vi.fn() }
  pc.ondatachannel({ channel })
  return {
    audio: document.querySelector("audio")!,
    speaker: document.querySelector<HTMLButtonElement>("#speaker")!,
    volume: document.querySelector<HTMLInputElement>("#volume")!,
    notice: (state: string) => channel.onmessage({ data: JSON.stringify({ t: "audio", state }) }),
    end: () => ui.update({ status: "Ended" }),
  }
}

test("view-only fullscreen volume and mute persist across sessions", async () => {
  const first = await soundFixture()
  first.notice("on")
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "F11" }))
  window.dispatchEvent(new MouseEvent("pointermove", { clientY: 2 }))
  expect(document.querySelector(".fullscreen #fullscreen-bar.revealed")?.contains(first.speaker)).toBe(true)
  first.volume.value = "40"
  first.volume.dispatchEvent(new Event("input"))
  first.speaker.click()
  expect(first.audio.muted).toBe(true)
  expect(first.audio.volume).toBe(0.4)
  first.end()
  const second = await soundFixture()
  expect(second.audio.muted).toBe(true)
  expect(second.volume.value).toBe("40")
  second.speaker.click()
  expect(second.audio.muted).toBe(false)
  expect(second.audio.volume).toBe(0.4)
  second.end()
  localStorage.removeItem("remote-collab.audio")
})

test.each(["bad json", '{"muted":true,"volume":2}'])("invalid audio preferences %s use defaults", async value => {
  localStorage.setItem("remote-collab.audio", value)
  const session = await soundFixture()
  expect(session.audio.volume).toBe(1)
  expect(session.audio.muted).toBe(false)
  session.end()
  localStorage.removeItem("remote-collab.audio")
})

test("audio notices disable both controls and take priority over the legacy timeout", async () => {
  const { speaker, volume, notice, end } = await soundFixture("m=video 9")
  notice("off")
  vi.advanceTimersByTime(3000)
  expect(speaker.textContent).toBe("對方已關閉聲音分享")
  expect(speaker.disabled && volume.disabled).toBe(true)
  notice("unavailable")
  expect(speaker.textContent).toBe("對方電腦的聲音無法分享")
  expect(speaker.disabled && volume.disabled).toBe(true)
  notice("on")
  expect(speaker.disabled || volume.disabled).toBe(false)
  end()
})

test("only a missing audio m-line without notices triggers legacy status after 3s", async () => {
  const old = await soundFixture("m=video 9")
  vi.advanceTimersByTime(2999)
  expect(old.speaker.disabled).toBe(false)
  vi.advanceTimersByTime(1)
  expect(old.speaker.textContent).toBe("對方未分享聲音")
  expect(old.speaker.disabled && old.volume.disabled).toBe(true)
  old.end()
  const current = await soundFixture("v=0\r\nm=audio 9")
  vi.advanceTimersByTime(3000)
  expect(current.speaker.disabled).toBe(false)
  current.end()
})
