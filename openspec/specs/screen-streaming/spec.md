# screen-streaming Specification

## Purpose

在已建立的會話中，把 Host 的螢幕畫面以低延遲即時串流到 Guest 並正確顯示，作為後續共同操作的視覺基礎。

## Requirements

### Requirement: Host 擷取主螢幕
會話進入「已連線」後，Host SHALL 擷取主螢幕的完整畫面並持續傳送；擷取的影像 MUST NOT 包含滑鼠游標，Host 游標改由 `cursor-presence` 另外送出並在 Guest 端呈現。會話結束時 MUST 停止擷取。擷取期間 Host UI MUST 顯示「正在分享畫面」的明顯提示。

#### Scenario: 連線後開始分享
- **WHEN** 會話進入「已連線」
- **THEN** Guest 在 3 秒內看到 Host 主螢幕的畫面，Host 顯示「正在分享畫面」提示

#### Scenario: 會話結束停止擷取
- **WHEN** 會話因任何原因結束
- **THEN** Host 停止擷取，「正在分享畫面」提示消失

#### Scenario: 影像不含游標
- **WHEN** Host 把滑鼠停在主螢幕中央不動
- **THEN** Guest 收到的影像在該處沒有游標圖示（Guest 看到的是另外畫出的藍色箭頭）

### Requirement: 畫面品質與延遲
串流 SHALL 以至少 30 FPS、解析度上限 1920×1080（超過時等比縮小）傳送。在區域網路下，端對端延遲（Host 畫面變化到 Guest 顯示）MUST 在 150 ms 以內（中位數）。

#### Scenario: 區域網路延遲
- **WHEN** 雙方在同一區域網路，Host 畫面上執行毫秒時鐘
- **THEN** 比對雙方畫面，延遲中位數不超過 150 ms，畫面更新率不低於 30 FPS

#### Scenario: 高解析度螢幕
- **WHEN** Host 主螢幕為 2560×1440
- **THEN** Guest 收到等比縮小為 1920×1080 的畫面，內容完整無裁切

### Requirement: 編碼器自動退路
Host SHALL 優先使用硬體 H.264 編碼；硬體編碼器不可用或初始化失敗時，MUST 自動改用軟體編碼並繼續串流，不得讓會話失敗。目前使用的編碼方式 MUST 顯示在 Host 的連線資訊中。

#### Scenario: 無硬體編碼器
- **WHEN** Host 電腦沒有可用的硬體 H.264 編碼器
- **THEN** 串流仍正常開始，Host 連線資訊顯示「軟體編碼」

### Requirement: Guest 顯示遠端畫面
Guest SHALL 在視窗中即時顯示遠端畫面並保持原始長寬比（多餘區域留黑邊），視窗縮放時畫面隨之縮放。Guest 端只有在 Host 開啟「允許對方操作」時才能送出滑鼠或鍵盤輸入；未獲允許時 MUST NOT 傳送滑鼠按鍵、滾輪、移動或鍵盤等會被注入的輸入給 Host。觀看模式仍可傳送 `cursor-presence` 定義的游標位置或隱藏訊息（`presence`），Host MUST NOT 將 `presence` 注入任何視窗。

#### Scenario: 視窗縮放
- **WHEN** Guest 調整視窗大小為與遠端畫面不同的長寬比
- **THEN** 畫面等比縮放並置中，不變形

#### Scenario: 唯讀
- **WHEN** Host 尚未允許操作，Guest 在遠端畫面上點擊或打字
- **THEN** Host 端沒有任何輸入發生

### Requirement: 畫面中斷後恢復
封包遺失造成畫面損壞時，Guest SHALL 要求新的關鍵影格，Host MUST 在收到要求後 1 秒內送出，使畫面恢復正常。

#### Scenario: 模擬封包遺失
- **WHEN** 網路短暫遺失 5% 封包持續 3 秒後恢復
- **THEN** Guest 畫面在網路恢復後 2 秒內回到無破圖狀態
