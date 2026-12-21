# Spec Delta：screen-streaming

## MODIFIED Requirements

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

### Requirement: Guest 顯示遠端畫面
Guest SHALL 在視窗中即時顯示遠端畫面並保持原始長寬比（多餘區域留黑邊），視窗縮放時畫面隨之縮放。Guest 端只有在 Host 開啟「允許對方操作」時才能送出滑鼠或鍵盤輸入；未獲允許時 MUST NOT 傳送滑鼠按鍵、滾輪、移動或鍵盤等會被注入的輸入給 Host。觀看模式仍可傳送 `cursor-presence` 定義的游標位置或隱藏訊息（`presence`），Host MUST NOT 將 `presence` 注入任何視窗。

#### Scenario: 視窗縮放
- **WHEN** Guest 調整視窗大小為與遠端畫面不同的長寬比
- **THEN** 畫面等比縮放並置中，不變形

#### Scenario: 唯讀
- **WHEN** Host 尚未允許操作，Guest 在遠端畫面上點擊或打字
- **THEN** Host 端沒有任何輸入發生
