VERDICT: PASS

# 審查結論：add-guest-fullscreen-shortcuts（第 1 輪）

- 審查範圍：`7d87627..9173c4e`（任務 1.1–4.1，共 9 個 commit），對照 `proposal.md`、`design.md`、`specs/guest-input/spec.md`、`tasks.md`。
- 結果：9/11 項任務完成。4.2、4.3 是手動驗證項目，依規則保留未勾選，不算 FAIL。

## 品質閘門

| 項目 | 結果 |
|---|---|
| `cargo fmt --all -- --check` | 通過（審查者重跑） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通過（審查者重跑） |
| `cargo test --workspace` | 全部通過（審查者重跑，含 `win_combo`、`win_windows`、`forbidden_apis`） |
| `pnpm -C apps/desktop lint && test` | 審查環境沒有執行權限，未重跑；採用 Codex 紀錄（lint 通過、36 項測試通過）。測試內容已逐項閱讀，見下表 |
| `openspec validate --strict` | 未重跑（權限不足）；採用 Codex 紀錄 |

## Requirement / Scenario 對照

### Guest 全螢幕觀看（ADDED）

| Scenario | 實作 | 測試 |
|---|---|---|
| 進入與離開全螢幕 | `fullscreen.ts`：capture 階段攔下 F11（`preventDefault` + `stopImmediatePropagation`），呼叫 `set_fullscreen`；`keyboard.ts` 對 F11 直接 return，不送出；`main.rs` 新增 `set_fullscreen` 指令 | `guest.test.ts` "F11 stays local…"：驗證 `set_fullscreen(true/false)` 的呼叫與 `input.send` 未被呼叫 |
| 全螢幕中操作 | `.fullscreen video` 用 `object-fit: contain` 佔滿視窗，座標換算沿用 `pointer.ts` | 同一測試：800×600 與 1920×1080 兩種版面下，同一相對位置換算出相同座標 |
| 會話結束 | `app.ts` 呼叫 `screen.connected(sharing)`，未分享時執行 `set(false)` | 同一測試：`Ended`/`PeerLeft` 後呼叫 `set_fullscreen(false)`，並顯示「對方已中斷連線」 |
| 上緣浮出列（6 px、2 秒隱藏） | `pointermove` 判斷 `clientY < 6`，`hideSoon` 為 2000 ms | 測試涵蓋 6/5 px 邊界與 1999/2000 ms |
| 失去原生全螢幕時同步 | `on_window_event` 在 Resized/Focused 時送出 `window://fullscreen`，前端 `ui.fullscreen` 同步 | `ui.fullscreen(false)` 的分支有測試 |

### 系統按鍵工具列（ADDED）

| Scenario | 實作 | 測試 |
|---|---|---|
| 切換視窗 | `window_list.rs` 的 `EnumWindows` 篩選條件：可見、未 cloak、無 owner、非工具視窗、有標題、與主螢幕相交（最小化視窗用 `rcNormalPosition` 判斷）；`list_windows` 經 `check`（含 `block_own_process`）過濾，最多 50 項、標題最長 128 字；`raise_window` 驗證 token/id/分類 → 最小化的先 `Restore`（`SW_SHOWNOACTIVATE`）並再次檢查 `IsIconic` → `SetWindowPos(HWND_TOP, NOMOVE\|NOSIZE\|NOACTIVATE\|NOOWNERZORDER)` → `release_keys`，再設為鍵盤目標 | 單元測試 `window_snapshot_rechecks_target_and_restores_before_raising`（舊 token、超出範圍的 id、高權限、先還原再提升、放開原目標按住的鍵、收回控制後 token 失效）；`win_windows`：跨行程的兩個視窗中提升較下層者，z-order 改變、`snapshot()`（前景與游標）不變、本行程視窗被排除；最小化視窗還原時沒有 `WM_ACTIVATE` |
| 送出 F11 | 工具列送 `key F11` 的按下與放開 | `guest.test.ts`：送出內容正確，全螢幕狀態不變 |
| 不提供 Win 鍵 | 說明文字「Win 與 Ctrl+Alt+Del 會影響對方整個桌面，因此不提供。」，沒有對應按鈕 | 測試檢查說明文字 |
| Alt+F4 / Alt+Space 按鈕 | 送 `combo` 並帶 `alt:true`；Host 端分別處理為 `SC_CLOSE` 與系統選單（錨點在 `root` 左上角） | 單元測試與 `win_combo` |
| 全螢幕時放進浮出列、失去控制時隱藏 | `#system-keys` 放在 `#fullscreen-bar` 內；`syncInput` 依控制權切換 `hidden` | 測試涵蓋 |

### 鍵盤與文字輸入（MODIFIED）

- F11 不送出、F1–F10 與 F12 送 `key`：`keyboard.ts` 的 `fn` 判斷加上 F11 排除。✔
- 取得控制時不觸發本機預設行為：所有含 Ctrl/Alt 的組合、F1–F12、單獨 Alt 一律 `preventDefault`。`keyboard.test.ts` 驗證 F5、單獨 Alt、Ctrl+S；`guest.test.ts` 驗證未取得控制時 Ctrl+S 不送出、也不 `preventDefault`。✔
- 原有中文組字、編輯鍵、Host 焦點獨立：行為不變，既有測試仍通過。✔

### 常用編輯快捷鍵（MODIFIED）

| Scenario | 實作 | 測試 |
|---|---|---|
| 複製貼上 | 只有不含 Alt、不含 Shift 的 Ctrl+C/X/V/A/Z 才走 `shortcut`，其餘行為不變 | `keyboard.test.ts`：Ctrl+C 走 `shortcut`；Ctrl+Shift+C 走 `combo` |
| 選單快捷鍵 | `combo.rs`：讀取 `GetMenu(root)` 的選單樹（頂層選單列不送 `WM_INITMENUPOPUP`，子選單照送）；`normalize` 為純函式；只收錄可用的葉節點；每個 `root` 快取 2 秒；命中時送 `WM_COMMAND`，不回 `combo.unverified` | `menu_shortcut_spelling`（涵蓋 tasks 要求的 6 種寫法，另含 Strg 與非法寫法）；`combo_routes_to_root…`（停用項目落到直接送鍵、2 秒快取）；`win_combo`：背景視窗收到 `WM_COMMAND 100`，前景與游標不變 |
| Alt+F4 | 送 `WM_SYSCOMMAND SC_CLOSE` 給 `root` | 單元測試與 `win_combo` |
| 無法確認的快捷鍵 | `keyboard::combo` 依序送修飾鍵按下 → 主鍵按下 → 主鍵放開 → 修飾鍵放開；含 Alt 時用 `WM_SYSKEY*` 並設 bit 29；送出失敗也會嘗試全部放開；之後回 `combo.unverified` | `win_combo` 驗證 Ctrl+K 與 Alt+K 的訊息順序和 bit 29；Guest 端「同一組合鍵 10 秒提示一次、點擊後重設」有測試 |

### 協定（design D2、D4）

`combo` 白名單、ctrl 與 alt 皆為假時以 `Reject::Code` 拒絕、`windows`/`window.raise` 的合法與非法樣本、兩種通知的序列化格式，都有 `protocol::tests` 覆蓋。`control.rs` 的 `forward_feedback` 把 `Windows` 與 `ComboUnverified` 送進 control 通道（有測試）；`notice_failure_event` 對這兩種通知不觸發 IceFailed。✔

## 設計變更

- D4：最小化視窗原本設計為直接張貼 `SC_RESTORE`，Codex 改為沿用既有的 `SystemCommand::Restore`（`SW_SHOWNOACTIVATE`），以避免非同步還原時搶走焦點。已寫入 `design.md`，commit `885c5c0` 也有說明，符合共同規則 2。認可。

## 非阻擋觀察（建議在手動驗證時留意，不需要現在修）

1. `crates/input/src/injector/windows.rs:38-44` 與 `crates/input/src/platform/mod.rs:368-377`：如果視窗是從「最大化」狀態被最小化，`SW_SHOWNOACTIVATE` 還原後若回到最大化，`Restore` 路徑會因 `is_zoomed` 回傳 `Nonclient`，`raise_window` 就會以 `no-target` 失敗。建議在 4.2 的 G5 加測「最大化 → 最小化 → 切換視窗」；若確實失敗，改成還原後只檢查 `!IsIconic`，不要求非最大化。
2. `apps/desktop/src/keyboard.ts:50-55`：`targetChanged()` 會清空 `lastCombo`，所以「送出未確認的組合鍵後立刻點擊」時，晚到的 `combo.unverified` 會被丟棄。影響極小，符合 D5「以點擊重設」的近似做法。
3. 單機雙開時，Guest 自己的 RemoteCollab 是另一個行程，會出現在「切換視窗」清單中。正式雙機情境不受影響；`docs/manual-test` 的 G5 已寫明「不含 Host 的 RemoteCollab」，與實作一致。
4. Ctrl+Alt 組合（含 AltGr）在第 3 層全部用 `WM_SYSKEY*` 送出。符合 D3 文字，但與 Windows 實際行為（Ctrl 按住時送 `WM_KEY*`）略有差異。目前屬盡力而為的範圍，可留待日後調整。

## 待手動驗證

- [ ] **4.2 [手動驗證] 單機雙開**：依 `docs/manual-test/guest-fullscreen-shortcuts.md` 的 G1–G10 與 G7 逐鍵結果表操作（F11 進出全螢幕與浮出列、全螢幕中點擊與打字、Notepad++／7-Zip 選單快捷鍵 Ctrl+S／Ctrl+O、Alt+F4、Edge 與 VS Code 的 Ctrl+T／Ctrl+Shift+T／Ctrl+S 是否生效與是否提示、工具列「切換視窗」「送出 F11」「Alt+Space」），並確認 Host 前景與焦點不變。另建議加測觀察 1。
- [ ] **4.3 [手動驗證] 雙機公開信令**：兩台電腦配對後重做 4.2 的主要項目，Host 同時在另一個視窗持續打字，記錄是否漏字、串到對方視窗或焦點跳走。

兩項完成並填好紀錄表後，即可執行 `/openspec-archive-change add-guest-fullscreen-shortcuts`（須在 `add-window-frame-control` 封存之後）。
