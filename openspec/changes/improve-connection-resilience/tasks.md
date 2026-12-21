# Tasks

## 1. 協定與用戶端狀態機（crates/core）

- [x] 1.1 `protocol.rs` 依 design D1 新增 `ping`、`pong`、`session.resume`、`session.resumed` 訊息、`ErrorCode::ResumeFailed`（`resume_failed`），`Accepted`/`Started` 新增 `resume_token: Option<String>`（`#[serde(default)]`，序列化欄位名 `resumeToken`）；驗證：`cargo test -p core protocol::` 新增測試：`Message::Ping.encode()` 正好等於 `{"v":1,"type":"ping"}`、`pong` 能解碼、不含 `resumeToken` 的舊版 `join.accepted` 仍能解碼為 `None`、各新訊息往返序列化
- [x] 1.2 `session.rs` 依 design D3 實作：`Peer.resume_token`、`Connected.signaling`、`Timer::Recovery`（30）與 `Timer::IceRestart`（3／10）、事件 `Resumed`/`ResumeFailed`、effect `Reconnect`/`FlushQueued`/`RestartIce`/`InputSuspend`/`InputResume`，以及 D3 表格中每一條轉換；驗證：`cargo test -p core session::` 為 D3 表格每一列各寫一個測試（含「非 Connected 狀態的 Unreachable 仍結束」「Connected 未中斷時 `PeerLeft{Disconnected}` 不結束」「中斷時 `IceFailed` 不再立即結束」「Recovery 屆滿以 NetworkLost 結束」「只有 Host 會 Arm IceRestart」）
- [x] 1.3 `client.rs` 依 design D4：多計時器、已連線期間 20 秒 ping 與 45 秒接收期限、`Reconnect` 的退避重連與 `session.resume`、60 秒上限、離線期間 `Signal` 佇列（上限 256，丟最舊）與 `FlushQueued`；驗證：`cargo test -p core client::` 以本機假伺服器與 `tokio::time::pause` 測試：已連線後每 20 秒收到 `ping`；45 秒沒有回應會重連；伺服器關閉 socket 後用戶端以 1/2/4 秒間隔重連並送出帶正確 `sessionId`/`resumeToken` 的 `session.resume`；重連期間送出的 `signal` 在 `session.resumed` 後依序抵達；收到 `resume_failed` 時狀態變為 `signaling: Unavailable` 且會話未結束；配對階段斷線仍以 `SignalingUnreachable` 結束

## 2. 信令伺服器（Rust 與 Worker）

- [x] 2.1 `services/signaling`（Rust）依 design D2：回 `pong`、發 `resumeToken`（128 bit 亂數 hex）、會話保留與 `session.resume`、保留期屆滿送 `peer.left`、離線期間丟棄 `signal`、`--resume-grace-secs`（預設 60）；驗證：`cargo test -p signaling` 現有測試全過，新增單元測試涵蓋憑證錯誤不改變狀態、恢復後 `signal` 照常轉送、屆滿後另一方收到 `peer.left{disconnected}`
- [x] 2.2 一致性測試（`services/signaling/tests/conformance.rs`，同時對 Rust 與 Worker 執行）新增案例：`ping`→`pong`；Guest 斷線 2 秒後以正確憑證恢復，Host 未收到 `peer.left` 且雙方 `signal` 可互傳；錯誤憑證得到 `resume_failed` 且正確憑證之後仍可恢復；保留期屆滿（讀 `SIGNALING_RESUME_GRACE_SECS`，本機伺服器以 2 秒啟動）後 Host 收到 `peer.left{disconnected}`、再恢復得到 `resume_failed`；不送 `ping`/`session.resume` 的舊版流程（配對、轉送、`session.leave`）行為不變；驗證：`cargo test -p signaling --test conformance` 對本機 Rust 伺服器全過
- [x] 2.3 `services/signaling-worker` 依 design D2：`setWebSocketAutoResponse` 回 `pong`、`sessions` 表新增憑證與 `offline_until` 欄位（含既有資料表的遷移）、`webSocketClose` 改為標記離線、`session.resume`、`schedule()` 納入 `offline_until`、alarm 處理屆滿、`vars.RESUME_GRACE_MS`；驗證：`pnpm -C services/signaling-worker lint && pnpm -C services/signaling-worker test` 新增對應 Vitest 測試（ping 自動回應、恢復成功、憑證錯誤、屆滿通知、休眠後 alarm 仍會屆滿），並以 `wrangler dev` 啟動後設 `SIGNALING_URL` 跑 2.2 的一致性測試全過

## 3. 傳輸與 Host 串接

- [x] 3.1 `crates/transport` 依 design D5 新增 `Host::restart_ice()`（`RTCOfferOptions { ice_restart: true }`），新 offer 送出時清空 `pending`；驗證：擴充 `crates/transport/tests/loopback.rs`：Host 與 webrtc-rs 模擬的 Guest 連線後，Host 呼叫 `restart_ice()`，Guest 以同一個 PeerConnection 回 answer，雙方 ICE 回到 connected，`control` 通道沒有關閉且之後仍能互傳訊息
- [x] 3.2 `crates/input` 依 design D6：輸入協定接受 `{"t":"resync","epoch":n}`；注入器新增 `Suspend`（補送放開、不改授權旗標、開始丟棄輸入）與 epoch 機制（收到相同 epoch 的 `resync` 前持續丟棄）；`control` 通道序列化 `{"t":"resync","epoch":n}`；驗證：`cargo test -p input protocol:: injector::` 新增測試：`Suspend` 後按住的鍵與滑鼠收到放開且授權仍為開啟、`Suspend` 之後到 `resync` 之前的輸入全部被丟棄、epoch 不符的 `resync` 不解除丟棄、`epoch` 為負數或非整數時 `parse` 拒絕
- [x] 3.3 `apps/desktop/src-tauri` 處理新 effect：`RestartIce` 呼叫 `restart_ice()` 並把 offer 送入 client、`InputSuspend`/`InputResume` 對應注入器與 `control` 通道的 `resync`、把 `Connected.interrupted` 透過既有狀態事件交給前端；驗證：`cargo test -p desktop` 新增測試：`InputSuspend` 會送 `Suspend` 給注入器、`InputResume` 會遞增 epoch 並送出 `resync`、`restart_ice` 失敗只記 log 不結束會話

## 4. 前端

- [x] 4.1 Guest（`guest.ts`）依 design D5、D6：已有 PeerConnection 時收到 offer 改為重新協商並回 answer；ICE `disconnected`/`failed` 時停止送出任何輸入並顯示「重新連線中，暫時無法操作」；收到 `control` 的 `resync` 後先在 `input` 通道回送同 epoch 的 `resync`，再依授權狀態恢復；驗證：Vitest（模擬 `RTCPeerConnection`）測試第二個 offer 不建立新連線且送出 answer、中斷期間的點擊與文字不呼叫 `send`、`resync` 回送早於任何恢復後的輸入
- [x] 4.2 兩端 UI 依 design D7：`Connected { interrupted: true }` 時顯示「連線不穩，正在重新連線…」，Host 的「允許對方操作」開關暫時不可切換，恢復後回到原顯示；結束原因文字不變；驗證：Vitest 測試狀態 `interrupted: true` 時顯示該文字且開關 disabled、`interrupted: false` 時恢復、`Ended{NetworkLost}` 仍顯示「網路中斷」

## 5. 文件、部署與手動驗證

- [x] 5.1 更新 `docs/testing-guide.md`（自動恢復的行為、雙方都要更新到 alpha.4、斷線時請回報兩端顯示的文字）與 `services/signaling-worker/README.md`（`RESUME_GRACE_MS`、資料表遷移），新增 `docs/manual-test/connection-recovery.md`（5.3 的步驟與結果表）；驗證：文件涵蓋 `connection-recovery` 每個規格情境對應的手動步驟
- [x] 5.2 [手動驗證] 部署與發佈（由 Claude Code 在 agent-loop 之外執行）：部署 Worker、對正式網址跑 2.2 一致性測試、版本改為 0.1.0-alpha.4、建置並發佈 GitHub prerelease `v0.1.0-alpha.4`；release 版雙開經正式服務配對一次（2026-12-21 完成：Worker 已部署，對正式網址跑一致性測試 9 項全過，保留期設為 60 秒；版本改為 0.1.0-alpha.4；release 版雙開經正式服務配對成功、Guest 看到畫面、Guest 中斷後 Host 顯示「對方已中斷連線」；發佈 v0.1.0-alpha.4）
- [x] 5.3 [手動驗證] 雙機實測：Guest 關閉 Wi-Fi 15 秒再開啟（兩端顯示重新連線並自動恢復）；Guest 從 Wi-Fi 切到手機熱點（30 秒內恢復）；已授權時中斷再恢復（仍可操作）；拖曳中拔網路（Host 記事本收到放開，恢復後不重播中斷期間的點擊）；已連線閒置 10 分鐘不斷線；工作管理員強制結束 Guest（Host 40 秒內顯示「網路中斷」）；結果記錄在 `docs/manual-test/connection-recovery.md`（2026-12-21 完成：使用者以兩台電腦、alpha.4、正式信令服務逐項實測，回報全部正常；各項恢復秒數未記錄，結果見 docs/manual-test/connection-recovery.md）

## Workflow follow-up

- 封存順序：`add-session-and-screen-share` → `add-cloud-signaling` → `add-guest-input` → `improve-connection-resilience`（本變更的 `session-pairing` delta 依賴第一個變更先封存）。
