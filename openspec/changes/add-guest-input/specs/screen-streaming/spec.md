# Spec Delta

## MODIFIED Requirements

### Requirement: Guest 顯示遠端畫面
Guest SHALL 在視窗中即時顯示遠端畫面並保持原始長寬比（多餘區域留黑邊），視窗縮放時畫面隨之縮放。Guest 端只有在 Host 開啟「允許對方操作」時才能送出滑鼠或鍵盤輸入；未獲允許時 MUST NOT 傳送任何輸入給 Host。

#### Scenario: 視窗縮放
- **WHEN** Guest 調整視窗大小為與遠端畫面不同的長寬比
- **THEN** 畫面等比縮放並置中，不變形

#### Scenario: 唯讀
- **WHEN** Host 尚未允許操作，Guest 在遠端畫面上點擊或打字
- **THEN** Host 端沒有任何輸入發生
