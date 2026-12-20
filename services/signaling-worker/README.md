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

## 協定一致性測試

對本機 `wrangler dev` 跑 Rust 那套一致性測試：

```powershell
./services/signaling-worker/scripts/conformance.ps1
```

對正式環境跑：

```powershell
$env:SIGNALING_URL = 'wss://remote-collab-signaling.w0327.workers.dev/ws'
cargo test -p signaling --test conformance
Remove-Item Env:SIGNALING_URL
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
