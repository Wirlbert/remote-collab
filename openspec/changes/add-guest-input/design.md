# Design

## Context

- 目前 Host 以 webrtc-rs 建立 `RTCPeerConnection`，送出影像軌與一條 `control` DataChannel（`{"t":"ping"}`/`{"t":"bye"}` 心跳與離開）。Guest 是 WebView2 內的 `RTCPeerConnection`（`apps/desktop/src/guest.ts`），`<video>` 目前 `pointer-events: none`，會關閉 `control` 以外的 DataChannel。
- 擷取的是 Host 的主螢幕（WGC/DXGI），Guest 的影像可能被縮放到 1080p。
- 依 `openspec/config.yaml` 的架構決策：Guest 輸入只能以視窗訊息注入目標視窗，禁止 `SendInput` 等影響全域游標/焦點的 API；無法注入的目標要偵測並提示。
- 這個變更沒有虛擬螢幕，Guest 操作的就是 Host 主螢幕上看得到的視窗。

## Goals / Non-Goals

**Goals**
- Guest 在 Host 授權後能點擊、拖曳、滾動、打字（含中文輸入法）操作 Host 的一般 Win32 視窗。
- 注入時不移動 Host 實體游標、不改變前景視窗、不搶 Host 的鍵盤焦點，並有自動化測試證明。
- 預設關閉、可隨時收回、禁止操作 RemoteCollab 自己。
- 注入邏輯可以在沒有視窗的環境下單元測試（平台無關的狀態機 + 平台抽象）。

**Non-Goals**
- 虛擬螢幕、雙游標、剪貼簿同步、UI Automation、移動/調整視窗大小、多 Guest（見 proposal 的 Out of scope）。

## Decisions

### D1 模組切分與執行緒

新增 `crates/input`：

| 模組 | 內容 | 平台 |
|---|---|---|
| `protocol` | 輸入協定 v1 的型別、解析、驗證（座標範圍、文字長度）、每秒 500 則的限流器 | 無關 |
| `injector` | 狀態機：控制開關、拖曳中的視窗（capture）、Guest 鍵盤目標、按住中的滑鼠鍵與按鍵、雙擊判定、「無法操作」提示的 3 秒節流。透過 `trait Desktop` 操作視窗 | 無關 |
| `platform` | `Desktop` 的 Win32 實作；所有 `unsafe` 集中於此，每個區塊附 `// SAFETY:` | Windows |

`Desktop` trait（示意）：`window_at(pt) -> Option<Win>`、`root(win)`、`hit_test(win, pt) -> Hit`、`classify(win) -> Target`（`Ok`/`OwnProcess`/`Elevated`/`Uwp`）、`post_mouse(...)`、`post_key(...)`、`post_char(...)`、`edit_command(...)`、`system_command(...)`、`is_window(win)`、`monitor_rect()`、`double_click_policy()`。單元測試用假實作記錄呼叫。

Host 端每個連線建立一條專用注入執行緒（`std::thread`），由 WebRTC 的 `on_message` 回呼透過 `std::sync::mpsc` 送入命令。執行緒啟動時呼叫 `SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`，保證 `WindowFromPoint`/`ScreenToClient` 使用實體像素；失敗時記錄警告並繼續（Tauri/tao 已在行程層級設定 Per-Monitor V2）。

### D2 輸入協定 v1

Guest → Host，走新的 DataChannel `input`（由 Host 建立；`ordered: true`、可靠傳輸；按鍵與放開不能遺失或亂序）。每則都是一個 JSON 文字訊息，必帶 `"v":1` 與 `"t"`：

| `t` | 欄位 | 說明 |
|---|---|---|
| `move` | `x: f64, y: f64` | 0–1 正規化座標，以 Guest 畫面「去掉黑邊後的影像區域」為基準 |
| `button` | `x, y, button: "left"\|"middle"\|"right", down: bool` | 按下/放開 |
| `wheel` | `x, y, dx: i32, dy: i32` | 單位為 `WHEEL_DELTA`（一格 120），正值 = 向上/向右，各自限制在 ±1200 |
| `key` | `code: string, down: bool` | `KeyboardEvent.code`，只接受白名單：`ArrowUp/Down/Left/Right`、`Enter`、`NumpadEnter`、`Backspace`、`Delete`、`Tab`、`Escape`、`Home`、`End`、`PageUp`、`PageDown`、`Insert`、`F1`–`F12` |
| `text` | `text: string` | 1–256 個 Unicode 字元，已完成組字的文字 |
| `shortcut` | `name: "copy"\|"cut"\|"paste"\|"selectAll"\|"undo"` | |
| `release` | — | Guest 視窗失焦或隱藏時送出，要求 Host 放開所有按住中的鍵 |

Host → Guest，沿用 `control` 通道（不帶 `v`，與現有 `ping`/`bye` 一致）：

| `t` | 欄位 |
|---|---|
| `control` | `enabled: bool`（連線建立後與每次改變時送出） |
| `input.blocked` | `reason: "elevated"\|"uwp"\|"nonclient"\|"own-window"\|"no-target"` |

驗證失敗（未知 `v`/`t`、缺欄位、座標不在 [0,1]、文字長度不符、白名單外的 `code`）一律丟棄並以 `eprintln!` 記錄一次（每種原因每 10 秒最多一次），不回應 Guest、不中斷會話。

座標換算：`px = rc.left + round(x * (rc.width - 1))`，`rc` 為擷取中的主螢幕 `MONITORINFO.rcMonitor`（`MonitorFromPoint((0,0), MONITOR_DEFAULTTOPRIMARY)` + `GetMonitorInfoW`）。

### D3 滑鼠注入（Win32）

使用的 API：`WindowFromPoint`、`GetAncestor(GA_ROOT)`、`SendMessageTimeoutW(WM_NCHITTEST, SMTO_ABORTIFHUNG, 100ms)`、`ScreenToClient`、`PostMessageW`、`GetClassLongPtrW(GCL_STYLE)`、`GetDoubleClickTime`、`GetSystemMetrics(SM_CXDOUBLECLK/SM_CYDOUBLECLK)`。

1. 目標：沒有按住任何鍵時用 `WindowFromPoint(pt)`；按下時記住該視窗為 capture，直到所有鍵放開，期間的移動/放開都送給 capture（實現拖曳，對應規格「拖曳選取」）。
2. 分類（D5）不是 `Ok` 時不注入，送 `input.blocked`。
3. `WM_NCHITTEST`（逾時視為 `HTCLIENT`）：
   - `HTCLIENT`：`ScreenToClient` 後 `PostMessageW` `WM_MOUSEMOVE`/`WM_{L,M,R}BUTTON{DOWN,UP}`，`wParam` = 目前按住的 `MK_*`，`lParam` = 有號 16 位元 client 座標。
   - `HTCLOSE`：在放開時 `PostMessageW(root, WM_SYSCOMMAND, SC_CLOSE, 0)`；`HTMINBUTTON`：`SC_MINIMIZE`。這兩者不會啟用視窗。
   - `HTCAPTION` 按下後移動超過 4 px、`HTLEFT`…`HTBOTTOMRIGHT`、`HTMAXBUTTON`：回報 `nonclient`，不送任何訊息。（`WM_NCLBUTTONDOWN` 會進入系統的移動/縮放模態迴圈並追蹤實體游標；最大化會啟用視窗搶前景。）
   - `HTVSCROLL`/`HTHSCROLL`/`HTMENU`/`HTSYSMENU`（捲軸、選單列、系統選單）按下：回報 `nonclient`，不送任何訊息（`WM_NC*` 訊息會啟用視窗或進入模態迴圈，見上）。
   - `HTCAPTION` 單純點擊、`HTNOWHERE`/`HTTRANSPARENT`/`HTERROR`：忽略。
4. 雙擊：同一視窗、`GetDoubleClickTime()` 內、位移不超過 `SM_CXDOUBLECLK`/`SM_CYDOUBLECLK` 的第二次按下，若視窗類別有 `CS_DBLCLKS`，改送 `WM_LBUTTONDBLCLK`（中/右鍵同理）。系統只會替真實輸入合成雙擊訊息，所以由 Host 自行判斷。
5. 滾輪：`PostMessageW(target, WM_MOUSEWHEEL / WM_MOUSEHWHEEL)`，`lParam` 為螢幕座標，`HIWORD(wParam)` = delta。滾輪**不做** `WM_NCHITTEST` 判斷：游標停在捲軸等非客戶區時照樣送給 `WindowFromPoint` 的視窗（分類仍須通過），因為標準控制項會自行依 `lParam` 的螢幕座標處理。
6. 移動只在座標改變時送出；Guest 端以 `requestAnimationFrame` 合併，約每秒 60 則。

**禁止使用**：`SendInput`、`mouse_event`、`keybd_event`、`SetCursorPos`、`SetForegroundWindow`、`SetFocus`、`SetActiveWindow`、`BringWindowToTop`、`AttachThreadInput`、`SwitchToThisWindow`。`crates/input` 以一個測試掃描自身原始碼，出現這些識別字就失敗。

已知副作用：目標視窗可能因真實游標不在其上而收到 `WM_MOUSELEAVE`、hover 效果不穩定，屬可接受。

### D4 鍵盤注入（Win32）

使用的 API：`PostMessageW(WM_CHAR / WM_KEYDOWN / WM_KEYUP)`、`MapVirtualKeyW(MAPVK_VK_TO_VSC)`、`GetClassNameW`、`SendMessageTimeoutW`。

- Guest 鍵盤目標 = 最近一次 `button down` 時的目標視窗（最深層子視窗），與 Host 的系統焦點無關；`IsWindow` 為假時回報 `no-target`。
- `text`：逐個 UTF-16 code unit `PostMessageW(target, WM_CHAR, unit, 1)`（代理對送兩則），`\n` 轉為 `\r`。不送 `WM_KEYDOWN`，避免目標的 `TranslateMessage` 用 Host 的鍵盤配置再產生一次字元。中文輸入法在 Guest 端組字，Host 只收到完成的文字，因此 Host 的輸入法狀態不受影響。
- `key`：白名單 `code` → VK；`lParam` = 重複次數 1 | 掃描碼 << 16 | 延伸鍵旗標 << 24（方向鍵、Home/End、PageUp/PageDown、Insert、Delete、NumpadEnter 為延伸鍵）；放開再加上 bit 30、31。Enter/Backspace/Tab/Esc 由目標自己的 `TranslateMessage` 產生對應 `WM_CHAR`，這正是期望行為。
- `shortcut`：目標類別（不分大小寫）為 `Edit` 或以 `RichEdit` 開頭時，送 `WM_COPY`/`WM_CUT`/`WM_PASTE`/`EM_SETSEL(0,-1)`/`WM_UNDO`；其他類別退回送 `VK_CONTROL` 按下 → 字母按下/放開 → `VK_CONTROL` 放開（多數程式以 `GetKeyState` 讀修飾鍵，會讀到實體鍵盤狀態，因此只是盡力而為，對應規格的提示）。
- Host 記錄按住中的 `key`，收回或 `release` 時補送 `WM_KEYUP`。

### D5 目標分類與 RemoteCollab 自我保護

對目標的 root 視窗：

1. `GetWindowThreadProcessId` 等於本行程 → `OwnProcess`（`own-window`）。WebView2 的子視窗屬於 `msedgewebview2.exe`，但它們的 root 是 RemoteCollab 的頂層視窗，所以以 root 判斷。
2. root 類別為 `ApplicationFrameWindow`、或目標類別為 `Windows.UI.Core.CoreWindow`、`Microsoft.UI.Content.DesktopChildSiteBridge` → `Uwp`。名單放在常數，之後依實測增修。
3. 完整性等級：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `OpenProcessToken(TOKEN_QUERY)` → `GetTokenInformation(TokenIntegrityLevel)`，與本行程比較，較高 → `Elevated`。`OpenProcess` 被拒時也視為 `Elevated`。另外 `PostMessageW` 失敗且 `GetLastError() == ERROR_ACCESS_DENIED`（UIPI）時，同樣回報 `elevated`，作為保底。
4. 分類結果以 root HWND 快取 2 秒，避免每次移動都開 token。

`Injector` 建構時接收 `Policy { block_own_process: bool }`：正式程式一律 `true`；Windows 整合測試需要對自己建立的測試視窗注入，才設 `false`，另有一個測試確認 `true` 時會被擋下。

### D6 控制開關與收回

- `Arc<AtomicBool>` 控制旗標由 Tauri 端持有；注入執行緒每次注入前檢查，旗標為假時直接丟棄（涵蓋收回當下已在傳輸中的訊息）。
- 收回時（開關、快捷鍵、結束分享）注入執行緒收到 `Revoke` 命令：對 capture 視窗補送所有按住中滑鼠鍵的 `WM_*BUTTONUP`、對鍵盤目標補送按住中按鍵的 `WM_KEYUP`，清除 capture 與鍵盤目標，然後透過 `control` 通道送 `{"t":"control","enabled":false}`。
- 新連線（`Notice::Connect` 建立新的 `Host`）時旗標重設為 `false`。
- 全域快捷鍵 `Ctrl+Alt+F12` 使用 `tauri-plugin-global-shortcut`（底層 `RegisterHotKey`，不影響焦點），只在 Host 連線中註冊、連線結束時解除。註冊失敗（被其他程式占用）時，Host UI 顯示「收回快捷鍵無法使用」，其他功能照常。
- Tauri 指令 `set_control(enabled: bool)`；狀態改變時 emit `session://control { enabled }`，讓 Host UI 與快捷鍵收回保持同步。

### D7 Guest 前端

- 收到 `control.enabled = true` 才讓影像區接收輸入（移除 `pointer-events: none`），並在頂端狀態顯示「可以操作」；否則「僅觀看」。
- 影像區域計算：依 `video.videoWidth/videoHeight` 與元素大小推算 `object-fit: contain` 的實際影像矩形；落在黑邊的事件不送出。
- 滑鼠：`pointerdown` 時 `setPointerCapture`，`pointermove` 以 `requestAnimationFrame` 合併，`contextmenu` 與 `wheel`（`passive: false`）`preventDefault`。滾輪依 `deltaMode` 換算為 `WHEEL_DELTA`（像素模式每 100 px 一格，行模式每 3 行一格），累積到整數再送。
- 鍵盤：影像上方疊一個透明、聚焦中的 `<textarea>`（點擊影像時聚焦）。`compositionend` 與非組字中的 `input` 事件送 `text` 後清空；`keydown` 遇白名單 `code` 送 `key` 並 `preventDefault`；`Ctrl`/`Meta` + C/X/V/A/Z 送 `shortcut`；`isComposing` 或 `key === "Process"` 時不處理。
- `blur`、`visibilitychange`（隱藏）時送 `release`。
- 第一次送出 `shortcut` 時顯示一次「部分快捷鍵可能無效」（`localStorage` 記錄）。
- `input.blocked` 依原因顯示提示文字，同一原因 3 秒內最多一次：
  - `elevated`：「此視窗以較高權限執行，無法遠端操作」
  - `uwp`：「此類型的視窗（市集/新式 App）目前無法遠端操作」
  - `nonclient`：「目前不支援視窗框線上的操作（移動、調整大小、捲軸、選單列），請改用滾輪或鍵盤」
  - `own-window`：「無法操作遠端協作程式本身」
  - `no-target`：「請先點擊要輸入的視窗」
- 接受 label 為 `input` 的 DataChannel（目前會被關閉）。

### D8 Host 前端

分享中的面板在「已連線」時顯示「允許對方操作」開關（預設關）與說明「隨時按 Ctrl+Alt+F12 收回」；開啟時狀態列顯示「對方可以操作」。開關呼叫 `set_control`，並監聽 `session://control` 同步（快捷鍵收回時開關自動關閉）。

## Risks / Trade-offs

- **相容性**：視窗訊息注入對傳統 Win32/WinForms/WPF 控制項效果最好；Chromium/Electron 對背景視窗的 posted 訊息支援不一，UWP/WinUI 3 不支援。→ 明確偵測 UWP 並提示，其他依手動驗證結果調整名單，後續再評估 UI Automation。
- **修飾鍵**：`GetKeyState` 讀的是 Host 的實體鍵盤，posted 的 Ctrl 不會生效。→ 只保證標準編輯控制項的五個快捷鍵，其他盡力而為並提示。
- **被遮住的視窗**：沒有虛擬螢幕時，Guest 只能操作看得到的視窗；被 Host 視窗蓋住的部分無法操作。→ 下一個變更的虛擬螢幕解決。
- **安全**：Guest 取得的是 Host 使用者等級的操作能力。→ 預設關閉、每次連線重置、隨時收回、禁止操作自己、UIPI 擋下高權限視窗。
- **規格依賴**：`screen-streaming` 的 MODIFIED 差異需要 `add-session-and-screen-share` 先封存（`openspec validate` 目前只提示 INFO）。封存順序：`add-session-and-screen-share` → `add-cloud-signaling` → 本變更。

## Migration Plan

純新增功能。舊版 Guest 不會建立 `input` 通道的接收端，也不會送輸入；新版 Host 對舊版 Guest 的行為等同唯讀。發佈為 v0.1.0-alpha.3。

## Open Questions

- Win11 新版記事本（WinUI 外框 + `RichEditD2DPT`）對 posted `WM_CHAR` 的反應，需手動驗證；若不支援，需把它加入 UWP 名單並在測試說明改用其他程式。
