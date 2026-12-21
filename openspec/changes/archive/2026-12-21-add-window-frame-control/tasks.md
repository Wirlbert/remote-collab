# Tasks

## 1. 移動、調整大小與最大化

- [x] 1.1 `crates/input` 依 design D1–D3：`Hit` 改為新列舉、`decode_hit` 對應新代碼；`Desktop` trait 新增 `window_rect`、`set_window_rect`（呼叫端保證不啟用）、`is_zoomed`、`caption_height`；注入器實作標題列/邊框拖曳（16 ms 節流、放開時補最後位置、40 像素可見性修正、最大化時不移動、套用無效回報 `nonclient`）、最大化按鈕與雙擊標題列切換；驗證：`cargo test -p input injector::` 以假 `Desktop` 新增測試：拖曳標題列 200 像素後視窗矩形平移 200、左上角拖曳時右下角不動、拖出螢幕上緣後被移回、最大化視窗拖曳不移動、最大化按鈕依 `is_zoomed` 送 `SC_MAXIMIZE`/`SC_RESTORE`、雙擊標題列切換且不產生拖曳、節流期間只套用最後位置、收回控制時中止拖曳
- [x] 1.2 `platform` 實作 D2–D3 的 Win32 部分（`GetWindowRect`、`SetWindowPos` 帶 `SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER`、`IsZoomed`、`SM_CYCAPTION`），每個 `unsafe` 附 `// SAFETY:`；驗證：`cargo test -p input --test win_frame`：以 `SW_SHOWNOACTIVATE` 建立的測試視窗，經注入器拖曳標題列與右下角後 `GetWindowRect` 符合預期、最小尺寸（測試視窗處理 `WM_GETMINMAXINFO`）被遵守、最大化/還原生效，且整個過程 `GetForegroundWindow` 與 `GetCursorPos` 不變；`cargo test -p input forbidden_apis` 仍通過

## 2. 捲軸與選單

- [x] 2.1 捲軸（design D4）：注入器依 `GetScrollBarInfo` 的部位送 `WM_VSCROLL`/`WM_HSCROLL`，按住 400 ms 後每 50 ms 重送、放開送 `SB_ENDSCROLL`；滑塊拖曳優先用 UI Automation `ScrollPattern.SetScrollPercent`，失敗退回 `SB_THUMBPOSITION`；驗證：`cargo test -p input injector::` 以假 `Desktop` 測試箭頭單擊送一次 `SB_LINEDOWN`、按住 1 秒的重送次數、軌道送 `SB_PAGEDOWN`、滑塊拖曳到 50% 時送出的位置、UIA 失敗時改用 `SB_THUMBPOSITION`；`cargo test -p input --test win_scroll`：對有 200 行文字、不在前景的多行 `EDIT` 注入點擊向下箭頭與拖曳滑塊後，`EM_GETFIRSTVISIBLELINE` 依序增加 1 與接近一半，前景與游標不變
- [x] 2.2 選單讀取與執行（design D5）：`platform` 以 `GetMenu`/`GetSystemMenu`/`WM_INITMENUPOPUP`（`SendMessageTimeoutW` 200 ms）/`GetMenuItemInfoW`/`GetMenuItemRect` 建立選單樹（4 層、300 項、128 字限制，略過無文字項目與 `SC_MOVE`/`SC_SIZE`）；注入器保存快照與 `token`，選取時驗證 token、id、視窗與分類後送 `WM_COMMAND` 或 `WM_SYSCOMMAND`，讀不出項目回報 `menu`；驗證：`cargo test -p input injector::` 以假 `Desktop` 測試舊 token 與不在集合內的 id 不執行並回報 `no-target`、系統選單用 `WM_SYSCOMMAND`、空選單回報 `menu`；`cargo test -p input --test win_menu`：建立帶選單列（「檔案」→「儲存\tCtrl+S」id 100、停用項目、子選單）的測試視窗，點擊「檔案」得到的樹結構正確、選取 id 100 後視窗程序收到 `WM_COMMAND` 100，系統選單不含移動與大小，過程中前景與游標不變

## 3. 協定與串接

- [x] 3.1 依 design D6：`protocol` 新增 `Notice::MenuOpen`、`Reason::Menu`、`Input::Menu { token, id }`；`apps/desktop/src-tauri` 把注入器產生的 `menu.open` 經 `control` 通道送給 Guest；驗證：`cargo test -p input protocol::` 測試 `menu.open` 序列化格式（含子選單與分隔線）、`menu` 訊息的合法與非法樣本；`cargo test -p desktop` 測試注入器回傳的選單通知會被送到 `control` 通道

## 4. Guest 介面與文件

- [x] 4.1 Guest 下拉選單（design D7）：依影像顯示矩形定位、`&` 與 `\t` 呈現、停用與勾選、子選單、滑鼠與方向鍵/Enter/Esc 操作、選單開著時不送遠端輸入、收回控制/中斷時關閉，選取時送 `{"v":1,"t":"menu","token","id"}`；更新 `nonclient` 文字並新增 `menu` 提示；驗證：Vitest 測試 16:9 影像在 4:3 視窗中的選單位置、`儲存(&S)\tCtrl+S` 的呈現、停用項目不可選、Esc 不送訊息、Enter 送出正確 token/id、選單開著時點擊與按鍵不送遠端輸入、收到 `control {enabled:false}` 時選單關閉
- [x] 4.2 更新 `docs/testing-guide.md`（已知限制改為：右鍵選單、Snap、自繪框線）與新增 `docs/manual-test/window-frame-control.md`（4.3、4.4 的步驟與結果表）；驗證：文件涵蓋本變更每個規格情境的手動步驟
- [x] 4.3 [手動驗證] 單機雙開：Guest 對記事本（Win11 新版與傳統程式各一，例如 Notepad++、7-Zip 檔案管理員）測試拖曳標題列、拖角落調整大小、拖出螢幕上緣、最大化按鈕、雙擊標題列、捲軸箭頭/軌道/滑塊、選單列存檔、系統選單；同時確認 Host 游標與前景不變（2026-12-21 使用者以 v0.1.0-alpha.5 實測回報一切正常；逐項結果與數字未記錄）
- [x] 4.4 [手動驗證] 雙機經公開信令重做 4.3 的主要項目，Host 同時在另一個視窗打字，確認互不干擾（2026-12-21 使用者以 v0.1.0-alpha.5 實測回報一切正常；逐項結果與數字未記錄）
