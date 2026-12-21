# guest-input Specification

## Purpose

讓 Guest 在 Host 授權後，以視窗層級注入操作 Host 電腦上的視窗，同時不影響 Host 自己的實體游標、前景視窗與鍵盤焦點，使雙方可以同時各做各的事。

## Requirements

### Requirement: Host 授權控制
Guest 能否操作 SHALL 由 Host 決定。每次連線開始時控制權 MUST 為關閉；Host 開啟「允許對方操作」後 Guest 才能送出輸入，Host 端 MUST 持續顯示目前是否允許操作。控制權狀態改變時，Guest MUST 在 1 秒內收到通知並更新畫面上的狀態。

#### Scenario: 預設不允許
- **WHEN** 連線剛建立，Host 尚未開啟「允許對方操作」
- **THEN** Guest 顯示「僅觀看」，在遠端畫面上點擊或打字，Host 端沒有任何輸入發生

#### Scenario: Host 開啟控制
- **WHEN** Host 開啟「允許對方操作」
- **THEN** Guest 在 1 秒內顯示「可以操作」，之後的點擊與打字會送到 Host

#### Scenario: 新連線重置
- **WHEN** 上一次連線中 Host 開啟過控制，之後結束並重新配對
- **THEN** 新連線的控制權為關閉

### Requirement: Host 收回控制
Host SHALL 能隨時收回控制：關閉開關、按全域快捷鍵 `Ctrl+Alt+F12`、或結束分享，三者都 MUST 立即生效。收回後 Host 端 MUST NOT 再注入任何來自 Guest 的輸入（包括已在傳輸中的輸入），且 Guest 正在按住的滑鼠按鍵與按鍵 MUST 補送放開，避免目標視窗卡在按下狀態。

#### Scenario: 拖曳中收回
- **WHEN** Guest 正按住左鍵拖曳選取文字，Host 按下 `Ctrl+Alt+F12`
- **THEN** 目標視窗收到左鍵放開，之後 Guest 的移動與點擊不再有作用，Guest 顯示「僅觀看」

#### Scenario: Host 視窗不在前景時收回
- **WHEN** RemoteCollab 視窗被最小化，Host 按下 `Ctrl+Alt+F12`
- **THEN** 控制權收回，且 Host 原本的前景視窗不變

### Requirement: 不影響 Host 的游標與焦點
注入 Guest 輸入時，Host 的實體游標位置、前景視窗與 Host 正在輸入的視窗的鍵盤焦點 MUST 保持不變；Host 自己的滑鼠與鍵盤操作 MUST 不受 Guest 輸入影響。

#### Scenario: 同時操作
- **WHEN** Host 在記事本 A 打字，同時 Guest 在畫面上另一個記事本 B 點擊並打字
- **THEN** Host 的文字只出現在 A、Guest 的文字只出現在 B，Host 的游標沒有移動，前景視窗仍是 A

#### Scenario: Guest 點擊背景視窗
- **WHEN** Guest 點擊一個不在前景的視窗
- **THEN** 該視窗收到點擊，但不會被帶到前景或搶走 Host 的鍵盤焦點

### Requirement: 滑鼠輸入
Guest 在遠端畫面上的移動、左/中/右鍵按下與放開、雙擊與滾輪 SHALL 送到 Host 畫面上同一位置最上層的視窗，座標 MUST 扣除 Guest 畫面的黑邊並依 Host 螢幕實際解析度換算，誤差不超過 2 個實體像素。從按下到放開之間的移動 MUST 持續送給按下時的那個視窗（拖曳），即使游標移出該視窗。

#### Scenario: 點擊按鈕
- **WHEN** Guest 點擊 Host 畫面上某個標準按鈕
- **THEN** 該按鈕被觸發

#### Scenario: 拖曳選取
- **WHEN** Guest 在文字編輯區按住左鍵拖曳
- **THEN** 文字被選取，拖曳到編輯區外時選取仍持續延伸

#### Scenario: 黑邊上的點擊
- **WHEN** Guest 視窗比例與 Host 螢幕不同，Guest 點在黑邊區域
- **THEN** 不送出任何輸入

#### Scenario: 滾輪
- **WHEN** Guest 在可捲動的清單上滾動滾輪
- **THEN** 清單捲動，方向與 Guest 滾動方向一致

### Requirement: 鍵盤與文字輸入
Guest 最後一次點擊的視窗 SHALL 成為 Guest 的鍵盤目標，獨立於 Host 的鍵盤焦點。Guest 輸入的可列印文字（含輸入法組字完成的中文）MUST 以文字原樣送達；方向鍵、Enter、Backspace、Delete、Tab、Esc、Home/End、PageUp/PageDown、F1–F10、F12 MUST 送達為對應按鍵；F11 保留給 Guest 全螢幕，MUST NOT 直接送出（改用工具列送出）。Guest 取得控制時，按鍵 MUST NOT 在 Guest 本機觸發瀏覽器或程式的預設行為（包括重新整理、列印、尋找、關閉分頁與 Alt 選單）。

#### Scenario: 輸入中文
- **WHEN** Guest 點擊 Host 的記事本後，用注音輸入法打「你好」並選字完成
- **THEN** 記事本出現「你好」，不出現注音符號或重複文字

#### Scenario: 編輯按鍵
- **WHEN** Guest 在已輸入文字的編輯區按 Backspace 與左方向鍵
- **THEN** 編輯區刪除一個字元並把插入點左移

#### Scenario: Host 焦點不受影響
- **WHEN** Guest 的鍵盤目標是視窗 B，Host 正在視窗 A 打字
- **THEN** Guest 的文字進入 B，Host 的文字進入 A

#### Scenario: 不觸發 Guest 本機預設行為
- **WHEN** Guest 取得控制後按 F5 與 `Ctrl+R`
- **THEN** Guest 的 RemoteCollab 畫面沒有重新整理，F5 與 `Ctrl+R` 送到 Host 的鍵盤目標

### Requirement: 常用編輯快捷鍵
Guest 按下 `Ctrl+C`、`Ctrl+X`、`Ctrl+V`、`Ctrl+A`、`Ctrl+Z` 時，若鍵盤目標是標準編輯控制項，Host SHALL 執行對應的複製、剪下、貼上、全選、復原；貼上使用 Host 的剪貼簿內容。其他含 `Ctrl` 或 `Alt` 的組合鍵 SHALL 送到 Guest 的鍵盤目標：`Alt+F4` MUST 對該視窗送出關閉要求；鍵盤目標所在視窗的傳統選單列上若有標示相同快捷鍵且可用的項目，MUST 執行該項目的命令；都不符合時才直接送出按鍵訊息，此時 Guest MUST 提示「這個快捷鍵可能沒有作用」，同一視窗的同一組合鍵 10 秒內最多提示一次。

#### Scenario: 複製貼上
- **WHEN** Guest 在 Host 的標準編輯框選取文字後按 `Ctrl+C`，再到另一個編輯框按 `Ctrl+V`
- **THEN** 文字被貼到第二個編輯框

#### Scenario: 選單快捷鍵
- **WHEN** Guest 的鍵盤目標是一個選單列有「儲存\tCtrl+S」項目的傳統程式，Guest 按 `Ctrl+S`
- **THEN** 該程式執行儲存，Guest 沒有看到「可能沒有作用」的提示

#### Scenario: Alt+F4
- **WHEN** Guest 的鍵盤目標是 Host 的某個一般視窗，Guest 按 `Alt+F4`
- **THEN** 該視窗收到關閉要求，Guest 自己的 RemoteCollab 視窗沒有關閉

#### Scenario: 無法確認的快捷鍵
- **WHEN** Guest 的鍵盤目標是瀏覽器，Guest 按 `Ctrl+Shift+T`
- **THEN** Host 對該視窗送出對應的按鍵訊息，Guest 顯示「這個快捷鍵可能沒有作用」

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

### Requirement: 禁止操作 RemoteCollab 自己的視窗
Host 端 MUST 拒絕把 Guest 輸入注入 RemoteCollab 程式自己的任何視窗（包括主視窗與同意對話框），並通知 Guest 原因，使 Guest 無法替 Host 允許連線、開啟控制或停止分享。

#### Scenario: Guest 點擊 Host 的控制開關
- **WHEN** Guest 在遠端畫面上點擊 Host 的 RemoteCollab 視窗
- **THEN** RemoteCollab 沒有收到輸入，Guest 顯示「無法操作遠端協作程式本身」

### Requirement: 輸入訊息驗證
Host SHALL 只接受符合輸入協定版本 1 的訊息：未知版本、未知類型、座標超出 0 到 1、文字超過 256 個字元、或每秒超過 500 則的訊息 MUST 丟棄，且 MUST NOT 讓會話中斷或讓 Host 程式當機。

#### Scenario: 格式錯誤
- **WHEN** Guest 端送出格式錯誤或版本不符的輸入訊息
- **THEN** 該訊息被丟棄，會話與後續合法輸入不受影響

#### Scenario: 訊息洪水
- **WHEN** 一秒內收到超過 500 則輸入訊息
- **THEN** 超出的訊息被丟棄，Host 程式保持回應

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

### Requirement: Guest 全螢幕觀看
連線中 Guest 按 F11 時，Guest 的 RemoteCollab 視窗 SHALL 進入全螢幕，只顯示遠端畫面（等比縮放、黑邊置中）；再按 F11 MUST 還原。全螢幕時滑鼠移到畫面最上緣 MUST 浮出含「離開全螢幕」的列。F11 MUST NOT 送到 Host。是否全螢幕 MUST NOT 影響座標換算與輸入；會話結束時 MUST 自動離開全螢幕。

#### Scenario: 進入與離開全螢幕
- **WHEN** Guest 已連線並看到遠端畫面，按 F11，之後再按一次 F11
- **THEN** 第一次 Guest 視窗變成全螢幕並只顯示遠端畫面，第二次還原為原本的視窗，Host 端沒有收到 F11

#### Scenario: 全螢幕中操作
- **WHEN** Guest 在全螢幕中已取得控制，點擊 Host 記事本並打字
- **THEN** 點擊位置正確、文字進入記事本

#### Scenario: 會話結束
- **WHEN** Guest 在全螢幕時 Host 按下「中斷」
- **THEN** Guest 離開全螢幕並顯示「對方已中斷連線」

### Requirement: 系統按鍵工具列
Guest 取得控制時 SHALL 顯示工具列（全螢幕時放在上緣浮出列中），提供「送出 F11」「Alt+F4」「Alt+Space」「切換視窗」。「Alt+F4」MUST 對 Guest 的鍵盤目標視窗送出關閉要求；「Alt+Space」MUST 以 Guest 端選單顯示該視窗的系統選單；「切換視窗」MUST 列出 Host 主螢幕上可見的一般視窗標題（不含 RemoteCollab 自己），選定後該視窗 MUST 移到最上層並成為 Guest 的鍵盤目標，已最小化的視窗 MUST 先還原，且 MUST NOT 被啟用或搶走 Host 的鍵盤焦點。工具列 MUST 說明為何不提供 `Win` 鍵與 `Ctrl+Alt+Del`。

#### Scenario: 切換視窗
- **WHEN** Guest 按「切換視窗」，從清單選擇一個被其他視窗蓋住的記事本
- **THEN** 該記事本出現在最上層，Guest 接著打字會進入它，Host 的前景視窗與鍵盤焦點不變

#### Scenario: 送出 F11
- **WHEN** Guest 的鍵盤目標是 Host 的某個程式，Guest 按工具列的「送出 F11」
- **THEN** 該程式收到 F11 按鍵，Guest 視窗的全螢幕狀態不變

#### Scenario: 不提供 Win 鍵
- **WHEN** Guest 查看工具列
- **THEN** 工具列沒有 `Win` 與 `Ctrl+Alt+Del` 按鈕，並可看到「這些按鍵會影響對方整個桌面，因此不提供」的說明
