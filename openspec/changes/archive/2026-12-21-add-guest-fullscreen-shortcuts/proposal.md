# Proposal：add-guest-fullscreen-shortcuts

## Why

Guest 目前只能在一般視窗裡看遠端畫面，畫面被縮小、四周還有介面元素，長時間操作很吃力。鍵盤方面只保證 `Ctrl+C/X/V/A/Z`，其他組合鍵（`Ctrl+S`、`Alt+F4`、`Ctrl+Shift+T`…）不一定有作用，Guest 也沒辦法送出會被自己電腦攔下的按鍵。使用者把這兩件事排在虛擬螢幕之前，優先處理。

## What Changes

- **F11 全螢幕觀看**：Guest 按 F11 讓自己的 RemoteCollab 視窗進入全螢幕、只顯示遠端畫面，再按一次 F11 或按畫面上緣浮出的「離開全螢幕」還原。F11 本身不送到 Host。
- **組合鍵直通**：Guest 按下含 `Ctrl` 或 `Alt` 的組合鍵時，送到 Host 的鍵盤目標視窗。Host 依序嘗試：已知命令的對應（例如 `Alt+F4` 關閉視窗）、該視窗傳統選單列上標示的快捷鍵、最後才直接送出按鍵訊息。只走到最後一步時，提示 Guest 這個快捷鍵可能沒有作用。
- **Guest 本機不再攔截**：控制中時，`F5`、`Ctrl+R`、`Ctrl+P`、`Ctrl+F`、`Ctrl+W`、`Alt` 等不會在 Guest 的 RemoteCollab 視窗觸發預設行為。
- **系統按鍵工具列**：控制中時顯示工具列，提供「送出 F11」「Alt+F4」「Alt+Space（系統選單）」「切換視窗」。「切換視窗」列出 Host 主螢幕上的視窗，選定後把該視窗移到最上層（不啟用、不搶焦點），並設為 Guest 的鍵盤目標。
- **不提供** `Win` 鍵與 `Ctrl+Alt+Del`：它們作用於 Host 的整個桌面（開始功能表、安全畫面），一定會打斷 Host，違反「互不衝突」。工具列說明原因。
- 輸入協定 v1 新增 `combo`、`windows`、`window.raise` 訊息與 `windows` 通知、`combo.unverified` 通知。

## Capabilities

### New Capabilities

（無）

### Modified Capabilities

- `guest-input`：修改「鍵盤與文字輸入」（F11 保留給全螢幕、控制中不觸發 Guest 本機預設行為）與「常用編輯快捷鍵」（擴充為組合鍵直通），新增「Guest 全螢幕觀看」「系統按鍵工具列」兩條 requirement。

## Out of scope

- `Win` 鍵、`Ctrl+Alt+Del`、`Alt+Tab` 等作用於 Host 整個桌面的按鍵（以「切換視窗」取代 `Alt+Tab`）。
- 讓瀏覽器、VS Code 等程式的所有快捷鍵都可靠生效：這類程式以 `GetKeyState` 讀修飾鍵，而背景送出的按鍵訊息不會改變目標程式看到的修飾鍵狀態；要做到必須用 `SendInput` 或 `AttachThreadInput`，會影響 Host 的鍵盤，違反架構決策。這些程式只能做到「盡力而為並提示」。
- 使用者自訂的按鍵對照表。
- 多螢幕全螢幕選擇（Guest 視窗在哪個螢幕就在哪個螢幕全螢幕）。

## Impact

- `crates/input`：協定新增訊息；注入器新增組合鍵分層處理、視窗清單與提升 z-order（`SetWindowPos(HWND_TOP, SWP_NOACTIVATE…)`）；重用 `add-window-frame-control` 的選單讀取來比對選單快捷鍵與開啟系統選單。
- `apps/desktop/src-tauri`：新增 `set_fullscreen` 指令；轉送新通知。
- `apps/desktop/src`：F11 全螢幕、浮出列、工具列、視窗清單、組合鍵送出與預設行為攔截。
- 依賴：`add-window-frame-control` 須先完成（重用選單讀取與 Guest 選單元件）。
