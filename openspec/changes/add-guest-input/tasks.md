# Tasks

## 1. 輸入協定與注入狀態機（平台無關）

- [x] 1.1 建立 `crates/input`（加入 workspace），`protocol` 模組依 design D2 實作輸入協定 v1 的型別、`parse(&str) -> Result<Input, Reject>`（未知 `v`/`t`、缺欄位、座標不在 [0,1]、文字 0 或超過 256 字元、白名單外 `code`、`dx`/`dy` 超過 ±1200 皆拒絕）與每秒 500 則的限流器（可注入時鐘）；Host→Guest 的 `control`/`input.blocked` 序列化；驗證：`cargo test -p input protocol::` 涵蓋每種輸入的合法樣本、每種拒絕原因、限流第 501 則被丟棄且下一秒恢復
- [x] 1.2 `injector` 模組：`trait Desktop`、`Injector`（`Policy`、控制旗標、capture、鍵盤目標、按住中的鍵、雙擊判定、`input.blocked` 每原因 3 秒節流）依 design D1、D3–D6，以假 `Desktop` 測試；驗證：`cargo test -p input injector::` 涵蓋：旗標關閉時不注入、拖曳期間移動送給 capture 視窗、按下的視窗成為鍵盤目標、雙擊條件成立才送 DBLCLK、`HTCLOSE`/`HTMINBUTTON` 轉系統命令、`HTCAPTION` 拖曳與邊框回報 `nonclient`、`Revoke` 補送所有放開並清除目標、`OwnProcess`/`Elevated`/`Uwp` 不注入且回報對應原因、節流

## 2. Win32 實作

- [x] 2.1 `platform` 模組的滑鼠與座標部分：`monitor_rect`、`window_at`、`root`、`hit_test`（`SendMessageTimeoutW` 100ms）、`post_mouse`、滾輪、`system_command`、雙擊參數、注入執行緒的 `SetThreadDpiAwarenessContext`；所有 `unsafe` 附 `// SAFETY:`；驗證：`cargo test -p input --test win_mouse`：建立以 `SW_SHOWNOACTIVATE` 顯示的測試視窗（`Policy { block_own_process: false }`），注入點擊與拖曳後確認視窗程序收到正確的 client 座標與 `MK_*`，且注入前後 `GetCursorPos`、`GetForegroundWindow` 不變
- [x] 2.2 `platform` 模組的鍵盤部分：`post_char`（UTF-16、`\n`→`\r`）、`post_key`（白名單 VK、掃描碼、延伸鍵旗標）、`edit_command`（`Edit`/`RichEdit*` 的 `WM_COPY`/`WM_CUT`/`WM_PASTE`/`EM_SETSEL`/`WM_UNDO`，其他類別退回 Ctrl 組合）；驗證：`cargo test -p input --test win_keyboard`：對不在前景的 `EDIT` 子視窗注入 `text("你好abc")`、`Backspace`、`selectAll` + `text("x")`，`GetWindowTextW` 依序為 `你好abc`→`你好ab`→`x`，且前景視窗與游標不變
- [x] 2.3 `platform` 模組的目標分類（design D5：本行程、UWP 類別名單、完整性等級比較、`ERROR_ACCESS_DENIED` 保底、2 秒快取）與禁用 API 掃描測試；驗證：`cargo test -p input --test win_classify`（本行程測試視窗在 `block_own_process: true` 時被擋下並回報 `own-window`；完整性比較邏輯以純函式單元測試覆蓋高/同/低三種情況）與 `cargo test -p input forbidden_apis`（掃描 `crates/input/src/**/*.rs`，出現 design D3 列出的任何禁用識別字即失敗）

## 3. 傳輸與 Host 串接

- [x] 3.1 `crates/transport`：Host 建立 label 為 `input`、`ordered: true` 的 DataChannel，收到的文字訊息轉交給呼叫端提供的 `std::sync::mpsc::Sender<String>`；新增經 `control` 通道送出 `control`/`input.blocked` 的方法；驗證：擴充 `crates/transport/tests/loopback.rs`：Guest 端（webrtc-rs 模擬）收到 `input` 通道且為有序，送出的訊息依序抵達 Host 的接收端，Host 送出的 `{"t":"control","enabled":true}` 抵達 Guest 的 `control` 通道
- [x] 3.2 `apps/desktop/src-tauri`：每個 Host 連線建立注入執行緒與控制旗標（新連線重設為關）、`set_control` 指令、`session://control` 事件、收回時送 `Revoke` 與 `control` 訊息、結束分享時收回並結束執行緒、`input.blocked` 轉送給 Guest；驗證：把旗標/執行緒的生命週期抽成可測的結構，`cargo test -p desktop` 新增「新連線預設關閉」「關閉後注入命令被丟棄」「結束分享會收回並停止執行緒」三項測試
- [x] 3.3 全域快捷鍵：加入 `tauri-plugin-global-shortcut`，Host 連線中註冊 `Ctrl+Alt+F12` 收回控制、連線結束時解除；註冊失敗時 emit 事件讓 Host UI 顯示「收回快捷鍵無法使用」；驗證：`cargo clippy`/`cargo test -p desktop` 通過，快捷鍵處理函式以單元測試確認會呼叫收回流程（實際按鍵在 5.2 手動驗證）

## 4. 前端

- [x] 4.1 Host UI（design D8）：已連線時顯示「允許對方操作」開關（預設關）與「隨時按 Ctrl+Alt+F12 收回」說明、狀態列「對方可以操作」、監聽 `session://control` 同步、快捷鍵無法使用的提示；把 `app.ts` 中「對方只能觀看，無法操作」等文字改為符合新行為；驗證：Vitest 測試開關呼叫 `set_control`、收到 `session://control {enabled:false}` 時開關關閉、未連線時不顯示開關
- [x] 4.2 Guest 滑鼠（design D7）：接受 `input` 通道、依 `control` 訊息切換「可以操作/僅觀看」與 `pointer-events`、`object-fit: contain` 影像矩形換算（黑邊不送）、`pointerdown/up/move`（`setPointerCapture`、rAF 合併）、`contextmenu` 阻擋、滾輪換算、`blur`/`visibilitychange` 送 `release`；驗證：Vitest 測試 16:9 影像在 4:3 視窗中的座標換算與黑邊判定、移動合併、滾輪三種 `deltaMode` 換算、未獲允許時不送任何訊息、失焦送 `release`
- [x] 4.3 Guest 鍵盤與提示（design D7）：透明 `<textarea>`、`compositionend`/`input` 送 `text`、白名單 `key`、`Ctrl/Meta` + C/X/V/A/Z 送 `shortcut`、組字中不送、第一次快捷鍵提示、`input.blocked` 五種原因的提示與 3 秒節流；驗證：Vitest 測試組字過程只在 `compositionend` 送出一次「你好」、`Backspace` 送 `key` 且 `preventDefault`、`Ctrl+C` 送 `shortcut:copy`、一般字母不重複送、同原因 3 秒內只顯示一次

## 5. 文件與手動驗證

- [x] 5.1 新增 `docs/manual-test/guest-input.md`（5.2–5.4 的步驟與結果表）並更新 `docs/testing-guide.md`（如何開啟/收回控制、已知限制：UWP、高權限視窗、移動視窗、快捷鍵、被遮住的視窗）；驗證：文件包含每個 `guest-input` 規格情境對應的手動步驟
- [ ] 5.2 [手動驗證] 單機雙開：Guest 在 Host 主螢幕上操作記事本（點擊、拖曳選取、滾輪、注音輸入「你好」、Backspace、Ctrl+C/V、關閉按鈕）；同時 Host 在另一個視窗打字，確認雙方文字互不干擾、Host 游標與前景不變；拖曳標題列被擋並提示；點擊 RemoteCollab 視窗被擋並提示；Host 最小化後按 `Ctrl+Alt+F12` 收回（待手動驗證：依 docs/manual-test/guest-input.md §5.2 雙開配對，測試記事本、注音、拖曳、拒絕提示與最小化快捷鍵，於互動桌面比對實體游標及前景）
- [ ] 5.3 [手動驗證] 相容性：以系統管理員執行的命令提示字元（顯示 elevated 提示）、「設定」App（顯示 uwp 提示）、檔案總管、Edge/Chrome、VS Code 各試點擊與打字，結果記錄在 `docs/manual-test/guest-input.md`，必要時調整 design D5 的 UWP 名單（待手動驗證：依 docs/manual-test/guest-input.md §5.3 逐一測試系統管理員視窗、設定、檔案總管、瀏覽器及 VS Code，記錄版本、提示與輸入結果）
- [ ] 5.4 [手動驗證] 雙機經公開信令：另一台電腦的 Guest 取得控制、操作 Host 的記事本與檔案總管，Host 隨時收回；記錄體感延遲（待手動驗證：依 docs/manual-test/guest-input.md §5.4 以兩台電腦配對，驗證同時輸入、焦點隔離、檔案總管與三種收回方式，記錄通知時間及體感延遲）

## 6. 審查修正（review.md 第 1 輪 WARNING）

- [x] 6.1 滾輪不經 `WM_NCHITTEST`（design D3 第 5 點）：`crates/input/src/injector.rs` 的 `Mouse::Wheel` 直接送給 `window_at(p)`（或 capture），只做分類檢查，`hit_test` 結果為 `Ignore`/`Unsupported` 時仍送出；驗證：`injector::tests` 新增「hit = Ignore（捲軸）時滾輪仍送出且不回報 blocked」與「分類為 elevated 時滾輪被擋並回報 elevated」兩項測試
- [x] 6.2 捲軸、選單列、系統選單的點擊回報 `nonclient`（design D3 第 3 點）：`platform/mod.rs` 的 hit test 把 `HTVSCROLL`/`HTHSCROLL`/`HTMENU`/`HTSYSMENU` 對應到 `Hit::Unsupported`（或新的 variant，行為與 `Unsupported` 相同：按下即回報 `nonclient`、不送訊息），並把 Guest 端 `nonclient` 提示文字改為 design D7 的新文字；同步更新 `docs/testing-guide.md` 已知限制與 `docs/manual-test/guest-input.md` 的預期提示；驗證：`injector::tests` 新增「按下捲軸回報 nonclient 且不送任何滑鼠訊息」測試，Vitest 更新提示文字斷言
- [ ] 6.3 通知送不出去不等於斷線：`apps/desktop/src-tauri/src/main.rs` 中 `InputNotice::Blocked` 送出失敗時只記錄 log（同一錯誤每 10 秒最多一次），不再送 `Event::IceFailed`；`InputNotice::Control` 送出失敗維持現行處理（結束會話）。把判斷抽成可測的純函式；驗證：`cargo test -p desktop` 新增「blocked 通知失敗不結束會話」「control 通知失敗結束會話」兩項測試
