# Design：add-cursor-presence

## Context

- 擷取：`crates/capture/src/platform/wgc.rs` 呼叫 `SetIsCursorCaptureEnabled(true)`；`duplication.rs` 的 `Pointer::overlay` 以 `GetFramePointerShape` 讀取游標形狀，再用 CPU 混合進每一幀。兩者都把 Host 游標燒進影像。
- Guest 輸入：`apps/desktop/src/guest.ts` 的 `syncInput()` 只在「Host 已授權、未中斷、input 通道開啟」時安裝 `capturePointer`，其他時候 `video.style.pointerEvents = "none"`。`pointer.ts` 的 `position()` 已處理黑邊換算，移動以 `requestAnimationFrame` 合併。
- Host 輸入：`apps/desktop/src-tauri/src/control.rs` 的接收端把 input 通道訊息交給 `input::protocol::Receiver`（每秒 500 則上限），再送到注入執行緒；未授權時注入器丟棄輸入。Host→Guest 的通知走 control 通道（`Notice`）。
- 注入器的目標查找：`platform/mod.rs` 的 `window_at` 使用 `WindowFromPoint`；`classify` 會拒絕 RemoteCollab 自己行程的視窗（`own-window`）。
- 名稱：Host 從 `join.request.guest_name` 得知 Guest 名稱，Guest 從 `join.accepted.host_name` 得知 Host 名稱。
- 禁用 API 清單（`forbidden_apis.rs`）不含 `GetCursorPos`、`SetWindowPos`、`UpdateLayeredWindow`、`SetWindowDisplayAffinity`。

## Goals / Non-Goals

**Goals:**
- 兩端都能一眼分辨「我的游標」與「對方的游標」。
- Guest 游標疊加完全不影響 Host 的輸入、焦點與擷取內容。
- Guest 在觀看模式也能當指示筆，且不會因此注入任何輸入。

**Non-Goals:**
- 不傳送 Host 游標形狀；不支援自選顏色、點擊效果。
- 不為非分享螢幕顯示游標。

## Decisions

### D1 影像不再包含游標

- WGC：`SetIsCursorCaptureEnabled(false)`。
- DXGI：不再呼叫 `Pointer::overlay`；移除只為游標合成而存在的程式（`Pointer` 結構、`GetFramePointerShape` 呼叫）。
- 為什麼不保留燒入的游標再加標籤：影像中的游標延遲較高、無法上色，而且會和 Guest 端畫的標籤錯位。

### D2 Guest→Host：`presence`（輸入協定 v1，新增）

```json
{"v":1,"t":"presence","x":0.42,"y":0.31}
{"v":1,"t":"presence","hidden":true}
```

- `x`、`y` 為 0–1（同 `move`）；`hidden: true` 時不帶座標。其他組合以 `Reject::Invalid` 丟棄。
- Guest 端：input 通道開啟且未在中斷恢復中時，不論是否取得控制，都追蹤 `<video>` 上的 `pointermove`。用 `position()` 換算，`requestAnimationFrame` 合併、位置變化少於 1/4000 時不送；已授權且按住按鍵拖曳進入黑邊時，沿用 `guest-input` 的拖曳行為，以貼邊座標繼續送 `move`，在黑邊放開時先送 `button` 再送 `hidden`。未拖曳時移到黑邊、`pointerleave`、Guest 視窗失去焦點或隱藏時送一次 `hidden`。為此 `video.style.pointerEvents` 改為「input 通道開啟就是 `auto`」；未取得控制時只追蹤位置，不呼叫 `preventDefault`、不送其他輸入。
- 取得控制時，`move`／`button` 也會更新 Host 的 Guest 游標位置（Host 端以最後收到的座標為準），所以 Guest 端在送 `move` 的同一幀不另送 `presence`。
- Host 端：接收端解析出 `presence` 後**不交給注入器**，直接送到疊加執行緒（D3）；`move`、`button`、`wheel` 的座標也複製一份給疊加執行緒。未授權時注入器照舊丟棄輸入，疊加照常顯示。

### D3 Host 端 Guest 游標疊加視窗

- 一個專用執行緒建立一個頂層視窗：`WS_POPUP`，延伸樣式 `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`。不出現在工作列與 Alt+Tab，滑鼠事件穿透，不會被啟用。
- 建立後呼叫 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`，讓 WGC 與 DXGI 擷取都看不到它（Windows 10 2004 以上；專案最低版本 21H2 符合）。呼叫失敗時記 log，並且**不顯示疊加**，避免它被編進傳給 Guest 的影像。
- 內容：以 GDI DIB（32 位元預乘 alpha）畫出橘色（`#F97316`，白色描邊）箭頭與圓角名稱標籤（白字、橘底），名稱超過 24 字元截斷加「…」。尺寸依主螢幕 DPI 縮放（基準 96 DPI 時箭頭 20×28 px）。用 `UpdateLayeredWindow` 更新，名稱或 DPI 改變時才重畫。
- 位置：座標依 `monitor_rect()`（與注入器相同的換算）轉為實體像素，箭頭尖端對準該點，以 `SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)` 移動，最多每 8 ms 一次。
- 隱藏：收到 `hidden`、超過 5 秒沒有更新、「顯示對方游標」關閉、P2P 中斷（`suspend`）、會話結束時 `ShowWindow(SW_HIDE)`；會話結束時銷毀視窗並結束執行緒。
- 程序需為 Per-Monitor V2 DPI aware（Tauri 預設）；在互動測試中驗證位置誤差。

### D4 注入器略過疊加視窗

- 分層 + `WS_EX_TRANSPARENT` 視窗會讓真實滑鼠穿透，但 `WindowFromPoint` 是否略過它要實測確認。`window_at` 改為：先 `WindowFromPoint`；若結果是 RemoteCollab 的疊加視窗（以註冊的視窗類別名 `RemoteCollabPeerCursor` 判斷），就從該視窗依 z-order（`GetWindow(GW_HWNDNEXT)`）往下找第一個「可見、未 cloak、不是 `WS_EX_TRANSPARENT` 分層視窗、矩形包含該點」的頂層視窗，再用 `ChildWindowFromPointEx(CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT)` 往下找子視窗（座標以 `ScreenToClient` 轉換）。
- `classify` 的 `own-window` 判斷不變（主視窗、同意對話框仍拒絕）。

### D5 Host→Guest：`cursor`（control 通道，新增）

```json
{"t":"cursor","x":0.5,"y":0.25}
{"t":"cursor","hidden":true}
```

- Host 端在擷取執行期間，每 16 ms 以 `GetCursorInfo` 取樣：`flags & CURSOR_SHOWING` 為 0、或位置不在 `monitor_rect()` 內時視為隱藏。位置換成 0–1 比例；只在變化超過 1/4000 或顯示狀態改變時送出，另每 2 秒送一次目前狀態，補償遺失。P2P 中斷時暫停。
- 為什麼不用 DXGI 的 `PointerPosition`：WGC 路徑沒有這個資訊，`GetCursorInfo` 兩種擷取都適用，而且只讀取、不改變游標。

### D6 Guest 端畫 Host 游標

- 在 `<video>` 上方疊一個 `pointer-events: none` 的元素：藍色（`#2563EB`，白色描邊）SVG 箭頭與 Host 名稱標籤（白字、藍底，截斷規則同 D3）。位置依 `imageRect()` 換算，視窗縮放、全螢幕、影像尺寸改變時重新計算。
- 收到 `hidden`、超過 5 秒沒有任何 `cursor` 通知、P2P 中斷或會話結束時隱藏。
- Guest 自己的游標維持系統樣式，CSS 不改 `cursor`。

### D7 設定與 Host 介面

- `crates/core/src/config.rs` 新增 `show_peer_cursor: bool`（預設 `true`，舊設定檔沒有此欄位時用預設值）。
- Host 會話面板新增「顯示對方游標」開關，切換時立即呼叫 Tauri 指令更新疊加執行緒並寫入設定。

## Risks / Trade-offs

- [`WDA_EXCLUDEFROMCAPTURE` 在部分驅動或遠端桌面環境無效，疊加會被編進影像] → D3 規定失敗時不顯示疊加；手動驗證須確認 Guest 影像中看不到橘色箭頭。
- [疊加視窗是 `TOPMOST`，可能蓋住其他置頂視窗的一小塊] → 視窗只有箭頭加標籤大小，且滑鼠穿透；屬可接受的視覺干擾，Host 可以關閉。
- [Guest 端畫的 Host 游標固定為箭頭，Host 在輸入文字時看不到 I 形游標] → 列為 Out of scope，日後可把形狀類型一起送出。
- [觀看模式下 Guest 的 `pointermove` 監聽可能影響既有行為] → 未取得控制時只讀座標，不 `preventDefault`，以前端測試確認未送出 `move`、`button`。

## Migration Plan

- 舊版 Host 收到 `presence` 會以未知類型丟棄；舊版 Guest 會忽略 `cursor` 通知。但新版 Host 的影像不再含游標，舊版 Guest 會完全看不到 Host 游標，所以測試說明寫明雙方都要更新到同一版。
- 與下一個發佈版（v0.1.0-alpha.6）一起發佈。
