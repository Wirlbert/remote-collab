# 遠端協作 v0.1.0-alpha 測試說明

這是早期測試版：**Guest 只能看，還不能操作**（共同操作會在之後的版本加入）。謝謝幫忙測試！

## 需求

- Windows 10 21H2 以上或 Windows 11（64 位元）
- 已安裝 Microsoft Edge WebView2 Runtime（Windows 11 內建；Windows 10 若打不開，請到微軟官網下載 WebView2 Runtime）

## 檔案

| 檔案 | 用途 |
|---|---|
| `RemoteCollab.exe` | 主程式。Host（分享畫面的人）和 Guest（觀看的人）都用這支 |
| `signaling.exe` | 信令伺服器，讓雙方找到彼此。只需要**其中一個人**執行 |

程式沒有數位簽章，第一次開啟時 Windows SmartScreen 可能會擋，按「其他資訊」→「仍要執行」。

## 怎麼連線

### 1. 啟動信令伺服器（只要一個人做）

由其中一人（通常是 Host）在 PowerShell 執行：

```powershell
.\signaling.exe --bind 0.0.0.0:8787
```

Windows 防火牆跳出詢問時，允許私人網路存取。

### 2. 雙方設定信令位址

開啟 `RemoteCollab.exe` → 右上「設定」→ 信令位址填：

- **同一個區域網路**：`ws://<執行 signaling.exe 那台電腦的區網 IP>:8787/ws`，例如 `ws://192.168.1.20:8787/ws`
- **不同網路**：雙方都加入同一個 Tailscale 網路，填 `ws://<那台電腦的 Tailscale IP>:8787/ws`（例如 `ws://100.x.y.z:8787/ws`）

填好後按「儲存」。「裝置名稱」會顯示在對方的同意視窗，可以改成好認的名字。
區網 IP 可在 PowerShell 用 `ipconfig` 查；Tailscale IP 在 Tailscale 圖示選單裡。

### 3. 配對

1. Host 在「分享畫面」按「開始分享」，會出現 6 位數配對碼。
2. Guest 切到「觀看畫面」，輸入配對碼，按「請求連線」。
3. Host 會跳出同意視窗，按「允許」。
4. Guest 幾秒內應該看到 Host 的主螢幕。任一方按「中斷」就會結束。

## 請幫忙回報

到 GitHub repo 的 Issues 開新 issue，或直接告訴我：

- 雙方的 Windows 版本、顯示卡、網路（同區網 / Tailscale / 其他）
- 是否成功連線、從按「允許」到看到畫面大約幾秒
- 畫面是否流暢、延遲大概多少、有沒有破圖
- Host 畫面上顯示的是「硬體編碼」還是「軟體編碼」
- 任何錯誤訊息（截圖最好）

## 已知限制

- Guest 目前只能觀看，不能操作
- 沒有中繼伺服器：兩台電腦不在同一網路、也沒用 Tailscale 時，部分網路環境可能無法直接連線
- 只分享主螢幕
- `ws://` 為明文傳輸（畫面本身仍經 WebRTC 加密），只建議在信任的網路或 Tailscale 內使用
