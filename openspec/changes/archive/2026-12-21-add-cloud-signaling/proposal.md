# Proposal

## Why

v0.1.0-alpha.1 只附了自架的信令伺服器，朋友要跨網路測試時，必須有一方執行 `signaling.exe`，雙方還得加入同一個 Tailscale 網路、手動填 IP。這讓「下載就能測」做不到，也讓外部測試者卻步。我們需要一個隨時在線、`wss://` 加密、雙方不用設定就能連的公開信令服務。

## What Changes

- 新增以 Cloudflare Workers + Durable Objects 實作的公開信令服務，完整相容現有信令協定 v1（訊息格式、配對碼規則、同意逾時、限流、取消請求、轉送與離開通知都一致）。
- 桌面程式的預設信令位址改為此公開服務的 `wss://` 位址；舊版預設值（`ws://127.0.0.1:8787/ws`）的使用者設定自動改為新預設，使用者自訂的位址保持不變。
- 現有 Rust 信令伺服器保留，作為區網離線與自架用途，行為不變。
- 同一套協定一致性測試可同時對 Rust 伺服器與 Worker 執行，確保兩者行為不分岔。
- 部署到 Cloudflare 並發佈新測試版 v0.1.0-alpha.2，測試說明改為「下載即可連線」。

## Out of scope

- TURN 中繼（對稱型 NAT 仍可能無法直連，維持顯示「無法建立直接連線（網路限制）」）。
- 自訂網域（先使用 `*.workers.dev`）。
- 帳號、登入、使用量儀表板。
- 多區域/水平擴充：所有配對由單一 Durable Object 協調，足以支撐測試規模。
- 協定版本升級（維持 v1，不新增訊息）。

## Capabilities

### New Capabilities
- `public-signaling`: 對外公開、`wss://` 加密、與協定 v1 相容的信令服務，以及桌面程式預設使用它的行為（含舊預設值遷移）。

### Modified Capabilities
（無。`session-pairing` 尚在 `add-session-and-screen-share` 中未封存，配對行為本身不變，本變更只新增託管方式與預設值。）

## Impact

- 新增 `services/signaling-worker/`（TypeScript、Wrangler、Vitest + `@cloudflare/vitest-pool-workers`）。
- 修改 `crates/core/src/config.rs`（預設位址與遷移）、`services/signaling/tests/`（可對外部 URL 執行的一致性測試）、`apps/desktop` 設定頁提示文字、`docs/testing-guide.md`。
- 新的外部依賴：Cloudflare 帳號（免費方案，使用 SQLite 型 Durable Objects）；部署需要 `wrangler` 已登入。
- 公開服務的流量只有配對與 SDP/ICE 交換，畫面不經過 Cloudflare。
