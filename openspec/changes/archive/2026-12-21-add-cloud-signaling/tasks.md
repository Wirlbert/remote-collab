# Tasks

## 1. Worker 骨架

- [x] 1.1 建立 `services/signaling-worker/`（pnpm、TypeScript strict、wrangler.jsonc 依 design D1：名稱、`LOBBY` binding、`new_sqlite_classes` migration、當日 compatibility_date）、Vitest + `@cloudflare/vitest-pool-workers`、ESLint；`src/index.ts` 實作路由（`/ws` 非升級回 426、其他路徑 404、升級請求轉交 `idFromName("global")` 並附 `CF-Connecting-IP`）；驗證：`pnpm -C services/signaling-worker test` 含 404/426 測試通過，`pnpm -C services/signaling-worker exec wrangler deploy --dry-run` 成功
- [x] 1.2 把 Worker 的 lint/test 加進 `.github/workflows` 與 AGENTS.md 品質閘門清單的前端段落（`pnpm -C services/signaling-worker lint && pnpm -C services/signaling-worker test`）；驗證：本機執行同樣指令通過

## 2. 協定實作（Durable Object Lobby）

- [x] 2.1 `src/protocol.ts`：協定 v1 全部訊息型別、解析與型別守衛、錯誤代碼，與 `crates/core/src/protocol.rs` 的 JSON 形狀一致；未知 `v` → `unsupported_version` 並以 1008 關閉；驗證：Vitest 以從 Rust `Message::encode()` 產出的 JSON 樣本（存成 `test/fixtures/*.json`）做解析往返測試
- [x] 2.2 `Lobby` 的 SQLite 表、WebSocket Hibernation 接線（`acceptWebSocket`、attachment）、`host.register`（6 位數碼、碰撞重抽、10 分鐘過期）與 alarm 排程/過期掃描；驗證：Vitest 測試註冊取得碼、`runDurableObjectAlarm` 推進後 Host 收到 `code_expired`、DO 重新建構（模擬休眠）後碼仍有效
- [x] 2.3 `guest.join` / `join.request` / `host.decision` / 35 秒保底逾時 / 等待中 Guest 斷線送 `join.cancelled` / 5 次錯誤鎖碼 / 每 IP 每分鐘 10 次無效碼限流；驗證：Vitest 覆蓋允許、拒絕、逾時、取消不計次、鎖碼、限流各情境
- [x] 2.4 `signal` 轉送、`session.leave`、斷線時 `peer.left{reason:"disconnected"}`、Host 斷線清除碼與請求；驗證：Vitest 雙用戶端轉送 offer/answer/candidate 與兩種離開路徑
- [x] 2.5 濫用防護（design D4）：>64 KiB 訊息回 `bad_request` 並以 1009 關閉、同 IP 第 21 條連線回 429；驗證：Vitest 覆蓋兩者且確認其他連線不受影響

## 3. 協定一致性測試

- [x] 3.1 將 `services/signaling/tests/ws.rs` 中不依賴注入時鐘的情境抽到 `services/signaling/tests/conformance.rs`，以 `SIGNALING_URL` 選擇對象（未設定時啟動本機 Rust 伺服器）；`ws.rs` 保留時鐘相關情境；驗證：`cargo test -p signaling` 全部通過，測試總數不減少
- [x] 3.2 對 `wrangler dev` 執行一致性測試並寫成腳本 `services/signaling-worker/scripts/conformance.ps1`（啟動 `wrangler dev --port 8787`、等待就緒、`$env:SIGNALING_URL='ws://127.0.0.1:8787/ws'; cargo test -p signaling --test conformance`、結束後關閉）；驗證：執行腳本全部通過

## 4. 用戶端預設值

- [x] 4.1 依 design D5 新增 `PUBLIC_SIGNALING_URL`（暫用 `wss://remote-collab-signaling.example.workers.dev/ws` placeholder）、`Config::default()` 改用它、`Config::load` 遷移舊預設值；驗證：`cargo test -p core config::` 新增「無設定檔→公開位址」「舊預設→公開位址且其他欄位不變」「自訂區網位址不變」三項測試
- [x] 4.2 設定頁 placeholder 與說明文字（design D5）；驗證：Vitest 更新 `settings.test.ts` 檢查新文字
- [x] 4.3 用戶端以 `wss://` 連線前安裝 rustls 加密後端（ring）：部署後對正式環境跑一致性測試時發現 `tokio-tungstenite` 未替 rustls 選擇後端，`wss://` 連線 panic（`no process-level CryptoProvider`），桌面程式連公開服務也會受影響；新增 `collab_core::install_tls_provider()` 並於 `client::run` 與一致性測試呼叫；驗證：`cargo test -p core tls_tests`，`SIGNALING_URL=wss://<正式網址> cargo test -p signaling --test conformance` 5/5 通過

## 5. 部署與發佈（由 Claude Code 在 agent-loop 外執行）

- [x] 5.1 [手動驗證] `wrangler deploy` 部署 Worker，把實際網址填入 `PUBLIC_SIGNALING_URL`，以 `SIGNALING_URL=<正式 wss 網址> cargo test -p signaling --test conformance` 對正式環境跑一致性測試；瀏覽器開啟服務網址確認回 404/426（2026-12-20 完成：部署於 wss://remote-collab-signaling.w0327.workers.dev/ws，/ 回 404、/ws 回 426，正式環境一致性測試 5/5）
- [x] 5.2 [手動驗證] 更新 `services/signaling-worker/README.md`（部署、回滾、查看 log）與 `docs/testing-guide.md`（預設即可跨網路連線，自架伺服器改為進階選項），版本號改為 0.1.0-alpha.2，建置並發佈 GitHub prerelease `v0.1.0-alpha.2`；以 release 版雙開對正式服務完成一次配對（2026-12-20 完成：release 版雙開經正式服務配對成功、Guest 看到畫面、Guest 中斷顯示「您已中斷連線」；發佈 v0.1.0-alpha.2）

## Workflow follow-up

- 5.x 完成後由 Claude Code 執行 `/openspec-verify-change add-cloud-signaling`。
- 本變更建立在 `change/add-session-and-screen-share` 之上，封存時須先封存 `add-session-and-screen-share`（`session-pairing` 主規格先存在）。
