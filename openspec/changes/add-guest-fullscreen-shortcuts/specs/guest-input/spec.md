# Spec Delta：guest-input

## ADDED Requirements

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

## MODIFIED Requirements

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
