VERDICT: PASS

# 審查結論：add-cursor-presence（第 2 輪）

- 審查範圍：第 1 輪結論之後的 5 個修正 commit（`582a289`..`9f0531a`），並回頭確認第 1 輪逐條對照的結果沒有被這些修正破壞。對照 `proposal.md`、`design.md`、`specs/cursor-presence/spec.md`、`specs/screen-streaming/spec.md`、`tasks.md`，以及 Codex 摘要 `.agent-logs/add-cursor-presence/codex-round2.md`。
- 品質閘門：本次審查環境不允許執行 cargo／pnpm／openspec，改以 agent-loop 匯入 bundle 後跑的 `.agent-logs/add-cursor-presence/gates.log`（17:40）為準。fmt、clippy `-D warnings`、`cargo test --workspace` 全部通過，沒有任何失敗；前端 `tsc` + eslint + Vitest 41 項通過；Worker lint + 38 項通過。`openspec validate --strict` 只有 Codex 的自述，我沒有親自重跑。
- 工作目錄中 `crates/input/tests/platform/mod.rs` 的修改只是 LF/CRLF 換行差異（`git diff` 沒有內容變動），不影響結論。

## 第 1 輪問題的處理結果

| 項目 | 結果 | 依據 |
|---|---|---|
| F1 觀看模式送 `presence` 與 screen-streaming 主規格衝突 | **已修正** | `specs/screen-streaming/spec.md:20-29` 新增 MODIFIED「Guest 顯示遠端畫面」。標題與主規格 `openspec/specs/screen-streaming/spec.md:38` 完全一致，兩個 scenario 原文保留。限制改成「MUST NOT 傳送滑鼠按鍵、滾輪、移動或鍵盤等會被注入的輸入」，並註明 `presence` 例外，且 Host MUST NOT 注入它。封存後兩份主規格不會再衝突。 |
| F2 授權拖曳進入黑邊後不再送 `move` | **已修正** | `apps/desktop/src/pointer.ts:78` 在 `pressed.size > 0 && controlling()` 時改用貼邊座標。`button()`（`pointer.ts:59,73`）在黑邊放開時先送 `button` 再 `hide()`。`pointer.test.ts`「captured drag follows the image edge…」照第 1 輪建議的順序驗證：按下 → 移入黑邊 → 只送貼邊的 `move`（`y: 0`），沒有 `hidden` → 放開後送 `button`，之後才送 `hidden`。`design.md` D2 與 cursor-presence 規格同步寫明這個行為，「移出畫面」scenario 限定為「未拖曳時」，彼此一致。 |
| S1 第二次 Connect 會用到舊的 `show_peer_cursor` 快照 | **已修正** | `apps/desktop/src-tauri/src/main.rs:230-234` 抽出 `show_peer_cursor()`，優先讀 `control.show_peer_cursor()`。`Worker::attach`（`main.rs:276`）和 UI 發布都改用它。`control.rs` 測試補上設定後的回讀斷言。 |
| S2 視窗隱藏時要立即送 `hidden` | **已補測試** | `visibilitychange` 監聽原本就有（`pointer.ts:105`）。新增的測試確認：隱藏時立即送 `presence hidden`，還在等 rAF 的移動被取消，之後的 `blur` 也不會重複送。 |
| S3 指示筆靜止 5 秒就隱藏的體感 | **已列入手動驗證** | `docs/manual-test/cursor-presence.md` C3 新增「指著按鈕超過 5 秒」的體感紀錄欄，C4 新增黑邊拖曳步驟。`docs/testing-guide.md` 補上拖曳貼邊的使用說明。 |

## 逐條對照（本輪有變動的部分）

| Requirement / Scenario | 實作 | 測試 | 結果 |
|---|---|---|---|
| cursor-presence「Host 螢幕顯示 Guest 游標」：授權拖曳進入黑邊時貼邊持續送移動，在黑邊放開後才隱藏 | `pointer.ts:78`、`pointer.ts:59-73` | `pointer.test.ts` 新增的拖曳測試，以及既有的「released in the letterbox ends at the image edge」 | 符合 |
| 「移出畫面」（未拖曳時） | `pointer.ts:79,83,104-105` | 既有的黑邊／`pointerleave` 測試，加上新增的 `visibilitychange` 測試 | 符合 |
| 「指示筆」，以及 screen-streaming「唯讀」（觀看模式只送 `presence`） | `pointer.ts:35,56,87`。`button` 和 `wheel` 在未授權時直接返回；Host 端 `presence` 不進注入器（第 1 輪已確認，本輪沒有改動） | `guest.test.ts`「viewers point without injecting…」、`control.rs` 的 `viewing_presence_never_enters_injector…` | 符合 |
| 「Host 可關閉顯示、保存、沿用」 | `main.rs:230-234,276` | `control.rs` 的設定回讀斷言 | 符合 |

第 1 輪逐條對照中的其他項目（疊加視窗不干擾、點擊穿透、藍色 Host 游標、Host 游標隱藏條件、會話結束時清理、影像不含游標、規則 7）本輪沒有動到相關程式碼，維持「符合」。

## 建議（不影響結論）

- N1 `pointer.ts:78`：如果 Host 在 Guest 拖曳中途收回控制，下一次 `pointermove` 會因為 `controlling()` 為 false 而改成觀看模式的行為（黑邊就送 `hidden`）。Host 端的按鍵釋放依賴既有的 revoke 流程。這和規格沒有衝突，手動驗證 C4 時可以順便試一次「拖曳中收回控制」。
- N2 封存前請在可以執行 CLI 的環境重跑一次 `openspec validate add-cursor-presence --strict`，確認 MODIFIED「Guest 顯示遠端畫面」能正確合併進主規格。

## 待手動驗證

以下項目依規則不算 FAIL。tasks.md 保持未勾選，步驟與結果表見 `docs/manual-test/cursor-presence.md`：

- **1.2** 在互動桌面分別用前後兩版 `grab` 擷取 WGC 與 DXGI，比對 `GetCursorPos` 附近 32×32 像素，確認新版沒有游標圖示。沙箱中 WGC 回報 `0x80070424`、DXGI 回報 `0x80070005`，目前還沒有 PNG（`.agent-logs/add-cursor-presence/grab-before.exe` 是舊版擷取程式，可直接拿來比對）。
- **4.1** 單機雙開，逐項測 C1–C11：觀看模式指示筆且沒有任何輸入；授權拖曳，包括本輪新增的拖入黑邊貼邊移動與放開後隱藏；點擊穿透；Guest 影像沒有橘色箭頭也沒有燒入的游標；藍色箭頭；開關；中斷；100%／150% 縮放下的位置誤差 ≤ 2 實體像素；指示筆靜止 5 秒隱藏的體感（S3）。
- **4.2** 兩台電腦經公開信令重做主要項目，記錄 Host 端延遲中位數（區網 ≤ 100 ms）；若有第二螢幕，測試藍色箭頭隱藏（C8）。

## 下一步

自動化可驗證的範圍已全部符合規格。完成 1.2、4.1、4.2 的手動驗證並勾選後，即可執行 `/openspec-archive-change add-cursor-presence`。
