# audio-sharing Specification

## Purpose

定義 Host 電腦播放的聲音如何單向分享給 Guest：Host 端擷取（排除 RemoteCollab 自身聲音）、Opus 編碼並經既有 P2P 連線傳送，Host 可開關分享並在同意視窗告知，Guest 可靜音與調整音量；聲音問題不得影響畫面與操作，並規範延遲目標。

## Requirements

### Requirement: Host 擷取並傳送電腦聲音
Host 開啟「分享電腦聲音」且會話已連線時，系統 SHALL 擷取 Host 電腦正在播放的聲音，以 48 kHz 立體聲 Opus 編碼，經既有的加密 P2P 連線（DTLS-SRTP）送給 Guest。系統 MUST 優先使用程序迴路擷取並排除 RemoteCollab 自己的程序樹。僅在程序迴路無法啟用時，依 D1 退回預設端點擷取，此時無法排除本程式的聲音。沒有聲音播放時，系統 MUST 仍以固定 20 ms 間隔送出靜音音框，使接收端時間軸連續。Host 的預設播放裝置變更（例如插上耳機）後，系統 MUST 在 3 秒內繼續擷取新裝置的聲音，不需重新連線。

#### Scenario: Guest 聽到 Host 播放的影片聲音
- **WHEN** 會話已連線、Host 的「分享電腦聲音」為開啟，Host 在瀏覽器播放影片
- **THEN** Guest 聽到該影片的聲音

#### Scenario: 不擷取 RemoteCollab 自己的聲音
- **WHEN** 使用程序迴路擷取，RemoteCollab（Host 程序或其 WebView2 子程序）播放提示音
- **THEN** 該聲音不會出現在送給 Guest 的音訊中

#### Scenario: 沒有聲音時持續送出靜音
- **WHEN** Host 電腦沒有任何程式在播放聲音
- **THEN** 系統每 20 ms 仍送出一個靜音音框，之後有聲音時 Guest 立即聽到、不需重新協商

#### Scenario: 切換播放裝置
- **WHEN** 分享聲音期間，Host 把預設播放裝置從喇叭換成耳機
- **THEN** 3 秒內 Guest 繼續聽到 Host 的聲音，會話不中斷

### Requirement: Host 控制是否分享聲音
Host 介面 SHALL 提供「分享電腦聲音」開關，預設開啟，設定 MUST 保存並在下次啟動時沿用（舊設定檔缺少此欄位時視為開啟）。開關在分享前與連線中都可切換；連線中關閉時，系統 MUST 在 1 秒內停止傳送 Host 的聲音並通知 Guest。開關為開啟時，Host 的連線同意視窗 MUST 告知「對方會聽到這台電腦播放的聲音」。聲音分享與操作授權彼此獨立：Guest 僅能觀看時同樣會收到聲音。

#### Scenario: 預設開啟並保存
- **WHEN** 使用者第一次啟動程式，或設定檔是沒有此欄位的舊版
- **THEN** 「分享電腦聲音」為開啟；使用者關閉後重新啟動，開關仍為關閉

#### Scenario: 連線中關閉分享
- **WHEN** 會話已連線且正在分享聲音，Host 關閉「分享電腦聲音」
- **THEN** 1 秒內 Guest 不再聽到 Host 的聲音，Guest 的喇叭按鈕顯示「對方已關閉聲音分享」；Host 再次開啟後 Guest 恢復聽到聲音

#### Scenario: 同意視窗告知聲音分享
- **WHEN** 「分享電腦聲音」為開啟，Host 收到連線請求
- **THEN** 同意視窗除了既有內容，另寫明對方會聽到這台電腦播放的聲音；開關為關閉時不顯示這行

#### Scenario: 觀看模式也有聲音
- **WHEN** Host 尚未開啟「允許對方操作」
- **THEN** Guest 仍聽得到 Host 的聲音

### Requirement: Guest 播放、靜音與音量
Guest 收到 Host 的音訊後 SHALL 自動播放。Guest 介面 SHALL 提供喇叭按鈕，可切換靜音並調整音量（0–100%）；靜音與音量 MUST 保存在 Guest 本機，下次連線沿用，預設為不靜音、音量 100%。若自動播放被拒絕，喇叭按鈕 MUST 改為提示「點一下開啟聲音」，使用者點擊後開始播放。全螢幕觀看時，喇叭按鈕 MUST 可從浮出的工具列操作。

#### Scenario: 連線後自動播放
- **WHEN** Guest 與分享聲音的 Host 完成連線
- **THEN** Guest 不需任何操作就聽到 Host 的聲音

#### Scenario: 靜音與音量保存
- **WHEN** Guest 把音量調到 40% 並按下靜音，之後中斷再重新連線
- **THEN** 新的會話維持靜音、音量 40%；取消靜音後以 40% 播放

#### Scenario: 自動播放被擋下
- **WHEN** 播放 Host 音訊時 `play()` 被拒絕
- **THEN** 喇叭按鈕顯示「點一下開啟聲音」；Guest 點擊後開始播放，提示消失

### Requirement: 聲音問題不影響畫面與操作
聲音擷取、編碼或播放失敗時，系統 MUST NOT 結束會話，也 MUST NOT 影響畫面串流與輸入。Host 擷取失敗時 SHALL 顯示「無法擷取這台電腦的聲音」並通知 Guest；Guest 的喇叭按鈕 SHALL 顯示「對方電腦的聲音無法分享」。Host 為不支援聲音的舊版（SDP 中沒有音訊軌）時，Guest 的喇叭按鈕 SHALL 顯示「對方未分享聲音」。舊版 Guest 連到新版 Host 時，畫面與操作 MUST 照常運作。連線恢復（ICE restart）後，聲音 MUST 隨畫面一起恢復。

#### Scenario: Host 沒有音訊裝置
- **WHEN** Host 電腦沒有任何播放裝置，或擷取初始化失敗
- **THEN** 會話照常連線、畫面與操作正常；Host 顯示「無法擷取這台電腦的聲音」，Guest 喇叭按鈕顯示「對方電腦的聲音無法分享」

#### Scenario: 新版 Guest 連舊版 Host
- **WHEN** Host 的 Offer 沒有音訊 m-line
- **THEN** Guest 畫面與操作正常，喇叭按鈕顯示「對方未分享聲音」且為停用狀態

#### Scenario: 舊版 Guest 連新版 Host
- **WHEN** v1.0.0 的 Guest 連到分享聲音的新版 Host
- **THEN** Guest 照常看到畫面並可操作，只是沒有聲音

#### Scenario: 斷線恢復後聲音繼續
- **WHEN** 分享聲音期間 P2P 連線短暫中斷並在 30 秒內恢復
- **THEN** 恢復後 Guest 再次聽到 Host 的聲音，不需重新連線

### Requirement: 聲音延遲
在同一區域網路下，Host 播放聲音到 Guest 聽到的延遲 SHALL 不超過 300 ms，且聲音與畫面的落差 SHALL 不超過 200 ms（以手動量測驗證）。

#### Scenario: 區域網路延遲
- **WHEN** 雙方在同一區域網路，Host 播放帶有畫面閃爍與「嗶」聲同步的測試影片
- **THEN** Guest 端以手機錄影量得聲音延遲 ≤ 300 ms，聲音與畫面落差 ≤ 200 ms
