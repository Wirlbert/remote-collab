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
