## Why

目前 Guest 只看得到 Host 的畫面、聽不到 Host 電腦的聲音。一起看影片、聽提示音、確認程式有沒有發出聲音時，Guest 都得靠 Host 口頭轉述。v1.0.0 漏掉了這一塊，下一版（v1.1.0）補上。

## What Changes

- Host 擷取「這台電腦正在播放的聲音」（系統聲音，排除 RemoteCollab 自己），以 Opus 編碼，和畫面走同一條加密 P2P 連線送給 Guest。只做 Host → Guest 單向；不做麥克風與語音通話。
- Host 介面新增「分享電腦聲音」開關，**預設開啟**，設定會保存；關掉後 1 秒內停止傳送。Host 的同意視窗會寫明「對方會聽到這台電腦播放的聲音」。
- Guest 連線後自動播放 Host 的聲音；Guest 工具列新增喇叭按鈕（靜音／音量），保存在本機。被瀏覽器自動播放政策擋下時，改為提示「點一下開啟聲音」。
- 聲音擷取失敗（例如 Host 沒有音訊裝置）不影響畫面與操作，雙方各自顯示原因。
- 相容性：v1.0.0 的 Guest 連新版 Host 時照常看畫面、只是沒有聲音；新版 Guest 連 v1.0.0 的 Host 時顯示「對方未分享聲音」。

## Capabilities

### New Capabilities
- `audio-sharing`: Host 電腦聲音的擷取、傳送、開關，以及 Guest 端的播放、靜音與音量。

### Modified Capabilities
（無。同意視窗的告知文字列在 `audio-sharing` 的需求裡，不改動 `session-pairing` 既有需求。）

## Impact

- `crates/capture`：新增 `platform/audio.rs`（WASAPI 迴路擷取，含 `unsafe` 與 `// SAFETY:`）與 Opus 編碼包裝；新增 Opus 編碼依賴（靜態連結，不需隨程式附 DLL；建置需 CMake，本機已有）。
- `crates/transport`：註冊 Opus、新增第二個 sendonly 音訊 transceiver、音訊管線、`audio` 控制通知。
- `crates/core/src/config.rs`：新增 `share_audio`（預設 `true`）。
- `apps/desktop`：Host 開關與同意視窗文字、Guest 的 `<audio>` 播放、喇叭按鈕與音量。
- 頻寬約增加 100 kbps；CPU 增加一個 20 ms 週期的編碼執行緒。
- 文件：`docs/testing-guide.md`、`README.md`、新增 `docs/manual-test/audio-sharing.md`。
