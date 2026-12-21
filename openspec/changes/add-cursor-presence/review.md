VERDICT: FAIL

# 審查結論：add-cursor-presence（第 1 輪）

- 審查範圍：`main...change/add-cursor-presence`（`13af955`..`efa8b63`，共 10 個 commit），對照 `proposal.md`、`design.md`、`specs/cursor-presence/spec.md`、`specs/screen-streaming/spec.md`、`tasks.md`。
- 品質閘門：本次審查環境不允許執行 cargo／pnpm，改以 agent-loop 留下的紀錄為準（`.agent-logs/add-cursor-presence/gate-3.3.log.*`）：fmt、clippy `-D warnings`、`cargo test --workspace`、前端 lint + 39 項測試、Worker lint + 38 項測試全部通過。
- 工作目錄中的 `crates/input/tests/platform/mod.rs` 只有 LF/CRLF 換行差異，沒有內容改動，不影響結論。

## 必須修正（FAIL 原因）

### F1 規格自相矛盾：觀看模式送 `presence` 違反 screen-streaming 主規格「未獲允許時 MUST NOT 傳送任何輸入」

- 位置：`openspec/changes/add-cursor-presence/specs/screen-streaming/spec.md`（缺少一條 MODIFIED requirement）；對應實作在 `apps/desktop/src/guest.ts` 的 `syncInput()`（觀看模式也安裝 `capturePointer` 並在 input 通道送 `presence`）。
- 原因：主規格 `openspec/specs/screen-streaming/spec.md:39`「Guest 顯示遠端畫面」寫明「未獲允許時 MUST NOT 傳送任何輸入給 Host」。本變更的 `cursor-presence` 規格要求觀看模式也要在 input 通道送出 `presence`，但 delta 只修改了「Host 擷取主螢幕」，沒有修改這一條。實作照 cursor-presence 規格做，本身沒有錯，可是封存後兩份主規格會互相衝突（這是提案階段漏寫的）。
- 建議修法：在 `specs/screen-streaming/spec.md` 新增 `MODIFIED Requirements` →「Guest 顯示遠端畫面」，完整保留原文與兩個 scenario，再把限制改成「未獲允許時 MUST NOT 傳送滑鼠按鍵、滾輪、移動或鍵盤等會被注入的輸入；`cursor-presence` 定義的游標位置訊息（`presence`）除外，Host MUST NOT 把它注入任何視窗」。依 AGENTS.md 規則 2，這個修改可以直接做在 change 內，並在 commit 訊息說明。

### F2 回歸：取得控制後拖曳進入黑邊時不再送出貼邊的 `move`

- 位置：`apps/desktop/src/pointer.ts:77-79`
- 原因：原本按住按鍵拖曳時，`pointermove` 使用 `position(video, event, pressed.size > 0)`，游標進入黑邊會被夾到影像邊緣並繼續送 `move`。現在一律用 `position(video, event)`，進入黑邊就呼叫 `hide()` 送 `presence hidden`，同時停止送 `move`。結果是拖曳選取、拖曳標題列或捲軸滑塊時，只要 Guest 游標滑進黑邊，Host 端的拖曳就停在最後一個影像內的點，直到放開才跳到邊緣。主規格 guest-input 要求「從按下到放開之間的移動 MUST 持續送給按下時的那個視窗」，本變更的 tasks／design 也沒有要求改變這個行為。原本的測試只驗證「放開」的位置，所以沒有抓到。
- 建議修法：`pressed.size > 0` 且 `controlling()` 時沿用 `position(video, event, true)` 的貼邊座標，繼續合併送 `move`，等放開時位置在影像外再 `hide()`（`button()` 已經這樣處理）。在 `pointer.test.ts` 補一個情境：按下 → 移到黑邊 → 斷言送出貼邊的 `move`、沒有送出 `presence hidden` → 放開後才送出 `hidden`。

## 建議（不影響結論）

- S1 `apps/desktop/src-tauri/src/main.rs:275`：`Worker::attach` 傳入的是 `begin()`（`main.rs:47`）讀取的 `settings.show_peer_cursor` 快照。`set_peer_cursor` 只寫入磁碟並更新目前的 `Ingress`，沒有更新 bridge 裡的 `settings`。如果同一個 bridge 內發生第二次 `Notice::Connect`，會回到舊值。目前看起來每個會話只會 Connect 一次，風險低。可以改成 attach 時優先使用 `control.show_peer_cursor()`，或在指令裡同步更新。
- S2 `apps/desktop/src/pointer.ts:79`：「Guest 視窗隱藏時送 hidden」只在下一次 `pointermove` 檢查 `document.hidden`，主要依賴 `window` 的 `blur`（`pointer.ts:104`）。最小化通常會觸發 blur，但建議補一個 `visibilitychange` 監聽，比較保險。
- S3 Guest 端只在移動時送 `presence`，所以觀看模式下 Guest 游標靜止超過 5 秒，Host 端就會隱藏。這符合規格（5 秒無更新即隱藏），但指示筆情境可能不直覺，手動驗證 C3 時請順便記錄體感。

## 逐條對照

| Requirement / Scenario | 實作 | 測試 | 結果 |
|---|---|---|---|
| Host 螢幕顯示 Guest 游標（橘色、名稱 24 字截斷、DPI、5 秒逾時） | `crates/input/src/platform/overlay.rs`、`overlay/paint.rs` | `unicode_label_and_dpi_scaled_pixels`、`movement_coalesces_and_hidden_cancels_queued_positions` | 符合；2 px 誤差與 100 ms 延遲待手動驗證 |
| 指示筆（未授權不注入） | `control.rs` 的 `receiver()`：`Presence` 不進注入 FIFO，未授權時其他輸入也不送 | `viewing_presence_never_enters_injector_and_visibility_is_independent` | 符合（規格衝突見 F1） |
| 操作時同步顯示 | `move`／`button`／`wheel` 座標複製給疊加執行緒 | 同上 | 符合 |
| 移出畫面 | `pointer.ts` 的黑邊／`pointerleave`／`blur` 送 `hidden` | `guest.test.ts`「viewers point without injecting…」 | 符合（拖曳中的副作用見 F2） |
| 不干擾：穿透、不啟用、不進工作列、擷取排除（失敗時不顯示） | `WS_EX_LAYERED|TRANSPARENT|TOOLWINDOW|NOACTIVATE|TOPMOST`、`WDA_EXCLUDEFROMCAPTURE` 並回讀確認，失敗就丟棄視窗 | `overlay_is_excluded_and_does_not_activate` | 符合；Guest 影像中確實看不到疊加需手動驗證 |
| Guest 點擊不被自己擋住 | `platform/mod.rs` 的 `window_at` → `below_overlay` | `win_mouse::guest_can_click_through_own_overlay` | 符合 |
| Guest 畫面區分 Host 游標（藍色、黑邊換算、全螢幕、`pointer-events:none`） | `hostCursor.ts`、`fullscreen.ts` 呼叫 `layout` | `guest.test.ts`「Host cursor follows contained video…」 | 符合 |
| Host 游標移到其他螢幕／隱藏 | `host_cursor.rs`：`CURSOR_SHOWING`、主螢幕範圍判斷、2 秒補送、中斷暫停 | `only_changes_and_two_second_refreshes`、`hide_outside_primary_…` | 符合；雙螢幕待手動驗證 |
| Host 可關閉顯示、保存、沿用 | `config.rs` 的 `show_peer_cursor`（預設 true）、`set_peer_cursor` 指令、`app.ts` 開關 | `legacy_config_shows_peer_cursor_by_default`、`app.test.ts` | 符合（見 S1） |
| 會話結束／P2P 中斷時立即消失 | `Control::disconnect`、`Worker::suspend`、`Drop` 關閉疊加；Guest 端 `close`／ICE 斷線時 `hide()` | 後端與前端測試均有涵蓋 | 符合 |
| screen-streaming：影像不含游標 | `wgc.rs` 的 `SetIsCursorCaptureEnabled(false)`；`duplication.rs` 移除 `Pointer` 合成 | 自動化只到編譯與單元測試 | 程式碼符合；截圖比對待手動驗證 |
| AGENTS 規則 7（unsafe 集中、附 SAFETY） | 新增的 unsafe 都在 `platform` 模組、範例的 `mod platform` 或測試中，皆附 `// SAFETY:` | — | 符合 |

## 待手動驗證

以下項目依規則不算 FAIL，tasks.md 保持未勾選，步驟與結果表見 `docs/manual-test/cursor-presence.md`：

- **1.2** 在互動桌面分別用前後兩版 `grab` 擷取 WGC 與 DXGI，比對 `GetCursorPos` 附近 32×32 像素，確認新版沒有游標圖示。沙箱中 WGC 回報 `0x80070424`、DXGI 回報 `0x80070005`，因此還沒有 PNG。
- **4.1** 單機雙開，逐項測 C1–C11：觀看模式指示筆且無輸入、授權拖曳、點擊穿透、Guest 影像沒有橘色箭頭也沒有燒入的游標、藍色箭頭、開關、中斷，以及 100%／150% 縮放下的位置誤差。
- **4.2** 兩台電腦經公開信令重做主要項目，記錄 Host 端延遲中位數（區網 ≤ 100 ms）；若有第二螢幕，測試藍色箭頭隱藏（C8）。

## 下一步

修正 F1（只改 change 內的 spec delta）與 F2（`pointer.ts` 加上對應測試）後再審。手動驗證項目可以和修正同時進行。
