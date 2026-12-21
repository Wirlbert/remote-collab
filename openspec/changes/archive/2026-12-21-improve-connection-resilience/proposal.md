# Proposal：improve-connection-resilience

## Why

2026-12-21 雙機實測（一台走手機熱點）可以連線、操作，但時常斷線，沒辦法完成其餘測試。檢查程式後發現，目前的連線比網路本身還脆弱：

- 已連線後，只要任一方連到信令伺服器的 WebSocket 斷掉，會話就立刻結束。自己這端的 WebSocket 斷了會以「信令伺服器無法連線」結束；對方的斷了，伺服器馬上送 `peer.left`（`disconnected`），這端立刻以「網路中斷」結束。這時兩台電腦之間的 P2P 連線可能還好好的，規格寫的「斷線超過 10 秒才算」也沒套用到這條路徑。
- 已連線後信令 WebSocket 完全沒有流量，也沒有保活訊息。手機網路和部分 NAT 會把閒置的 TCP 連線砍掉，會話因此在沒有任何操作時突然結束。
- P2P 路徑一旦失效（例如熱點換 IP），不會嘗試 ICE restart，10 秒後就結束，只能重新配對。

使用者實際會在家用、公司、手機熱點等不穩定網路下使用，這是讓外部測試能進行下去的前提。

## What Changes

- **信令保活**：已連線期間，桌面程式定時送應用層 ping，伺服器回 pong；一段時間收不到任何訊息就判定信令連線已死。
- **信令斷線不結束會話**：已連線後信令 WebSocket 斷線時，會話繼續，以 P2P 連線是否存活為準；桌面程式在背景以退避間隔自動重連信令，並用伺服器發的恢復憑證把新連線接回原會話。
- **伺服器保留會話**：Rust 自架伺服器與 Cloudflare Worker 在一方信令斷線後保留會話 60 秒，期間內可以恢復；逾時才通知另一方 `peer.left`（`disconnected`）。新增 `session.resume` / `session.resumed` 訊息、`resume_failed` 錯誤碼，`join.accepted` 與 `session.started` 新增 `resumeToken` 欄位。協定版本維持 v1，只新增欄位與訊息，舊版桌面程式仍可使用。
- **P2P 自動恢復**：P2P 中斷時雙方顯示「連線不穩，正在重新連線…」，Host 透過信令發起 ICE restart，Guest 在同一個連線上重新協商。30 秒內恢復就回到原會話（Guest 的操作授權保留），逾時才以「網路中斷」結束。**BREAKING（行為）**：「網路中斷」的判定從 10 秒改為 30 秒。
- **中斷期間的輸入安全**：P2P 中斷時 Host 立即對目標視窗補送放開（同收回控制），Guest 停止送出輸入，避免恢復後重播舊的點擊或按鍵。
- 部署新版 Worker、發佈 v0.1.0-alpha.4。

## Capabilities

### New Capabilities

- `connection-recovery`：已連線會話在信令或 P2P 路徑短暫失效時的保活、偵測、自動恢復與逾時結束規則，以及信令伺服器保留與恢復會話的協定行為。

### Modified Capabilities

- `session-pairing`：「任一方可隨時中斷」requirement 的網路中斷判定改為 30 秒恢復期，並明定信令斷線本身不結束會話。（此 capability 由尚未封存的 `add-session-and-screen-share` 新增，封存須排在其後。）

## Out of scope

- TURN 中繼伺服器（雙方網路都不允許打洞時仍會連不上）。
- 配對階段（等待 Guest、等待同意、連線建立中）的信令斷線恢復；這些階段斷線仍照舊結束，重新配對即可。
- Host 或 Guest 程式當機、重開後接回原會話。
- 依網路品質自動調整解析度、位元率或畫面更新率。
- 會話中斷後保留 Guest 的操作授權；只有在同一個會話內恢復才保留。

## Impact

- `crates/core`：`protocol.rs`（新訊息、欄位、錯誤碼）、`session.rs`（恢復期狀態與計時器）、`client.rs`（保活、自動重連、恢復、離線期間的訊息佇列）。
- `crates/transport`：Host 端 ICE restart（webrtc-rs 0.14 的 `RTCOfferOptions::ice_restart`）。
- `crates/input`／`apps/desktop/src-tauri`：P2P 中斷時補送放開、傳遞重新連線狀態。
- `apps/desktop/src`：Guest 在同一個 `RTCPeerConnection` 上接受重新協商；中斷期間停止輸入；兩端顯示重新連線狀態。
- `services/signaling`、`services/signaling-worker`：ping/pong、會話保留與恢復、逾時通知；一致性測試新增對應案例。
- 部署：Worker 須先於新版桌面程式上線；舊版桌面程式不受影響（只是對方斷線的通知延後最多 60 秒）。
