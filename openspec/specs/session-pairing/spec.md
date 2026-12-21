# session-pairing Specification

## Purpose

讓 Guest 能以一次性配對碼找到並連上指定的 Host，在 Host 明確同意後建立端對端加密的 P2P 會話，並讓雙方都能看見會話狀態、隨時中斷。

## Requirements

### Requirement: Host 產生一次性配對碼
Host 開始分享時，系統 SHALL 向信令伺服器註冊並顯示一組 6 位數字配對碼。配對碼 MUST 在一次成功配對、Host 停止分享或 10 分鐘未使用後失效，失效的配對碼 MUST NOT 再被接受。

#### Scenario: 開始分享後顯示配對碼
- **WHEN** 使用者在 Host 模式按下「開始分享」且信令伺服器可連線
- **THEN** Host 畫面顯示一組 6 位數字配對碼，狀態為「等待連線」

#### Scenario: 配對碼逾時失效
- **WHEN** 配對碼產生後 10 分鐘內沒有任何 Guest 使用
- **THEN** 該配對碼失效，Guest 使用它會收到「配對碼無效或已過期」，Host 可重新產生新碼

#### Scenario: 信令伺服器無法連線
- **WHEN** 使用者按下「開始分享」但信令伺服器無法連線
- **THEN** Host 顯示「無法連線信令伺服器」與伺服器位址，不顯示配對碼

### Requirement: Guest 以配對碼請求連線
Guest SHALL 輸入配對碼向對應 Host 送出連線請求。配對碼不存在或已失效時，系統 MUST 立即回報錯誤，不得等待逾時。同一配對碼連續輸入錯誤 5 次後，信令伺服器 MUST 讓該配對碼失效。

#### Scenario: 配對碼正確
- **WHEN** Guest 輸入一組有效的配對碼並送出
- **THEN** Host 收到連線請求，Guest 狀態顯示「等待對方同意」

#### Scenario: 配對碼錯誤
- **WHEN** Guest 輸入不存在的配對碼
- **THEN** Guest 在 3 秒內看到「配對碼無效或已過期」

#### Scenario: 暴力嘗試
- **WHEN** 針對同一 Host 的配對碼累計 5 次錯誤嘗試
- **THEN** 該 Host 的配對碼失效，Host 顯示需要重新產生配對碼

### Requirement: Host 必須明確同意連線
Host 收到連線請求時，系統 SHALL 顯示同意對話框（含 Guest 裝置名稱）。只有在 Host 按下「允許」後才可建立會話；按下「拒絕」或 30 秒內未回應 MUST 視為拒絕。

#### Scenario: Host 允許
- **WHEN** Host 在對話框按下「允許」
- **THEN** 雙方開始建立 P2P 連線，狀態變為「連線中」

#### Scenario: Host 拒絕
- **WHEN** Host 在對話框按下「拒絕」
- **THEN** Guest 顯示「對方拒絕連線」，不建立任何媒體連線

#### Scenario: Host 未回應
- **WHEN** 同意對話框顯示 30 秒後 Host 仍未回應
- **THEN** 對話框關閉並視為拒絕，Guest 顯示「對方未回應」

### Requirement: 端對端加密的 P2P 會話
Host 同意後，系統 SHALL 建立點對點連線，所有媒體與資料 MUST 經 DTLS-SRTP / DTLS 加密，信令伺服器 MUST NOT 能取得畫面內容。雙方位於同一區域網路時，系統 MUST 能在沒有網際網路的情況下（信令伺服器位於該區域網路內）完成連線。

#### Scenario: 跨網路連線成功
- **WHEN** 兩台電腦位於不同網路且 NAT 允許 STUN 打洞
- **THEN** 雙方在 Host 同意後 10 秒內進入「已連線」狀態

#### Scenario: 區域網路離線連線
- **WHEN** 兩台電腦與信令伺服器都在同一個沒有網際網路的區域網路
- **THEN** 雙方仍能在 Host 同意後進入「已連線」狀態

#### Scenario: 無法打洞
- **WHEN** ICE 在 20 秒內無法找到可用的候選路徑
- **THEN** 雙方顯示「無法建立直接連線（網路限制）」，會話結束

### Requirement: 會話狀態可見
雙方 UI SHALL 持續顯示目前會話狀態：等待連線、等待對方同意、連線中、已連線、已中斷。進入「已中斷」時 MUST 顯示原因（使用者中斷、對方中斷、網路中斷、被拒絕、逾時）。

#### Scenario: 連線中狀態轉換
- **WHEN** 會話從建立到成功連線
- **THEN** 雙方 UI 依序顯示對應狀態，最終顯示「已連線」與對方裝置名稱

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
