# 遠端協作（RemoteCollab）

Windows 雙端遠端協作軟體：連線到對方電腦共享畫面與操作，目標是雙方滑鼠、鍵盤互不衝突，可以「一人做一件事」。

> v1.1：支援配對、加密 P2P 連線、畫面串流、經 Host 授權後由 Guest 操作 Host 的視窗（不移動 Host 的游標、不搶鍵盤焦點），網路不穩時的自動恢復，以及移動、調整大小、捲軸、選單列等視窗框線操作與 Guest 全螢幕、組合鍵直通，雙方游標也會以不同顏色與名字標示在對方畫面上；v1.1 起 Guest 也聽得到 Host 電腦播放的聲音。雙方共用 Host 的主螢幕，在同一個畫面上各自用自己的滑鼠和鍵盤（不提供各自獨立的虛擬螢幕）。

- 下載：見 [Releases](../../releases)
- 使用說明：[docs/testing-guide.md](docs/testing-guide.md)

## 分享電腦聲音

v1.1 起預設會把 Host 電腦播放的聲音傳給 Guest，僅觀看時也聽得到。通知音、會議和其他應用程式都可能被聽見。分享前可到「設定」關閉「分享電腦聲音」，連線後也可在分享面板切換。Guest 可在工具列靜音或調整音量。聲音只從 Host 傳給 Guest，不使用麥克風。

雙方都要更新才有聲音。與 v1.0.0 混用仍可觀看和操作。同機雙開請先將 Guest 靜音，詳見[聲音分享驗證紀錄](docs/manual-test/audio-sharing.md)。

## 技術

- Rust + Tauri 2（前端 TypeScript），僅支援 Windows 10 21H2+ / 11
- WebRTC P2P（webrtc-rs ↔ WebView2）；公開信令服務跑在 Cloudflare Workers + Durable Objects（[services/signaling-worker](services/signaling-worker)），區網離線可用 Rust 自架伺服器（[services/signaling](services/signaling)）
- Windows.Graphics.Capture / DXGI 擷取，Media Foundation 硬體 H.264 編碼（退路 OpenH264）
- WASAPI 迴路擷取，48 kHz 立體聲 Opus 經相同的 WebRTC 加密連線送出。建置需要 CMake，libopus 靜態連結，執行時不必另裝 Opus DLL。

## 開發

本專案以 [OpenSpec](https://github.com/Fission-AI/OpenSpec) 管理變更，由 Claude Code 與 Codex 自動協作開發，規則見 [AGENTS.md](AGENTS.md)。

```powershell
cargo test --workspace
pnpm -C apps/desktop install
pnpm -C apps/desktop tauri build
cargo build --release -p signaling
```
