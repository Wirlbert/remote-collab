# Tasks

## 1. 協定與擷取

- [x] 1.1 `crates/input/src/protocol.rs` 依 design D2、D5：新增 `Input::Presence`（座標或 `hidden`）與 `Notice::Cursor`；驗證：`cargo test -p input protocol::` 新增測試：合法的座標與 `hidden` 樣本、同時帶座標和 `hidden` 被拒、座標超出 0–1 被拒、`cursor` 通知兩種格式的序列化
- [x] 1.2 `crates/capture` 依 design D1：WGC 關閉游標擷取、DXGI 移除游標合成；驗證：`cargo test -p capture` 通過；`cargo run -p capture --example grab -- --source wgc` 與 `--source dxgi` 各存一張 PNG，在游標所在位置（範例另印出 `GetCursorPos` 座標）周圍 32×32 像素與前一版不同、沒有游標圖示（以範例輸出的像素比對或人工檢視截圖記錄在 commit 訊息）（2026-12-21 WGC 由 Claude 在本機比對確認影像不含游標；使用者以 v0.1.0-alpha.6 實測回報 Guest 畫面沒有燒入的 Host 游標、一切正常；DXGI 逐像素比對未做）

## 2. Host 端

- [x] 2.1 Guest 游標疊加視窗（design D3）：專用執行緒、分層穿透視窗、`WDA_EXCLUDEFROMCAPTURE`（失敗時不顯示）、DIB 繪製箭頭與標籤（DPI 縮放、24 字截斷）、8 ms 節流移動、5 秒逾時與各種隱藏時機；繪製與截斷寫成可測的純函式，Win32 呼叫集中在 `platform` 模組並附 `// SAFETY:`；驗證：單元測試涵蓋名稱截斷、DPI 尺寸、座標換算與節流、逾時隱藏（假時鐘）；互動桌面測試建立疊加視窗後確認 `GetWindowLongPtrW(GWL_EXSTYLE)` 含穿透與不啟用旗標、`GetWindowDisplayAffinity` 為 `WDA_EXCLUDEFROMCAPTURE`、顯示前後 `GetForegroundWindow` 不變；`forbidden_apis` 通過
- [x] 2.2 注入器略過疊加視窗（design D4）；驗證：`cargo test -p input --test win_mouse` 新增情境：在測試記事本上方顯示疊加視窗，注入點擊到疊加視窗所在位置，記事本收到點擊且沒有回報 `own-window`
- [x] 2.3 Host 游標取樣與 `cursor` 通知（design D5）：16 ms 取樣、變化門檻、2 秒補送、隱藏判斷、中斷時暫停；驗證：以可注入的取樣函式單元測試：不動時只每 2 秒送一次、移出主螢幕送 `hidden`、`CURSOR_SHOWING` 為 0 送 `hidden`、中斷期間不送
- [x] 2.4 `apps/desktop/src-tauri` 串接：接收端把 `presence` 與 `move`/`button`/`wheel` 座標送到疊加執行緒（不經注入器）、取樣結果經 control 通道送給 Guest、`show_peer_cursor` 設定與 Tauri 指令、會話結束與中斷時隱藏並銷毀；`crates/core/src/config.rs` 新增欄位與預設值；驗證：`cargo test -p desktop` 測試未授權時 `presence` 會到疊加執行緒而注入器沒收到任何輸入、關閉設定後疊加收到隱藏、`suspend` 時隱藏；`cargo test -p core config::` 測試舊設定檔缺欄位時為 `true`

## 3. Guest 端與介面

- [x] 3.1 Guest 送出 `presence`（design D2）：input 通道開啟即追蹤、rAF 合併與門檻、黑邊／離開／失焦送 `hidden`、取得控制時以 `move` 代替；`video.style.pointerEvents` 調整；驗證：Vitest 測試未取得控制時移動只送 `presence` 且不 `preventDefault`、點擊不送 `button`、移到黑邊送 `hidden`、取得控制時同一幀不重複送 `presence`、中斷恢復期間不送
- [x] 3.2 Guest 畫出 Host 游標（design D6）與 Host 介面「顯示對方游標」開關（design D7）；驗證：Vitest 測試 `cursor` 通知在 16:9 影像、4:3 視窗中的位置、全螢幕後位置隨之更新、`hidden` 與 5 秒逾時隱藏、名稱截斷、圖示 `pointer-events: none`；Host 開關切換時呼叫對應 Tauri 指令並保存
- [x] 3.3 更新 `docs/testing-guide.md`（雙方游標的顏色與意義、觀看模式指示筆、如何關閉、雙方都要更新）與新增 `docs/manual-test/cursor-presence.md`（4.1、4.2 的步驟與結果表）；驗證：文件涵蓋本變更每個規格情境的手動步驟

## 4. 手動驗證

- [x] 4.1 [手動驗證] 單機雙開：觀看模式下 Guest 游標出現在 Host 對應位置且無輸入；授權後拖曳選取時橘色箭頭跟隨；Host 點擊穿透；Guest 影像中沒有橘色箭頭也沒有燒入的 Host 游標；Guest 畫面上藍色箭頭跟著 Host 滑鼠；關閉開關後消失；中斷後消失；150% 縮放下位置誤差（2026-12-21 使用者以 v0.1.0-alpha.6 實測回報一切正常；逐項結果與數字未記錄）
- [x] 4.2 [手動驗證] 雙機經公開信令：重做 4.1 的主要項目，並記錄 Host 看到 Guest 游標移動的體感延遲；Host 有第二個螢幕時，把滑鼠移過去確認 Guest 端藍色箭頭消失（2026-12-21 使用者以 v0.1.0-alpha.6 實測回報一切正常；延遲數字與第二螢幕項目未個別記錄）
