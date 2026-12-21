# Proposal

## Why

目前 Guest 只能觀看 Host 的畫面，還做不到「共享操作」。產品的核心目標是兩人同時工作、滑鼠鍵盤互不衝突，而輸入隔離的關鍵在於：Guest 的輸入要直接送進 Host 上的目標視窗，不能移動 Host 的實體游標，也不能搶走 Host 的鍵盤焦點。這個「視窗層級輸入注入」可以先在目前分享的主螢幕上獨立完成並驗證；虛擬螢幕之後再接上，就能讓兩人各在自己的螢幕上做事。

## What Changes

- 新增 `crates/input`：把 Guest 的滑鼠、滾輪、按鍵、文字輸入，以視窗訊息（`PostMessage`/`SendMessage`）注入 Host 上的目標視窗。全程不使用 `SendInput`、`SetCursorPos`、`SetForegroundWindow`、`SetFocus` 等會影響全域游標或焦點的 API。
- 新增 WebRTC DataChannel `input`（有序、可靠），以及版本化的輸入協定 v1（JSON）；Host 透過既有的 `control` 通道回報控制狀態與「無法操作」的原因。
- Host 端新增「允許對方操作」開關：每次連線預設關閉，Host 隨時可以收回，也可以用全域快捷鍵 `Ctrl+Alt+F12` 收回。
- Guest 端：取得控制權後，遠端畫面可以點擊、拖曳、滾動、打字。座標會依黑邊換算；中文輸入法在 Guest 本機組字，完成的文字再送出。
- 無法以視窗注入操作的目標（權限較高的視窗、UWP/WinUI 3 視窗、RemoteCollab 自己的視窗、標題列拖曳等）會明確偵測，並提示 Guest，不會默默失敗。
- 修改 `screen-streaming` 的「Guest 顯示遠端畫面」：移除「此階段唯讀」的限制，改為「未獲 Host 允許時不得送出輸入」。

## Out of scope

- 虛擬螢幕（IDD）與「Guest 專屬螢幕」：下一個變更 `add-virtual-display`，使用現成已簽章的開源 IDD 驅動。這個變更裡，雙方看的都是 Host 的主螢幕。
- 雙游標顯示（在畫面上畫出對方的游標）。
- 剪貼簿同步與檔案傳輸。
- 以 UI Automation 操作 UWP/WinUI 3 視窗（這個變更只偵測並提示）。
- 標題列拖曳移動視窗、拖曳邊框調整大小、最大化視窗：這些會啟動系統的模態迴圈或啟用視窗，會影響 Host 的游標或前景，所以先不支援，只提示。
- 修飾鍵組合的完整支援：只對標準編輯控制項保證複製、剪下、貼上、全選、復原，其他組合鍵盡力而為。
- 多個 Guest 同時操作。

## Capabilities

### New Capabilities
- `guest-input`: Host 授權後，Guest 以視窗層級注入操作 Host 的視窗，不影響 Host 的實體游標、前景視窗與鍵盤焦點；包含輸入協定、Host 控制開關與收回、無法操作的偵測與提示。

### Modified Capabilities
- `screen-streaming`: 「Guest 顯示遠端畫面」移除唯讀限制，改為依 Host 授權決定能否送出輸入（`add-session-and-screen-share` 封存後生效）。

## Impact

- 新增 `crates/input`（Win32 FFI 集中在 `crates/input/src/platform/`，依 AGENTS.md 規則 7）。
- 修改 `crates/transport`（建立 `input` DataChannel、轉交訊息）、`apps/desktop/src-tauri`（控制開關、注入執行緒、全域快捷鍵）、`apps/desktop/src`（Guest 輸入擷取、Host 開關 UI、提示）。
- 新的 `windows` crate features：`Win32_UI_WindowsAndMessaging`、`Win32_UI_Input_KeyboardAndMouse`、`Win32_System_Threading`、`Win32_Security`、`Win32_UI_HiDpi`。
- 安全：Guest 取得的是「以 Host 使用者權限操作視窗」的能力，因此預設關閉、需要 Host 明確開啟、可以一鍵收回，並且禁止操作 RemoteCollab 自己的視窗（避免 Guest 自己按下同意或關閉分享）。
