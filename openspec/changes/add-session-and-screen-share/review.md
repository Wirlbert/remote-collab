VERDICT: PASS

# 審查結論：add-session-and-screen-share（第 2 輪）

- 審查者：Claude Code
- 審查對象：`change/add-session-and-screen-share`，本輪新增 `97d5c5b`（8.1）、`aab94d0`（8.2）、`1427433`（8.3），比對基準 `7d3ffd5`。Codex 摘要見 `.agent-logs/add-session-and-screen-share/codex-round1.md`
- 依據：`specs/session-pairing/spec.md`、`specs/screen-streaming/spec.md`、`design.md`（D1–D7）、`tasks.md`
- 第 1 輪逐條 requirement 對照表仍然有效。本輪只修改第 8 組牽涉的檔案，未影響其他 scenario 的實作與測試。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 29 項任務中 20 項完成，第 8 組 3 項全部勾選；其餘 9 項為「待手動驗證」，已依規則 5 標註且未勾選 |
| 正確性 | 第 1 輪 WARNING 1–3 都已修正，每項都有測試涵蓋 tasks.md 指定的驗證內容 |
| 一致性 | D3 新增 `join.cancelled` 訊息與取消規則，D4 新增 Approving／取消轉換與 `respond_consent` 比對請求 ID。內容與實作一致，commit 訊息有說明 |
| 規則 3 | 一個任務一個 commit，訊息格式正確 |
| 規則 6 | 未修改 `openspec/specs/`、`AGENTS.md`、`scripts/agent-loop.ps1` |
| 規則 7 | 本輪沒有新增 `unsafe` 區塊 |

阻擋問題：**無**。

## 品質閘門（審查者本機重跑）

- `cargo fmt --all -- --check`：通過
- `cargo clippy --workspace --all-targets -- -D warnings`：通過
- `cargo test --workspace`：通過，共 30 項（第 1 輪 24 項，本輪多 6 項）
- `pnpm -C apps/desktop lint` / `test`：審查環境沒有執行權限，**未重跑**。Codex 回報 lint 通過、Vitest 8 項全過。我已閱讀新增的 `app.test.ts`「a cancelled request closes the prompt and stops its countdown」，內容符合 8.1 的驗證要求。

## 第 8 組任務對照

### 8.1 Guest 等待同意期間斷線（第 1 輪 WARNING 1）

| 要求 | 實作 | 測試 |
|---|---|---|
| `disconnect` 移除 `guest == id` 的請求並通知 Host | `services/signaling/src/lib.rs:274-283` 用 `extract_if` 取出請求，並送 `join.cancelled` | `ws.rs guest_disconnect_cancels_consent_without_counting_a_failure` |
| 不計失敗次數，其他 Guest 可立即加入 | 取消路徑沒有呼叫 `failed_attempt` | 同上：連續 5 次取消後，下一位 Guest 仍成功配對（若計數，第 5 次就會鎖碼） |
| `decide` 先確認 Guest 在線，再消耗配對碼 | `lib.rs:228-230` 在 `codes.remove` 之前檢查 `peers`；決定與取消在線路上交錯時忽略（`lib.rs:215-220`） | 同上：取消後送出 `accept:true`，不消耗配對碼，Host 也不會被結束 |
| core 協定與狀態機 | `protocol.rs` 新增 `Cancelled`；`session.rs:176-198` 在 `AwaitingConsent`／`Approving` 收到相符 ID 時回到 `WaitingForGuest`；`Consent(Uuid, bool)` 忽略過期 ID | `protocol` 往返測試；`session::tests::cancellation_only_clears_the_matching_request` |
| 前端關閉對話框、停止倒數、回應帶請求 ID | `app.ts:125-135`；`main.rs:87-96` 解析 `request_id` | `app.test.ts`（對話框關閉、計時器歸零、只送出新 ID） |

競態檢查：Host 送出允許時 Guest 剛好斷線，伺服器處理順序只有兩種。(a) 先處理斷線：伺服器送出 `join.cancelled`，Host 從 `Approving` 回到等待，晚到的決定被忽略。(b) 先處理決定：會話建立，接著由 `peer.left` 結束。兩種順序都不會卡住。

### 8.2 每 IP 限流只計入無效碼（第 1 輪 WARNING 2）

- 實作：`lib.rs:174-188`。計次移到 `codes.get` 找不到配對碼的分支，被限流時回傳 `invalid_code`，`message` 為 `"rate_limited"`。README 已同步說明。
- 測試：`ws.rs invalid_code_per_ip_rolling_window` 驗證第 11 次無效碼被限流、有效碼仍能加入、60 秒視窗滑動後恢復。`eleven_valid_joins_from_one_ip_do_not_use_invalid_code_quota` 驗證同一 IP 連續 11 次以有效碼加入都不受限流。兩者都符合 tasks.md 的驗證描述。

### 8.3 解析度改變時重建硬體 MFT（第 1 輪 WARNING 3）

- 實作：`crates/capture/src/platform/hardware.rs:263-342`。`AdaptiveEncoder` 改成由工廠建立 `HardwareSession`。`Pixels::Nv12` 會帶上 `source_size`，因此即使兩種桌面解析度縮放到相同的 1080p 輸出也偵測得到。來源或輸出尺寸改變時，先釋放舊的 MFT 再重建，並強制送出 IDR。重建失敗時，同一幀改由 OpenH264 編碼。強制軟體編碼模式不會開啟硬體編碼器。
- 測試：`adaptive_encoder_rebuilds_once_per_resolution_change`、`adaptive_encoder_uses_software_for_the_same_frame_if_rebuild_fails`、`forced_software_never_opens_hardware_on_resize`（mock 編碼器），符合 tasks.md 要求。
- 實機部分已依任務要求併入 4.3 的待手動驗證說明。

## 建議修正（NIT，不阻擋）

1. **後端仍送出已無人監聽的 `session://consent-request` 事件**：`apps/desktop/src-tauri/src/main.rs:161-162`（測試在 `main.rs:290`）
   - 原因：前端 `main.ts` 已移除這個事件的監聽，改從 `session://state` 的 `AwaitingConsent.request_id` 開啟對話框。現在的後端事件是死碼，以後容易讓人誤會有兩條同意流程。
   - 建議：下次修改這個檔案時，一併移除這個 emit 和對應的斷言。

2. **前端閘門仍未由審查者重跑**：與第 1 輪相同，請在 agent-loop 的品質閘門輸出中附上 `pnpm -C apps/desktop lint && pnpm -C apps/desktop test` 的結果。

## 待手動驗證

以下任務的程式與可自動化部分已完成，依規則 5 保留未勾選，**不列入本次 FAIL 判定**。全部確認後才能 archive。

| 任務 | 待驗證內容 |
|---|---|
| 4.2 | WGC 擷取：游標、Win11 無黃框、`grab --source wgc` 輸出 PNG、平均 FPS ≥ 30 |
| 4.3 | DXGI 退路：`--source dxgi` 輸出 PNG、游標疊加、切換解析度後持續擷取；**另外**在硬體編碼串流中切換解析度，確認 Host 仍顯示「硬體編碼」，Guest 畫面持續更新（8.3 的實機部分） |
| 4.4 | `grab --scale`：高解析度等比縮小、NV12 色彩正確、四角完整 |
| 4.6 | 硬體 MFT：`encode` 範例印出 `EncoderKind`、`ffprobe` 可解析；加 `--force-software-encoder` 複測 |
| 6.3 | Guest 視窗縮放時畫面置中、等比、有黑邊；點擊與打字不影響 Host |
| 6.4 | 設定頁修改三個欄位後重啟仍保留；STUN 清空時可區網直連 |
| 7.1 | 同機雙開完整流程（配對、允許、3 秒內首幀、雙向中斷、舊碼失效），結果寫入 `docs/manual-test/session-and-screen-share.md` |
| 7.2 | 雙機離線區網：延遲中位數 ≤ 150 ms、FPS ≥ 30、5% 丟包持續 3 秒後 2 秒內恢復 |
| 7.3 | 跨 NAT 10 秒內連線、拒絕、30 秒逾時、斷網 10 秒、強制軟體編碼與「軟體編碼」標示 |

## 下一步

1. 使用者依 `docs/manual-test/session-and-screen-share.md` 完成上表的手動驗證並填寫結果，再勾選對應任務。
2. NIT 1 可在下次修改 `main.rs` 時順手處理，不需要為它另開一輪。
3. 手動驗證全部完成後，執行 `/openspec-archive-change add-session-and-screen-share`。
