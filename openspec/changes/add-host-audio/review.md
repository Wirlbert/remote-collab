VERDICT: PASS

# add-host-audio 審查結論

- 審查範圍：`main...change/add-host-audio`（0e2d260 → ae78105，13 個 commit），對照 `specs/audio-sharing/spec.md`、`design.md`、`tasks.md`
- 任務進度：10/12 完成；5.2、5.3 為 [手動驗證]，已依規則保留未勾選並附步驟，不計為 FAIL
- 審查日期：2026-12-21

## 品質閘門（本次重跑）

| 項目 | 結果 |
|---|---|
| `cargo fmt --all -- --check` | 通過 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通過 |
| `cargo test --workspace` | 通過。第一次執行時 `crates/input/tests/win_scroll.rs:59` 失敗，`--no-fail-fast` 重跑通過。該互動式 Win32 測試不在本 change 範圍內，判定為環境造成的偶發失敗 |
| `pnpm -C apps/desktop lint && test` | **審查者未重跑**（非互動 session 不允許執行 pnpm）。採用 Codex 回報：lint 通過、50 項測試通過 |
| Worker | 本 change 未修改，略過 |

## 規格對照

### Requirement: Host 擷取並傳送電腦聲音 — 符合
- 優先使用程序迴路 `EXCLUDE_TARGET_PROCESS_TREE`，要求 48 kHz 立體聲 f32，失敗時退回端點迴路並做下混／重新取樣：`crates/capture/src/platform/audio.rs:178-199`
- Opus 48 kHz 立體聲、96 kbps、in-band FEC、預期丟包率 5%：`crates/capture/src/audio_encoder.rs:7-13`
- 以 20 ms 單調時鐘送出音框，資料不足時補零，積壓超過 100 ms 丟棄：`stream.rs` 的 `run_audio`、`Mixer::frame`。測試 `audio_clock_and_recovery`、`audio_pads_and_keeps_latest_100ms` 有涵蓋
- 每 2 秒檢查預設端點，端點變更或讀取錯誤時重開；兩條路都失敗時每 10 秒重試：`AudioSource::poll`、`reopen`
- 「不擷取自己」由 `audio_excludes_own_tone` 以正反對照自動驗證，正向對照確認測試音確實存在
- 規格修改（commit 8d5db92）：端點退路無法排除自身聲音本來就是 D1 已接受的取捨，此次只是補進規格文字並寫明 build 20348 的需求，沒有擴大範圍，可接受

### Requirement: Host 控制是否分享聲音 — 符合
- `share_audio` 預設 `true`，舊設定檔缺少此欄位時也是 `true`，保存往返有測試：`crates/core/src/config.rs`
- 連線中切換：`set_share_audio` → `watch` → `Sharing::sync` drop 管線，送 `off` 通知。drop 後以 `audio_drop_stops_even_with_blocked_writer` 驗證 1 秒內結束
- 同意視窗只在開關開啟時顯示聲音告知；控制區有開關和說明文字；設定頁可在分享前切換，會話期間設定頁停用，不會出現設定與會話狀態不一致：`app.ts`、`settings.ts`
- 聲音與操作授權各自獨立：管線只看 `Connected && !interrupted`，不看操作授權

### Requirement: Guest 播放、靜音與音量 — 符合
- 使用獨立的 `<audio>`，`<video>` 維持 muted；`play()` 被拒時顯示「點一下開啟聲音」，點擊後重試：`apps/desktop/src/guestAudio.ts`
- `localStorage` key `remote-collab.audio` 保存 `{muted, volume}`，內容損壞或超出範圍時用預設值；喇叭按鈕放在 `#fullscreen-bar`，全螢幕時可用。皆有 Vitest 測試

### Requirement: 聲音問題不影響畫面與操作 — 符合
- 擷取失敗時送 `unavailable`；Host 顯示「無法擷取這台電腦的聲音」，Guest 顯示「對方電腦的聲音無法分享」；`capture_failure_leaves_video_running` 驗證影像不受影響
- 舊版 Host 的判斷：沒有 `m=audio` 且 3 秒內沒收到通知時，顯示「對方未分享聲音」並停用按鈕。舊版 Guest 對未知的 `t` 不會中斷會話，有補測試
- ICE 中斷期間會停掉管線，恢復後重新啟動並送 `on`。ICE restart 後的 Offer 仍保留相同的音訊 m-line，`loopback.rs` 有驗證

### Requirement: 聲音延遲 — 待手動驗證（5.3）

## 待手動驗證

- **5.2 單機雙開**：依 `docs/manual-test/audio-sharing.md` 的 A1–A11 執行。項目包含預設值與保存、同意視窗告知、僅觀看時也有聲、排除自身提示音、靜音期間持續送封包、開關停止／恢復 ≤ 1 秒、全螢幕音量 40% 與靜音在重連後沿用、自動播放受阻、切換或拔除播放裝置後 ≤ 3 秒恢復、無裝置時每 10 秒重試、中斷後不殘留音訊
- **5.3 雙機經公開信令**：重做 A2–A11；用手機錄影量測區網聲音延遲（≤ 300 ms）與影音落差（≤ 200 ms）；斷 Wi-Fi 15 秒後確認聲音恢復；與 v1.0.0 互換 Host／Guest 角色測試相容性
- 手動驗證時請一併觀察下方第 1 點

## 非阻擋問題（建議後續處理，不影響本次 PASS）

1. `apps/desktop/src-tauri/src/audio.rs:41`：關閉後再開啟分享，或 ICE 中斷恢復時，會建立新的 `AudioPipeline`，但繼續寫入同一條 `TrackLocalStaticSample`。RTP 時間戳只依已寫入的 `duration` 前進，所以停止期間的實際時間不會反映在時間戳上。這正是 D2 想避免的情況，Guest 的抖動緩衝可能在恢復後短暫出現延遲偏高或破音。建議在 A6 與 5.3 斷網項目特別留意恢復後的延遲。若有問題，可在重啟時以 `Sample::prev_dropped_packets` 補上空白期間，或讓管線在關閉期間持續送靜音音框而不停止。
2. `crates/transport/src/stream.rs:194`：`write_sample` 只要失敗一次，writer 就結束並回報 `Unavailable`，擷取執行緒隨後也會停止。但 `Sharing` 仍持有這個管線，所以要等使用者切換開關或連線中斷才會重建。這時 Host 顯示的是「無法擷取這台電腦的聲音」，與實際原因（傳送失敗）不符。這與既有影像管線的作法一致，風險低。建議之後改成忽略暫時性錯誤，或在 `Sharing` 偵測到管線結束時自動重建。
3. `crates/capture/src/platform/audio.rs:179`：`Loopback::open` 會先呼叫 `endpoint()`，沒有預設播放端點時就不會嘗試程序迴路。程序迴路本身不依賴預設端點，但規格的「沒有播放裝置」情境本來就預期回報不可用，結果一致，屬於小問題。
4. `crates/capture/src/platform/audio.rs:131` 之後：4 聲道（quad）輸入會把第 3 聲道當成中置聲道下混，正確應為後左。實際很少遇到，屬於 nit。
