# Spec Delta：guest-input

## ADDED Requirements

### Requirement: 移動與調整視窗大小
Guest 按住標題列拖曳時，Host SHALL 讓該視窗跟著移動；按住視窗邊框或角落拖曳時，Host SHALL 依拖曳方向調整視窗大小。移動與調整大小期間，Host 的實體游標、前景視窗與鍵盤焦點 MUST 保持不變，被移動的視窗 MUST NOT 被帶到前景。視窗大小 MUST 遵守該視窗自己的最小與最大尺寸。放開滑鼠時，視窗標題列至少要有 40 個實體像素留在 Host 主螢幕內，超出時 MUST 移回到符合這個條件的最近位置。已最大化的視窗拖曳標題列時 MUST NOT 移動。

#### Scenario: 拖曳標題列移動視窗
- **WHEN** Guest 在 Host 記事本的標題列按住左鍵，往右下拖曳 200 像素後放開
- **THEN** 記事本往右下移動約 200 像素，記事本沒有被帶到前景，Host 的游標沒有移動

#### Scenario: 拖曳角落調整大小
- **WHEN** Guest 在某視窗右下角按住左鍵往內拖曳到比該視窗最小尺寸更小
- **THEN** 視窗縮小到它的最小尺寸後就不再縮小，Host 的前景視窗不變

#### Scenario: 拖出螢幕
- **WHEN** Guest 把視窗的標題列拖到 Host 主螢幕上緣之外再放開
- **THEN** 視窗被移回，標題列至少有 40 像素在螢幕內

### Requirement: 最大化與還原
Guest 點擊標題列上的最大化按鈕或雙擊標題列時，Host SHALL 切換該視窗的最大化與還原狀態，且 MUST NOT 把該視窗帶到前景。點擊最小化與關閉按鈕的行為維持不變。

#### Scenario: 最大化按鈕
- **WHEN** Guest 點擊一個一般大小視窗的最大化按鈕
- **THEN** 該視窗最大化，Host 的前景視窗不變

#### Scenario: 雙擊標題列還原
- **WHEN** Guest 雙擊一個已最大化視窗的標題列
- **THEN** 該視窗還原為原本大小

### Requirement: 捲軸操作
Guest 點擊視窗標準捲軸的箭頭時，內容 SHALL 捲動一行，按住超過 0.4 秒後 MUST 持續捲動直到放開；點擊捲軸軌道時內容 SHALL 往該方向捲動一頁，按住時持續捲動；拖曳捲軸滑塊時內容 SHALL 跟著捲到滑塊對應的位置。這些操作 MUST NOT 移動 Host 的游標或改變前景視窗。

#### Scenario: 點擊捲軸箭頭
- **WHEN** Guest 點擊一個多行文字框垂直捲軸的向下箭頭一次
- **THEN** 內容往下捲動一行

#### Scenario: 拖曳滑塊
- **WHEN** Guest 把多行文字框的捲軸滑塊從最上方拖到中間
- **THEN** 內容捲動到大約一半的位置，放開後停在該處

#### Scenario: 按住軌道
- **WHEN** Guest 在滑塊下方的軌道按住 2 秒
- **THEN** 內容持續往下一頁一頁捲動，放開後停止

### Requirement: 選單列與系統選單
Guest 點擊視窗選單列上的項目時，Host SHALL 讀出該選單的內容（文字、分隔線、停用、勾選、子選單）送給 Guest，Guest MUST 在遠端畫面上對應的位置顯示下拉選單，並可用滑鼠或方向鍵、Enter、Esc 操作。Guest 選定項目後，Host MUST 對該視窗執行該項目的命令，且 MUST NOT 在 Host 端開出真正的選單、MUST NOT 把該視窗帶到前景。Guest 點擊視窗左上角圖示時 SHALL 以同樣方式顯示系統選單，但 MUST 隱藏「移動」與「大小」兩項。停用的項目 MUST 無法選取；選單顯示後若該視窗已關閉或選單已改變，選取 MUST NOT 執行任何命令並提示 Guest。

#### Scenario: 用選單列存檔
- **WHEN** Guest 點擊傳統程式選單列的「檔案」，在 Guest 畫面上出現的下拉選單中選「儲存」
- **THEN** Host 上該程式執行儲存，Host 端沒有出現下拉選單，前景視窗不變

#### Scenario: 取消選單
- **WHEN** Guest 開啟下拉選單後按 Esc 或點擊選單外的地方
- **THEN** 選單關閉，Host 端沒有執行任何命令

#### Scenario: 系統選單
- **WHEN** Guest 點擊某視窗標題列左上角的圖示
- **THEN** Guest 顯示含「還原」「最小化」「最大化」「關閉」等項目的系統選單，沒有「移動」與「大小」

#### Scenario: 選單已失效
- **WHEN** Guest 開啟某視窗的下拉選單後，該視窗在 Host 端被關閉，Guest 才選取項目
- **THEN** 不執行任何命令，Guest 顯示「請先點擊要輸入的視窗」

## MODIFIED Requirements

### Requirement: 無法操作的目標須提示
Host SHALL 偵測下列無法以視窗注入操作的情況並通知 Guest，MUST NOT 默默丟棄輸入：目標視窗的權限高於 RemoteCollab（例如以系統管理員執行）、UWP/WinUI 3 視窗、選單列或系統選單讀不出任何可顯示的項目、視窗拒絕移動或調整大小、目標視窗已關閉。Guest MUST 顯示可理解的原因，同一原因在 3 秒內最多提示一次。

#### Scenario: 系統管理員視窗
- **WHEN** Guest 點擊一個以系統管理員權限執行的視窗，而 RemoteCollab 不是
- **THEN** Guest 顯示「此視窗以較高權限執行，無法遠端操作」，該視窗沒有收到輸入

#### Scenario: 拖曳標題列
- **WHEN** Guest 拖曳一個拒絕改變位置的視窗的標題列（套用新位置後視窗矩形沒有改變）
- **THEN** 視窗不動，Host 游標不動，Guest 顯示「這個視窗不允許遠端移動或調整大小」

#### Scenario: 讀不出內容的選單
- **WHEN** Guest 點擊一個選單項目全部由程式自行繪製、沒有可讀文字的選單列
- **THEN** 不顯示下拉選單，Guest 顯示「這個選單無法遠端開啟，請改用鍵盤操作」

#### Scenario: 關閉按鈕
- **WHEN** Guest 點擊某個一般視窗標題列上的關閉按鈕
- **THEN** 該視窗收到關閉要求
