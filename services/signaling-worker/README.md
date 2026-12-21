# 公開信令服務（Cloudflare Workers）

與 `services/signaling`（Rust）相同的信令協定 v1，部署在 Cloudflare Workers + Durable Objects。
桌面程式預設連到這裡：`wss://remote-collab-signaling.w0327.workers.dev/ws`。

只轉送配對與 SDP/ICE 訊息，畫面不經過 Cloudflare。

## 開發

```powershell
pnpm -C services/signaling-worker install
pnpm -C services/signaling-worker lint
pnpm -C services/signaling-worker test
```

本機執行：`pnpm -C services/signaling-worker exec wrangler dev --port 8787`，用戶端填 `ws://127.0.0.1:8787/ws`。

## 會話保留與資料表遷移

`wrangler.jsonc` 的 `vars.RESUME_GRACE_MS` 以毫秒為單位，預設 60000。只在已配對的 WebSocket 關閉時開始計時。期間丟棄送往離線端的信令，原角色可用自己的憑證恢復。任一角色的保留期先屆滿，alarm 就會清除會話並通知在線端。主動送 `session.leave` 會立即結束會話。每 20 秒的固定格式 ping 由 WebSocket 自動回覆，不會延長保留期。

新版 Lobby 第一次載入時檢查 SQLite 的 `PRAGMA table_info(sessions)`，僅對缺少的欄位執行 `ALTER TABLE`。兩個角色各有一個憑證欄位（`host_token`、`guest_token`）與離線期限（`host_offline_until`、`guest_offline_until`，Unix 毫秒，在線為 NULL）。保留既有資料列，舊會話的憑證為 NULL，須重新配對才會取得憑證。不必清空儲存或建立新的 Durable Object 類別。請先部署 Worker，再發佈兩端桌面程式，勿記錄憑證或原始 WebSocket 訊息。

## 協定一致性測試

腳本在 8787 埠啟動本機 `wrangler dev`，以獨立儲存和 5000 毫秒保留期執行共用測試。

```powershell
./services/signaling-worker/scripts/conformance.ps1
```

部署後在獨立 PowerShell 視窗執行下列測試。等待秒數需與伺服器一致，並長於成功案例的 2 秒斷線時間。

```powershell
$env:SIGNALING_URL = 'wss://remote-collab-signaling.w0327.workers.dev/ws'
$env:SIGNALING_RESUME_GRACE_SECS = '60'
cargo test -p signaling --test conformance -- --test-threads=1
Remove-Item Env:SIGNALING_URL, Env:SIGNALING_RESUME_GRACE_SECS
```

## 部署

需要 `wrangler login` 且授權包含 Workers 寫入權限（`wrangler whoami` 應列出 `workers_scripts (write)`）。

```powershell
pnpm -C services/signaling-worker exec wrangler deploy
```

部署後執行上面的正式環境一致性測試。

## 回滾與記錄

```powershell
pnpm -C services/signaling-worker exec wrangler deployments list
pnpm -C services/signaling-worker exec wrangler rollback
pnpm -C services/signaling-worker exec wrangler tail      # 即時查看 log
```

## 限制

- 所有配對由單一 Durable Object 協調，適合測試規模。
- 每 IP 最多 20 條同時連線、單則訊息上限 64 KiB、找不到 Host 的配對碼每 IP 每分鐘 10 次。
- 沒有 TURN 中繼：雙方網路都不允許打洞時仍無法直連。
