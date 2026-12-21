VERDICT: PASS

# 審查結論：improve-connection-resilience（第 2 輪）

審查範圍：第 1 輪範圍（`4997ab4..de28971`），以及本輪修正 `f3a45b4..a0a0d2b`（`8113c97`、`5173038`、`a0a0d2b`）。對照的文件有 `proposal.md`、`design.md`、`specs/connection-recovery/spec.md`、`specs/session-pairing/spec.md`、`tasks.md`，以及 Codex 摘要 `.agent-logs/improve-connection-resilience/codex-round2.md`。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整度 | 完成 12/14 個任務。未完成的 5.2、5.3 都是 [手動驗證] 任務，已依規則標註，不算 FAIL |
| 正確性 | 6 條 requirement 都有實作。第 1 輪的 F1 已修正並補上測試 |
| 一致性 | D3、D4 已補上對應的設計列與說明，實作與設計一致 |
| 品質閘門 | 本機重跑 `cargo fmt --check`、`cargo clippy -D warnings`、`cargo test --workspace --no-fail-fast` 全部通過；`openspec validate --strict` 也通過 |
| 未親自執行 | `pnpm -C apps/desktop lint/test`、`pnpm -C services/signaling-worker lint/test`：審查環境拿不到 pnpm 的執行核准。本輪 `git diff f3a45b4..HEAD -- apps services` 沒有變動，因此沿用第 1 輪與 Codex 紀錄（前端 25 項、Worker 38 項通過） |

## 第 1 輪問題的處理

### F1（已修正）會話被伺服器刪除後，Host 的 ICE restart 被拒時會提前以「信令伺服器無法連線」結束

- `crates/core/src/session.rs:205-218`：`Connected` 收到 `Remote(Error)` 時，與 `ResumeFailed` 走同一個分支，改為 `signaling: Unavailable`，並保留原本的 `interrupted`。這個分支排在通用的 `(_, Remote(Error)) => end(...)` 之前，所以配對階段的錯誤仍會照常結束會話（測試有斷言 `connecting` 狀態仍以 `SignalingUnreachable` 結束）。
- `crates/core/src/client.rs:255-263`：進入 `Unavailable` 後丟棄 socket，之後的 `Send` 不會再寫到失效的連線（`client.rs:149`）。
- 測試：
  - `session::bad_request_preserves_connected_peer`
  - `session::rejected_restart_after_peer_expiry_waits_for_recovery`：完整重現 F1 路徑，即 `peer.left{disconnected}` → 中斷 → `RestartIce` → `bad_request` → 會話保持 → `Recovery` 屆滿時以 `NetworkLost` 結束
  - `client::bad_request_does_not_shorten_or_restart_recovery`：Host 角色、真實 socket，確認第 30 秒才以 `NetworkLost` 結束
- 這樣就符合 `session-pairing`「網路中斷」，以及 `connection-recovery`「恢復失敗但 P2P 仍正常」兩個情境。

### W1（已修正）重連期間佇列裡的多個 ICE restart offer

- `client.rs:76-97`：新的 offer 入列時，會截掉佇列中前一個 offer 和它之後的候選，只保留最新一輪協商。
- 測試 `client::reconnect_flushes_only_latest_offer_and_its_candidates`：第一次重連失敗、產生兩輪 offer，恢復後只送出 `new` offer 和它的候選。

### W2（已修正）送出失敗的旗標被覆寫

- `client.rs:99-114`：`send_or_queue` 在第一次寫入失敗後停止寫入，同批剩下的 `Signal` 改為入列，`FlushQueued` 也會先檢查 `failed`（`client.rs:181`）。
- 測試 `client::first_write_failure_stops_batch_and_queues_remaining_signals`：只寫入 1 次，兩則 signal 都入列，`Ping` 被丟棄。

### S1（已處理）

`docs/manual-test/connection-recovery.md` 新增 A、B 兩案兩端的恢復耗時與剩餘秒數表，以及「信令恢復到下一個 offer」的間隔欄。實測結果仍待 5.3 填寫。

## 警告

無。

## 建議（不影響結論）

- S3：`Connected` 收到任何 `error` 都會關閉信令連線，且不會再嘗試恢復（`client.rs:255-263`）。如果伺服器仍保留該會話，只是因其他原因回錯（例如之後新增的限流錯誤碼），這一端就永久失去 ICE restart 的能力，對方也會在 60 秒後收到 `peer.left`。這仍比原本直接結束會話好，目前的伺服器在已連線期間也只會因會話不存在而回 `bad_request`。未來新增錯誤碼時，可考慮只對 `bad_request` 降級，或改走 `Reconnect` 流程。
- S4：`signaling: Unavailable` 且 `interrupted: true` 時，Host 仍每 10 秒觸發一次 `RestartIce`，產生的 offer 會被丟棄（測試在第 26 秒也有斷言這個行為）。這不影響正確性，但會白白重建本地描述。可以在 `Unavailable` 時略過 `RestartIce`。另外，測試名稱裡的「restart」容易被誤解成「不會重啟 ICE」，可以改得更精確。
- S5：`crates/input/tests/win_keyboard.rs::background_edit` 在首次執行 `cargo test --workspace` 時失敗了一次（第 20 行的 `snapshot()` 前景／游標斷言），以 `--no-fail-fast` 重跑後通過。這個檔案不在本 change 的範圍內，判斷是互動桌面上其他視窗干擾造成的不穩定。如果 agent-loop 常常因此卡住，建議另開 change 處理。
- S2（沿用）：`openspec validate` 提示 `session-pairing` 主規格還不存在。封存時必須依 tasks.md 的「封存順序」，先封存 `add-session-and-screen-share`、`add-cloud-signaling`、`add-guest-input`。

## 需求對照

| Requirement | 實作 | 測試 | 結論 |
|---|---|---|---|
| 信令連線保活 | `client.rs` PING／SILENCE；Rust 伺服器回 pong；Worker `setWebSocketAutoResponse` | `client::ping_every_twenty_and_silent_socket_reconnects_at_45`、conformance `ping_pong`、Worker 自動回應測試 | 符合 |
| 信令斷線不結束會話 | `session.rs` 的 Unreachable／PeerLeft／Error 轉換 | `signal_loss_reconnects_both_roles`、`peer_signal_loss_does_not_end_healthy_ice`、`signal_loss_before_connected_ends`、`bad_request_preserves_connected_peer` | 符合（F1 已修正） |
| 信令自動重連與會話恢復 | `client.rs::reconnect`、佇列與 flush；Rust／Worker 的 resume、保留期與屆滿 | `backoff_and_flush_in_order`、`rejected_resume_preserves_peer`、`reconnect_flushes_only_latest_offer_and_its_candidates`、conformance 恢復／錯誤憑證／屆滿／舊版流程 | 符合 |
| P2P 中斷自動恢復 | `session.rs` Recovery／IceRestart；`Host::restart_ice`；`guest.ts` 重新協商 | `only_interrupted_host_restarts_every_ten_seconds`、`restart_ice_preserves_control`（loopback）、Vitest 重新協商測試 | 符合（W1 已修正） |
| 中斷期間的輸入安全 | `Injector::suspend/await_resync`、`control.rs` 閘門、`guest.ts` iceDown／pendingEpoch | `suspend_releases_held_input_without_revoking`、`only_matching_resync_after_resume_opens_the_gate`、Vitest resync 順序測試 | 符合 |
| （MODIFIED）任一方可隨時中斷 | Recovery 從 10 秒改為 30 秒 | `recovery_expires`、`allow_ice_and_disconnect_both_roles`、`rejected_restart_after_peer_expiry_waits_for_recovery` | 符合 |

## 待手動驗證

下列任務已依規則保留未勾選並附上步驟，不算 FAIL，需要人工完成：

- **5.2** [手動驗證] 部署 Worker，以 `SIGNALING_URL` 對正式網址跑 2.2 的一致性測試；版本改為 0.1.0-alpha.4，建置並發佈 GitHub prerelease `v0.1.0-alpha.4`；用 release 版雙開，經正式服務配對一次。這一項由 Claude Code 在 agent-loop 之外執行。
- **5.3** [手動驗證] 雙機實測，結果與恢復秒數記錄在 `docs/manual-test/connection-recovery.md`：
  - Guest 關閉 Wi-Fi 15 秒後再開，兩端應顯示重新連線並自動恢復
  - Guest 從 Wi-Fi 切到手機熱點，應在 30 秒內恢復
  - 已授權時中斷再恢復，應仍可操作
  - 拖曳時拔網路，Host 的記事本應收到放開，且不重播中斷期間的輸入
  - 閒置 10 分鐘，連線應維持
  - 用工作管理員強制結束 Guest，Host 應在 40 秒內顯示「網路中斷」
  - 「信令與相容性」表中的各規格情境（包含保留期屆滿後再切斷 P2P，可驗證 F1 的修正）
