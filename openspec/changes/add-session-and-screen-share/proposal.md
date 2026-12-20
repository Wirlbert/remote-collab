# Proposal

## Why

專案目前是空的。要做到「雙方各自操作互不衝突」，必須先有一條能跑起來的基礎管線：兩台 Windows 電腦能找到彼此、Host 同意後建立加密的 P2P 連線，並把 Host 畫面即時送到 Guest。後續的虛擬螢幕與視窗層級輸入注入都建立在這條管線上，因此先做出「可連線、可觀看（唯讀）」的最小垂直切片，讓後面每個 change 都能在實機上驗證。

這個 change 雖然包含專案骨架、連線與畫面三部分，但三者單獨都無法被驗證（沒有連線就看不到畫面、沒有畫面就無從確認連線品質），所以合併為一個可端到端驗證的切片。

## What Changes

- 建立 Cargo workspace 與 Tauri 2 桌面程式骨架；同一支程式可切換為 Host（分享端）或 Guest（觀看端）模式。
- 新增自架信令伺服器（WebSocket），以一次性配對碼讓 Guest 找到 Host，並轉送 WebRTC SDP/ICE。
- Host 收到連線請求時跳出同意對話框，拒絕或逾時則連線失敗；Host 與 Guest 任一方可隨時中斷。
- 建立 WebRTC P2P 連線（STUN 打洞；同一區域網路可用 host candidate 直連），全程 DTLS-SRTP 加密。
- Host 擷取主螢幕，以 H.264（優先硬體編碼，失敗時退回軟體編碼）串流給 Guest；Guest 視窗即時顯示，保持長寬比。
- 雙方 UI 顯示連線狀態（等待中、連線中、已連線、已中斷及原因）。

## Out of scope

- 虛擬螢幕（IDD 驅動）與 Guest 專屬桌面區域 —— 下一個 change。
- 任何輸入（滑鼠/鍵盤）從 Guest 傳到 Host，包含視窗層級注入 —— 之後的 change。本 change 的 Guest 為**唯讀**。
- 雙游標顯示、剪貼簿同步、檔案傳輸、音訊。
- TURN 中繼伺服器（對稱型 NAT 下連線失敗屬已知限制，會明確顯示失敗原因）。
- 多螢幕選擇、多位 Guest 同時連線、帳號系統、安裝程式與自動更新。

## Capabilities

### New Capabilities
- `session-pairing`: Guest 以配對碼經信令伺服器找到 Host、Host 同意、建立加密 P2P 會話、會話狀態與中斷。
- `screen-streaming`: Host 擷取畫面、編碼並即時串流，Guest 端顯示遠端畫面。

### Modified Capabilities
（無）

## Impact

- 新增程式碼：`apps/desktop`（Tauri 2 + TypeScript）、`crates/core`、`crates/capture`、`crates/transport`、`services/signaling`。
- 新增主要依賴：`tauri` 2、`tokio`、`axum`（信令 WebSocket）、`webrtc`（webrtc-rs）、`windows`（WGC / D3D11 / Media Foundation）、`openh264`（軟體編碼退路）。
- 需要部署一台信令伺服器（網際網路連線時）；區域網路可在任一台機器上執行信令伺服器。
- 預設使用公開 STUN 伺服器，可在設定中更換。
