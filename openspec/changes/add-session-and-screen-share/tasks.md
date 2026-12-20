# Tasks

## 1. 專案骨架

- [x] 1.1 建立 Cargo workspace（`crates/core`、`crates/capture`、`crates/transport`、`services/signaling`、`apps/desktop/src-tauri`），設定共用 `[workspace.dependencies]`、`rust-toolchain.toml`（stable）與 `rustfmt.toml`；驗證：`cargo build --workspace` 成功
- [x] 1.2 以 Tauri 2 + Vite + TypeScript 建立 `apps/desktop` 前端（pnpm），加入 ESLint 與 Vitest；驗證：`pnpm -C apps/desktop lint`、`pnpm -C apps/desktop test`、`pnpm -C apps/desktop tauri build --debug` 皆成功
- [x] 1.3 新增 GitHub Actions（windows-latest）跑 AGENTS.md 的品質閘門與前端 lint/test；驗證：本機以 `act` 或推送分支後 workflow 綠燈（無遠端時以本機執行同樣指令替代）

## 2. 協定型別與會話狀態機（crates/core）

- [x] 2.1 依 design D3 實作信令訊息型別（serde，`v` 版本欄位、`type` tag、camelCase），含未知版本的錯誤處理；驗證：`cargo test -p core protocol::` 涵蓋每種訊息的序列化往返與 `unsupported_version`
- [x] 2.2 依 design D4 實作 Host 與 Guest 狀態機（純函式 `(State, Event) -> (State, Vec<Effect>)`）與 `EndReason`；驗證：`cargo test -p core session::` 涵蓋 session-pairing spec 的每個 scenario（允許、拒絕、30 秒逾時、ICE 20 秒失敗、網路中斷 10 秒、雙方中斷）
- [x] 2.3 實作信令客戶端（tokio-tungstenite）把伺服器訊息轉為狀態機事件、執行 Effect；設定檔載入（design D7）；驗證：`cargo test -p core client::` 以 mock WebSocket 伺服器測試註冊與連線失敗（`SignalingUnreachable`）

## 3. 信令伺服器（services/signaling）

- [x] 3.1 以 axum 實作 WebSocket 端點 `/ws`、Host 註冊與 6 位數配對碼（CSPRNG、不碰撞、10 分鐘過期、成功即作廢）；驗證：`cargo test -p signaling` 整合測試啟動伺服器並驗證註冊、過期（以可注入時鐘測試）
- [x] 3.2 實作 `guest.join` / `join.request` / `host.decision` / 35 秒保底逾時 / `signal` 轉送 / `session.leave` / `peer.left`（WebSocket 斷線時送 `reason:"disconnected"`）；驗證：整合測試以兩個客戶端跑完整流程與拒絕、逾時、斷線
- [x] 3.3 實作暴力嘗試防護（每碼 5 次錯誤作廢並通知 Host、每 IP 每分鐘 10 次限流），錯誤碼 3 秒內回應；驗證：整合測試覆蓋 `code_locked` 與 `invalid_code`
- [x] 3.4 加入 CLI 參數（`--bind 0.0.0.0:8787`）與 `services/signaling/README.md`（含區網離線部署與 wss 反向代理說明）；驗證：`cargo run -p signaling -- --bind 127.0.0.1:8787` 啟動後依 README 指令可連上

## 4. 畫面擷取與編碼（crates/capture）

- [x] 4.1 定義 `FrameSource` 與 `VideoEncoder` trait、`Frame`、`EncoderKind`（design D5/D6），建立 `platform/` 模組與 D3D11 device 建立；驗證：`cargo test -p capture` 編譯與 trait 單元測試通過
- [x] 4.2 實作 WGC 主螢幕擷取（含游標、Win11 關閉邊框）；驗證：`cargo run -p capture --example grab -- --source wgc --frames 60 --out target/grab.png` 輸出畫面截圖並印出平均 FPS ≥ 30 [手動驗證]（已於 2026-12-20 單機實機驗證，結果見 docs/manual-test/session-and-screen-share.md）
- [ ] 4.3 實作 DXGI Desktop Duplication 退路（含游標疊加、`ACCESS_LOST` 重建）與自動選擇邏輯；驗證：`--source dxgi` 同上輸出截圖，切換解析度後仍持續擷取 [手動驗證]（待手動驗證：以 --source dxgi 擷取動態畫面，切換解析度後檢查 PNG、游標及持續更新；另依實機驗證文件第 4.3 節，在硬體編碼串流中切換解析度，確認 Host 仍顯示「硬體編碼」且 Guest 畫面持續更新）
- [x] 4.4 實作 D3D11 VideoProcessor 縮放與 BGRA→NV12（>1920×1080 等比縮小、寬高取偶數）；驗證：單元測試計算輸出尺寸（2560×1440→1920×1080、3440×1440→1920×802）；`grab` 範例加 `--scale` 輸出 NV12 轉回的 PNG 目視正確 [手動驗證]（已於 2026-12-20 單機實機驗證，結果見 docs/manual-test/session-and-screen-share.md）
- [x] 4.5 實作 openh264 軟體編碼器（staging 讀回、I420、強制關鍵影格）；驗證：`cargo test -p capture openh264` 以合成畫面編碼，確認輸出為 Annex-B、首幀與 `request_keyframe()` 後為 IDR
- [x] 4.6 實作 Media Foundation 硬體 H.264 MFT（非同步事件、DXGI device manager、低延遲 CBR 8 Mbps、Constrained Baseline、強制 IDR）與失敗自動降級為 openh264；驗證：`cargo run -p capture --example encode -- --seconds 5 --out target/out.h264` 印出 `EncoderKind`，`ffprobe target/out.h264` 可解析 [手動驗證]（已於 2026-12-20 單機實機驗證，結果見 docs/manual-test/session-and-screen-share.md）

## 5. WebRTC 傳輸（crates/transport）

- [x] 5.1 以 webrtc-rs 建立 Host 端 PeerConnection（STUN 設定、H.264 sendonly track `42e01f`、`control` DataChannel、ICE candidate 回呼）並產生 offer；驗證：`cargo test -p transport` 檢查 offer SDP 含 H264 `profile-level-id=42e01f` 與 DataChannel
- [x] 5.2 擷取→編碼→track 串流管線（獨立 tokio task / 專用執行緒、30 FPS 節拍、會話結束即停止），並把 RTCP PLI/FIR 轉為 `request_keyframe()`；驗證：迴路整合測試（同行程 webrtc-rs 接收端，使用合成 FrameSource + openh264）收到 ≥ 30 幀 H.264 且送出 PLI 後 1 秒內收到 IDR
- [x] 5.3 `control` DataChannel 心跳（2 秒）與 `bye`，以及 ICE 狀態到狀態機事件的對應（disconnected 10 秒、failed、20 秒未連線）；驗證：迴路測試中關閉接收端，Host 2 秒內進入 `Ended(PeerLeft)`；模擬 ICE 不通時 20 秒內 `Ended(IceFailed)`

## 6. 桌面程式（apps/desktop）

- [x] 6.1 Tauri 端膠水：commands（`start_sharing`、`stop_sharing`、`join(code)`、`respond_consent(accept)`、`leave`、Guest 的 `send_local_sdp` / `send_local_candidate`）與 events（`session://state`、`session://consent-request`、`webrtc://remote-sdp`、`webrtc://remote-candidate`）；驗證：`cargo test -p desktop` 以 mock 狀態機測試 command → event 對應
- [x] 6.2 Host UI：開始/停止分享、配對碼顯示、同意對話框（Guest 名稱、30 秒倒數）、狀態與原因、「正在分享畫面」提示、編碼方式顯示；驗證：Vitest 元件測試覆蓋各狀態的畫面文字與倒數到 0 自動拒絕
- [ ] 6.3 Guest UI：輸入配對碼、狀態與原因、以 `RTCPeerConnection`（recvonly、`jitterBufferTarget=0`）接收並在 `<video>` 等比顯示（黑邊置中）、中斷按鈕；遠端畫面不綁定任何輸入事件轉送；驗證：Vitest 測試 SDP/candidate 事件流與錯誤訊息顯示；CSS `object-fit: contain` 經視窗縮放目視確認 [手動驗證]（待手動驗證：連線後縮放 Guest 視窗，確認畫面置中、等比黑邊及點擊打字不影響 Host）
- [ ] 6.4 設定檔讀寫（design D7）與設定頁（信令位址、STUN、裝置名稱）；驗證：`cargo test -p core config::` 測試預設值與讀回；修改設定後重啟仍保留 [手動驗證]（待手動驗證：修改三個欄位並重新啟動程式，確認設定保留，再驗證空白 STUN 能離線直連）

## 7. 端對端驗證

- [ ] 7.1 [手動驗證] 同機雙開（Host + Guest，本機信令）完成配對、允許、看到畫面、雙方中斷；把步驟與結果寫入 `docs/manual-test/session-and-screen-share.md`（待手動驗證：依實機驗證文件第 7.1 節雙開、核對首幀和雙向中斷並記錄結果）
- [ ] 7.2 [手動驗證] 雙機區域網路（拔除對外網路）連線成功；量測延遲（Host 執行毫秒時鐘網頁、以相機或截圖比對）中位數 ≤ 150 ms、FPS ≥ 30；以 clumsy 製造 5% 封包遺失 3 秒，確認 2 秒內恢復；結果寫入同一份文件（待手動驗證：依第 7.2 節以雙機離線實測中位延遲、FPS 及丟包恢復秒數）
- [ ] 7.3 [手動驗證] 跨網路（不同 NAT）連線成功與拒絕/逾時/網路中斷流程；無硬體編碼器（停用顯卡驅動或強制旗標 `--force-software-encoder`）時串流仍正常且顯示「軟體編碼」；結果寫入同一份文件（待手動驗證：依第 7.3 節跨 NAT 驗證成功與失敗路徑，記錄強制軟體編碼的畫面及標示）

## 8. 審查修正（來自 review.md 第 1 輪 WARNING）

- [x] 8.1 信令伺服器：Guest 在等待同意期間斷線時，`disconnect` 也要移除 `guest == id` 的請求，並通知 Host 取消同意對話框、回到 `WaitingForGuest`（新增伺服器→Host 的取消訊息，更新 design D3 訊息表與 core 協定型別/狀態機/前端）；`decide` 先確認 Guest 在線再消耗配對碼；驗證：`cargo test -p signaling` 新增整合測試「Guest 等待中斷線 → Host 收到取消、其他 Guest 可立即加入、錯誤計數未增加」，並有 `cargo test -p core` 與 Vitest 覆蓋取消後的狀態與對話框關閉
- [x] 8.2 信令伺服器：每 IP 限流只計入找不到對應 Host 的 `guest.join`（與 design D3 一致），有效配對碼不計次；驗證：`cargo test -p signaling` 新增測試「同一 IP 連續 11 次以有效碼加入不被限流；11 次無效碼第 11 次被限流」
- [x] 8.3 硬體編碼：輸入/輸出尺寸改變時重建硬體 MFT 而不是永久降級到 OpenH264（重建失敗才降級）；驗證：`cargo test -p capture` 以 mock 編碼器測試 `AdaptiveEncoder` 在尺寸改變時重建、重建失敗才降級；實機切換解析度後 Host 仍顯示硬體編碼，併入 4.3 手動驗證
- [ ] 8.4 修正 Guest 主動按「中斷」後，Guest 自己顯示「對方已中斷連線」（`EndReason::PeerLeft`）而非「您已中斷連線」（`UserLeft`）的問題（2026-12-20 同機實測發現；Host 端顯示正確）。先查清楚 Guest 離開時是哪個事件先讓狀態機結束（例如 Guest 前端送出 `bye` / 關閉 PeerConnection 後回流成本地的 `Bye` 或 `peer.left`），確保本地發起的離開一律以 `UserLeft` 結束、之後的遠端事件不覆寫原因；Host 主動中斷時同樣檢查；驗證：`cargo test -p core session::` 新增「Guest/Host 主動離開後即使再收到 Bye 或 peer.left，原因仍為 UserLeft」的測試，Vitest 新增 Guest 按中斷後提示為「您已中斷連線」的測試

## Workflow follow-up

- 所有 [手動驗證] 項目確認後，由 Claude Code 執行 `/openspec-verify-change add-session-and-screen-share`，通過後 `/openspec-archive-change add-session-and-screen-share`。
- 合併 `change/add-session-and-screen-share` 到 `main`。
- 下一個 change：`add-virtual-display`（IDD 虛擬螢幕作為 Guest 專屬區域與擷取來源）。
