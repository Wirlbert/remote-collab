# cursor-presence Specification

## Purpose

讓 Host 與 Guest 都能在自己的畫面上看到對方的游標，並以顏色與名稱標籤和自己的游標區分；對方游標的顯示不得干擾任何一方的輸入、焦點或傳送的影像。

## Requirements

### Requirement: Host 螢幕顯示 Guest 游標
連線期間，Guest 的游標在遠端畫面的影像範圍內移動時，Host SHALL 在 Host 主螢幕上對應位置顯示 Guest 游標：橘色箭頭，旁邊附 Guest 連線時填寫的名稱標籤（超過 24 個字元時截斷並加「…」）。位置 MUST 依 Host 主螢幕實際解析度換算，誤差不超過 2 個實體像素；Guest 移動後 Host 端更新的延遲在區域網路下 MUST 不超過 100 ms（中位數）。不論 Host 是否已授權操作，Guest 游標都 MUST 顯示；未授權時 MUST NOT 對任何視窗注入輸入。已授權的拖曳進入黑邊時，Guest MUST 以最接近的影像邊緣座標持續送出移動，若在黑邊放開則於放開後通知 Host 隱藏游標。未拖曳時移出影像範圍、離開 Guest 視窗、或超過 5 秒沒有更新時，Host 端 MUST 隱藏它。

#### Scenario: 指示筆
- **WHEN** Host 尚未開啟「允許對方操作」，Guest 把游標移到遠端畫面上某個按鈕上
- **THEN** Host 螢幕上該按鈕處出現帶 Guest 名稱的橘色箭頭，該按鈕沒有收到任何輸入

#### Scenario: 操作時同步顯示
- **WHEN** Host 已允許操作，Guest 在 Host 記事本上拖曳選取文字
- **THEN** Host 看到橘色箭頭隨選取範圍移動，Host 自己的游標沒有移動

#### Scenario: 移出畫面
- **WHEN** Guest 未拖曳時把游標移到 Guest 視窗的黑邊或視窗外
- **THEN** Host 螢幕上的 Guest 游標消失，移回影像範圍後重新出現

### Requirement: Guest 游標不干擾 Host
Host 端顯示的 Guest 游標 MUST NOT 攔截 Host 或 Guest 的滑鼠點擊（點擊會落到下方的視窗）、MUST NOT 成為前景視窗或取得鍵盤焦點、MUST NOT 出現在工作列或 Alt+Tab 清單、MUST NOT 被擷取進傳給 Guest 的畫面。Guest 的點擊落在 Guest 游標所在位置時，注入 MUST 送到游標下方的視窗，而非被視為「RemoteCollab 自己的視窗」而拒絕。

#### Scenario: Host 點擊穿透
- **WHEN** Guest 游標停在 Host 的某個按鈕上，Host 用自己的滑鼠點擊同一個按鈕
- **THEN** 按鈕被觸發，Host 的前景視窗變為該按鈕所在的視窗

#### Scenario: Guest 點擊不被自己擋住
- **WHEN** Host 已允許操作，Guest 點擊 Host 記事本
- **THEN** 記事本收到點擊，Guest 沒有看到「無法操作遠端協作程式本身」

#### Scenario: 不出現在傳給 Guest 的畫面
- **WHEN** Guest 在遠端畫面上移動游標
- **THEN** Guest 收到的影像中沒有橘色箭頭與名稱標籤

### Requirement: Guest 畫面區分 Host 游標
Host 的游標在被分享的主螢幕內且為顯示狀態時，Guest SHALL 在遠端畫面上對應位置畫出藍色箭頭，旁邊附 Host 名稱標籤（截斷規則同上），位置依影像實際顯示範圍（扣除黑邊）換算，全螢幕時亦同。Host 游標移到其他螢幕、被隱藏或會話中斷時，Guest MUST 隱藏它。Guest 自己的游標 MUST 維持 Guest 系統的樣式，不加標籤。Host 游標的圖示 MUST NOT 攔截 Guest 的滑鼠事件。

#### Scenario: 雙游標一眼可辨
- **WHEN** Host 移動自己的滑鼠，Guest 同時在遠端畫面上移動自己的游標
- **THEN** Guest 畫面上同時看到一個帶 Host 名稱的藍色箭頭（跟著 Host 移動）和 Guest 自己的系統游標，影像中沒有第三個游標

#### Scenario: Host 游標移到其他螢幕
- **WHEN** Host 有兩個螢幕，Host 把滑鼠移到非分享的螢幕
- **THEN** Guest 畫面上的藍色箭頭消失，移回主螢幕後重新出現

#### Scenario: 點擊不被 Host 游標擋住
- **WHEN** Host 已允許操作，Host 游標停在某個按鈕上，Guest 點擊同一位置
- **THEN** Guest 的點擊照常送出

### Requirement: Host 可關閉對方游標顯示
Host 介面 SHALL 提供「顯示對方游標」開關，預設開啟，設定 MUST 保存並在下次啟動時沿用。關閉時 Host 螢幕上 MUST NOT 顯示 Guest 游標，但 Guest 的操作與 Guest 畫面上的 Host 游標不受影響。會話結束、P2P 中斷或 Guest 離開時，Host 螢幕上的 Guest 游標 MUST 立即消失。

#### Scenario: 關閉顯示
- **WHEN** Host 關閉「顯示對方游標」，Guest 繼續移動與點擊
- **THEN** Host 螢幕上沒有橘色箭頭，Guest 的點擊仍照常注入

#### Scenario: 會話結束
- **WHEN** Guest 游標顯示在 Host 螢幕上時，Guest 按下「中斷」
- **THEN** Host 螢幕上的 Guest 游標立即消失
