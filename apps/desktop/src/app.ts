import { fullscreen } from "./fullscreen"
import { settingsPage } from "./settings"
import { Viewer, type Signal } from "./guest"

export type Session = {
  status: "Idle" | "Registering" | "WaitingForGuest" | "AwaitingConsent" | "Approving"
    | "Joining" | "AwaitingHostApproval" | "Connecting" | "Connected" | "Ended"
  code?: string
  guest_name?: string
  request_id?: string
  reason?: string
  signaling_url?: string
  stun_servers?: string[]
  encoder?: string
  interrupted?: boolean
  show_peer_cursor?: boolean
  share_audio?: boolean
  audio_unavailable?: boolean
  peer?: { name: string; host: boolean }
}

export type Command = (name: string, args?: Record<string, unknown>) => Promise<unknown>

const labels: Record<Session["status"], string> = {
  Idle: "尚未連線", Registering: "正在取得配對碼", WaitingForGuest: "等待連線",
  AwaitingConsent: "等待您同意", Approving: "連線中", Joining: "正在送出請求",
  AwaitingHostApproval: "等待對方同意", Connecting: "連線中", Connected: "已連線", Ended: "已中斷",
}

const reasons: Record<string, string> = {
  UserLeft: "您已中斷連線", PeerLeft: "對方已中斷連線", NetworkLost: "網路中斷",
  Rejected: "對方拒絕連線", Timeout: "對方未回應", IceFailed: "無法建立直接連線（網路限制）",
  InvalidCode: "配對碼無效或已過期", CodeLocked: "配對碼已鎖定，請重新產生配對碼",
}

export function description(state: Session) {
  if (state.reason === "SignalingUnreachable") return "無法連線信令伺服器 " + state.signaling_url
  if (state.reason) return reasons[state.reason] ?? state.reason
  return state.peer?.name ?? ""
}

export function mount(root: HTMLElement, invoke: Command) {
  root.innerHTML = `
    <header>
      <svg width="34" height="34" viewBox="0 0 34 34" fill="none" aria-hidden="true">
        <rect width="34" height="34" rx="9" fill="#05665d"/>
        <path d="M20 8H8v12h5M14 26h12V14h-5" stroke="white" stroke-width="2.5" stroke-linejoin="round"/>
        <path d="M13 16h6m-3-3 3 3-3 3" stroke="#80f5c8" stroke-width="2" stroke-linecap="round"/>
      </svg>
      <h1>遠端協作</h1>
      <span id="status" role="status"></span>
    </header>
    <section class="workspace">
      <nav><button class="selected" id="share">分享畫面</button><button id="watch">觀看畫面</button><button id="settings">設定</button></nav>
      <article id="host">
        <div class="display" aria-hidden="true">
          <svg width="112" height="88" viewBox="0 0 112 88" fill="none">
            <path d="M45 59v14h22V59" fill="#98cebe"/>
            <rect x="9" y="8" width="94" height="58" rx="7" fill="#fff" stroke="#165d57" stroke-width="3"/>
            <rect x="16" y="15" width="80" height="44" rx="3" fill="#dbf4eb"/>
            <path d="M35 75h42M56 49V25m-10 10 10-10 10 10" stroke="#12786b" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>
          </svg>
        </div>
        <h2 id="title"></h2>
        <p id="hint"></p>
        <output id="code" aria-label="配對碼"></output>
        <strong id="sharing" hidden>正在分享畫面</strong>
        <p id="encoder"></p>
        <div id="permissions" hidden>
          <label><input type="checkbox" role="switch" id="control" aria-describedby="shortcut">允許對方操作</label>
          <p id="shortcut"></p>
          <label><input type="checkbox" role="switch" id="peer-cursor" checked>顯示對方游標</label>
          <label><input type="checkbox" role="switch" id="share-audio" aria-describedby="audio-info audio-error" checked>分享電腦聲音</label>
          <small id="audio-info">對方會聽到這台電腦播放的所有聲音</small>
          <p id="audio-error" role="alert"></p>
        </div>
        <button id="action" class="primary"></button>
      </article>
      <article id="viewer" hidden>
        <h2 id="viewer-title">觀看遠端畫面</h2>
        <p id="viewer-hint"></p>
        <form id="join">
          <label for="pair">輸入對方提供的六位數配對碼</label>
          <input id="pair" placeholder="000000" type="text" maxlength="6" pattern="[0-9]{6}" inputmode="numeric" autocomplete="off" required>
          <button class="primary">請求連線</button>
        </form>
        <div id="fullscreen-bar">
          <button type="button" id="exit-fullscreen" hidden>離開全螢幕</button>
          <button type="button" id="speaker" hidden>點一下開啟聲音</button>
          <input type="range" id="volume" aria-label="音量" min="0" max="100" value="100" hidden>
          <div id="system-keys" role="group" aria-label="系統按鍵" hidden>
            <button type="button" data-code="F11">送出 F11</button>
            <button type="button" data-code="F4">Alt+F4</button>
            <button type="button" data-code="Space">Alt+Space</button>
            <button type="button" id="windows" aria-haspopup="menu">切換視窗</button>
            <small>Win 與 Ctrl+Alt+Del 會影響對方整個桌面，因此不提供。</small>
          </div>
        </div>
        <audio hidden autoplay></audio>
        <video hidden autoplay muted playsinline aria-label="遠端畫面"></video>
        <button class="danger" id="leave" hidden>中斷</button>
      </article>
      <p id="error" role="alert"></p>
    </section>
    <dialog id="consent" aria-labelledby="prompt">
      <h2 id="prompt">允許對方觀看畫面？</h2>
      <p><b id="guest-name"></b> 想觀看您的主螢幕。請先確認對方身分。</p>
      <p id="consent-audio" hidden>對方也會聽到這台電腦播放的聲音</p>
      <p id="remaining"></p>
      <div class="actions"><button id="deny">拒絕</button><button id="allow" class="primary">允許</button></div>
    </dialog>`
  const el = <T extends HTMLElement = HTMLElement>(id: string) => root.querySelector<T>("#" + id)!
  const dialog = root.querySelector("dialog")!
  let timer: number | undefined
  let request: string | undefined
  let active = false
  const error = (e: unknown) => { el("error").textContent = String(e) }
  const send: Command = async (name, args) => {
    el("error").textContent = ""
    try { return await invoke(name, args) } catch (e) { error(e) }
  }
  const settings = settingsPage(root, invoke, error)
  let watching = false
  let interrupted = false
  const video = root.querySelector("video")!
  function guestStatus(enabled: boolean) {
    if (watching && !video.hidden && !interrupted)
      el("status").textContent = enabled ? "已連線 · 可以操作" : "已連線 · 僅觀看"
  }
  const viewer = new Viewer(video, send, guestStatus, el("system-keys"), root.querySelector("audio")!)
  const screen = fullscreen(el("fullscreen-bar"), invoke, error, viewer.cursor.layout)
  const showMode = (guest: boolean) => {
    if (active) return
    watching = guest
    el("host").hidden = guest
    el("viewer").hidden = !guest
    el("share").classList.toggle("selected", !guest)
    el("watch").classList.toggle("selected", guest)
    el("error").textContent = ""
    update({ status: "Idle" })
  }
  el("share").onclick = () => showMode(false)
  el("watch").onclick = () => showMode(true)
  el("join").onsubmit = e => {
    e.preventDefault()
    if (!active) void send("join", { code: el<HTMLInputElement>("pair").value })
  }
  // Wait for Ended in update() before sending bye so peer.left cannot race Leave.
  el("leave").onclick = () => void send("leave")
  window.addEventListener("pagehide", () => viewer.close())
  async function remote(signal: Signal) {
    if (!watching || !active) return
    try { await viewer.receive(signal) } catch (e) {
      if (active) { viewer.close(); await send("report_ice", { status: "failed" }); error(e) }
    }
  }
  function dismiss() {
    window.clearInterval(timer)
    request = undefined
    if (dialog.open) dialog.close()
  }
  function respond(accept: boolean) {
    if (!dialog.open || !request) return
    const requestId = request
    dismiss()
    void send("respond_consent", { requestId, accept })
  }
  function consent(id: string, name: string) {
    if (id === request) return
    dismiss()
    request = id
    el("guest-name").textContent = name
    const deadline = Date.now() + 30_000
    const tick = () => {
      const seconds = Math.max(0, Math.ceil((deadline - Date.now()) / 1000))
      el("remaining").textContent = seconds + " 秒後自動拒絕"
      if (!seconds) respond(false)
    }
    dialog.showModal()
    tick()
    timer = window.setInterval(tick, 250)
  }
  el("allow").onclick = () => respond(true)
  el("deny").onclick = () => respond(false)
  dialog.oncancel = e => { e.preventDefault(); respond(false) }
  el("action").onclick = () => void send(active ? "stop_sharing" : "start_sharing")
  const toggle = el<HTMLInputElement>("control")
  const cursorToggle = el<HTMLInputElement>("peer-cursor")
  const audioToggle = el<HTMLInputElement>("share-audio")
  audioToggle.onchange = async () => {
    const enabled = audioToggle.checked
    audioToggle.disabled = true
    try {
      await invoke("set_share_audio", { enabled })
      if (!enabled) el("audio-error").textContent = ""
    } catch (e) {
      audioToggle.checked = !enabled
      error(e)
    } finally {
      audioToggle.disabled = false
    }
  }
  cursorToggle.onchange = async () => {
    const enabled = cursorToggle.checked
    cursorToggle.disabled = true
    try {
      await invoke("set_peer_cursor", { enabled })
    } catch (e) {
      cursorToggle.checked = !enabled
      error(e)
    } finally {
      cursorToggle.disabled = false
    }
  }
  let allowed = false
  function control(enabled: boolean) {
    allowed = enabled && !el("permissions").hidden
    toggle.checked = allowed
    if (!el("permissions").hidden && !interrupted)
      el("status").textContent = allowed ? "已連線 · 對方可以操作" : "已連線 · 對方僅可觀看"
  }
  function shortcut(available: boolean) {
    el("shortcut").textContent = available ? "隨時按 Ctrl+Alt+F12 收回" : "收回快捷鍵無法使用，請關閉開關收回控制。"
    el("shortcut").classList.toggle("danger", !available)
  }
  toggle.onchange = async () => {
    const enabled = toggle.checked
    toggle.checked = allowed
    try { await invoke("set_control", { enabled }) } catch (e) { error(e) }
  }
  function update(state: Session) {
    active = !["Idle", "Ended"].includes(state.status)
    const sharing = state.status === "Connected"
    interrupted = sharing && state.interrupted === true
    toggle.disabled = interrupted
    el("status").textContent = interrupted ? "連線不穩，正在重新連線…" : labels[state.status]
    el("status").classList.toggle("live", sharing && !interrupted)
    if (el("permissions").hidden && sharing && state.peer?.host) cursorToggle.checked = state.show_peer_cursor ?? true
    if (el("permissions").hidden && sharing && state.peer?.host) audioToggle.checked = state.share_audio ?? true
    el("consent-audio").hidden = !(state.share_audio ?? true)
    el("audio-error").textContent = sharing && state.audio_unavailable && audioToggle.checked
      ? "無法擷取這台電腦的聲音" : ""
    el("permissions").hidden = watching || !sharing || !state.peer?.host
    control(allowed)
    if (!sharing) shortcut(true)
    el("host").classList.toggle("connected", sharing && !watching)
    settings.disabled = active
    el<HTMLButtonElement>("share").disabled = active
    el<HTMLButtonElement>("watch").disabled = active
    if (watching) {
      el("viewer-title").textContent = state.status === "Idle" || interrupted ? "觀看遠端畫面" : labels[state.status]
      el("viewer-hint").textContent = description(state)
      el("join").hidden = active
      el("leave").hidden = !active
      screen.connected(sharing)
      if (sharing) viewer.sound.ready()
      video.hidden = !sharing
      guestStatus(viewer.controlling)
      root.classList.toggle("playing", sharing)
      if (state.status === "Connecting") viewer.start(state.stun_servers ?? [])
      if (!active) viewer.close()
      else viewer.cursor.session(state.peer?.name ?? "", interrupted)
      return
    }
    el("title").textContent = state.status === "Idle" || interrupted ? "分享您的主螢幕" : labels[state.status]
    el("hint").textContent = description(state) || (state.code ? "將這組一次性配對碼告訴對方，10 分鐘內有效。" :
      active ? "只有您允許後，對方才能觀看畫面。" : "開始後會取得一次性配對碼。連線後預設僅供觀看，您可隨時開放或收回操作權。")
    el("code").textContent = state.code ?? ""
    el("sharing").hidden = !sharing
    el("encoder").textContent = sharing ? state.encoder ?? "正在啟動編碼器" : ""
    el("action").textContent = sharing ? "中斷" : active ? "停止分享" : "開始分享"
    el("action").classList.toggle("danger", active)
    if (state.status === "AwaitingConsent") consent(state.request_id!, state.guest_name!)
    else dismiss()
  }
  update({ status: "Idle" })
  return { update, error, remote, control, shortcut, fullscreen: screen.sync }
}
