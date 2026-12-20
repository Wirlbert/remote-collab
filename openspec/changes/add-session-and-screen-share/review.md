VERDICT: PASS

# 審查結論：add-session-and-screen-share（第 1 輪）

- 審查者：Claude Code
- 審查對象：`change/add-session-and-screen-share`（`22cfe26`..`aa23a44`，26 個任務 commit），Codex 摘要見 `.agent-logs/add-session-and-screen-share/codex-round1.md`
- 依據：`specs/session-pairing/spec.md`、`specs/screen-streaming/spec.md`、`design.md`（D1–D7）、`tasks.md`

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 26 項任務中 17 項完成；其餘 9 項皆為「待手動驗證」，已依 AGENTS.md 規則 5 標註、未勾選 |
| 正確性 | 兩份 spec 共 11 個 requirement、23 個 scenario 都有對應實作；可自動化的 scenario 皆有測試 |
| 一致性 | 符合 D1–D7。Codex 對 D2（`report_ice`）、D3（`hostName`、錯誤計數歸屬）、D4（`Approving` 狀態）的補充都寫回 design.md，commit 訊息有說明 |
| 規則 7（unsafe） | `unsafe` 全部集中在 `crates/capture/src/platform/`，每個區塊都有 `// SAFETY:` |
| 規則 6 | `scripts/agent-loop.ps1` 的修改來自使用者的 `410c856 chore:` commit，不是 Codex 實作，不算違規 |

阻擋問題：**無**。以下列出的是建議修正項目，不影響本輪 PASS。

## 品質閘門（審查者本機重跑）

- `cargo fmt --all -- --check`：通過
- `cargo clippy --workspace --all-targets -- -D warnings`：通過
- `cargo test --workspace`：通過（capture 4、core 9、desktop 1、signaling 7、transport 3，共 24 項）
- `pnpm -C apps/desktop lint` / `test`：審查環境沒有執行權限，**未重跑**。Codex 回報 7 項 Vitest 全過；我已逐一閱讀 `app.test.ts`、`guest.test.ts`，內容與 6.2、6.3 的驗證要求相符。

## Requirement 對照

### session-pairing

| Requirement / Scenario | 實作 | 測試 |
|---|---|---|
| 開始分享後顯示配對碼 | `signaling/src/lib.rs:104` register；`app.ts:173-175` | `ws.rs unique_and_expired`、`client::tests::register`、`app.test.ts` |
| 配對碼 10 分鐘逾時 | `lib.rs:72-87` expire → `code_expired` | `ws.rs unique_and_expired`（可注入時鐘） |
| 信令伺服器無法連線 | `client.rs:38-41`；`app.ts:33` 顯示位址 | `client::tests::unreachable`、`app.test.ts` |
| 配對碼正確 → 等待對方同意 | `lib.rs:181-208`；`session.rs:209` | `ws.rs pair_relay_leave_and_disconnect`、`guest.test.ts` |
| 配對碼錯誤 3 秒內回報 | `lib.rs:182-184` 立即回 `invalid_code` | `ws.rs invalid_code_per_ip_rolling_window` |
| 暴力嘗試 5 次鎖碼 | `lib.rs:60-70`；`app.ts:29` | `ws.rs code_locked_after_five_failed_joins` |
| Host 允許／拒絕／30 秒未回應 | `session.rs:173-208`；`app.ts:134-151`；伺服器 35 秒保底 `lib.rs:88-101` | `session::tests::reject_or_timeout`、`ws.rs reject_and_timeouts`、`app.test.ts` 倒數測試 |
| 跨網路／區網離線連線 | `transport/src/lib.rs`；STUN 可為空 `lib.rs:59` | `loopback.rs`（同行程）；實機為 7.2／7.3 手動驗證 |
| ICE 20 秒無法打洞 | `session.rs:242`；`client.rs` 計時 | `client::ice_deadline_without_candidates` |
| 會話狀態可見 | `app.ts:20-37` | `app.test.ts`、`guest.test.ts` |
| Host 中斷 → Guest 2 秒內 | `session.rs:137` + `peer.left`；`control.rs:56-61` bye | `clients.rs two_clients_either_side_can_leave` |
| Guest 中斷／關窗 | `guest.ts:72-81` bye；`main.rs:223-227` | `loopback.rs control_heartbeat_and_close`（2 秒內 `PeerLeft`） |
| 網路中斷 10 秒 | `session.rs:243-275` | `session::tests::allow_ice_and_disconnect_both_roles` |

### screen-streaming

| Requirement / Scenario | 實作 | 測試 |
|---|---|---|
| 連線後開始擷取、提示 | `session.rs:229-241` StartCapture；`main.rs:177-181`；`app.ts:176` | `app.test.ts`；實機 7.1 |
| 會話結束停止擷取 | `main.rs:152`（Ended 即 drop pipeline）、`stream.rs:38-44` | `app.test.ts`（提示消失） |
| 30 FPS、1080p 上限 | `stream.rs:25` 節拍；`scale.rs:7` | `loopback.rs video_and_pli`（≥30 幀）、`scale::even_dimensions` |
| 延遲中位數 ≤150 ms | — | 7.2 手動驗證 |
| 編碼器自動退路、顯示方式 | `hardware.rs:255-309`；`main.rs:141-145` | 7.3 手動驗證（含 `--force-software-encoder`） |
| Guest 等比顯示、唯讀 | `style.css:45` `object-fit: contain; pointer-events: none`；`guest.ts` 沒有輸入轉送 | `guest.test.ts`（點擊／按鍵不送出）；縮放為手動驗證 |
| PLI → 1 秒內 IDR | `stream.rs:71-80, 104-106` | `loopback.rs video_and_pli` |

## 建議修正（WARNING，不阻擋）

1. **Guest 在等待同意期間斷線時，請求沒有清掉**：`services/signaling/src/lib.rs:267-272`
   - 原因：`disconnect()` 只呼叫 `cancel_requests(id)`，而這個函式只清除 `host == id` 的請求，所以 Guest 自己斷線時，它的 `Request` 還留著。後果有三個：(a) Host 仍會看到一個已離開 Guest 的同意對話框。(b) 在 Host 決定或 35 秒逾時之前，其他合法 Guest 的 `guest.join` 都會在 `lib.rs:186-189` 被當成「已有請求」，並累加錯誤次數，可能害 Host 的碼被鎖。(c) 如果 Host 按下允許，`lib.rs:230` 會先 `codes.remove` 再在 `lib.rs:233` 檢查 Guest 是否在線，結果配對碼被消耗，Host 收到 `invalid_code` 而結束，畫面顯示「配對碼無效或已過期」。
   - 建議：`disconnect` 也移除 `guest == id` 的請求，並讓 Host 回到 `WaitingForGuest`（可新增一個伺服器→Host 的取消通知，或沿用 `join.request` 的反向訊息；需要時更新 D3）。`decide` 應該先檢查 `peers.contains_key(&guest)`，確認在線再移除配對碼。另外補一個整合測試。

2. **每個 IP 的限流套用到所有 `guest.join`**：`services/signaling/src/lib.rs:130-136`
   - 原因：D3 寫的是「錯誤碼無法對應到 Host 時」才以 IP 限流，但實作對有效碼也計次，被限流時回傳 `invalid_code`。同一個 NAT 後面的多名使用者可能因此誤看到「配對碼無效」。這比規格嚴格，不違反 spec，但與 design 描述不一致。
   - 建議：只在 `codes.get(&code)` 找不到時計次，或在 design.md 明確寫成「所有 join 都計次」。

3. **解析度變更後硬體編碼會永久降級**：`crates/capture/src/platform/hardware.rs:195`
   - 原因：`Scaler::convert` 會依新的輸入尺寸重建，而 4K→1080p 等變更會讓輸出尺寸也改變。這時 `Hardware::encode` 的 `ensure!(frame.size == self.size)` 失敗，`AdaptiveEncoder` 會在整個會話剩餘時間改用 OpenH264，Host 改顯示「軟體編碼」。功能上符合「不得讓會話失敗」，但效能會下降。
   - 建議：尺寸改變時重建 `Hardware`，不要直接放棄。在 4.3 手動驗證時一併觀察。

4. **前端 Vitest 未由審查者重跑**：請在下一輪 agent-loop 的品質閘門輸出附上 `pnpm -C apps/desktop lint && pnpm -C apps/desktop test` 的結果，作為佐證。

## 待手動驗證

以下任務已完成程式與可自動化部分，依規則 5 保留未勾選，**不列入本次 FAIL 判定**。全部確認後才能 archive。

| 任務 | 待驗證內容 |
|---|---|
| 4.2 | WGC 擷取：游標、Win11 無黃框、`grab --source wgc` 輸出 PNG、平均 FPS ≥ 30 |
| 4.3 | DXGI 退路：`--source dxgi` 輸出 PNG、游標疊加、切換解析度後持續擷取（一併觀察上方 WARNING 3） |
| 4.4 | `grab --scale`：高解析度等比縮小、NV12 色彩正確、四角完整 |
| 4.6 | 硬體 MFT：`encode` 範例印出 `EncoderKind`、`ffprobe` 可解析；`--force-software-encoder` 複測 |
| 6.3 | Guest 視窗縮放時置中、等比、黑邊；點擊打字不影響 Host |
| 6.4 | 設定頁修改三個欄位後重啟仍保留；STUN 清空時區網直連 |
| 7.1 | 同機雙開完整流程（配對、允許、3 秒內首幀、雙向中斷、舊碼失效），結果寫入 `docs/manual-test/session-and-screen-share.md` |
| 7.2 | 雙機離線區網：延遲中位數 ≤ 150 ms、FPS ≥ 30、5% 丟包 3 秒後 2 秒內恢復 |
| 7.3 | 跨 NAT 10 秒內連線、拒絕、30 秒逾時、斷網 10 秒、強制軟體編碼與「軟體編碼」標示 |

## 下一步

1. 使用者依 `docs/manual-test/session-and-screen-share.md` 完成上表手動驗證並填寫結果，再勾選對應任務。
2. 建議 Codex 修正 WARNING 1（signaling 請求清理），可另開小任務或併入下一輪。
3. 手動驗證全部完成後，執行 `/openspec-archive-change add-session-and-screen-share`。
4. Codex 回報 26 個 commit 原本只存在 bundle 裡；目前分支上已有全部 26 個 commit（`22cfe26`..`aa23a44`），同步問題已解決。
