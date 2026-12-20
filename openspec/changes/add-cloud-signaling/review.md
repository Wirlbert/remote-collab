VERDICT: PASS

# 審查結論：add-cloud-signaling（第 1 輪）

審查對象：`change/add-cloud-signaling` 分支 `315d336..9eee4a7`（13 個任務 commit），以 `specs/public-signaling/spec.md` 與 `design.md` D1–D6 為準逐條對照。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 11/13 任務完成；5.1、5.2 為 [手動驗證]，已依規則附步驟並保留未勾選 |
| 正確性 | 4 項 Requirement、9 個 Scenario 都有對應實作；自動化可驗證的部分都有測試 |
| 一致性 | 符合 D1–D5；D2 的 `codes` 表增加 `host_name` 欄，已同步改 design.md，並在 2.2 的 commit 訊息說明 |
| 範圍 | 只改了 tasks 涵蓋的檔案；AGENTS.md 的修改是任務 1.2 明確要求的，符合規則 6 |

## 品質閘門（審查時重跑）

- `cargo fmt --all -- --check`：通過
- `cargo clippy --workspace --all-targets -- -D warnings`：通過
- `cargo test --workspace`：全部通過（signaling 測試共 9 項：conformance 5、ws 3、clients 1；抽出前 ws.rs 8 + clients 1 = 9，**總數沒有減少**，符合 3.1）
- `pnpm -C services/signaling-worker lint/test`、`pnpm -C apps/desktop lint/test`：審查環境沒有 pnpm 執行權限，**沒有重跑**。以 Codex 回報為準（Worker 34/34、桌面 9/9、Wrangler 本機一致性 5/5），CI workflow 已納入這兩組指令。

## Requirement 對照

### 公開服務以 wss 提供協定 v1
- 路由：`services/signaling-worker/src/index.ts:5-14`。`/ws` 以外的路徑回 404，非 GET 或沒有升級的請求回 426，回應主體為空。`test/routes.test.ts` 涵蓋 `/`、`/ws/other`、GET/POST `/ws`，並斷言回應主體為空字串。✅
- 時序規則（`src/lobby.ts`）：
  - 6 位數碼含前導零，以拒絕取樣保持均勻分布，碰撞時重抽（`:77-89`）
  - 10 分鐘過期由 alarm 處理（`:177-207`）
  - 配對成功即刪碼（`:165`）
  - 5 次失敗鎖碼（`:131-140`）
  - 35 秒保底逾時，以及 30 秒後的拒絕回報為 timeout（`:163`，與 Rust `now - sent >= 30_000` 等價）
  - 等待中 Guest 斷線時送 `join.cancelled`，且不計入失敗次數（`:231-236`）
  - `peer.left` 帶 left/disconnected 兩種原因（`:217-228`）

  以上逐項比對 `services/signaling/src/lib.rs` 的 `expire/join/decide/disconnect`，語意一致。✅
- 錯誤訊息文字（`InvalidCode` 等、限流時的 `rate_limited`）與 Rust 的 `format!("{code:?}")` 相同（`src/protocol.ts:1-7`）。✅
- 一致性測試：`services/signaling/tests/conformance.rs` 以 `SIGNALING_URL` 選擇對象，`scripts/conformance.ps1` 會在隔離的 persist 目錄啟動 `wrangler dev` 後執行。正式環境的部分屬 5.1（手動）。✅

### 配對狀態在服務閒置後仍保留
- 狀態存在 SQLite，連線身分存在 attachment，計時全部改用 alarm，沒有 `setTimeout`。✅
- `test/register.test.ts`、`pairing.test.ts`、`session.test.ts` 在註冊後、請求後、會話中各以 `evictDurableObject` 模擬休眠，之後仍能完成配對與轉送。✅

### 公開服務的濫用防護
- IP 只取 `CF-Connecting-IP`，缺少時用 `"unknown"`（`lobby.ts:45`）。✅
- 無效碼限流：每 IP 滾動 60 秒內最多 10 次（`lobby.ts:97-104`、`:178`）。測試涵蓋跨連線同 IP、不同 IP 不受影響、視窗滑動。✅
- 單則訊息超過 64 KiB 時回 `bad_request` 並以 1009 關閉（`protocol.ts:97-103`）。測試涵蓋文字與二進位、剛好 64 KiB 的訊息仍可接受，以及其他連線不受影響。✅
- 同 IP 第 21 條連線回 429 且不升級（`lobby.ts:46-49`）。測試確認既有連線與其他 IP 不受影響，關閉一條後可以再連。✅

### 桌面程式預設使用公開服務
- `crates/core/src/config.rs:10-11,24,44-46`：已設定 `PUBLIC_SIGNALING_URL`，舊預設值只在記憶體中遷移，不改寫檔案。三個 Scenario 各有對應測試：`missing_file_uses_public_signaling`、`legacy_default_migrates_only_in_memory`（同時驗證 STUN 與裝置名稱不變、檔案內容不變）、`custom_lan_address_is_preserved`。✅
- 設定頁 placeholder 與說明文字符合 D5（`apps/desktop/src/settings.ts:13,15`），`settings.test.ts` 有檢查。✅

## 問題與建議（皆不阻擋，可另開任務或在 5.x 前處理）

1. **WARNING：DO 非休眠重啟後會殘留過期狀態**：`services/signaling-worker/src/lobby.ts:21-42`、`:92-119`
   原因：部署新版或執行個體被回收時，WebSocket 會中斷，但不一定會觸發 `webSocketClose`，SQLite 裡的 `codes`、`requests`、`sessions` 可能還指向已經不存在的 peerId。這時 Guest 輸入舊 Host 的碼，會先收到 `join.pending`，35 秒後收到 `join.rejected{timeout}`，還會被計一次失敗。Rust 版在斷線當下就刪碼，會立刻回 `invalid_code`，兩邊行為不一致。另外 `sessions` 表沒有過期機制，殘留的列會一直累積。
   建議：在 constructor 裡用 `ctx.blockConcurrencyWhile` 把 peerId 已不在 `ctx.getWebSockets()` 中的 `codes`、`requests`、`sessions` 列刪掉（或在 `join` 和 `sessionPeer` 查到 peer 沒有活著的 socket 時，視同斷線清理），並以 Vitest 模擬「列存在但 socket 不存在」的情境驗證。
2. **SUGGESTION：二進位小訊息的處理與 Rust 不同**：`src/protocol.ts:104`
   原因：小於 64 KiB 的二進位訊息，Worker 回 `bad_request` 但保留連線；Rust 版（`services/signaling/src/lib.rs:320`）則直接斷線。協定 v1 只定義文字訊息，用戶端不會送二進位，影響很小。
   建議：在 design D3 註明這項差異，或讓兩邊行為一致。
3. **SUGGESTION：測試與正式環境的 compatibility_date 不同**：`services/signaling-worker/vitest.config.ts:9`
   原因：測試用 `2026-08-22`（pool 內建 workerd 的上限），正式環境用 `2026-12-20`，兩個日期之間的行為變更沒有被測試涵蓋。
   建議：保留註解，並在 5.1 正式環境跑一致性測試時特別留意。之後 pool 升級再改回同一天。
4. **注意（屬 5.1 範圍）**：`crates/core/src/config.rs:10` 目前仍是 placeholder `wss://remote-collab-signaling.example.workers.dev/ws`，單元測試只檢查開頭是 `wss://`。發佈 `v0.1.0-alpha.2` 之前**一定要**換成實際部署的網址，否則全新安裝會連不上。

## 待手動驗證

- **5.1** `wrangler deploy` 部署 Worker → 把實際網址填入 `PUBLIC_SIGNALING_URL` → 執行 `SIGNALING_URL=<正式 wss 網址> cargo test -p signaling --test conformance` → 用瀏覽器確認 `/` 回 404、`/ws` 沒有升級時回 426。
- **5.2** 撰寫 `services/signaling-worker/README.md`（部署、回滾、查看 log），並把 `docs/testing-guide.md` 改成「預設即可跨網路連線，自架伺服器為進階選項」 → 版本號改為 0.1.0-alpha.2 → 建置並發佈 GitHub prerelease `v0.1.0-alpha.2` → 以 release 版雙開連正式服務完成一次配對。
- 5.x 完成後重新執行 verify，通過後再封存。封存前要先封存 `add-session-and-screen-share`。
