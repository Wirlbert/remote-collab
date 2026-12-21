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
Guest 最後一次點擊的視窗 SHALL 成為 Guest 的鍵盤目標，獨立於 Host 的鍵盤焦點。Guest 輸入的可列印文字（含輸入法組字完成的中文）MUST 以文字原樣送達；方向鍵、Enter、Backspace、Delete、Tab、Esc、Home/End、PageUp/PageDown、F1–F12 MUST 送達為對應按鍵。Guest 的按鍵 MUST NOT 在 Guest 本機觸發瀏覽器或程式的預設行為。

#### Scenario: 輸入中文
- **WHEN** Guest 點擊 Host 的記事本後，用注音輸入法打「你好」並選字完成
- **THEN** 記事本出現「你好」，不出現注音符號或重複文字

#### Scenario: 編輯按鍵
- **WHEN** Guest 在已輸入文字的編輯區按 Backspace 與左方向鍵
- **THEN** 編輯區刪除一個字元並把插入點左移

#### Scenario: Host 焦點不受影響
- **WHEN** Guest 的鍵盤目標是視窗 B，Host 正在視窗 A 打字
- **THEN** Guest 的文字進入 B，Host 的文字進入 A

### Requirement: 常用編輯快捷鍵
Guest 按下 `Ctrl+C`、`Ctrl+X`、`Ctrl+V`、`Ctrl+A`、`Ctrl+Z` 時，若鍵盤目標是標準編輯控制項，Host SHALL 執行對應的複製、剪下、貼上、全選、復原。貼上使用 Host 的剪貼簿內容。其他修飾鍵組合為盡力而為，Guest 端 MUST 在第一次使用時提示「部分快捷鍵可能無效」。

#### Scenario: 複製貼上
- **WHEN** Guest 在 Host 的標準編輯框選取文字後按 `Ctrl+C`，再到另一個編輯框按 `Ctrl+V`
- **THEN** 文字被貼到第二個編輯框

### Requirement: 無法操作的目標須提示
Host SHALL 偵測下列無法以視窗注入操作的情況並通知 Guest，MUST NOT 默默丟棄輸入：目標視窗的權限高於 RemoteCollab（例如以系統管理員執行）、UWP/WinUI 3 視窗、標題列拖曳/邊框調整大小/最大化、點擊非客戶區的捲軸/選單列/系統選單、目標視窗已關閉。Guest MUST 顯示可理解的原因，同一原因在 3 秒內最多提示一次。

#### Scenario: 系統管理員視窗
- **WHEN** Guest 點擊一個以系統管理員權限執行的視窗，而 RemoteCollab 不是
- **THEN** Guest 顯示「此視窗以較高權限執行，無法遠端操作」，該視窗沒有收到輸入

#### Scenario: 拖曳標題列
- **WHEN** Guest 在某視窗的標題列按住拖曳
- **THEN** 視窗不移動，Host 游標不動，Guest 顯示「目前不支援視窗框線上的操作（移動、調整大小、捲軸、選單列），請改用滾輪或鍵盤」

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
