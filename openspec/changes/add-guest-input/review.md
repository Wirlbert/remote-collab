VERDICT: PASS

# add-guest-input 審查結論（第 1 輪）

- 審查範圍：`592c8bd..cc34e90`（分支 `change/add-guest-input`，15 個任務 commit）
- 依據：`specs/guest-input/spec.md`、`specs/screen-streaming/spec.md`、`design.md` D1–D8、`tasks.md`
- 品質閘門：本環境（非互動）無法直接執行 cargo / pnpm，改以 agent-loop 留存的 `.agent-logs/add-guest-input/gates.log` 與 `gate-5.4.log.*` 為準：`cargo fmt --check`、`cargo clippy -D warnings` 通過；`cargo test --workspace` 全數通過（含 `input` 8 項單元測試、`forbidden_apis`、`win_classify`、`win_keyboard`、`win_mouse`、`desktop` 5 項、`transport` loopback）；前端 `tsc + eslint` 通過、Vitest 20/20；Worker lint 通過、34/34。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 15 項任務中 12 項完成；5.2–5.4 為 [手動驗證]，已依規則標註待驗步驟且未勾選 |
| 正確性 | `guest-input` 9 條 requirement、21 個 scenario 與 `screen-streaming` 修改皆有對應實作；自動化可測部分皆有測試 |
| 一致性 | 符合 design D1–D8；unsafe 集中於 `crates/input/src/platform`，每個區塊附 `// SAFETY:`；禁用 API 有掃描測試 |

## Requirement 對照

| Requirement | 實作 | 測試 / 證據 |
|---|---|---|
| Host 授權控制（預設關、1 秒內通知、新連線重置） | `apps/desktop/src-tauri/src/control.rs:96`（每個 Worker 新建 `AtomicBool(false)`）、`main.rs:191-197`、`crates/transport/src/control.rs:29-34`（control 通道開啟即送目前狀態）、`apps/desktop/src/guest.ts:43-61` | `control::tests::new_connection_defaults_off`、`app.test.ts` 開關測試、`guest.test.ts` 「only an open input channel with an active grant sends input」 |
| Host 收回控制（開關 / Ctrl+Alt+F12 / 結束分享；在途輸入丟棄；補送放開） | `control.rs:30-44`（先清旗標再同步等待 `Revoke` 完成）、`injector.rs:271-288`、`shortcut.rs`、`main.rs:29-31,186-189` | `control::tests::disabled_input_is_discarded`、`stop_revokes_and_joins`、`injector::tests::drag_keys_and_revoke`、`shortcut::only_press_revokes` |
| 不影響 Host 游標與焦點 | 只用 `PostMessageW` / `SendMessageTimeoutW`；`crates/input/tests/forbidden_apis.rs` 擋禁用 API | `win_mouse`、`win_keyboard` 斷言前景視窗不變（游標斷言見下方「待手動驗證」） |
| 滑鼠輸入（黑邊、座標換算、拖曳 capture、雙擊、滾輪） | `apps/desktop/src/pointer.ts`、`injector.rs:169-260`、`platform/mod.rs:136-173` | `pointer.test.ts`、`injector::tests::double_click_conditions`、`win_mouse`（client 座標、`MK_*`、滾輪方向） |
| 鍵盤與文字輸入（中文組字、白名單按鍵、不觸發本機預設行為） | `apps/desktop/src/keyboard.ts`、`platform/keyboard.rs`、`platform/mod.rs:182-188` | `keyboard.test.ts`（組字只送一次「你好」、preventDefault）、`win_keyboard`（`你好abc`→`你好ab`→`x`） |
| 常用編輯快捷鍵 + 首次提示 | `platform/keyboard.rs:55-71`、`keyboard.ts:71-85` | `keyboard.test.ts` 「Ctrl and Meta editing commands use one persistent hint」、`win_keyboard` 的 selectAll |
| 無法操作的目標須提示（elevated / uwp / nonclient / no-target，3 秒節流） | `platform/classify.rs`、`injector.rs:106-120,178-209`、`keyboard.ts:19-28` | `injector::tests::frame_actions`、`denied_targets_are_throttled_independently`、`classify::integrity_comparison`、`keyboard.test.ts` 節流測試 |
| 禁止操作 RemoteCollab 自己的視窗 | `classify.rs:69-75`（以 root 視窗 PID 判斷，涵蓋 WebView2 子視窗）、`control.rs:74-76`（正式程式 `block_own_process: true`） | `win_classify::protects_own_root_including_child` |
| 輸入訊息驗證（v1、座標、256 字、每秒 500 則，不中斷會話） | `crates/input/src/protocol.rs:119-187`（限流計入格式錯誤訊息，於進入佇列前執行） | `protocol::tests::invalid`、`flood_recovers` |
| screen-streaming：未獲允許時不送輸入 | `guest.ts:43-61`（`allowed` 且 `input` 通道開啟才掛上事件；否則 `pointer-events: none`） | `guest.test.ts` |

## 問題

### CRITICAL

無。

### WARNING（不阻擋封存，建議後續處理或在手動驗證時留意）

1. `crates/input/src/injector.rs:199-209` — 滾輪也會經過 `WM_NCHITTEST` 判斷，游標落在捲軸（`HTVSCROLL`/`HTHSCROLL`，屬非客戶區）時被歸為 `Hit::Ignore`，滾輪事件會被無聲丟棄。規格「滾輪」情境寫的是「在可捲動的清單上滾動」，使用者很常把游標停在捲軸上滾動。建議：`Mouse::Wheel` 不需要 hit test，直接送給 `window_at(p)`（分類通過後即可）；並在 `injector::tests` 補一個 `hit = Ignore` 時仍會送出滾輪的測試。5.2 手動驗證時請特別試試在捲軸上滾動。
2. `crates/input/src/injector.rs:200-208` 與 `platform/mod.rs:117-118` — 點擊捲軸、選單列（`HTMENU`）、系統選單（`HTSYSMENU`）也會被 `Hit::Ignore` 吃掉，而且不會提示。這些情況不在規格「MUST NOT 默默丟棄」的列舉範圍內，所以不算違反規格；但使用者會覺得「點了沒反應」。建議在 5.3 記錄實際影響，再決定要回報 `nonclient`，還是改送 `WM_NC*` 訊息（後者需要先確認不會啟用視窗）。
3. `apps/desktop/src-tauri/src/main.rs:241` — 任何 `input.blocked`／`control` 通知送出失敗都會觸發 `Event::IceFailed`，導致整個會話結束。一般情況下 control 通道在授權期間都是開啟的，風險不高；但「通知送不出去」不應該等同於斷線。建議 `input_blocked` 失敗時只記錄 log，`set_control` 失敗才維持現行處理。

### SUGGESTION

1. `apps/desktop/src/pointer.ts:55-58` — 拖曳時游標移到影像外（黑邊或視窗外）的 `pointermove` 會被忽略，在 Host 端看起來就是拖曳停在影像邊緣。可以考慮在按住按鍵期間把座標夾在 [0,1] 內後再送出，讓拖曳到螢幕邊緣時的選取更自然。這不影響規格（規格只要求拖曳出 Host 的目標視窗後仍持續送給同一視窗，`injector` 的 capture 已做到）。
2. `crates/input/tests/platform/mod.rs:119-126` — 隔離桌面上 `GetCursorPos` 被拒時，游標斷言會被略過，只印出警告。在 CI 上這項保證實際上沒有被驗證，建議在 README 或 CI 設定中註明，並在 5.2 補上實機結果。

## 待手動驗證

以下任務標註為 [手動驗證]，依規則不算 FAIL，但封存前必須完成並把結果記錄在 `docs/manual-test/guest-input.md`：

- **5.2 單機雙開**：依 `docs/manual-test/guest-input.md` §5.2，測試記事本點擊、拖曳選取、滾輪（含在捲軸上滾動，見 WARNING 1）、注音「你好」、Backspace、Ctrl+C/V、關閉按鈕；拖曳標題列與點擊 RemoteCollab 視窗時應被擋下並提示；Host 最小化後按 `Ctrl+Alt+F12` 收回。另外要在互動桌面執行 `cargo test -p input --test win_mouse -- --nocapture` 與 `--test win_keyboard`，確認實體游標確實不動（Codex 的沙箱拒絕了 `GetCursorPos`，這一點目前沒有自動化證據）。
- **5.3 相容性**：依 §5.3 測試系統管理員命令提示字元（應顯示 elevated 提示）、「設定」App（應顯示 uwp 提示）、檔案總管、Edge/Chrome、VS Code、Win11 新版記事本（design Open Question：`RichEditD2DPT` 是否接受 posted `WM_CHAR`），必要時調整 D5 的 UWP 名單。
- **5.4 雙機經公開信令**：依 §5.4 用兩台電腦配對，驗證同時輸入、焦點隔離、檔案總管操作，以及三種收回方式；記錄控制狀態通知時間（規格要求 1 秒內）與體感延遲。

## 其他備註

- 封存順序相依：`screen-streaming` 的 MODIFIED delta 要等 `add-session-and-screen-share` 封存後才能套用（design「規格依賴」）。封存順序：`add-session-and-screen-share` → `add-cloud-signaling` → 本變更。
- 本結論 PASS 代表自動化可驗證的部分符合規格；本變更要等 5.2–5.4 完成後才可以封存。
