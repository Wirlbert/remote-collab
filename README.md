# 遠端協作（RemoteCollab）

Windows 雙端遠端協作軟體：連線到對方電腦共享畫面與操作，目標是雙方滑鼠、鍵盤互不衝突，可以「一人做一件事」。

> 目前為早期測試版（v0.1.0-alpha）：已完成配對、加密 P2P 連線、畫面串流、經 Host 授權後由 Guest 操作 Host 的視窗（不移動 Host 的游標、不搶鍵盤焦點），網路不穩時的自動恢復，以及移動、調整大小、捲軸、選單列等視窗框線操作與 Guest 全螢幕、組合鍵直通，雙方游標也會以不同顏色與名字標示在對方畫面上。雙方共用 Host 的主螢幕，在同一個畫面上各自用自己的滑鼠和鍵盤（不提供各自獨立的虛擬螢幕）。

- 下載測試版：見 [Releases](../../releases)
- 測試說明：[docs/testing-guide.md](docs/testing-guide.md)

## 技術

- Rust + Tauri 2（前端 TypeScript），僅支援 Windows 10 21H2+ / 11
- WebRTC P2P（webrtc-rs ↔ WebView2）；公開信令服務跑在 Cloudflare Workers + Durable Objects（[services/signaling-worker](services/signaling-worker)），區網離線可用 Rust 自架伺服器（[services/signaling](services/signaling)）
- Windows.Graphics.Capture / DXGI 擷取，Media Foundation 硬體 H.264 編碼（退路 OpenH264）

## 開發

本專案以 [OpenSpec](https://github.com/Fission-AI/OpenSpec) 管理變更，由 Claude Code 與 Codex 自動協作開發，規則見 [AGENTS.md](AGENTS.md)。

```powershell
cargo test --workspace
pnpm -C apps/desktop install
pnpm -C apps/desktop tauri build
cargo build --release -p signaling
```
