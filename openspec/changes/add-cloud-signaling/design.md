# Design

## Context

協定 v1 定義在 `add-session-and-screen-share` 的 design D3（尚未封存，仍是唯一事實來源）。Rust 實作在 `services/signaling/src/lib.rs`：單一 `Lobby` 物件以記憶體保存配對碼、請求、會話、失敗計數與 IP 限流，每秒 `expire(now)` 掃描逾時。測試在 `services/signaling/tests/ws.rs`，以 `serve_with_clock` 注入時鐘。

用戶端（`crates/core`）的 `tokio-tungstenite` 已啟用 `rustls-tls-webpki-roots`，可直接連 `wss://`，不需改傳輸層。`Config::default()` 在 `crates/core/src/config.rs`。

動機見 proposal.md；需求見 `specs/public-signaling/spec.md`。

## Goals / Non-Goals

**Goals:**
- Worker 與 Rust 伺服器在協定層完全可互換，用同一套一致性測試證明。
- 免費方案即可運作，閒置時不產生持續計費（使用 WebSocket Hibernation）。

**Non-Goals:**
- 不把 Rust 伺服器改為呼叫 Worker，或反之；兩份實作各自維護，以一致性測試綁住。
- 不做多區域分片。

## Decisions

### D1. Cloudflare Workers + 單一 Durable Object「Lobby」

```
services/signaling-worker/
  wrangler.jsonc        name: remote-collab-signaling；DO binding LOBBY → class Lobby；
                        migrations: [{ tag: "v1", new_sqlite_classes: ["Lobby"] }]；compatibility_date 取實作當日
  src/index.ts          fetch：只接受 GET /ws 且 Upgrade: websocket，否則 /ws 回 426、其他路徑 404；
                        以 env.LOBBY.idFromName("global") 轉交 DO，並把 CF-Connecting-IP 放進轉交請求的標頭
  src/lobby.ts          class Lobby extends DurableObject：協定狀態機
  src/protocol.ts       v1 訊息型別與驗證（手寫型別守衛，不引入 zod 以減少依賴）
  test/*.test.ts        @cloudflare/vitest-pool-workers
```

- 為什麼單一 DO：協定需要「依配對碼找 Host」，碼在註冊前未知，無法用碼分片；測試規模下單一 DO（單執行緒、強一致）最簡單，也與 Rust `Lobby` 的語意一一對應。
- 替代方案：(a) 每個配對碼一個 DO —— Guest 連線時才知道碼，Host 註冊時卻要先拿到碼，需要額外的分配器，複雜度高；(b) Workers KV —— 最終一致，無法保證「配對成功即作廢」與鎖碼計數；(c) 部署 Rust 伺服器到 VPS / Fly.io —— 需要主機與 TLS 維運，與「免維運」目標相反。

### D2. WebSocket Hibernation 與狀態持久化

- 使用 `this.ctx.acceptWebSocket(server, [peerId])`（Hibernation API），在 `webSocketMessage` / `webSocketClose` / `webSocketError` 處理事件；DO 休眠後記憶體會清空，因此：
  - 每條連線的身分以 `ws.serializeAttachment({ peerId, ip, role, code?, sessionId? })` 保存，喚醒後以 `deserializeAttachment()` 取回。
  - 協定狀態存在 DO 內建 SQLite（`this.ctx.storage.sql`），建表於 constructor 中以 `CREATE TABLE IF NOT EXISTS`：
    - `codes(code TEXT PK, host TEXT, host_name TEXT, expires_at INT, failures INT)`（保留 `join.accepted` 所需的 Host 名稱，避免休眠後遺失）
    - `requests(request_id TEXT PK, code TEXT, host TEXT, guest TEXT, guest_name TEXT, deadline INT)`
    - `sessions(session_id TEXT PK, host TEXT, guest TEXT)`
    - `ip_failures(ip TEXT, at INT)`（滾動一分鐘窗口，查詢時刪除過期列）
  - 依 peerId 找連線：`this.ctx.getWebSockets(peerId)[0]`。
- 計時：不用 `setTimeout`（休眠會遺失）。每次狀態變動後，以 `this.ctx.storage.setAlarm(最早的 deadline)` 排程；`alarm()` 掃描過期配對碼（送 Host `error{code:"code_expired"}` 並刪除）與 35 秒保底逾時（送 Guest `join.rejected{reason:"timeout"}`），再排下一個 alarm。
- 斷線：`webSocketClose` / `webSocketError` 執行與 Rust `disconnect()` 相同的清理（Host 斷線 → 刪碼、撤銷請求、會話對方收 `peer.left{reason:"disconnected"}`；等待中的 Guest 斷線 → 刪請求、Host 收 `join.cancelled`）。
- 時間來源：`Date.now()`。Workers 執行期間時間只在 I/O 後前進，與協定的秒級規則無衝突。

### D3. 協定一致性

- 錯誤代碼、欄位名稱、camelCase、`v` 檢查與 Rust 版逐一對照 D3 表格；`unsupported_version` 送錯誤後以 close code 1008 關閉。
- 配對碼以 `crypto.getRandomValues` 產生 000000–999999（保留前導零），與現存碼碰撞時重抽。
- requestId / sessionId 以 `crypto.randomUUID()` 產生。
- 一致性測試：把 `services/signaling/tests/ws.rs` 中**不依賴注入時鐘**的情境抽成 `services/signaling/tests/conformance.rs`，以環境變數 `SIGNALING_URL` 決定對象：未設定時啟動本機 Rust 伺服器（CI 預設）；設定時連到外部 URL（`wrangler dev` 的 `ws://127.0.0.1:8787/ws` 或正式 `wss://` 位址）。依賴時鐘的情境（10 分鐘過期、35 秒逾時）留在 `ws.rs`，Worker 端以 vitest-pool-workers 的 `runDurableObjectAlarm` 驗證。
- 限流需要「同一 IP」：一致性測試從同一台機器發出，自然同 IP；Worker 在 `wrangler dev` 下 `CF-Connecting-IP` 可能缺席，缺席時以 `"unknown"` 作為 IP 鍵。

### D4. 濫用防護

- 單則訊息 > 64 KiB：回 `error{code:"bad_request"}`，以 1009 關閉。
- 同 IP 同時連線上限 20：在 `fetch()` 接受升級前，以 `this.ctx.getWebSockets()` 統計 attachment 中相同 IP 的數量，超過即回 HTTP 429 不升級。
- IP 來源只信任 `CF-Connecting-IP`（由 Cloudflare 邊緣設定，用戶端無法偽造）。

### D5. 用戶端預設值與遷移

- `crates/core/src/config.rs` 新增 `pub const PUBLIC_SIGNALING_URL: &str`（部署後填入實際的 `wss://remote-collab-signaling.<subdomain>.workers.dev/ws`；實作階段先以 placeholder 常數存在並有測試）與 `const LEGACY_DEFAULT_URL: &str = "ws://127.0.0.1:8787/ws"`。
- `Config::default().signaling_url = PUBLIC_SIGNALING_URL`；`Config::load` 讀到 `signaling_url == LEGACY_DEFAULT_URL` 時改為 `PUBLIC_SIGNALING_URL`（只改記憶體中的值；使用者下次儲存時才寫回檔案）。
- 設定頁 placeholder 與提示文字改為：「預設使用公開伺服器；區網離線時改填區網信令位址並清空 STUN」。
- Rust 信令伺服器、`--bind` 參數與 README 的區網用法維持不變。

### D6. 部署與發佈

- 部署由 Claude Code 在 agent-loop 之外執行（Codex 沙箱無法使用使用者的 wrangler 登入）：`pnpm -C services/signaling-worker exec wrangler deploy`，取得網址後更新 `PUBLIC_SIGNALING_URL`，對正式網址跑一致性測試，再建置並發佈 v0.1.0-alpha.2。
- 回滾：`wrangler rollback`；用戶端可在設定頁改回自架位址。

## Risks / Trade-offs

- [單一 DO 是單點與吞吐上限] → 測試規模足夠；之後若需要，可依配對碼首碼分片（協定不變）。
- [免費方案每日請求額度] → Hibernation 下 WebSocket 訊息按 20:1 計費，配對流程訊息量很小；超量時服務回錯誤，用戶端已會顯示「無法連線信令伺服器」。
- [兩份實作可能分岔] → 一致性測試同時對兩者執行；協定變更時兩邊必須同一個 change 修改。
- [`*.workers.dev` 在部分網路被封鎖] → 用戶端仍可改用自架伺服器；之後可加自訂網域。
- [公開端點遭濫用（大量註冊配對碼）] → 每 IP 連線上限 20 + 訊息大小上限；必要時再加每 IP 註冊頻率限制。

## Migration Plan

1. 實作並通過一致性測試 → 2. 部署 Worker → 3. 更新 `PUBLIC_SIGNALING_URL`、發佈 v0.1.0-alpha.2 → 4. 舊版 alpha.1 使用者不受影響（仍可用自架伺服器）。
