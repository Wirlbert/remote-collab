# Spec Delta：session-pairing

## MODIFIED Requirements

### Requirement: 任一方可隨時中斷
Host 與 Guest SHALL 都能隨時中斷會話。中斷後 Host MUST 立即停止畫面擷取與傳送。已連線後，P2P 連線中斷且 30 秒內未恢復 MUST 視為會話結束；只有信令連線中斷而 P2P 連線正常時 MUST NOT 視為會話結束。

#### Scenario: Host 中斷
- **WHEN** Host 在已連線狀態按下「中斷」
- **THEN** Host 立即停止傳送畫面，Guest 在 2 秒內顯示「對方已中斷連線」

#### Scenario: Guest 中斷
- **WHEN** Guest 按下「中斷」或關閉視窗
- **THEN** Host 停止擷取畫面並顯示「對方已中斷連線」，回到可重新分享的狀態

#### Scenario: 網路中斷
- **WHEN** 已連線後任一方網路斷線超過 30 秒
- **THEN** 雙方顯示「網路中斷」，Host 停止擷取畫面

#### Scenario: 對方程式異常結束
- **WHEN** 已連線後一方的程式被強制結束，沒有送出中斷通知
- **THEN** 另一方在 40 秒內顯示「網路中斷」並結束會話
