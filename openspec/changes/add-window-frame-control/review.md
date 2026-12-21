VERDICT: PASS

# 審查結論：add-window-frame-control（第 2 輪後）

審查範圍：`main...change/add-window-frame-control`（至 `16c2328`），重點為本輪修正 `fb79bb9`（D3、D5：最大化／還原不啟用視窗）與 `16c2328`（D2：縮放達尺寸限制時不誤報拒絕）。依據：`specs/guest-input/spec.md`、`design.md`、`tasks.md`。

## 品質閘門

- 依 `.agent-logs/add-window-frame-control/round4-1.1.*`（HEAD `16c2328` 提交前）：`cargo fmt --check`、`cargo clippy -D warnings`、`cargo test --workspace` 全過（含 `win_frame`、`win_scroll`、`win_menu`、`forbidden_apis`）；前端 Vitest 33 項、Worker 38 項通過。
- 本次審查工作階段不允許執行 cargo，未能親自重跑；結論以上述日誌為準。
- `openspec/specs/`、`AGENTS.md`、`scripts/agent-loop.ps1` 未被修改；新增 `unsafe` 皆位於 `crates/input/src/platform/` 或測試 fixture，且附 `// SAFETY:`。

## 規格逐條對照

| Requirement / Scenario | 實作 | 測試 | 結果 |
|---|---|---|---|
| 移動與調整大小：拖曳標題列 | `injector/frame.rs` `dragged`/`apply_drag`，`SetWindowPos` 帶 `SWP_NOACTIVATE \| SWP_NOZORDER \| SWP_NOOWNERZORDER`（`platform/mod.rs` `set_window_rect`）、16 ms 節流、放開補最後位置 | `caption_throttles_and_flushes_last_position`、`win_frame`（檢查 `WM_ACTIVATE`、前景） | 符合 |
| 拖曳角落調整大小（遵守最小尺寸） | 交由 `WM_GETMINMAXINFO`；左／上邊以實際矩形修正錨點；本輪新增 `constrained_resize` 避免達限制時誤報 | `resize_anchors_opposite_corner...`、`resize_at_limit_does_not_report_refusal_on_release`、`refused_resize_still_reports_nonclient`、`win_frame`（縮至 220×150） | 符合 |
| 拖出螢幕（標題列 40 px 可見） | `keep_visible`：水平至少 40 px、上緣不超出主螢幕 | `resize_anchors_..._caption_stays_reachable` | 符合 |
| 最大化視窗拖曳不移動 | `begin_frame` 不記錄 `initial`；`update_frame` 檢查 `is_zoomed` | `zoomed_or_revoked_drag_does_nothing` | 符合 |
| 最大化與還原：按鈕／雙擊標題列、不帶到前景 | `toggle` → `maximize_without_activation`（`WS_MAXIMIZE` + `SetWindowPos` + `SWP_NOACTIVATE`）；還原 `ShowWindow(SW_SHOWNOACTIVATE)` | `double_caption_toggles_without_dragging`、`frame_actions`、`win_frame`（按鈕與系統選單各一輪，無 `WM_ACTIVATE`、還原後矩形相同） | 符合（前一輪 D3 問題已修正） |
| 最小化／關閉行為不變 | `PostMessageW(WM_SYSCOMMAND)` | `frame_actions` | 符合 |
| 捲軸：箭頭／軌道／按住重送／滑塊 | `injector/scroll.rs`、`platform/scroll.rs`（`GetScrollBarInfo`、UIA `SetScrollPercent` 退回 `SB_THUMBPOSITION`）；`control.rs` 以 `recv_timeout` 驅動 `tick` | `arrow_click_hold_leave_and_revoke`、`track_stops_repeating_when_thumb_arrives`、`thumb_prefers_uia...`、`win_scroll` | 符合 |
| 選單列與系統選單：讀取、Guest 呈現、執行命令 | `platform/menu.rs`（4 層／300 項／128 字、略過 `SC_MOVE`/`SC_SIZE`、`WM_INITMENUPOPUP` 200 ms）；快照 + token；`menu.ts` 呈現與鍵盤操作 | `win_menu`、`menu_*` 單元測試、`guest.test.ts`、`loopback.rs` | 符合 |
| 系統選單最大化／還原不啟用視窗（D5） | `menu_command` 對 `SC_MAXIMIZE`/`SC_RESTORE` 改走 D3 路徑 | `win_frame` 末段 | 符合（前一輪 D5 問題已修正） |
| 選單已失效 → 不執行並提示 no-target | `select_menu` 驗證 token、id、`check`、重讀選單比對 | `menu_rejects_stale_disabled_missing_and_changed_commands`、`menu_checks_classification_and_revoke...` | 符合 |
| 無法操作的目標須提示（nonclient／menu 新文字、3 秒節流） | `keyboard.ts` 文字更新；`Reason::Menu`；`report` 節流 | `refused_drag_reports_only_once`、`system_menu_executes_once_and_empty_menu_reports`、前端測試 | 符合 |
| 協定 D6 | `Notice::MenuOpen`、`Input::Menu`、`parse` 拒絕非 u32 | `menu_wire_format`、`menu_only_accepts_unsigned_32_bit_ids_and_tokens` | 符合 |

## 非阻擋建議（不影響本次 PASS）

1. `crates/input/src/platform/menu.rs:112-118`：選單列上「沒有子選單、直接是命令」的頂層項目（或停用的頂層項目）會讀出空樹而回報 `menu`（「這個選單無法遠端開啟」）。規格沒有涵蓋這個情況；之後可考慮直接以 `WM_COMMAND` 執行頂層命令，或另給提示。
2. `crates/input/src/platform/mod.rs:106-108`：`showCmd == SW_SHOWMAXIMIZED` 時直接回 `Ok(())`，但呼叫端是依 `IsZoomed` 決定切換方向；兩者不一致時（極少見）會變成沒有動作也沒有提示。可改為同樣以 `IsZoomed` 判斷。
3. `crates/input/src/injector/scroll.rs:148-150`：游標離開箭頭／軌道後停止重送，回到原部位不會恢復（Windows 原生會恢復）。符合 design D4 的寫法，僅記錄差異。
4. Win32 整合測試在沙箱中 `GetCursorPos` 被拒（fixture 會記錄並略過游標比對），實體游標不變只能靠手動驗證確認（見下）。

## 待手動驗證

- [ ] **4.3** 單機雙開：依 `docs/manual-test/window-frame-control.md` 的 F1–F6、S1–S3、M1–M5、B1–B3、C1 逐項操作，記錄每項結果以及 Host 前景視窗、焦點、實體游標；在互動桌面重跑 `cargo test -p input --test win_frame|win_scroll|win_menu -- --nocapture`，確認沒有出現 `GetCursorPos denied`。
- [ ] **4.4** 雙機經公開信令：重做 4.3 的主要項目，Host 同時在另一個視窗打字，確認互不干擾，並記錄體感延遲。

兩項在 `tasks.md` 中都還沒勾選，也都附了待手動驗證的步驟，符合 AGENTS.md 規則 5。手動驗證完成並回填結果後，就可以封存。
