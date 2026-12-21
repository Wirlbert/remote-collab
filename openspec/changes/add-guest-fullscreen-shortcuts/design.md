# Design：add-guest-fullscreen-shortcuts

## Context

- Guest 鍵盤：`apps/desktop/src/keyboard.ts` 用透明 `<textarea>` 收鍵。`Ctrl/Meta` 組合只對 C/X/V/A/Z 送 `shortcut`，其餘 `preventDefault` 後丟棄；白名單鍵送 `key`。
- Host：`crates/input/src/platform/keyboard.rs` 以 `PostMessageW(WM_KEYDOWN/WM_KEYUP)` 送鍵；`edit` 對 `Edit`/`RichEdit*` 直接送 `WM_COPY` 等，其他類別退回送 `Ctrl` 加字母。
- 根本限制：`PostMessage` 送出的按鍵訊息不會更新目標執行緒的鍵盤狀態，目標程式用 `GetKeyState(VK_CONTROL)` 或 `TranslateAccelerator` 判斷修飾鍵時看不到 `Ctrl`。要改變它只能用 `SendInput`（作用在 Host 的前景視窗）或 `AttachThreadInput` + `SetKeyboardState`（會和 Host 共用輸入狀態），兩者都在禁用清單內。所以組合鍵只能分層處理，最後一層是盡力而為。
- Tauri 前端目前只用自訂指令（`invoke`），沒有 `capabilities` 設定檔。
- `add-window-frame-control` 已提供選單讀取（`GetMenu`/`GetMenuItemInfoW`）、選單快照與 Guest 端選單元件（本變更依賴它先完成）。

## Goals / Non-Goals

**Goals:**
- 傳統 Win32 程式的選單快捷鍵與常見視窗命令可靠生效。
- 無法保證的情況明確告知 Guest，而不是默默失效。
- 全螢幕只影響 Guest 本機，不改變任何輸入換算。

**Non-Goals:**
- 不用 UI Automation 搜尋 `AcceleratorKey`（成本高、命中率不確定，留待日後評估）。
- 不改變 Host 端的任何全域狀態（游標、前景、鍵盤狀態）。

## Decisions

### D1 全螢幕（Guest 本機）

- 新增 Tauri 指令 `set_fullscreen(on: bool)`，在 Rust 端呼叫 `WebviewWindow::set_fullscreen`；不需新增 capability。
- `keydown` 的 `F11`（不論是否取得控制）由 Guest 攔下並切換全螢幕，不送出。全螢幕時加上 `body.fullscreen` 樣式：隱藏頁首與狀態列，`<video>` 佔滿視窗（`object-fit: contain`），座標換算沿用 `pointer.ts` 的影像矩形計算，不需修改。
- 浮出列：滑鼠進入視窗上緣 6 px 時顯示，離開 2 秒後隱藏；內容是「離開全螢幕」，取得控制時加上 D4 的工具列。
- 會話結束（`Ended`）、Tauri 視窗失去全螢幕（例如使用者按 Win 鍵切走）時同步狀態；`Ended` 時呼叫 `set_fullscreen(false)`。

### D2 組合鍵協定（輸入協定 v1，新增）

```json
{"v":1,"t":"combo","code":"KeyS","ctrl":true,"alt":false,"shift":false}
```

- 只在 `ctrl` 或 `alt` 為真時使用；`Shift` 加可列印字元走既有 `text`；單一非可列印鍵走既有 `key`；`Ctrl+C/X/V/A/Z`（無 Alt、無 Shift）走既有 `shortcut`。
- `code` 白名單：`KeyA`–`KeyZ`、`Digit0`–`Digit9`、`F1`–`F12`、既有 `key` 白名單、`Space`、`Minus`、`Equal`、`BracketLeft`、`BracketRight`、`Backslash`、`Semicolon`、`Quote`、`Comma`、`Period`、`Slash`、`Backquote`。不在白名單、或 `ctrl` 與 `alt` 都為假時，`parse` 以 `Reject::Code` 丟棄。
- `Meta`（Win）不送：Guest 端不產生含 Meta 的 `combo`。
- `key` 白名單仍含 `F11`（工具列「送出 F11」用 `{"t":"key","code":"F11"}` 的按下與放開），Guest 鍵盤直接按 F11 不會送出。

### D3 Host 端分層處理

注入器收到 `combo` 時，以 Guest 的鍵盤目標（`keyboard`；沒有時回報 `no-target`）及其頂層視窗 `root` 依序處理，前一層成功就停止：

1. **已知命令**：`Alt+F4` → `PostMessageW(root, WM_SYSCOMMAND, SC_CLOSE, 0)`；`Alt+Space` → 以 `add-window-frame-control` 的系統選單流程開啟 Guest 端選單（錨點為 `root` 左上角）。
2. **選單快捷鍵**：讀 `GetMenu(root)` 的選單樹（重用 D5 讀取，含 `WM_INITMENUPOPUP` 與 200 ms 逾時、4 層、300 項限制），解析每個項目 `\t` 後的文字並正規化（不分大小寫；`Ctrl`/`Control`/`Strg` 視為 Ctrl；修飾鍵順序不拘；`Ins`、`Del`、`PgUp`、`PgDn`、`Enter`、`Space`、`F1`–`F12`、單一字母或數字），與 `combo` 比對；找到可用（未停用）的葉節點就 `PostMessageW(root, WM_COMMAND, id, 0)`。快取每個 `root` 的解析結果 2 秒。
3. **直接送鍵**：依序送修飾鍵按下、主鍵按下、主鍵放開、修飾鍵放開。含 `Alt` 時用 `WM_SYSKEYDOWN`/`WM_SYSKEYUP`，`lParam` 設定 context code（bit 29）；其他用 `WM_KEYDOWN`/`WM_KEYUP`，掃描碼與延伸鍵旗標沿用現有 `send_key`。送完以 `control` 通道回 `{"t":"combo.unverified"}`。
- `Ctrl+C/X/V/A/Z` 的 `shortcut` 行為不變。
- 收回控制、P2P 中斷時不需額外處理：第 3 層每次都成對送出按下與放開，不留下按住的鍵。

### D4 系統按鍵工具列與視窗清單

- 工具列（取得控制時才顯示）：「送出 F11」「Alt+F4」「Alt+Space」「切換視窗」，以及說明文字（`Win` 與 `Ctrl+Alt+Del` 會影響對方整個桌面，因此不提供）。前三個按鈕分別送 `key F11`（按下加放開）、`combo Alt+F4`、`combo Alt+Space`。
- 視窗清單協定：
  - Guest→Host：`{"v":1,"t":"windows"}`。
  - Host→Guest：`{"t":"windows","token":9,"items":[{"id":0,"title":"記事本 - 未命名"}]}`。`id` 是這份快照內的索引，`title` 最多 128 字元。
  - Guest→Host：`{"v":1,"t":"window.raise","token":9,"id":0}`。
- 清單來源：`EnumWindows` 的頂層視窗，條件為可見、未被 cloak（`DwmGetWindowAttribute(DWMWA_CLOAKED)` 為 0）、沒有 `WS_EX_TOOLWINDOW`、沒有 owner、標題非空、與主螢幕有交集（最小化的也列出）、不屬於 RemoteCollab 行程、通過 `classify`（高權限視窗不列出）。依 z-order 排序，最多 50 項。
- 提升：token 與 id 有效、視窗仍存在且通過 `classify` 時，最小化的先走既有 `SC_RESTORE` 的 `SystemCommand::Restore` 路徑，以 `ShowWindow(SW_SHOWNOACTIVATE)` 還原並檢查 `IsIconic`（直接張貼非同步 `SC_RESTORE` 可能啟用視窗，且無法保證在提升前完成），再 `SetWindowPos(w, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER)`，並把它設為 Guest 的鍵盤目標（先放開原目標上按住的鍵）。無效時回報 `no-target`。
- 為什麼不用 `BringWindowToTop`/`SetForegroundWindow`：兩者會啟用視窗或改變前景，在禁用清單內；`SetWindowPos` 加 `SWP_NOACTIVATE` 只改變 z-order。代價是 Host 會看到該視窗被移到上層（尚無專屬虛擬螢幕前的必然結果）。

### D5 Guest 端按鍵處理

- 取得控制時，`keydown` 對以下按鍵一律 `preventDefault`：所有含 `Ctrl`/`Alt` 的組合、`F1`–`F12`、單獨的 `Alt`（避免 WebView 進入選單模式）。`F11` 切換全螢幕；其他依 D2 分流送出。
- 未取得控制時：只處理 `F11`（全螢幕），其餘按鍵維持原狀（不送出）。
- `combo.unverified` 提示：「這個快捷鍵可能沒有作用」，以「目前鍵盤目標代號 + combo」為鍵，10 秒內同一鍵只提示一次。Host 不送視窗代號，Guest 以「最後一次點擊後」作為同一目標的近似（點擊即重設節流）。
- 移除原本第一次使用快捷鍵時的「部分快捷鍵可能無效」提示（由 `combo.unverified` 取代）。

## Risks / Trade-offs

- [瀏覽器、VS Code、Office 的多數快捷鍵走到第 3 層後仍無效] → 規格明訂為盡力而為並提示；工具列與選單列（`add-window-frame-control`）提供替代操作。說明文件列出已知可用與不可用的程式。
- [選單快捷鍵文字格式不一（在地化、自訂）] → 正規化涵蓋常見寫法；比對不到就落到第 3 層並提示，不會誤執行其他命令。
- [`WM_INITMENUPOPUP` 讓少數程式有副作用] → 與 `add-window-frame-control` 相同的逾時與限制；快取 2 秒減少重送。
- [「切換視窗」改變 Host 看到的視窗疊放順序] → 只在 Guest 主動選擇時發生，不改變 Host 的前景與焦點；說明文件註明。
- [Guest 按 Win 鍵、Alt+Tab 時仍由 Guest 自己的系統處理] → 屬預期；Tauri 視窗失去全螢幕時同步 UI 狀態。

## Migration Plan

純新增。舊版 Host 收到 `combo`、`windows`、`window.raise` 會以未知類型丟棄（不影響會話），舊版 Guest 不會送出。測試說明寫明雙方都要更新。與 `add-window-frame-control` 一起發佈為 v0.1.0-alpha.5。
