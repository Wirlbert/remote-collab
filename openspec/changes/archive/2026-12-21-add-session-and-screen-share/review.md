VERDICT: PASS

# 審查結論：add-session-and-screen-share（第 3 輪）

- 審查者：Claude Code
- 審查對象：`change/add-session-and-screen-share`，比對基準 `93e1211`（上一輪 PASS）。本輪範圍：
  - `e79f092` 記錄單機實機驗證結果，勾選 4.2、4.4、4.6
  - `3d2a64f` 新增任務 8.4
  - `c34736a` 8.4 實作（Codex 摘要見 `.agent-logs/add-session-and-screen-share/codex-round1.md`）
- 依據：`specs/session-pairing/spec.md`、`specs/screen-streaming/spec.md`、`design.md`、`tasks.md`
- 第 1、2 輪的逐條 requirement 對照仍然有效。本輪程式只改了 `apps/desktop/src/app.ts`、`apps/desktop/src/guest.test.ts`、`crates/core/src/session.rs`（只加測試），沒有影響其他 scenario 的實作。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 30 項任務中 24 項完成。4.2、4.4、4.6 已有實機紀錄可佐證；8.4 已完成。其餘 6 項待手動驗證，依規則 5 標註並保留未勾選 |
| 正確性 | 8.4 的根因判斷正確，修法能消除競態，tasks.md 指定的兩項測試都有 |
| 一致性 | 符合 session-pairing「會話狀態可見」（MUST 顯示正確原因）與「任一方可隨時中斷／Guest 中斷」的要求；不需要修改 design |
| 規則 3 | 一個任務一個 commit，訊息格式正確 |
| 規則 6 | 未修改 `openspec/specs/`、`AGENTS.md`、`scripts/agent-loop.ps1` |
| 規則 7 | 本輪沒有新增 `unsafe` 區塊 |

阻擋問題：**無**。

## 品質閘門

- 審查環境沒有執行 `cargo` 和 `pnpm` 的權限，因此**沒有在本機重跑**，改以 agent-loop 的 `.agent-logs/add-session-and-screen-share/gates.log` 為準。
  - 這份紀錄確實屬於本輪：裡面有新增的 `session::tests::local_leave_keeps_user_left_after_late_peer_events_for_both_roles ... ok`。
  - `cargo test --workspace`：全部通過，各 test binary 加總 31 項，與 Codex 回報一致。
  - clippy 的編譯段落沒有錯誤或警告；fmt 沒有輸出。
- 前端：gates.log 沒有 `pnpm lint` 和 `pnpm test` 的輸出。Codex 回報 ESLint 通過、Vitest 9 項全過。我已逐行讀過新增的 Vitest 測試，內容符合 8.4 的要求（見下文）。

## 8.4 Guest 主動中斷的原因文字

### 根因

- `crates/core/src/session.rs:139`：狀態進入 `Idle` 或 `Ended` 後會忽略所有事件，所以原因一旦寫入就不會被改掉。Guest 會顯示 `PeerLeft`，表示遠端事件比本機的 `Leave` 先進了事件佇列。
- 舊版 `app.ts` 的中斷按鈕會先執行 `viewer.close()`，透過 DataChannel 送出 `bye` 並關閉 PeerConnection，然後才 `invoke("leave")`。Host 收到 `bye` 後以 `PeerLeft` 結束，信令伺服器接著把 `peer.left` 送給 Guest。在同機環境下，這條路徑可能比 Guest 自己的 Tauri IPC `leave` 更早抵達，結果 Guest 以 `PeerLeft` 結束。
- 我搜尋了全 repo，`EndReason::PeerLeft` 只會由狀態機產生（`session.rs:141`、`:309-315`），沒有其他路徑繞過狀態機。這支持上述根因判斷。

### 修法與驗證

| 要求 | 實作 | 測試 |
|---|---|---|
| 本機發起的離開一律以 `UserLeft` 結束 | `app.ts:117-118`：中斷按鈕只送 `leave`。等 `update()` 收到 `Ended` 後，才由 `app.ts:172` 的 `viewer.close()` 送出 `bye` 並關閉連線。這樣 Host 一定是在 Guest 狀態機進入 `Ended(UserLeft)` 之後才收到 `bye` 或 `peer.left` | `guest.test.ts`「Guest waits for UserLeft before sending bye and closing the connection」：按下中斷後 `bye` 和 `pc.close` 都還沒發生；收到 `Ended/UserLeft` 後顯示「您已中斷連線」，`bye` 只送一次，PeerConnection 已關閉，計時器已清空 |
| 之後的遠端事件不覆寫原因（Host／Guest 兩種角色） | `session.rs:139` 原本就有這個行為 | `session.rs` 新增 `local_leave_keeps_user_left_after_late_peer_events_for_both_roles`：兩種角色在 `Leave` 之後，收到 `Bye`、`peer.left(Left)`、`peer.left(Disconnected)` 都維持原狀態，也不產生任何 effect |
| Guest 中斷時 Host 仍顯示「對方已中斷連線」（spec scenario「Guest 中斷」） | Guest 的 `Leave` effect 會送 `session.leave`，伺服器再送 `peer.left` 給 Host；稍後 Guest 送出的 `bye` 也能讓 Host 結束。兩條路徑任一條都夠 | 既有的 `signaling tests/clients.rs` 和 `session` 測試涵蓋；原測試改為驗證 `Ended/PeerLeft` 時仍會關閉連線 |
| 關閉視窗 | `main.rs:232` 在視窗關閉時送 `Leave`，`pagehide` 仍會執行 `viewer.close()`，行為不變 | — |

## 4.2、4.4、4.6 勾選

`docs/manual-test/session-and-screen-share.md` 的「單機實測紀錄（2026-12-20）」逐項記錄了 tasks.md 的驗證條件：WGC 61 FPS、有游標、沒有黃框；`--scale` 輸出 1920×1080，四角完整、色彩正確；`encode` 硬體與強制軟體兩種模式都能被 ffprobe 正確解析。紀錄完整，勾選合理。4.3 因為還沒測切換解析度，正確地保留未勾選。

## 建議修正（NIT，不阻擋）

1. **`leave` 指令失敗時，Guest 的連線不會在本機關閉**：`apps/desktop/src/app.ts:118`
   - 原因：改版後只有收到 `Ended` 時才會執行 `viewer.close()`。如果 `invoke("leave")` 回傳錯誤（例如會話通道已關閉），PeerConnection 和心跳會一直留著，使用者只能再按一次或關閉視窗。
   - 建議：讓 `send` 在失敗時回傳失敗旗標。`leave` 失敗時退回舊行為，直接呼叫 `viewer.close()`。
2. **後端仍送出沒有人監聽的 `session://consent-request` 事件**：`apps/desktop/src-tauri/src/main.rs:162`（測試在 `main.rs:290`）。上一輪已提出，目前還沒處理，下次修改 `main.rs` 時一併移除。
3. **gates.log 沒有前端閘門的輸出**：請讓 agent-loop 把 `pnpm -C apps/desktop lint && pnpm -C apps/desktop test` 的結果也寫進 gates.log，審查者才能直接核對。
4. **實機紀錄需要更新**：`docs/manual-test/session-and-screen-share.md` 7.1 表格的「Guest 按中斷」仍記為問題。8.4 修正後，請在 7.1 手動驗證時重測這一項，並更新紀錄。

## 待手動驗證

以下任務的程式與可自動化的部分都已完成，依規則 5 保留未勾選，**不列入本次 FAIL 判定**。全部確認後才能 archive。

| 任務 | 待驗證內容 |
|---|---|
| 4.3 | 用 `--source dxgi` 擷取，切換解析度後 PNG、游標和畫面更新都正常；另外在硬體編碼串流中切換解析度，確認 Host 仍顯示「硬體編碼」，Guest 畫面持續更新（8.3 的實機部分） |
| 6.3 | 縮放 Guest 視窗時畫面置中、等比、有黑邊；在 Guest 點擊和打字不影響 Host |
| 6.4 | 設定頁修改三個欄位後重啟仍保留；STUN 留空時可以在區網直連 |
| 7.1 | 同機雙開的完整流程。已部分實測，**尚缺**：8.4 修正後重測 Guest 按中斷顯示「您已中斷連線」、視窗縮放、唯讀、設定重啟 |
| 7.2 | 雙機離線區網：延遲中位數 ≤ 150 ms、FPS ≥ 30；5% 丟包持續 3 秒後，2 秒內恢復 |
| 7.3 | 跨 NAT 連線成功；拒絕、30 秒逾時、斷網 10 秒；強制軟體編碼時畫面正常並標示「軟體編碼」 |

## 下一步

1. 使用者依 `docs/manual-test/session-and-screen-share.md` 完成上表的手動驗證並填寫結果，再勾選對應任務。7.1 請優先重測 Guest 中斷。
2. NIT 1、2 可在下次修改相關檔案時順手處理，不需要為它們另開一輪。
3. 手動驗證全部完成後，執行 `/openspec-archive-change add-session-and-screen-share`。
