import type { Command } from "./app"

type Config = { device_name: string; signaling_url: string; stun_servers: string[]; show_peer_cursor: boolean; share_audio: boolean }

export function settingsPage(root: HTMLElement, invoke: Command, error: (e: unknown) => void) {
  const button = root.querySelector<HTMLButtonElement>("#settings")!
  const dialog = document.createElement("dialog")
  dialog.setAttribute("aria-label", "連線設定")
  dialog.innerHTML = `
    <form id="settings-form">
      <h2>連線設定</h2>
      <label>裝置名稱<input name="device" required maxlength="80"></label>
      <label>信令位址<input name="url" required placeholder="預設使用公開伺服器"></label>
      <label>STUN 伺服器<textarea name="stun" rows="3" placeholder="每行一個位址"></textarea></label>
      <small>預設使用公開伺服器；區網離線時改填區網信令位址並清空 STUN。</small>
      <label><input type="checkbox" role="switch" name="audio">分享電腦聲音</label>
      <p role="alert"></p>
      <div class="actions"><button type="button">取消</button><button class="primary">儲存</button></div>
    </form>`
  root.append(dialog)
  const form = dialog.querySelector("form")!
  const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement
  const message = form.querySelector("p")!
  let showPeerCursor = true
  button.onclick = async () => {
    try {
      const config = await invoke("read_config") as Config
      if (button.disabled) return
      showPeerCursor = config.show_peer_cursor
      field("audio").checked = config.share_audio ?? true
      field("device").value = config.device_name
      field("url").value = config.signaling_url
      field("stun").value = config.stun_servers.join("\n")
      message.textContent = ""
      dialog.showModal()
    } catch (e) { error(e) }
  }
  form.querySelector("button")!.onclick = () => dialog.close()
  form.onsubmit = async event => {
    event.preventDefault()
    const settings: Config = {
      show_peer_cursor: showPeerCursor,
      share_audio: field("audio").checked,
      device_name: field("device").value.trim(),
      signaling_url: field("url").value.trim(),
      stun_servers: field("stun").value.split("\n").map(s => s.trim()).filter(Boolean),
    }
    try {
      await invoke("save_config", { settings })
      dialog.close()
    } catch (e) { message.textContent = String(e) }
  }
  return button
}
