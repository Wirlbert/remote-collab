VERDICT: PASS

# add-guest-input 審查結論（第 2 輪：第 6 組審查修正）

- 審查範圍：`fd54670..5aea2db`（任務 6.1–6.3 共 3 個 commit）；1.1–5.1 已在第 1 輪（`22e4073`）通過，本輪只確認修正沒有破壞既有行為
- 依據：`specs/guest-input/spec.md`（含 6.2 依 D7 同步修改的 requirement 文字與「拖曳標題列」scenario）、`design.md` D3 第 3、5 點與 D7、`tasks.md` §6、`.agent-logs/add-guest-input/codex-round1.md`
- 品質閘門：本環境（非互動）沒有直接執行 cargo / pnpm，以 agent-loop 留存的 `.agent-logs/add-guest-input/gates.log` 與 `gate-6.*.log.*` 為準。`cargo fmt --check`、`cargo clippy -D warnings` 沒有任何 warning 或 error，`cargo test --workspace` 全部通過，新增測試都有出現在紀錄中：
  - `injector::tests::wheel_over_scrollbar_skips_hit_test`
  - `wheel_is_blocked_for_elevated_windows`
  - `wheel_respects_capture_and_bypasses_pending_frame_press`
  - `scrollbar_click_reports_nonclient_without_posting_mouse_messages`
  - `platform::scrollbars_and_menus_are_unsupported`
  - desktop 的 `blocked_notification_failure_keeps_session_open`、`control_notification_failure_ends_session`、`blocked_errors_are_logged_once_per_error_every_ten_seconds`

  前端 Vitest 20/20、Worker 34/34 也都通過。

## 摘要

| 面向 | 結果 |
|---|---|
| 完整性 | 18 項任務中 15 項完成；5.2–5.4 為 [手動驗證]，已標註待驗步驟且沒有勾選 |
| 正確性 | 6.1–6.3 的實作都符合 tasks 描述與 design，每項指定的驗證測試都有對應且通過 |
| 一致性 | 6.2 依規則 2 同步修改了差異規格（requirement 列舉與 scenario 提示文字），與 design D7 一致；沒有修改 `openspec/specs/`、`AGENTS.md`、`scripts/agent-loop.ps1` |

## 任務對照

| 任務 | 實作 | 驗證 |
|---|---|---|
| 6.1 滾輪不經 `WM_NCHITTEST` | `crates/input/src/injector.rs:178-201`：`wheel` 時跳過 `frame_press` 分支與 hit test，但仍經過 `capture.or(window_at)` 與 `self.check(w)` 分類，以及 `allowed()` 判斷 | `injector/tests.rs` 中：`Ignore`/`Unsupported` 都送出且 `hit_tests == 0`；elevated 時回報 `Elevated`、不送任何訊息；拖曳中走 capture；標題列按下尚未放開時滾輪仍送出 |
| 6.2 捲軸、選單列、系統選單回報 `nonclient` | `crates/input/src/platform/mod.rs:32-43` 抽出 `decode_hit`，`HTVSCROLL`/`HTHSCROLL`/`HTMENU`/`HTSYSMENU` 對應到 `Hit::Unsupported`；`apps/desktop/src/keyboard.ts:14` 改用 D7 新文字；`docs/testing-guide.md`、`docs/manual-test/guest-input.md` 已同步，並新增「捲軸與選單」手動列 | `scrollbars_and_menus_are_unsupported`、`scrollbar_click_reports_nonclient_without_posting_mouse_messages`（按下回報、放開不回報，也不送滑鼠或系統命令）、`keyboard.test.ts` 新文字斷言 |
| 6.3 通知失敗不等於斷線 | `apps/desktop/src-tauri/src/main.rs:159-179` 新增純函式 `notice_failure_event` 與 `BlockedErrorLog`（依錯誤字串分別計時，每 10 秒最多記錄一次，並清掉過期項目，不會無限成長）；`main.rs:268-278`：Blocked 失敗只記錄 log，Control 失敗維持送 `Event::IceFailed` | 三項 desktop 測試，涵蓋兩種 Control 狀態與 10 秒邊界 |

## 問題

### CRITICAL

無。

### WARNING

無。

### SUGGESTION（不阻擋封存）

1. `crates/input/src/platform/mod.rs:45-51`：`scrollbars_and_menus_are_unsupported` 是直接放在模組層級的 `#[test]` 函式，沒有包在 `#[cfg(test)] mod tests` 裡。非測試建置時會被排除，功能上沒問題，但和 crate 其他地方的測試寫法不一致。建議之後順手移進 `#[cfg(test)] mod tests`。
2. `specs/guest-input/spec.md`「無法操作的目標須提示」：requirement 已列入「點擊非客戶區的捲軸／選單列／系統選單」，但沒有對應的 scenario。可以考慮補一個「點擊捲軸」scenario（WHEN 點擊捲軸 → THEN 不捲動、顯示 nonclient 提示；游標停在捲軸上滾動仍可捲動），讓封存後的主規格能直接看出 6.1 和 6.2 的行為。手動驗證表已經涵蓋這部分。
3. 第 1 輪 SUGGESTION 1（拖曳超出影像範圍時把座標夾在 [0,1] 內）與 SUGGESTION 2（CI 隔離桌面無法斷言游標）仍未處理，維持原建議。後者的證據會在 5.2 實機結果中補上。

## 待手動驗證

以下任務標註為 [手動驗證]，依規則不算 FAIL，但封存前必須完成，並把結果記錄在 `docs/manual-test/guest-input.md`：

- **5.2 單機雙開**：依 §5.2 測試記事本的點擊、拖曳選取、滾輪、注音「你好」、Backspace、Ctrl+C/V 與關閉按鈕。本輪新增的檢查項目：
  - 「滾輪」列：游標停在捲軸上滾動應可捲動，且不出現提示（驗證 6.1）
  - 「捲軸與選單」列：點擊捲軸、選單列、系統選單應顯示新的 nonclient 提示，文件不捲動、選單不開啟、前景不變（驗證 6.2）

  其他檢查：拖曳標題列與點擊 RemoteCollab 視窗都應被擋下並提示；Host 最小化後按 `Ctrl+Alt+F12` 收回。另外要在互動桌面執行 `cargo test -p input --test win_mouse -- --nocapture` 與 `--test win_keyboard`，確認實體游標不動（commit `1201f4d` 已記錄一次結果，請在 5.2 結果表中確認）。
- **5.3 相容性**：依 §5.3 測試以下項目，必要時調整 D5 的 UWP 名單：
  - 系統管理員命令提示字元（應顯示 elevated 提示）
  - 「設定」App（應顯示 uwp 提示）
  - 檔案總管、Edge/Chrome、VS Code
  - Win11 新版記事本：`RichEditD2DPT` 是否接受 posted `WM_CHAR`
- **5.4 雙機經公開信令**：依 §5.4 驗證以下項目：
  - 同時輸入、焦點隔離、檔案總管操作
  - 三種收回方式
  - 控制狀態通知時間（規格要求 1 秒內）與體感延遲

## 其他備註

- 封存順序不變：`add-session-and-screen-share` → `add-cloud-signaling` → 本變更（`screen-streaming` 的 MODIFIED delta 依賴前者先封存）。
- 本結論 PASS 代表自動化可驗證的部分符合規格；本變更要等 5.2–5.4 完成後才能封存。
