VERDICT: FAIL

# 審查結論：improve-connection-resilience（第 1 輪）

審查範圍：`4997ab4..de28971`（任務 1.1–5.1，共 12 個 commit），對照 `proposal.md`、`design.md`、`specs/connection-recovery/spec.md`、`specs/session-pairing/spec.md` 與 `tasks.md`。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整度 | 12/14 任務完成；未完成的 5.2、5.3 皆為 [手動驗證]，已依規則標註，不計入 FAIL |
| 正確性 | 6 條 requirement（5 ADDED + 1 MODIFIED）皆有實作；1 個情境組合與規格不符（見「必須修正」） |
| 一致性 | D1–D7 大致遵循；1 項設計造成的健壯性風險（W1） |
| 品質閘門 | `cargo fmt --check`、`cargo clippy -D warnings`、`cargo test --workspace` 本機重跑全過；`openspec validate --strict` 通過 |
| 未親自執行 | `pnpm -C apps/desktop lint/test`、`pnpm -C services/signaling-worker lint/test`：本次審查環境無法取得 pnpm 執行核准，僅依 Codex 紀錄（codex-round1.md）與閱讀測試程式判斷 |

## 必須修正（造成 FAIL）

### F1 會話已被伺服器刪除後，Host 送出 ICE restart 會因 `bad_request` 立刻以「信令伺服器無法連線」結束，而非 30 秒後「網路中斷」

- 位置：`crates/core/src/session.rs:213`（`(_, Remote(M::Error { code, .. })) => end(..., R::SignalingUnreachable)` 對 `Connected` 也生效）；搭配 `crates/core/src/session.rs:403-410`（`Connected{interrupted:false}` 收到 `PeerLeft{Disconnected}` 不變）。
- 重現路徑（決定性，不靠時序巧合）：
  1. 已連線後 Guest 信令斷線且未在 60 秒內恢復（例如收到 `resume_failed` 成為 `Unavailable`，或對方是 alpha.3 舊版）。
  2. 伺服器保留期屆滿：刪除會話並送 Host `peer.left{disconnected}`；Host 因 P2P 正常而依 D3 忽略。
  3. 之後 P2P 中斷 → Host 3 秒後 `RestartIce` 送出 `signal` → 會話已不存在，伺服器回 `error bad_request`（Rust `services/signaling/src/lib.rs:197`、Worker `services/signaling-worker/src/lobby.ts:277`）→ Host 立即 `end(SignalingUnreachable)`。
- 違反的規格：
  - `session-pairing`「網路中斷」情境：任一方網路斷線超過 30 秒時「雙方顯示『網路中斷』」——Host 實際約 3–8 秒內就顯示「無法連線信令伺服器」。
  - `connection-recovery`「恢復失敗但 P2P 仍正常」情境要求之後的 P2P 中斷在 30 秒恢復期屆滿時以「網路中斷」結束；`docs/manual-test/connection-recovery.md:50` 的手動步驟（保留期屆滿後切斷 P2P）正好會在 Host 端觸發本問題。
  - 同理也影響「舊版桌面程式」情境下新版 Host 的結束原因。
- 建議修法（擇一或併用，並補測試）：
  - 在 `session.rs` 為 `Connected` 增加：`Remote(M::Error { .. })` 不結束會話，改為 `signaling: Unavailable`（保留 `interrupted`），讓 P2P 決定存亡；或
  - `Connected{interrupted:false}` 收到 `PeerLeft{Disconnected}` 時改為 `signaling: Unavailable`，並讓 `client.rs` 在 `signaling != Online` 時不送 `Signal`（目前 `Unavailable` 仍有 socket 時會照送，見 `client.rs:113-121`）。
  - 測試：`session::` 新增「Connected 中收到 `error bad_request` 不結束」與「peer.left{disconnected} 後再中斷，Recovery 屆滿以 `NetworkLost` 結束」；`client::` 以假伺服器在已連線後回 `bad_request`，斷言會話未結束。

## 警告（建議修正，不單獨造成 FAIL）

### W1 信令重連期間排入佇列的多個 ICE restart offer 會在恢復後全部送出，導致過期 answer 被套用

- 位置：`crates/core/src/client.rs:113-121`、`client.rs:76`（`enqueue` 保留所有 `Signal`）；`crates/transport/src/lib.rs:141-150`。
- 情境：Host 本身信令在重連、P2P 也中斷（Host 換網路時常見）。`IceRestart` 每 10 秒產生新的 offer 並 `set_local_description`，舊 offer 留在佇列；`FlushQueued` 後 Guest 依序回 answer1、answer2。Host 目前的本地描述是 offer2，卻先套用 answer1（ICE 憑證不匹配），answer2 抵達時已是 stable 狀態而失敗（轉成 `IceFailed`）。結果是恢復被拖到下一次 10 秒重試，30 秒恢復期內可能來不及。
- 建議：`enqueue` 遇到新的 `Payload::Offer` 時，移除佇列中較早的 offer 及其後的 Host candidate（只保留最新一輪協商）；或在 `Reconnecting` 時不產生 offer，改在 `Resumed` 後立即觸發一次 `RestartIce`。補一個 `client::` 測試：重連期間兩次 offer，恢復後只送出最新一則。

### W2 `Effect::Send` 迴圈中的 `failed` 會被後續成功的送出覆寫

- 位置：`crates/core/src/client.rs:117`（`failed = !send(ws, &msg).await;`）。
- 同一批 effect 中前一則送出失敗、後一則成功時，`failed` 變回 `false`，不會觸發 `Unreachable`；後續只能靠 45 秒接收期限偵測。
- 建議：改為 `failed |= !send(...)`，失敗後同批其餘 `Signal` 直接入佇列。

## 建議

- S1：Guest 信令恢復後 Host 並不知道，只能等下一次 10 秒 `IceRestart`。依目前退避（1、2、4、8 秒）與重試節奏，「斷網 15 秒」情境的恢復時間會接近 30 秒上限。可考慮在伺服器恢復一方時通知另一方，或在 5.3 實測中特別記錄 A、B 兩案的實際恢復秒數，若接近 30 秒再調整。
- S2：`openspec validate` 提示 `session-pairing` 主規格尚不存在，封存必須照 tasks.md 的「封存順序」先封存 `add-session-and-screen-share`。

## 需求對照

| Requirement | 實作 | 測試 | 結論 |
|---|---|---|---|
| 信令連線保活 | `client.rs` PING/SILENCE 常數與 select 分支；Rust `lib.rs` socket 迴圈直接回 pong；Worker `setWebSocketAutoResponse` | `client::ping_every_twenty_and_silent_socket_reconnects_at_45`、conformance `ping_pong`、Worker「auto-responds to a heartbeat after eviction」 | 符合（ping 不經 lobby，不計入限流） |
| 信令斷線不結束會話 | `session.rs` Unreachable／PeerLeft 轉換 | `signal_loss_reconnects_both_roles`、`peer_signal_loss_does_not_end_healthy_ice`、`signal_loss_before_connected_ends` | 符合，但見 F1 |
| 信令自動重連與會話恢復 | `client.rs::reconnect`；Rust `Lobby::resume/disconnect/expire`；Worker `resume`/`webSocketClose`/`expire`/`schedule` | `backoff_and_flush_in_order`、`rejected_resume_preserves_peer`、`resume_budget_and_recovery_run_independently`、conformance 恢復／錯誤憑證／屆滿／舊版流程、Worker 恢復與遷移測試 | 符合（憑證 128 bit hex、固定時間比較、不序列化到前端） |
| P2P 中斷自動恢復 | `session.rs` Recovery/IceRestart；`Host::restart_ice`；`guest.ts` 同一 PeerConnection 重新協商 | `interruption_suspends_and_only_host_arms_restart`、`only_interrupted_host_restarts_every_ten_seconds`、`restart_ice_preserves_control`（loopback）、Vitest「answers a restart offer on the original PeerConnection」 | 符合，健壯性見 W1 |
| 中斷期間的輸入安全 | `Injector::suspend/await_resync`、`control.rs` Worker ingress 閘門、`guest.ts` iceDown/pendingEpoch | `suspend_releases_held_input_without_revoking`、`only_matching_resync_after_resume_opens_the_gate`、`buffered_burst_cannot_crowd_out_the_marker`、Vitest「blocks all input during … until ordered resync」 | 符合 |
| （MODIFIED）任一方可隨時中斷 | Recovery 30 秒取代 10 秒 | `recovery_expires`、`allow_ice_and_disconnect_both_roles` | 主要路徑符合；F1 為例外路徑 |

## 待手動驗證

以下任務已依規則保留未勾選並附步驟，不計入 FAIL，需由人工完成：

- **5.2** [手動驗證] 部署 Worker、以 `SIGNALING_URL` 對正式網址跑 2.2 一致性測試、版本改為 0.1.0-alpha.4、建置並發佈 GitHub prerelease `v0.1.0-alpha.4`，release 版雙開經正式服務配對一次。（由 Claude Code 在 agent-loop 之外執行；建議在 F1 修正後再部署發佈。）
- **5.3** [手動驗證] 雙機實測：Guest 關閉 Wi-Fi 15 秒再開、Wi-Fi 切手機熱點、已授權時中斷再恢復、拖曳中拔網路不重播、閒置 10 分鐘、工作管理員強制結束 Guest；以及 `docs/manual-test/connection-recovery.md`「信令與相容性」表的各規格情境。結果記錄於該文件。

## 下一輪檢查重點

1. F1 修正與對應的 `session::`／`client::` 測試。
2. W1、W2 若有修正，確認佇列只送最新 offer、送出失敗會立即觸發重連。
3. 重跑全部品質閘門（含前端與 Worker 的 pnpm lint/test）。
