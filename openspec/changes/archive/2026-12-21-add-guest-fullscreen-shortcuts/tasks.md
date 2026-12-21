# Tasks

## 1. 協定

- [x] 1.1 `crates/input/src/protocol.rs` 依 design D2、D4：新增 `Input::Combo { code, ctrl, alt, shift }`（白名單、`ctrl`/`alt` 皆假時拒絕）、`Input::Windows`、`Input::WindowRaise { token, id }`，`Notice::Windows { token, items }` 與 `Notice::ComboUnverified`；驗證：`cargo test -p input protocol::` 新增測試：`Ctrl+Shift+KeyT` 合法、`ctrl` 與 `alt` 皆假被拒、白名單外的 `code`（例如 `MetaLeft`）被拒、`windows`/`window.raise` 合法與非法樣本、兩種通知的序列化格式

## 2. Host 端

- [x] 2.1 注入器依 design D3：`combo` 分層處理（`Alt+F4` → `SC_CLOSE`、`Alt+Space` → 系統選單通知、選單快捷鍵比對與 2 秒快取、直接送鍵並回 `combo.unverified`），`Desktop` trait 新增送出組合鍵的方法（含 `WM_SYSKEYDOWN` 與 bit 29）；快捷鍵文字正規化寫成純函式；驗證：`cargo test -p input injector::` 以假 `Desktop` 測試 `Alt+F4` 送 `SC_CLOSE` 給頂層視窗、選單有「儲存\tCtrl+S」時 `Ctrl+S` 送 `WM_COMMAND` 且不回 `combo.unverified`、停用的選單項目不執行並落到直接送鍵、沒有鍵盤目標時回報 `no-target`；正規化測試涵蓋 `Ctrl+Shift+S`、`Shift+Ctrl+s`、`Control+O`、`Ctrl+PgDn`、`Alt+F4`、`F5`
- [x] 2.2 `platform` 實作直接送組合鍵與選單快捷鍵讀取的 Win32 部分；驗證：`cargo test -p input --test win_combo`：測試視窗選單列含「儲存\tCtrl+S」（id 100），對不在前景的該視窗注入 `combo Ctrl+S` 後收到 `WM_COMMAND` 100；注入 `combo Alt+F4` 後收到 `WM_SYSCOMMAND SC_CLOSE`；注入沒有對應選單的 `combo Ctrl+K` 後依序收到 `WM_KEYDOWN VK_CONTROL`、`K` 按下放開、`VK_CONTROL` 放開；過程中前景與游標不變
- [x] 2.3 視窗清單與提升（design D4）：`EnumWindows` 篩選（可見、未 cloak、非工具視窗、無 owner、有標題、與主螢幕相交、非本行程、通過分類，依 z-order，最多 50 項）、快照與 token、`window.raise` 的驗證、`SC_RESTORE`、`SetWindowPos(HWND_TOP, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER)` 與設定鍵盤目標；驗證：`cargo test -p input injector::` 以假 `Desktop` 測試舊 token 被拒、最小化視窗先還原、提升後鍵盤目標改變且原目標按住的鍵被放開；`cargo test -p input --test win_windows`：建立兩個測試視窗，清單包含它們且不含本行程的排除視窗（`block_own_process: true`），提升較下層的那個後其 z-order 在另一個之上，`GetForegroundWindow` 不變；`cargo test -p input forbidden_apis` 通過
- [x] 2.4 `apps/desktop/src-tauri`：新增 `set_fullscreen` 指令；把 `windows`、`combo.unverified` 通知經 `control` 通道送給 Guest；驗證：`cargo test -p desktop` 測試注入器產生的這兩種通知會被送到 `control` 通道；`cargo clippy` 通過

## 3. Guest 端

- [x] 3.1 全螢幕（design D1）：F11 切換、`body.fullscreen` 樣式、上緣 6 px 浮出列與 2 秒自動隱藏、「離開全螢幕」、會話結束時離開全螢幕；驗證：Vitest 測試 F11 呼叫 `set_fullscreen(true)` 再按呼叫 `false` 且不送任何輸入訊息、`Ended` 狀態會呼叫 `set_fullscreen(false)`、全螢幕前後同一點擊位置換算出的座標相同
- [x] 3.2 按鍵處理（design D2、D5）：取得控制時攔截預設行為的範圍、`combo`/`key`/`shortcut`/`text` 的分流、`combo.unverified` 提示與 10 秒節流、移除舊的「部分快捷鍵可能無效」提示；驗證：Vitest 測試 `Ctrl+S` 送 `combo` 且 `preventDefault`、`Ctrl+C` 仍送 `shortcut`、`Shift+A` 走 `text`、F5 送 `key` 且 `preventDefault`、單獨 `Alt` 被 `preventDefault`、未取得控制時 `Ctrl+S` 不送出、同一提示 10 秒內只顯示一次
- [x] 3.3 系統按鍵工具列與視窗清單（design D4）：按鈕送出的訊息、說明文字、視窗清單呈現與選取、全螢幕時放進浮出列、失去控制時隱藏；驗證：Vitest 測試「送出 F11」送出按下與放開、「Alt+F4」送 `combo`、收到 `windows` 通知後顯示清單且選取送出正確 token/id、未取得控制時工具列不顯示、說明文字存在

## 4. 文件與手動驗證

- [x] 4.1 更新 `docs/testing-guide.md`（F11 全螢幕、工具列、快捷鍵的三層行為與已知限制、為何沒有 Win 與 Ctrl+Alt+Del、切換視窗會改變疊放順序）與新增 `docs/manual-test/guest-fullscreen-shortcuts.md`（4.2、4.3 的步驟與結果表）；驗證：文件涵蓋本變更每個規格情境的手動步驟
- [x] 4.2 [手動驗證] 單機雙開：F11 進出全螢幕與浮出列；全螢幕中點擊與打字；Notepad++ 或 7-Zip 檔案管理員的選單快捷鍵（`Ctrl+S`、`Ctrl+O`）；`Alt+F4`；Edge 與 VS Code 的 `Ctrl+T`、`Ctrl+Shift+T`、`Ctrl+S` 是否有效與是否提示；工具列「切換視窗」「送出 F11」「Alt+Space」；確認 Host 前景與焦點不變（2026-12-21 使用者以 v0.1.0-alpha.5 實測回報一切正常；逐項結果與數字未記錄）
- [x] 4.3 [手動驗證] 雙機經公開信令重做 4.2 的主要項目，Host 同時在另一個視窗打字（2026-12-21 使用者以 v0.1.0-alpha.5 實測回報一切正常；逐項結果與數字未記錄）

## Workflow follow-up

- 本變更依賴 `add-window-frame-control`，須在其後實作與封存。
