# AGENTS.md — Claude Code × Codex 協作規範

本專案由 **Claude Code** 與 **ChatGPT Codex** 全自動協作開發，所有變更透過 **OpenSpec** 管理。
產品背景與已定案架構決策見 `openspec/config.yaml` 的 `context`，此處不重複。

## 角色分工

| 階段 | 負責 | 做法 |
|---|---|---|
| 提案 propose | Claude Code | `/openspec-propose`：寫 proposal / design / specs / tasks |
| 實作 apply | Codex | `$openspec-apply-change <change>`：依 tasks.md 逐項實作 |
| 驗證 verify | Claude Code | `/openspec-verify-change <change>`：比對實作與規格，產出審查結論 |
| 修正 fix | Codex | 依審查結論修正，再回到驗證 |
| 封存 archive | Claude Code | 全部任務完成、驗證通過後 `/openspec-archive-change` |

自動化迴圈：`scripts/agent-loop.ps1 -Change <change-name>`（Codex 實作 → 品質閘門 → Claude 審查 → 不通過則回饋 Codex，最多 N 輪）。

## 共同規則（兩個 agent 都必須遵守）

1. **沒有 change 就不寫程式碼。** 任何功能或行為變更都先有 `openspec/changes/<name>/`。純格式、錯字、依賴升級例外。
2. **只做 tasks.md 裡的事。** 發現規格不足或錯誤時，修改 change 內的 design/specs 並在 commit 訊息說明，不要自行擴充範圍。
3. **一個任務一個 commit**，訊息格式：`<change-name>: <任務編號> <簡述>`。在 `change/<change-name>` 分支上工作，不直接動 `main`。
4. **品質閘門**（每次 commit 前必須全過）：
   ```
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
   前端（若有變動）：`pnpm -C apps/desktop lint && pnpm -C apps/desktop test`
   Worker：`pnpm -C services/signaling-worker lint && pnpm -C services/signaling-worker test`
5. **標註「[手動驗證]」的任務**：寫好程式與自動化可測的部分，在 tasks.md 該項後面加上 `（待手動驗證：<步驟>）`，不要勾選完成。
6. **不得修改** `openspec/specs/`（主規格只在 archive 時更新）、`AGENTS.md`、`scripts/agent-loop.ps1`，除非 change 明確要求。
7. **unsafe / Win32 FFI** 必須集中在 `crates/*-sys` 或標明的 `platform` 模組，每個 `unsafe` 區塊附 `// SAFETY:` 說明。
8. 審查結論檔寫在 `openspec/changes/<name>/review.md`，格式：第一行 `VERDICT: PASS` 或 `VERDICT: FAIL`，其後列出問題（檔案:行號 + 原因 + 建議修法）。

## 預計的 repo 結構

```
apps/desktop/        Tauri 2 桌面程式（Host 與 Guest 同一支程式，切換模式）
crates/core/         會話、協定、狀態機（平台無關）
crates/capture/      畫面擷取 + 硬體編碼
crates/input/        視窗層級輸入注入（Guest 輸入 → Host 虛擬螢幕上的視窗）
crates/vdisplay/     虛擬螢幕（IDD）控制
crates/transport/    WebRTC、DataChannel 協定
services/signaling/  信令伺服器
drivers/idd/         Indirect Display Driver（獨立建置）
```
