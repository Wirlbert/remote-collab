# Proposal：add-window-frame-control

## Why

目前 Guest 只能操作視窗的內容區。拖曳標題列移動視窗、拖邊框調整大小、最大化、點捲軸、開選單列或系統選單都會被攔下，只顯示「目前不支援視窗框線上的操作」。實測時這是最常碰到的限制：視窗擋住要操作的區域時 Guest 沒辦法自己移開，傳統程式的功能也大多藏在選單列裡。

原本攔下這些操作，是因為 Windows 處理框線的方式（`WM_NCLBUTTONDOWN`、`SC_MOVE`、`TrackPopupMenu`）會進入以實體游標為準的模態迴圈並把視窗帶到前景，會直接搶走 Host 的游標與焦點。這個變更改用不經模態迴圈的做法，讓這些操作可以用，同時維持「不影響 Host 游標與焦點」。

## What Changes

- **移動與調整大小**：Guest 拖曳標題列或邊框時，由 Host 直接計算新位置並以不啟用視窗的方式套用，不進入 Windows 的移動/調整大小模式。
- **最大化與還原**：最大化按鈕與雙擊標題列可以切換最大化/還原。
- **捲軸**：點捲軸箭頭捲一行（按住連續捲）、點軌道捲一頁、拖曳捲軸滑塊時內容跟著捲動。
- **選單列與系統選單**：Host 讀出該視窗的選單內容送給 Guest，由 Guest 在自己的畫面上畫出下拉選單；Guest 選定後 Host 對該視窗送出對應命令。Host 端不會開出真正的選單，所以不會搶焦點。系統選單隱藏「移動」「大小」兩項（它們會進入以實體游標為準的模式）。
- 輸入協定 v1 新增 Host→Guest 的 `menu.open` 與 Guest→Host 的 `menu` 訊息。
- 「無法操作的目標須提示」縮小範圍：上述操作不再被攔下；只有選單讀不出內容、視窗拒絕移動等情況才提示。

## Capabilities

### New Capabilities

（無）

### Modified Capabilities

- `guest-input`：新增視窗框線操作的 requirement（移動、調整大小、最大化、捲軸、選單列與系統選單），並修改「無法操作的目標須提示」的範圍。

## Out of scope

- 內容區裡由程式呼叫 `TrackPopupMenu` 開出的右鍵選單（會在 Host 實體游標處開出並搶前景，留待之後處理）。
- 拖曳到螢幕邊緣的貼齊（Snap）與 Snap Layouts。
- 自繪標題列、沒有標準捲軸或選單的程式（例如瀏覽器、VS Code、Win11 新版記事本），這些程式的框線操作照它們回報的命中區域處理，不保證全部可用。
- 以系統管理員執行的視窗（照舊攔下）。
- 全螢幕觀看與快捷鍵直通（下一個變更 `add-guest-fullscreen-shortcuts`）。

## Impact

- `crates/input`：`Hit` 新增邊框、最大化、捲軸、選單等命中類型；注入器新增框線拖曳、捲軸連續捲動與選單快照的狀態；`platform` 新增 `SetWindowPos`、`GetScrollBarInfo`、捲動訊息、選單讀取（`GetMenu`、`GetSystemMenu`、`GetMenuItemInfoW`、`GetMenuItemRect`）與 UI Automation `ScrollPattern`。
- `crates/input/protocol.rs`、`crates/transport`、`apps/desktop/src-tauri`：新訊息的序列化與轉送。
- `apps/desktop/src`：Guest 端的下拉選單元件；提示文字更新。
- 文件：`docs/testing-guide.md` 已知限制、手動測試文件。
