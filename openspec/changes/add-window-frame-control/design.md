# Design：add-window-frame-control

## Context

- `crates/input/src/injector.rs` 的 `mouse()`：按下時呼叫 `hit_test`（`WM_NCHITTEST`，`SendMessageTimeoutW` 100 ms）。非 `HTCLIENT` 的按下會記成 `frame_press`；放開時只有 `Close`/`Minimize` 會轉成 `WM_SYSCOMMAND`，`Caption` 拖曳超過 4 像素與 `Unsupported`（邊框、最大化、捲軸、選單）回報 `Reason::Nonclient`。
- `platform/mod.rs` 的 `decode_hit` 把 `HTLEFT..=HTBOTTOMRIGHT | HTMAXBUTTON | HTVSCROLL | HTHSCROLL | HTMENU | HTSYSMENU` 都歸為 `Unsupported`。
- `crates/input/tests/forbidden_apis.rs` 禁止 `SendInput`、`SetCursorPos`、`SetForegroundWindow`、`SetFocus`、`SetActiveWindow`、`BringWindowToTop`、`AttachThreadInput` 等。這個限制不變。
- Windows 預設的框線處理會進入模態迴圈：`WM_NCLBUTTONDOWN(HTCAPTION)` 與 `SC_MOVE`/`SC_SIZE` 會 `SetCapture` 並以實體游標位置追蹤；選單列與系統選單會呼叫 `TrackPopupMenu`，在 Host 實體游標附近開出選單並啟用視窗。這些都會影響 Host，所以不能直接把滑鼠訊息轉送給框線。
- Host→Guest 的通知走 `control` DataChannel（`Notice`），Guest→Host 走 `input` DataChannel（輸入協定 v1）。

## Goals / Non-Goals

**Goals:**
- 用「Host 自己計算結果、直接套用」取代模態迴圈，讓框線操作不碰 Host 的游標與焦點。
- 選單完全在 Guest 端呈現，Host 只負責讀取與執行命令。
- 所有新路徑都可用假 `Desktop` 單元測試，Win32 部分有互動桌面測試。

**Non-Goals:**
- 不模擬 Windows 拖曳時的視覺效果（外框預覽、Snap）。
- 不支援非標準的自繪框線與捲軸，只照 `WM_NCHITTEST` 的結果處理。

## Decisions

### D1 命中類型

`Hit` 改為：`Client`、`Caption`、`Close`、`Minimize`、`Maximize`、`Edge(Edge)`（`Edge` 為 `Left/Right/Top/Bottom/TopLeft/TopRight/BottomLeft/BottomRight`，對應 `HTLEFT..=HTBOTTOMRIGHT`）、`VScroll`、`HScroll`、`Menu`、`SysMenu`、`Ignore`、`Unsupported`（其他非客戶區代碼，例如 `HTBORDER`、`HTHELP`）。`Unsupported` 仍回報 `nonclient`。

### D2 移動與調整大小：直接 `SetWindowPos`

- 按下 `Caption` 或 `Edge` 時記下 `(root, hit, 起點, 起始視窗矩形)`（`GetWindowRect`），之後每次移動依位移算出新矩形：`Caption` 平移；`Edge` 依方向調整對應的邊。
- 以 `SetWindowPos(root, null, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | flags)` 套用，移動時加 `SWP_NOSIZE`。套用頻率最多每 16 ms 一次，放開時一定套用最後位置。
- 最小/最大尺寸：交給視窗自己。`SetWindowPos` 會送 `WM_WINDOWPOSCHANGING`，`DefWindowProc` 會套用 `WM_GETMINMAXINFO` 的限制。調整左/上邊時，以套用後實際的 `GetWindowRect` 為準，避免視窗被頂到右/下。
- 放開時檢查標題列（視窗上緣往下 `GetSystemMetrics(SM_CYCAPTION)` 的範圍）與主螢幕 `monitor_rect` 的交集：寬至少 40 像素、而且上緣不在螢幕上方之外；不符合就平移到最近的合法位置。
- `IsZoomed(root)` 為真時拖曳標題列不做任何事。
- 套用後 `GetWindowRect` 沒有任何改變（視窗拒絕）就回報 `nonclient`（同一次拖曳只回報一次）。若本次拖曳已讓視窗朝要求的尺寸縮放，寬高各自已達目標或停在起始值與目標值之間，繼續拖過尺寸限制或在原處放開時不重複判為拒絕。
- 為什麼不用 `WM_SYSCOMMAND SC_MOVE` 或轉送 `WM_NCLBUTTONDOWN`：兩者都會進入以實體游標為準的模態迴圈，並可能啟用視窗。`SetWindowPos` 不在禁用清單內，加上 `SWP_NOACTIVATE` 不會改變前景或焦點。
- UIPI：比 RemoteCollab 權限高的視窗在 `classify` 就會被攔下，不會走到這裡。

### D3 最大化與還原

- 放開在 `Maximize` 上（按下與放開都在同一個按鈕上）：依 `IsZoomed(root)` 切換還原或最大化。關閉與最小化維持以 `PostMessageW` 傳送系統命令。
- 雙擊 `Caption`：沿用現有雙擊判定（`double_click_policy`）。第二次按下時若仍在同一視窗的 `Caption`，送同一個切換命令，並取消這次拖曳。
- Win32 測試確認 `SC_MAXIMIZE` 會讓標準視窗收到 `WM_ACTIVATE`，且 Windows 並未提供 `SW_SHOWMAXNOACTIVE`。最大化時先以 `GetWindowPlacement` 取得正常位置，設定 `WS_MAXIMIZE` 後以 `SetWindowPos` 套用所在螢幕的工作區及對應 DPI 的框線寬度，帶入 `SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER`。還原使用 `ShowWindow(root, SW_SHOWNOACTIVATE)`。測試同時檢查目標是否收到啟用通知、Host 前景視窗與游標是否改變，以及還原後的完整矩形。

### D4 捲軸

- 按下 `VScroll`/`HScroll` 時以 `GetScrollBarInfo(root 或命中的視窗, OBJID_VSCROLL/OBJID_HSCROLL)` 判斷按在哪個部分：上/左箭頭、上/左軌道、滑塊、下/右軌道、下/右箭頭。
- 箭頭：送 `WM_VSCROLL`/`WM_HSCROLL`（`SB_LINEUP`/`SB_LINEDOWN` 或 `SB_LINELEFT`/`SB_LINERIGHT`）。軌道：`SB_PAGEUP`/`SB_PAGEDOWN`（或左右）。按住超過 400 ms 後每 50 ms 重送一次，直到放開、游標離開該部分（軌道時則是滑塊抵達游標處），或收回控制。放開時送 `SB_ENDSCROLL`。重送由注入執行緒的計時處理，不另開執行緒。
- 滑塊：拖曳時把游標在軌道上的比例換算成捲動位置。優先用 UI Automation：對該視窗取 `IUIAutomationScrollPattern`，呼叫 `SetScrollPercent`。取不到時改送 `SB_THUMBPOSITION`，位置由 `GetScrollInfo(SIF_RANGE | SIF_PAGE)` 換算（16 位元上限內）。最多每 33 ms 更新一次，放開時再送一次並送 `SB_ENDSCROLL`。
- UI Automation 在注入執行緒以 `CoInitializeEx(COINIT_MULTITHREADED)` 初始化，每次呼叫限時 200 ms。失敗只退回 `SB_THUMBPOSITION`，不中斷其他輸入。
- 獨立的 `SCROLLBAR` 類別子視窗（命中為該子視窗的 `HTCLIENT`）維持現有的內容區轉送行為，不在本變更範圍。

### D5 選單：Host 讀取、Guest 呈現

- 讀取：選單列用 `GetMenu(root)`；系統選單用 `GetSystemMenu(root, FALSE)`（不修改選單）。開啟某個子選單前先以 `SendMessageTimeoutW(root, WM_INITMENUPOPUP, hmenu, index, SMTO_ABORTIFHUNG, 200 ms)` 讓程式更新項目狀態，再用 `GetMenuItemCount` 與 `GetMenuItemInfoW`（`MIIM_STRING | MIIM_ID | MIIM_STATE | MIIM_SUBMENU | MIIM_FTYPE`）逐項讀取。限制：最多 4 層、總共 300 項、每項文字 128 個字元。沒有文字的自繪項目略過。系統選單略過 `SC_MOVE`、`SC_SIZE`。
- 錨點：選單列項目用 `GetMenuItemRect(root, hmenu, index)` 找出 Guest 點到的項目，下拉選單出現在該項目下緣；系統選單出現在按下的位置。座標換成相對主螢幕的 0–1 比例。
- 若讀不出任何可顯示的項目，回報新的原因 `menu`。
- 快照：Host 為每次開啟產生 `token`（遞增 u32），保留「視窗、選單種類、可選 id 集合」。同一時間只保留最新一份。Guest 選取時須帶相同 `token`，id 必須在集合內，視窗須仍存在且通過 `classify`，否則不執行，並回報 `no-target`。
- 執行：選單列項目 `PostMessageW(root, WM_COMMAND, MAKEWPARAM(id, 0), 0)`；系統選單的最大化與還原沿用 D3，其餘項目 `PostMessageW(root, WM_SYSCOMMAND, id, 0)`。
- 為什麼不在 Host 端開出真正的選單：`TrackPopupMenu` 與 `WM_SYSCOMMAND SC_KEYMENU` 會以 Host 實體游標與鍵盤追蹤，並啟用視窗，違反不影響 Host 的要求。
- 風險：部分程式只在真的開出選單時才更新項目（未處理 `WM_INITMENUPOPUP`）；這時顯示的狀態可能過時，但執行的命令仍正確。

### D6 協定（輸入協定 v1，新增）

Host→Guest（`control` 通道）：

```json
{"t":"menu.open","token":7,"x":0.12,"y":0.08,
 "items":[{"label":"儲存(&S)\tCtrl+S","id":3,"enabled":true,"checked":false},
          {"separator":true},
          {"label":"最近的檔案","enabled":true,"items":[...]}]}
```

- `label` 原樣保留 `&` 與 `\t` 後的快捷鍵文字，由 Guest 決定怎麼呈現；`id` 只在可執行的葉節點出現（u32）；`items` 只在子選單出現。
- `input.blocked` 的 `reason` 新增 `menu`。

Guest→Host（`input` 通道）：

```json
{"v":1,"t":"menu","token":7,"id":3}
```

- `token`、`id` 為 u32。Guest 取消選單時不送任何訊息。
- `parse` 接受新型別；`id` 或 `token` 不是非負整數時以 `Reject::Invalid` 丟棄。

### D7 Guest 介面

- 收到 `menu.open` 時，在 `<video>` 上方疊一層選單，位置依影像實際顯示矩形（扣除黑邊）換算。超出 Guest 視窗時往內移。
- 選單開著時，遠端畫面不送任何滑鼠或鍵盤輸入；方向鍵、Enter、Esc 只操作本地選單。點選單外或按 Esc 關閉。子選單向右展開。
- `label` 呈現：去掉單個 `&`（`&&` 顯示成 `&`），`\t` 後的文字靠右顯示。
- 控制權被收回、P2P 中斷或會話結束時立即關閉選單。
- 提示文字：`nonclient` 改為「這個視窗不允許遠端移動或調整大小」，新增 `menu`：「這個選單無法遠端開啟，請改用鍵盤操作」。

## Risks / Trade-offs

- [自繪框線程式可能拒絕變更最大化樣式或尺寸] → D3 以標準視窗驗證，無法套用時回報 `nonclient`。
- [`GetMenuItemInfoW` 跨行程讀取文字在少數程式會失敗或拿到空字串] → 略過該項；全部失敗時回報 `menu`。
- [`WM_INITMENUPOPUP` 送給沒回應的程式會卡住] → `SMTO_ABORTIFHUNG` 加 200 ms 逾時，逾時就不送直接讀。
- [拖曳時高頻 `SetWindowPos` 讓重繪慢的程式閃爍] → 限 60 Hz，放開時補最後一次。
- [Host 看到自己的視窗被 Guest 移動] → 屬預期行為；尚未有專屬虛擬螢幕之前，雙方共用同一個主螢幕。

## Migration Plan

純新增功能。舊版 Guest 收不到 `menu.open` 時會忽略（未知的 `control` 訊息不處理），點選單列不會有反應；測試說明寫明雙方都要更新。發佈為 v0.1.0-alpha.5（與下一個變更一起或單獨發佈皆可）。
