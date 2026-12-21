# Design：improve-connection-resilience

## Context

背景見 proposal.md「Why」。和這次設計直接相關的現況：

- 兩端的信令都由 `crates/core/src/client.rs` 的 `run` 處理（Guest 的 WebView 只負責 WebRTC）。它只持有一條 WebSocket、只能同時有一個計時器（註解寫「Consent、handshake、interrupted ICE 互斥」），socket 出錯或關閉一律變成 `Event::Unreachable`。
- `session.rs`：`(_, Unreachable)` 在任何狀態都會 `end(SignalingUnreachable)`；`Remote(PeerLeft { reason: Disconnected })` 立刻 `end(NetworkLost)`；`Connected` 時 `IceDisconnected` 進入 `interrupted: true` 並啟動 10 秒 `Timer::Network`，`IceFailed` 立刻結束。
- 伺服器：Worker `lobby.ts` 的 `webSocketClose` 與 Rust `services/signaling/src/lib.rs` 的 `leave(id, Disconnected)` 都在 socket 關閉當下刪除會話並送 `peer.left`。已連線後信令完全沒有流量。
- Host 是 webrtc-rs 0.14 的 offerer（`crates/transport/src/lib.rs` 的 `Host::offer`/`remote`），`remote` 遇到 `Offer` 直接 `bail!`；webrtc-rs 0.14 支援 `RTCOfferOptions { ice_restart: true, .. }`。Guest 是 WebView2 的 `RTCPeerConnection` answerer，`guest.ts` 的 `receive` 在 `this.pc` 已存在時收到 offer 會 `throw Error("重複的連線請求")`。
- P2P 存活目前靠 ICE 狀態，以及 `control` DataChannel 每 2 秒一次的 `ping`；`control` 通道 `on_close` 會送 `Event::Bye`。
- `input` DataChannel 是 ordered、reliable：網路中斷時已送出的輸入會留在 SCTP 緩衝，恢復後才抵達。

## Goals / Non-Goals

**Goals:**
- 信令斷線與 P2P 斷線分開處理：前者在背景恢復、使用者無感；後者顯示重新連線狀態，30 秒內自動恢復。
- 伺服器端兩份實作（Rust、Worker）行為一致，用同一套一致性測試驗證。
- 舊版桌面程式（alpha.3 以前）連新版伺服器仍能正常使用。

**Non-Goals:**
- 不做 TURN、不做配對階段的斷線恢復、不做程式重開後接回會話（見 proposal「Out of scope」）。
- 不改變協定版本號，也不改變 P2P 媒體與輸入協定的既有欄位。
- 舊版 Guest 與新版 Host 之間不保證能自動恢復（舊版 Guest 不接受重新協商），只保證不比現在差。

## Decisions

### D1 信令訊息（協定 v1，新增）

所有訊息仍是 `{"v":1,"type":...}` 的 JSON 文字，欄位 camelCase。新增或變更如下：

| 方向 | type | 欄位 | 說明 |
|---|---|---|---|
| client→server | `ping` | 無 | 已連線期間每 20 秒送一次。字串 MUST 正好是 `{"v":1,"type":"ping"}` |
| server→client | `pong` | 無 | 字串正好是 `{"v":1,"type":"pong"}` |
| server→guest | `join.accepted` | 既有欄位 + `resumeToken: string` | 新增欄位 |
| server→host | `session.started` | 既有欄位 + `resumeToken: string` | 新增欄位 |
| client→server | `session.resume` | `sessionId: uuid`, `resumeToken: string` | 新連線要求接回會話，只接受 `idle` 狀態的連線 |
| server→client | `session.resumed` | `sessionId: uuid` | 接回成功 |
| server→client | `error` | `code: "resume_failed"` | 憑證錯、會話不存在、已逾時、或該角色已在線上 |

- `resumeToken`：伺服器以密碼學亂數產生 128 bit，編成 32 字元小寫 hex；Host 與 Guest 各一個，比對用固定時間比較。憑證只存在伺服器記憶體或 Durable Object 儲存，不寫 log。
- 相容性：Rust 端 `Accepted`/`Started` 的 `resume_token` 為 `Option<String>`（`#[serde(default)]`），接到舊伺服器時沒有憑證，就不做恢復。舊版用戶端忽略未知欄位（serde 預設行為），也不會送 `ping`/`session.resume`。
- `ping` 不經過配對失敗計數或每 IP 限流；也不重設任何配對碼。
- 替代方案：用 WebSocket 協定層 ping frame。Cloudflare Durable Object 的休眠 WebSocket 無法讓我們確實觀察到 pong，用戶端也就無法用它偵測死連線，所以改用應用層訊息。

### D2 伺服器端會話保留

- 會話資料新增：每個角色的 `token`、`offline_until`（毫秒時間戳，在線為 null）。
- 已在會話中的連線關閉時：不刪會話，把該角色設為離線，`offline_until = now + grace`（預設 60 000 ms），不通知另一方。
- 收到 `session.resume`：會話存在、該角色離線、`offline_until > now`、憑證相符 → 把新連線綁到該角色（連線的 role/sessionId 一併更新）、清除 `offline_until`、回 `session.resumed`。任一條件不符 → 回 `error resume_failed`，不改變任何狀態。兩個角色都用同一則訊息，角色由憑證判斷。
- 保留期屆滿（Worker 用 alarm、Rust 用 tokio 計時）：刪除會話，對另一方送 `peer.left`（`disconnected`）；若雙方都離線則直接刪除。
- 離線期間另一方送來的 `signal`：丟棄，不回錯誤（Host 會在 D5 定時重送 ICE restart）。另一方送 `session.leave`：照常刪除會話，離線方之後恢復會收到 `resume_failed`。
- Worker：`setWebSocketAutoResponse(new WebSocketRequestResponsePair('{"v":1,"type":"ping"}','{"v":1,"type":"pong"}'))`，ping 不喚醒 Durable Object；`schedule()` 的最近期限加入 `min(offline_until)`。保留秒數由 `wrangler.jsonc` 的 `vars.RESUME_GRACE_MS` 設定（預設 60000），測試設定可覆寫。
- Rust：`signaling` 執行檔新增 `--resume-grace-secs <n>`（預設 60），在 socket 迴圈直接回 `pong`。
- 替代方案：讓用戶端在恢復時重新配對（新的配對碼與同意流程）。這會讓使用者看到中斷，也需要 Host 重新按允許，違背「信令斷線無感」的目標。

### D3 用戶端狀態機（`crates/core/src/session.rs`）

- `Peer` 新增 `resume_token: Option<String>`，由 `Accepted`/`Started` 填入。
- `State::Connected` 新增 `signaling: Signaling`，值為 `Online`、`Reconnecting`、`Unavailable`（恢復失敗或伺服器沒有憑證）。`interrupted` 維持原意（P2P 中斷中）。
- 計時器改為 `Timer::Recovery`（30 秒，取代 `Network` 的 10 秒）與 `Timer::IceRestart`（第一次 3 秒、之後 10 秒，只有 Host 使用）。`Consent`、`Ice` 不變。用戶端改為可同時持有多個計時器（以 `Timer` 為 key）。
- 轉換規則（只列新增或變更的）：

| 狀態 | 事件 | 結果 |
|---|---|---|
| `Connected`（`signaling: Online`，有憑證） | `Unreachable` | `signaling: Reconnecting`，effect `Reconnect` |
| `Connected`（沒有憑證） | `Unreachable` | `signaling: Unavailable`，會話繼續 |
| `Connected` | `Resumed` | `signaling: Online`，effect `FlushQueued` |
| `Connected` | `ResumeFailed` | `signaling: Unavailable`，會話繼續；若 `interrupted` 則立即 `end(NetworkLost)` |
| `Connected` | `Remote(Error)`（例如伺服器刪除會話後拒絕 ICE restart） | `signaling: Unavailable`，關閉信令連線，保留 P2P 狀態與原有的恢復期限 |
| `Connected { interrupted: false }` | `IceDisconnected` 或 `IceFailed` | `interrupted: true`，Arm `Recovery`；Host 另 Arm `IceRestart(3s)`；effect `InputSuspend` |
| `Connected { interrupted: true }` | `IceFailed` | 不變（不再立即結束） |
| `Connected { interrupted: true }` | `IceConnected` | `interrupted: false`，Cancel `Recovery`、`IceRestart`；effect `InputResume` |
| `Connected`（Host，`interrupted: true`） | `Elapsed(IceRestart)` | effect `RestartIce`，Arm `IceRestart(10s)` |
| `Connected { interrupted: true }` | `Elapsed(Recovery)` | `end(NetworkLost)` |
| `Connected { interrupted: false }` | `Remote(PeerLeft{Disconnected})` | 不變（對方信令沒回來，但 P2P 正常） |
| `Connected { interrupted: true }` | `Remote(PeerLeft{Disconnected})` | `end(NetworkLost)` |
| 非 `Connected` 狀態 | `Unreachable` | 與現在相同，`end(SignalingUnreachable)` |

- `Remote(PeerLeft{Left})`、`Bye`、`Leave` 行為不變。

### D4 用戶端信令連線（`crates/core/src/client.rs`）

- 已連線期間每 20 秒送 `ping`；每收到任何訊息就重設 45 秒的接收期限，期限到就關閉 socket 並當作 `Unreachable`。
- effect `Reconnect`：背景以 1、2、4、8、8、8… 秒的間隔重連（每次 `connect_async` 逾時 10 秒），連上後送 `session.resume`；收到 `session.resumed` → `Event::Resumed`，收到 `error resume_failed` → `Event::ResumeFailed`。從第一次斷線起算超過 60 秒仍未接回，就送 `Event::ResumeFailed`。重連期間仍持續處理命令與計時器。
- 重連期間 `Effect::Send(Signal)` 放進佇列（上限 256 則，滿了丟最舊的），`FlushQueued` 時依序送出；`Leave` 等其他訊息在離線時直接丟棄。
- Host 在重連期間產生新 offer 時，捨棄佇列中前一個 offer 及其後的候選，只傳送與目前本地描述相符的協商。同批訊息一旦傳送失敗，保留失敗的 signal 與後續 signal，停止寫入該 socket，立即進入斷線處理。
- 重連與保活的時間值集中成常數，測試用 `tokio::time::pause` 驗證。

### D5 ICE restart（Host 發起）

- `Host::restart_ice()`：`create_offer(Some(RTCOfferOptions { ice_restart: true, ..Default::default() }))`、`set_local_description`，回傳 `Payload::Offer`，經信令送給 Guest。`Host::remote` 在 restart 後照常處理 `Answer` 與 `Candidate`；舊的 `pending` 佇列在每次送出新 offer 時清空。
- effect `RestartIce` 由 `apps/desktop/src-tauri` 處理：呼叫 `restart_ice()` 後把 offer 當作 `Event::Local` 送進 client（信令離線時會進 D4 的佇列）。
- 為什麼由 Host 發起：Host 本來就是 offerer，維持同一個方向可避免雙方同時發 offer（glare）；Guest 不發起 restart。
- Guest（`guest.ts`）：`this.pc` 已存在時收到 offer → `setRemoteDescription(offer)`、`createAnswer`、`setLocalDescription`、送 `answer`，不建立新的 `RTCPeerConnection`。候選照常處理。
- 失敗退路：`restart_ice()` 失敗只記 log，等下一次 `IceRestart` 計時器重試；恢復期屆滿就照 D3 結束。

### D6 中斷期間的輸入

- Host：effect `InputSuspend` → 對注入器送 `Suspend`：補送所有按住的鍵與滑鼠放開（與 `Revoke` 相同的放開邏輯），不改變授權旗標，並開始丟棄所有收到的輸入。effect `InputResume` → 遞增 `epoch`，經 `control` 通道送 `{"t":"resync","epoch":<u32>}`；注入器在收到 `input` 通道上同 `epoch` 的 `{"t":"resync","epoch":<u32>}` 之前持續丟棄輸入。因為 `input` 通道有序，中斷期間留在緩衝的舊輸入一定排在 `resync` 之前，會被丟掉。
- Guest：`pc.iceConnectionState` 變成 `disconnected` 或 `failed` 時停止送出任何輸入（包含 `release`，此時通道不通），狀態顯示「重新連線中，暫時無法操作」；收到 `control` 的 `resync` 時，先在 `input` 通道送同一個 `resync`，之後依授權狀態恢復送出。
- 輸入協定 v1 新增 Guest→Host 的 `{"t":"resync","epoch":<u32>}`，Host→Guest 的 `control` 通道新增 `{"t":"resync","epoch":<u32>}`；`crates/input` 的 `parse` 接受新型別，`epoch` 必須是非負整數。

### D7 UI

- 兩端在 `Connected { interrupted: true }` 時顯示「連線不穩，正在重新連線…」，Host 的分享狀態與「允許對方操作」開關維持原樣但暫時不可切換。恢復後回到原本的「已連線」顯示。
- `signaling: Reconnecting/Unavailable` 不顯示在主狀態，只寫 log（使用者無感）。
- 結束時的原因文字不變：恢復期屆滿顯示「網路中斷」。

## Risks / Trade-offs

- [程式當機時，對方要較久才發現（最多約 40 秒）] → 正常關閉或按「中斷」仍會經 DataChannel 的 `bye` 與 `session.leave` 立即通知；只影響異常結束。規格已把上限寫成 40 秒。
- [SCTP 在長時間中斷時可能自行關閉 DataChannel，觸發 `Bye` 而提早結束] → 一致性與 loopback 測試加入「中斷 15 秒後恢復」案例；若實測發現 SCTP 在 30 秒內關閉通道，於 design 記錄並把恢復期調到實測可行的值。
- [ICE restart 在雙方網路都不允許打洞時仍會失敗] → 屬 TURN 範圍，逾時照常顯示「網路中斷」。
- [恢復憑證被竊取可冒充一方接回會話] → 憑證只經 `wss://` 傳送、只在保留期內有效、只能接回離線中的角色；接回後仍需完成 DTLS（ICE restart 不更換 DTLS 憑證，冒充者沒有對方的 DTLS 私鑰無法收發媒體與輸入）。
- [舊版 Guest 搭配新版 Host：Host 發起 ICE restart 時舊 Guest 會 throw 並結束] → 與現在「斷線就結束」相同，不比現在差；測試說明寫明雙方都更新到 alpha.4 才有自動恢復。
- [Worker 保留會話會延長 Durable Object 的儲存與 alarm 使用] → 每個會話只多一筆資料、保留 60 秒，免費額度內影響可忽略。

## Migration Plan

1. 實作並通過兩份伺服器的一致性測試（含 ping、恢復成功、憑證錯誤、保留期屆滿、舊版用戶端流程）。
2. 由 Claude Code 在 agent-loop 之外部署 Worker（`pnpm -C services/signaling-worker exec wrangler deploy`），對正式網址跑一致性測試（保留期屆滿案例以 `SIGNALING_RESUME_GRACE_SECS=60` 等待）。舊版 alpha.3 用戶端照常可用。
3. 建置並發佈 v0.1.0-alpha.4，測試說明寫明雙方都要更新。
4. 回滾：Worker 以 `wrangler rollback` 回到前一版；舊伺服器沒有 `resumeToken`，新版用戶端會自動退回「不恢復信令、只做 P2P 恢復」。
