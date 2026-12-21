VERDICT: PASS

# add-host-audio 審查結論（第 2 輪）

- 審查範圍：`main...change/add-host-audio`，第 1 輪已 PASS 的內容（0e2d260 → ae78105）不再逐條重審，本輪重點是新增的 6.1、6.2（9fc3e73 → aa29615）
- 對照依據：`specs/audio-sharing/spec.md`、`design.md` D2、`tasks.md` 6.1／6.2 的驗證條件、Codex 摘要 `.agent-logs/add-host-audio/codex-round5.md`
- 任務進度：12/14 完成；5.2、5.3 屬於 [手動驗證]，已依規則保留未勾選並附上步驟，不算 FAIL
- 審查日期：2026-12-21

## 品質閘門（本次重跑）

| 項目 | 結果 |
|---|---|
| `cargo fmt --all -- --check` | 通過 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通過 |
| `cargo test --workspace --no-fail-fast` | 全部通過，沒有失敗或略過 |
| `pnpm -C apps/desktop lint && test` | 6.1、6.2 沒有改到前端，審查者未重跑；採用 Codex 回報的結果：lint 通過、50 項測試通過 |
| Worker | 本 change 未修改，略過 |

## 6.1 恢復後時間戳連續：符合

- 做法：選擇「重啟時補足空白」這條路。`AudioClock`（`crates/transport/src/stream.rs` 的 `AudioClock::write`）存在 `Host` 裡，所以跨管線重建時仍會保留。每次寫入前，如果單調時鐘比預期的下一個時間戳晚 ≥ 20 ms，就先寫一個空 payload 的 `Sample`，duration 設為落後的時間長度。
- 我對照了 webrtc-rs 原始碼，確認這個做法成立：
  - `webrtc-0.14.0/src/track/track_local/track_local_static_sample.rs:136-141`：`write_sample` 一律呼叫 `packetizer.packetize(&sample.data, samples)`
  - `rtp-0.14.0/src/codecs/opus/mod.rs:14`：payload 為空時不產生任何封包
  - `rtp-0.14.0/src/packetizer/mod.rs:135`：無論是否產生封包，timestamp 都會 `wrapping_add(samples)`

  結論：空 Opus 樣本只會推進 RTP 時間戳，不送封包，也不消耗序號。單次空白上限是 86400 秒，避免 u32 溢位。
- ICE 中斷恢復時也成立：`restart_ice(&mut Host)` 沿用同一個 `Host`，所以 `AudioClock` 跟著保留（`apps/desktop/src-tauri/src/main.rs:225`）。
- 關閉期間 Guest 不會收到非靜音音訊：關閉時 drop 管線，擷取和傳送都停止，期間沒有任何 RTP。
- 測試：`audio_track_clock_survives_toggle_and_ice_restart` 用真實的 `OpusPayloader` 封包器加假時鐘，模擬暫停 3 秒、5 秒後恢復，檢查每個封包的時間戳和實際經過時間相差 ≤ 40 ms，並確認空白樣本不產生封包（共 9 個封包、11 個樣本）。這符合任務要求的驗證條件。
- 我另外檢查是否會在正常執行中累積時間戳漂移，結果不會：
  - 擷取端落後 ≥ 20 ms 時，`run_audio` 會把 `deadline` 重設為現在，不會連發補幀。
  - writer 卡住時，`try_send` 的通道容量只有 2，所以時間戳最多領先實際時間 40 ms，而且不會累積。

## 6.2 傳送暫時失敗不讓聲音永久停止：符合

- `write_audio`（`crates/transport/src/stream.rs`）：寫入失敗時記錄 `failed_since`，任何一次成功就重設；連續失敗超過 1 秒才送出 `AudioNotice::SendFailed` 並結束。writer 結束後，擷取執行緒會因 `tx.is_closed()` 一起停止。
- 「可用」的判定改成第一次寫入成功之後才回報 `Available`；擷取期間補靜音時回報 `Unavailable`，而且這段期間的成功寫入不算恢復。
- `Sharing::update`（`apps/desktop/src-tauri/src/audio.rs`）：收到 `SendFailed` 時 drop 管線，並在 250 ms 後回傳 `None`。`bridge` 每輪迴圈開頭都會呼叫 `sync`，所以會在 2 秒內重建，不需要使用者切換開關。重試的期限存在 `retry_at`，即使 `tokio::select!` 被其他分支搶先也不會遺失；在重試期間關閉開關會清掉 `retry_at`，不會再重建。
- Host 文字：`audio_unavailable` 只在 `AudioState::Unavailable` 時為 true（`main.rs:267`）。傳送失敗期間 `state` 是 `None`，所以不會顯示「無法擷取這台電腦的聲音」。
- 測試涵蓋任務要求的四個條件：
  - `audio_send_failures_require_over_one_continuous_second`：單次失敗不發通知、成功會重設計時、連續失敗超過 1 秒回報 `SendFailed`、新管線第一次成功前不回報 `On`
  - `send_failure_restarts_without_capture_warning`、`disabling_during_retry_prevents_restart`：自動重建流程，以及重試期間關閉開關的情況
  - `audio_clock_and_recovery`：擷取失敗仍回報 `Unavailable`

## 待手動驗證

- **5.2 單機雙開**：依 `docs/manual-test/audio-sharing.md` 的 A1–A11 執行，項目包括：
  - 預設值與保存
  - 同意視窗的聲音告知
  - 僅觀看時也聽得到聲音
  - 排除 RemoteCollab 自己的提示音
  - Guest 靜音期間仍持續送封包
  - 開關停止與恢復 ≤ 1 秒
  - 全螢幕音量 40% 與靜音在重連後沿用
  - 自動播放受阻時的處理
  - 切換或拔除播放裝置後 ≤ 3 秒恢復
  - 沒有播放裝置時每 10 秒重試
  - 中斷後不殘留音訊
- **5.3 雙機經公開信令**：
  - 重做 A2–A11
  - 用手機錄影量測區網聲音延遲（≤ 300 ms）與影音落差（≤ 200 ms）
  - 斷 Wi-Fi 15 秒後確認聲音恢復
  - 與 v1.0.0 互換 Host／Guest 角色，確認相容性
- 手動驗證時請特別觀察 6.1 的實際效果：A6（關閉再開啟分享）和 5.3 斷網恢復後，Guest 端不應出現延遲持續偏高或長時間破音。

## 非阻擋問題（建議之後處理，不影響本次 PASS）

1. `crates/transport/src/stream.rs`（`AudioPipeline::spawn` 內 `run_audio` 的錯誤分支）：`AudioEncoder::new` 或 `encode` 失敗時改成回報 `SendFailed`。如果編碼器持續失敗，`Sharing` 會每 250 ms 重新開啟 WASAPI 並重建管線，形成無限迴圈，而且 Host 不會看到任何提示。Opus 是靜態連結，實際上幾乎不會發生。建議把編碼失敗當成 `Unavailable`，或對連續重建加上退避（例如逐次加倍，上限 10 秒）。
2. `crates/transport/src/stream.rs` `AudioClock::write`：如果 track 尚未綁定，或所有 binding 都暫停，`write_sample` 會提早回傳 `Ok`，不推進封包器，但 `AudioClock` 已經前進，兩者會不同步。目前程式不會讓 binding 暫停，所以只是潛在風險，在註解中寫明這個前提即可。
3. 第 1 輪非阻擋問題 3（`platform/audio.rs:179` 沒有預設端點時不嘗試程序迴路）與問題 4（4 聲道輸入把第 3 聲道當成中置聲道下混）仍未處理。這兩項本來就不在 tasks 範圍內，維持 nit。
