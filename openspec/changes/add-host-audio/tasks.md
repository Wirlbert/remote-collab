# Tasks

## 1. 擷取與編碼（`crates/capture`）

- [x] 1.1 `platform/audio.rs` 依 design D1、D2：程序迴路擷取（排除自己的程序樹、要求 48 kHz 立體聲 f32）、失敗時退回端點迴路擷取（下混／重新取樣、預設裝置變更時重開）、兩者皆失敗回報不可用並每 10 秒重試；對外提供安全的 20 ms 音框來源；`unsafe` 集中且附 `// SAFETY:`；驗證：`cargo test -p capture audio` 新增測試——重新取樣與下混的純函式（44.1 kHz、單聲道、5.1 聲道輸入）、補零與積壓丟棄（假時鐘）；互動測試（無播放裝置時自動略過並印出原因）開啟擷取 300 ms 至少取得 14 個 20 ms 音框；另一互動測試在本程序以 WASAPI 播放 1 kHz 正弦波，確認程序迴路擷取到的音框能量低於門檻（證明有排除自己）
- [x] 1.2 `audio_encoder.rs` 依 design D3：靜態連結的 Opus 編碼器包裝（48 kHz、立體聲、96 kbps、FEC）；驗證：`cargo test -p capture audio_encoder` 將 1 秒 1 kHz 正弦波編碼成 50 個封包、全部非空且 ≤ 400 bytes，用 Opus 解碼器還原後與原訊號的頻率峰值相同；靜音音框編碼結果 ≤ 10 bytes；`cargo build --release -p desktop` 後確認輸出目錄沒有新增需要隨附的 DLL（記錄在 commit 訊息）

## 2. 傳輸（`crates/transport`）

- [x] 2.1 依 design D4 註冊 Opus 並新增 sendonly 音訊 transceiver（PT 111、stream id `desktop`）；驗證：擴充 `h264_sendonly_offer` 測試，Offer 依序含 `m=video`（H.264 sendonly）、`m=audio`（`opus/48000/2`、`useinbandfec=1`、sendonly）與 datachannel；ICE restart 後的 Offer 仍含相同的音訊 m-line
- [x] 2.2 `stream.rs` 新增 `AudioPipeline`：以 20 ms 節拍從音框來源取資料、編碼、寫入音訊軌；drop 後 1 秒內結束；擷取不可用與恢復以通知回報；驗證：以假音框來源與假時鐘的測試——2 秒內寫出 100 個 `duration = 20 ms` 的樣本、來源暫停時仍以靜音音框維持節拍、drop 後 1 秒內執行緒結束、來源回報不可用時送出對應通知且不 panic
- [x] 2.3 control 通道新增 `audio` 通知（design D5）；驗證：序列化測試涵蓋 `on`／`off`／`unavailable`；確認既有 Guest 解析路徑對未知 `t` 不會中斷會話（補一個測試）

## 3. Host 端（`crates/core`、`apps/desktop/src-tauri`、Host 介面）

- [x] 3.1 `config.rs` 新增 `share_audio`（預設 `true`，舊設定檔缺欄位為 `true`）與設定頁開關；驗證：`cargo test -p core config::` 新增缺欄位與保存往返測試；`settings.test.ts` 測試開關讀寫
- [x] 3.2 Host 串接（design D4、D5、D6）：連線後依 `share_audio` 啟動或不啟動 `AudioPipeline`、連線中切換開關 1 秒內停止／恢復並送 `audio` 通知、擷取失敗顯示「無法擷取這台電腦的聲音」、會話結束與中斷時停止；Host 控制區開關與說明文字；同意視窗在開關開啟時多一行聲音告知；驗證：`cargo test -p desktop` 測試開關切換時管線啟停與通知順序、擷取失敗不影響視訊管線；`app.test.ts` 測試控制區開關呼叫對應 Tauri 指令、同意視窗依設定顯示或隱藏聲音告知、失敗提示

## 4. Guest 端

- [x] 4.1 `guest.ts` 依 design D7：音訊軌接到獨立的 `<audio>`、`play()` 被拒時進入「點一下開啟聲音」狀態、連線結束時清空；驗證：`guest.test.ts` 新增——收到 `kind: "audio"` 的軌設定到 `<audio>` 而 `<video>` 不變、`play()` 拒絕後按鈕狀態與點擊後重試、中斷時 `srcObject` 清空
- [x] 4.2 喇叭按鈕（靜音、音量 0–100%、`localStorage` 保存、全螢幕浮出工具列可用）與依 `audio` 通知／缺少音訊 m-line 顯示的狀態文字（design D5）；驗證：Vitest 測試靜音與音量保存後新會話沿用、`localStorage` 內容損壞時用預設值、`off`／`unavailable`／舊版 Host（3 秒內無通知且 SDP 無 `m=audio`）各自的文字與停用狀態

## 5. 文件與驗證

- [x] 5.1 更新 `docs/testing-guide.md`（聲音分享的開關、Guest 靜音與音量、同機測試請 Guest 靜音或戴耳機以免回授、雙方版本相容性）、`README.md`，新增 `docs/manual-test/audio-sharing.md`（5.2、5.3 的步驟與結果表）；驗證：文件涵蓋本變更每個規格情境的手動步驟
- [ ] 5.2 [手動驗證] 單機雙開（Guest 戴耳機或只看音量表）：Host 播放影片 Guest 聽得到；RemoteCollab 自己的提示音不被分享；Host 關閉開關 1 秒內無聲、再開恢復；Guest 靜音、音量 40% 重新連線後沿用；同意視窗的聲音告知；拔掉或切換播放裝置後 3 秒內恢復（待手動驗證：依 docs/manual-test/audio-sharing.md 的 A1–A11 單機雙開，記錄同意提示、聲音排除、開關與切換裝置耗時、音量保存及失敗恢復）
- [ ] 5.3 [手動驗證] 雙機經公開信令：重做 5.2 主要項目；以手機錄影量測聲音延遲（目標 ≤ 300 ms）與影音落差（目標 ≤ 200 ms）；斷 Wi-Fi 15 秒恢復後聲音繼續；新版 Guest 連 v1.0.0 Host 顯示「對方未分享聲音」、v1.0.0 Guest 連新版 Host 畫面正常（待手動驗證：依 docs/manual-test/audio-sharing.md 第 5.3 節雙機配對，錄影量測區網延遲與影音落差，斷 Wi-Fi 15 秒後確認恢復，與 v1.0.0 互換角色測試）

## 6. 審查後修正（第 1 輪非阻擋問題）

- [x] 6.1 恢復後時間戳連續（design D2）：`apps/desktop/src-tauri/src/audio.rs` 關閉後再開啟分享、或 ICE 中斷恢復時，重建的 `AudioPipeline` 繼續寫同一條音訊軌，暫停期間的實際時間沒有反映在 RTP 時間戳上。修正為重啟時讓時間戳補上暫停期間的長度（例如記錄上次寫入的單調時間，重啟後第一個樣本以 `Sample::prev_dropped_packets` 或等效方式補足空白），或改成會話期間管線持續以靜音音框維持節拍、關閉分享只改送靜音而不停止；二擇一並在 commit 訊息說明；驗證：以假音軌（記錄每個樣本的 duration 與 prev_dropped_packets）與假時鐘測試——分享關閉 3 秒後再開啟，恢復後的累計時間戳與真實經過時間差 ≤ 40 ms；ICE 中斷 5 秒後恢復同樣成立；關閉期間 Guest 不會收到非靜音音訊
- [ ] 6.2 傳送暫時失敗不讓聲音永久停止（`crates/transport/src/stream.rs:194`）：`write_sample` 失敗時不立即結束管線與回報 `Unavailable`；連續失敗超過 1 秒才停止並回報新的 `AudioNotice::SendFailed`（或等效），`Sharing` 偵測到管線結束後於 2 秒內自動重建，不需使用者切換開關；Host 只在「擷取」失敗時顯示「無法擷取這台電腦的聲音」，傳送失敗不顯示該文字；驗證：以會失敗的假音軌測試——偶發單次失敗後管線持續且不送任何通知；連續失敗 1 秒後回報 `SendFailed`、`Sharing` 2 秒內重建新管線並在成功寫入後回報 `On`；擷取失敗仍回報 `Unavailable`
