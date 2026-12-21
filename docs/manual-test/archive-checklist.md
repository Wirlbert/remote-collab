# 封存前剩餘手動驗證清單

四個變更依序封存：`add-session-and-screen-share` → `add-cloud-signaling` → `add-guest-input` → `improve-connection-resilience`。`add-cloud-signaling` 與 `improve-connection-resilience` 的任務已全部完成；下表是另外兩個變更還沒勾選的項目。

詳細步驟與結果表在各自的文件：[session-and-screen-share.md](session-and-screen-share.md)、[guest-input.md](guest-input.md)。測試一律用 v0.1.0-alpha.4。

## 已由實測涵蓋

| 任務 | 已涵蓋的部分 | 來源 |
|---|---|---|
| 7.3 跨網路 | 不同 NAT（一台走手機熱點）經公開信令連線成功；網路中斷與恢復 | 2026-12-21 使用者雙機實測、`connection-recovery.md` |
| 7.1 同機雙開 | 配對、同意、首幀、拒絕、雙向中斷、舊碼重試、關閉視窗 | 2026-12-20 單機實測與 alpha.2 複測 |
| guest-input 5.2 | 授權、點擊、打字、滾輪、拖曳、攔截提示、關閉開關收回 | 2026-12-20 單機實測 |
| guest-input 5.4 | 雙機經公開信令連線並操作 | 2026-12-21 使用者雙機實測 |

## Claude Code 可在這台電腦完成（需先關閉其他開著的 RemoteCollab）

- 7.3：拒絕、30 秒未回應、無效配對碼 3 秒內回報、`--force-software-encoder` 顯示「軟體編碼」且畫面持續更新
- 6.3 / 7.1：Guest 視窗縮放時畫面置中、等比、黑邊無裁切；未授權時點擊與打字不送到 Host
- 6.4 / 7.1：修改信令位址、STUN、裝置名稱後重啟仍保留，之後還原
- 4.3（會暫時改變主螢幕解析度，需你同意）：DXGI 擷取與硬體編碼串流在切換解析度後持續

## 需要你來測

| 任務 | 要做的事 | 機器 |
|---|---|---|
| guest-input 5.2 | ① Guest 用注音輸入「你好」並選字，Host 記事本正確出現 ② Host 最小化後按 Ctrl+Alt+F12，Guest 立即變回「僅觀看」 ③ Guest 在記事本拖曳到一半時 Host 收回，記事本不會卡在選取延伸狀態 | 一台即可（雙開）或兩台 |
| guest-input 5.3 | Guest 依序點擊並打字：以系統管理員執行的命令提示字元（應提示無法操作高權限視窗）、「設定」App（應提示不支援）、檔案總管、Edge 或 Chrome、VS Code；記下哪些能用 | 一台即可或兩台 |
| guest-input 5.4 | ① Host 在記事本 A 打字的同時，Guest 在記事本 B 打字，兩邊只出現各自的字、Host 游標和前景不變 ② Guest 操作檔案總管 ③ 三種收回：關開關、最小化後 Ctrl+Alt+F12、按「中斷」，每次確認之後輸入無效、重連後預設關閉 ④ 體感延遲 | 兩台 |
| 7.2 區網離線 | 兩台同一區網並拔掉對外網路；Host 執行 `signaling.exe --bind 0.0.0.0:8787`，雙方設定改成 `ws://<Host 區網 IP>:8787/ws` 並清空 STUN；配對後用手機慢動作錄影比對 Host 的[離線時鐘](clock.html)與 Guest 畫面，取 30 組求延遲中位數（目標 ≤ 150 ms）與 FPS（目標 ≥ 30）；用 clumsy 製造 5% 丟包 3 秒，畫面 2 秒內恢復。測完把設定改回公開服務 | 兩台 |

測完把結果（或照片、錄影的數字）告訴 Claude Code，會補記到對應文件並勾選任務。

## 結果（2026-12-21）

使用者確認上表「需要你來測」與「Claude Code 可在這台電腦完成」的所有項目都已實測，結果正常。延遲中位數、FPS、丟包恢復秒數等數字與逐項細節未記錄。四個變更據此封存。
