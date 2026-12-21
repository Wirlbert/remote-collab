# Proposal：add-cursor-presence

## Why

目前 Host 完全看不到 Guest 指在哪裡：Guest 的操作是直接注入視窗，Host 的實體游標不會動，所以 Host 只能看到東西「自己動起來」。Guest 這端則相反：畫面裡的 Host 游標是隨影像一起編碼的普通箭頭，和 Guest 自己的游標長得一樣，常常分不清哪個是誰的。兩人同時工作時，需要一眼就看出對方在哪裡、正在指什麼。

## What Changes

- **Host 螢幕上顯示 Guest 游標**：Host 畫面上疊一個橘色箭頭，旁邊標示 Guest 的名稱，位置跟著 Guest 在遠端畫面上的游標移動。它不擋滑鼠點擊、不搶焦點，也不會被擷取進傳給 Guest 的畫面。
- **觀看模式也顯示（指示筆）**：Host 還沒授權操作時，Guest 的游標一樣會出現在 Host 螢幕上，方便口頭說明「這裡」；這時只顯示位置，不會注入任何輸入。
- **Host 可關閉顯示**：Host 介面新增「顯示對方游標」開關，預設開啟，設定會保存。
- **Guest 畫面上區分 Host 游標**：影像不再包含 Host 的游標；Host 另外送出游標位置，Guest 在畫面上以藍色箭頭加 Host 名稱標籤畫出。Guest 自己的游標維持系統樣式。
- 輸入協定 v1 新增 Guest→Host 的 `presence` 訊息；控制通道新增 Host→Guest 的 `cursor` 通知。

## Capabilities

### New Capabilities

- `cursor-presence`：雙方游標在對方畫面上的顯示、外觀區分、隱私與關閉方式。

### Modified Capabilities

- `screen-streaming`：「Host 擷取主螢幕」改為影像不含游標，游標改由 `cursor-presence` 另外呈現。

## Out of scope

- 顯示 Host 游標的實際形狀（I 形、調整大小箭頭等）：這版 Guest 端一律畫成箭頭。
- 使用者自選游標顏色、顯示點擊漣漪或軌跡。
- 多螢幕：只處理被分享的主螢幕；Host 游標移到其他螢幕時，Guest 端隱藏 Host 游標。
- 多位 Guest。

## Impact

- `crates/capture`：WGC 關閉游標擷取（`SetIsCursorCaptureEnabled(false)`）、DXGI 不再疊加游標；移除不再使用的游標合成程式。
- 新增 Host 端游標疊加視窗（Win32 分層視窗，放在 `crates/input` 的 `platform` 或新的 `platform` 模組），以及 Host 游標位置的取樣。
- `crates/input/protocol.rs`：`presence` 訊息與 `cursor` 通知；注入器的視窗查找須略過疊加視窗。
- `crates/core/src/config.rs`：新增 `show_peer_cursor` 設定。
- `apps/desktop/src-tauri`：串接疊加視窗、游標取樣與通知；名稱來源為既有的 `guest_name`／`host_name`。
- `apps/desktop/src`：Guest 送出 `presence`、畫出 Host 游標；Host 介面的開關。
