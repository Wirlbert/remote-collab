## Context

- Host 端媒體由 Rust（webrtc-rs 0.14）送出：`crates/transport/src/lib.rs` 只註冊 H.264（PT 125），一個 sendonly 視訊 transceiver，`TrackLocalStaticSample` 的 stream id 為 `desktop`；`stream.rs` 的 `Pipeline` 以專用執行緒擷取與編碼，drop 時停止。
- Guest 端是 WebView2 裡的瀏覽器 `RTCPeerConnection`（`apps/desktop/src/guest.ts`）。`ontrack` 目前只接 `kind === "video"`，其他軌直接忽略；`<video>` 帶 `muted autoplay`（為了自動播放）。
- 因此 Guest 端的 Opus 解碼、抖動緩衝與播放都由瀏覽器負責，本變更在 Guest 端只需處理播放元素與 UI。
- 專案需求 Windows 10 21H2+，[程序迴路擷取](https://learn.microsoft.com/windows/win32/api/audioclientactivationparams/ne-audioclientactivationparams-process_loopback_mode) 要求 build 20348 以上，較舊組建需依 D1 退回端點模式。
- 舊版 Guest 遇到音訊軌會走 `ontrack` 的早退分支，天然相容。

## Goals / Non-Goals

**Goals：** Host 系統聲音單向送給 Guest；Host 可開關、Guest 可靜音與調音量；失敗不影響畫面與操作；與 v1.0.0 雙向相容。

**Non-Goals：** 麥克風、語音通話、回音消除；Guest → Host 的聲音；只分享單一程式的聲音；嚴格的影音同步（只要求落差 ≤ 200 ms）。

## Decisions

### D1：擷取用「程序迴路擷取、排除自己」，失敗時退回端點迴路擷取
- 首選 `ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS{ ActivationType = PROCESS_LOOPBACK, TargetProcessId = 自己的 PID, ProcessLoopbackMode = EXCLUDE_TARGET_PROCESS_TREE })`。
  - 排除自己的程序樹，WebView2 子程序發出的聲音也一併排除。
  - 這種模式由呼叫端指定格式：直接要求 48 000 Hz、2 聲道、32-bit float，系統負責重新取樣與混音，不需自己做取樣率轉換。
  - 它擷取的是「所有程式（排除自己）送往播放的聲音」，與預設播放裝置無關，切換耳機時自然延續。
- 程序迴路擷取啟用失敗（例如舊版系統或驅動問題）時，退回對預設播放端點 `AUDCLNT_STREAMFLAGS_LOOPBACK` 擷取：
  - 以 `GetMixFormat` 取得格式，轉成 48 kHz 立體聲 f32（聲道下混或複製、線性內插重新取樣）。
  - 每 2 秒檢查預設播放端點 ID，變了就重開；讀取遇到 `AUDCLNT_E_DEVICE_INVALIDATED` 也重開。
  - 這條退路無法排除自己的聲音（可接受：Host 端 RemoteCollab 本身幾乎不出聲）。
- 兩條路都失敗 → 回報 `AudioNotice::Unavailable`，不重試到天荒地老：之後每 10 秒重試一次，成功則回報 `Available`。
- 所有 WASAPI/COM 呼叫集中在 `crates/capture/src/platform/audio.rs`，每個 `unsafe` 附 `// SAFETY:`；對外只暴露安全的 `AudioSource`（`next_frame(timeout) -> Option<[f32; 1920]>` 之類的 20 ms 音框介面）。
- 擷取執行緒以事件驅動（`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`）或 10 ms 輪詢皆可，由實作者選；需保證輸出為連續的 20 ms 音框（960 取樣 × 2 聲道）。

### D2：沒有聲音也送靜音音框，以真實時間為節拍
- WASAPI 迴路擷取在沒有任何播放時「不給封包」（或帶 `AUDCLNT_BUFFERFLAGS_SILENT`）。若跟著不送，`TrackLocalStaticSample` 的時間戳不前進，有聲音後 Guest 端抖動緩衝會錯亂。
- 管線以單調時鐘每 20 ms 產出一個音框：有擷取資料就用，不足的部分補零；累積超過 100 ms 的積壓就丟掉最舊的，避免延遲越積越大。
- Opus 對靜音音框的輸出只有數個位元組，頻寬可忽略。

### D3：Opus 編碼
- 依賴選用以 `audiopus_sys`（或其上的 `opus` crate）靜態編譯 libopus；建置需要 CMake（開發機已有），執行時不需額外 DLL。實作者若發現其他已維護、可在 MSVC 靜態建置的 crate 更合適，可替換，但需在 commit 訊息說明。
- 參數：48 kHz、立體聲、`Application::LowDelay`（或 `Audio` 搭配 20 ms 音框，二擇一，以延遲為優先）、位元率 96 kbps、開啟 in-band FEC、預期丟包率 5%。
- 包裝在 `crates/capture/src/audio_encoder.rs`（安全 Rust，不含 FFI），單元測試以解碼器驗證可還原。

### D4：傳輸：同一條 PeerConnection 加一條 sendonly 音訊 transceiver
- `MediaEngine` 另外註冊 `MIME_TYPE_OPUS`，clock rate 48 000、channels 2、fmtp `minptime=10;useinbandfec=1`、PT 111，`RTPCodecType::Audio`。
- 視訊 transceiver 照舊先加，音訊 transceiver 後加（m-line 順序：video、audio、datachannel），stream id 同為 `desktop`、track id `audio`。
- 不論 `share_audio` 是否開啟，**音訊 transceiver 一律存在**：開關只影響管線是否運作，避免連線中切換時重新協商。ICE restart 只換 ICE 參數，音訊軌自然延續。
- `stream.rs` 新增 `AudioPipeline`（與視訊 `Pipeline` 同樣 drop 即停，需在 1 秒內結束執行緒），每個音框以 `Sample { duration: 20 ms }` 寫入音訊軌。
- 關閉分享時直接 drop `AudioPipeline`：Guest 端軌道仍在但不再收到 RTP，靜默即可，不需 `replace_track`。

### D5：控制通知
- Host → Guest 在既有 control 通道新增 `{"t":"audio","state":"on"|"off"|"unavailable"}`。
  - 連線建立時送一次目前狀態；開關切換、擷取失敗或恢復時再送。
- Guest 端狀態決定喇叭按鈕的顯示：
  - `on`：可靜音／調音量。
  - `off`：「對方已關閉聲音分享」。
  - `unavailable`：「對方電腦的聲音無法分享」。
  - 連線完成後 3 秒內沒有收到 `audio` 通知、且遠端 SDP 沒有 `m=audio` → 「對方未分享聲音」（舊版 Host），按鈕停用。
- 舊版 Guest 收到未知的 `t` 會忽略（沿用既有 control 解析行為，實作時確認並補測試）。

### D6：Host 介面與設定
- `crates/core/src/config.rs` 新增 `share_audio: bool`，`#[serde(default = "true")]` 語意，舊檔缺欄位為 `true`。
- Host 連線後的控制區（「允許對方操作」「顯示對方游標」旁）新增「分享電腦聲音」開關，下方小字「對方會聽到這台電腦播放的所有聲音」。分享前也可在設定頁切換。
- 同意視窗在開關開啟時多一行「對方也會聽到這台電腦播放的聲音」。
- 擷取失敗時開關下方顯示「無法擷取這台電腦的聲音」，開關維持可切換。

### D7：Guest 播放
- 另建隱藏的 `<audio autoplay>` 元素接音訊軌（`new MediaStream([event.track])`），`<video>` 維持 `muted`，兩者互不影響。
- `audio.play()` 被拒（`NotAllowedError`）時，喇叭按鈕進入「點一下開啟聲音」狀態，點擊時再呼叫 `play()`。
- 音量以 `audio.volume`（0–1）、靜音以 `audio.muted` 控制；保存在 `localStorage`（key `remote-collab.audio`，內容 `{muted, volume}`），讀取失敗時用預設值。
- 喇叭按鈕放在 Guest 工具列；全螢幕時隨既有的上緣浮出工具列一起出現。
- 音訊軌的 `jitterBufferTarget` 不特別調整（讓瀏覽器自動管理，以聲音連續為優先）。

## Risks / Trade-offs

- **同機雙開會形成回授**：Guest 程序播放的聲音會被 Host 擷取再送回去。程序迴路只排除 Host 自己的程序樹，排除不了同機的 Guest 程序。→ 測試說明寫明同機測試時 Guest 先靜音或戴耳機；不額外處理。
- **隱私**：預設開啟會把通知音、通話聲一起分享。→ 同意視窗與開關說明文字明確告知，Host 隨時可關。
- **Opus 原生依賴增加建置需求（CMake）**：只影響開發與 CI 建置，不影響使用者。
- **程序迴路擷取的格式轉換由系統完成**，品質與延遲取決於系統混音器；量測不到 300 ms 目標時，再評估改走端點擷取。
- **影音不同步**：音訊與視訊分屬兩條 RTP 串流，瀏覽器以 RTCP SR 做 lip-sync；webrtc-rs 會送 SR，預期落差在目標內，手動驗證確認。

## Migration Plan

- 新版 Host + 舊版 Guest：舊 Guest 忽略音訊軌與 `audio` 通知，畫面與操作照常。
- 新版 Guest + 舊版 Host：無音訊 m-line，按鈕顯示「對方未分享聲音」。
- 信令伺服器不需變更。版本號於發佈時改為 v1.1.0（由 Claude 在迴圈外處理）。

## Open Questions

- 無。Opus crate 的最終選擇交由實作時以「MSVC 可靜態建置、仍在維護」為準。
