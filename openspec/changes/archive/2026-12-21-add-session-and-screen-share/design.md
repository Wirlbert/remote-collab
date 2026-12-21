# Design

## Context

Greenfield 專案，repo 內目前只有 OpenSpec 與協作規範（AGENTS.md）。平台、技術堆疊、網路與輸入隔離方向已在專案層級定案（Windows only、Rust + Tauri 2、WebRTC P2P + 自架信令）。需求見 `specs/session-pairing` 與 `specs/screen-streaming`；動機見 proposal.md。

本 change 必須為後續兩個關鍵 change 預留接縫：
- 虛擬螢幕：擷取來源未來要從「主螢幕」換成「Guest 專屬虛擬螢幕」→ 擷取來源必須可抽換。
- 輸入注入：Guest 輸入未來走 DataChannel → 本 change 就先建立 `control` DataChannel（只傳心跳與 bye）。

## Goals / Non-Goals

**Goals:**
- 一支 Tauri 程式涵蓋 Host 與 Guest；Rust 核心可在沒有 UI 的情況下以整合測試驗證（信令、狀態機、WebRTC 迴路）。
- 擷取 → 編碼 → 傳送全程盡量留在 GPU（D3D11 texture），以達成 150 ms 延遲目標。

**Non-Goals:**
- 位元率自適應（固定目標位元率 8 Mbps，之後再調）。
- 信令伺服器的持久化與水平擴充（單一行程、記憶體內狀態）。
- 程式碼簽章與安裝程式。

## Decisions

### D1. Repo 結構（Cargo workspace）

```
Cargo.toml                 workspace
apps/desktop/              Tauri 2；前端 TypeScript + Vite（無 UI 框架，原生 DOM 即可）
  src-tauri/               Tauri Rust 端，只做 command/event 膠水
crates/core/               協定型別（serde）、會話狀態機、信令客戶端（tokio-tungstenite）
crates/capture/            擷取來源 trait + WGC / DXGI 實作 + 編碼器 trait + MF / openh264 實作
crates/transport/          Host 端 WebRTC（webrtc-rs）：建立 PeerConnection、H.264 track、control DataChannel
services/signaling/        axum WebSocket 信令伺服器（可獨立執行，也可被測試以 lib 方式啟動）
```

Win32 / COM 的 `unsafe` 集中在 `crates/capture/src/platform/`（遵守 AGENTS.md 規則 7）。

### D2. Host 用 webrtc-rs，Guest 用 WebView2 內建的 RTCPeerConnection

- Host：Rust 端 `webrtc` crate 建立 PeerConnection，`TrackLocalStaticSample`（mime `video/H264`，`profile-level-id=42e01f`，packetization-mode=1）送出編碼後的 NAL。
- Guest：Tauri 在 Windows 上就是 WebView2（Chromium），直接用瀏覽器的 `RTCPeerConnection` 接收，`<video>` 播放。好處：免費得到硬體解碼、jitter buffer、PLI/NACK 與渲染；Guest 不需要 Rust 解碼管線。設定 `receiver.jitterBufferTarget = 0`（不支援時用 `playoutDelayHint = 0`）壓低延遲。
- 替代方案：
  - 兩端都 webrtc-rs + Rust 端 MF 解碼 + 自繪：控制力最高，但要自己做 jitter buffer、解碼、D3D 呈現，工作量大一個量級。
  - 兩端都用 libwebrtc（C++ 綁定）：建置複雜、二進位龐大。
- 兩端之間的 SDP/ICE 仍經 Rust 信令客戶端轉送：Guest 的 Rust 端以 Tauri event 把遠端 SDP/candidate 交給前端、前端以 command 回傳本地 SDP/candidate。前端也透過 `report_ice(status)` 回報 `connected`、`completed`、`disconnected`、`failed` 或控制通道的 `bye`。這讓會話狀態機只寫一份（在 `crates/core`）。

### D3. 信令協定 v1

WebSocket + JSON，每則訊息都有 `v`（協定版本，目前 `1`）與 `type`。伺服器收到不認得的 `v` 回 `error{code:"unsupported_version"}` 並關閉連線。

| 方向 | type | 欄位 |
|---|---|---|
| Host→S | `host.register` | `deviceName: string` |
| S→Host | `host.registered` | `code: string(6 digits)`, `expiresAt: i64 (unix ms)` |
| Guest→S | `guest.join` | `code: string`, `deviceName: string` |
| S→Guest | `join.pending` | — |
| S→Host | `join.request` | `requestId: string(uuid)`, `guestName: string` |
| S→Host | `join.cancelled` | `requestId: string(uuid)`（等待同意的 Guest 已斷線） |
| Host→S | `host.decision` | `requestId: string`, `accept: bool` |
| S→Guest | `join.accepted` | `sessionId: string(uuid)`, `hostName: string`（供 Guest 顯示對方裝置名稱） |
| S→Host | `session.started` | `sessionId: string` |
| S→Guest | `join.rejected` | `reason: "rejected" \| "timeout"` |
| 雙向（S 轉送） | `signal` | `sessionId`, `payload: {kind:"offer"\|"answer", sdp:string} \| {kind:"candidate", candidate:string, sdpMid:string?, sdpMLineIndex:u16?}` |
| 雙向 | `session.leave` | `sessionId` |
| S→對方 | `peer.left` | `sessionId`, `reason: "left" \| "disconnected"` |
| S→任一 | `error` | `code: "invalid_code"\|"code_expired"\|"code_locked"\|"unsupported_version"\|"bad_request"`, `message: string` |

伺服器規則：
- 配對碼 6 位數字，用 `rand` 的 CSPRNG 產生，避免與現存碼碰撞；10 分鐘過期；配對成功即作廢。
- 每個配對碼累計 5 次錯誤 `guest.join`（已知碼遭拒、請求逾時或已有請求時重複加入均按該 Host 計數，錯誤碼無法對應到 Host 時，以「來源 IP 每分鐘 10 次」限流）→ 作廢並送 Host `error{code:"code_locked"}`。
- 同意逾時由 Host 客戶端計 30 秒後送 `accept:false`；伺服器另設 35 秒保底逾時，送 Guest `join.rejected{reason:"timeout"}`。
- Guest 等待同意時斷線，伺服器清除請求並通知 Host，不計失敗次數，保留原配對碼與期限。仍在等待配對的 Host 若送來已撤銷的決定，伺服器忽略該決定。
- 伺服器只轉送 `signal`，不解讀 SDP；媒體永不經過伺服器。

Offer 由 Host 建立（sendonly video + `control` DataChannel），Guest 回 answer（recvonly）。

### D4. 會話狀態機（`crates/core`）

狀態：`Idle → Registering → WaitingForGuest(code) → AwaitingConsent → Connecting → Connected → Ended(reason)`（Guest 端：`Idle → Joining → AwaitingHostApproval → Connecting → Connected → Ended(reason)`）。
`EndReason = UserLeft | PeerLeft | NetworkLost | Rejected | Timeout | IceFailed | SignalingUnreachable | InvalidCode | CodeLocked`。Host 允許後先進入 `Approving`，收到對應的 `session.started` 才進入 `Connecting`，防止未同意就開始協商。
狀態機為純函式 `(State, Event) -> (State, Vec<Effect>)`，副作用（送訊息、啟停擷取）由外層執行，方便單元測試涵蓋每個 scenario。
UI 只訂閱狀態變化（Tauri event `session://state`）。
Host 在 `AwaitingConsent` 或 `Approving` 收到相符的 `join.cancelled` 時，關閉對話框、取消倒數並回到 `WaitingForGuest`。前端回覆 `respond_consent(requestId, accept)` 時也要比對請求 ID，避免舊操作影響下一位 Guest。

斷線判定：ICE 狀態 `disconnected` 持續 10 秒或 `failed` → `NetworkLost`；ICE 20 秒內未 `connected` → `IceFailed`；`control` DataChannel 每 2 秒心跳，收到 `{"t":"bye"}` 立即 `PeerLeft`（比等信令更快，滿足 2 秒內通知）。

### D5. 畫面擷取（`crates/capture`）

```rust
trait FrameSource { fn next_frame(&mut self) -> Result<Frame>; fn size(&self) -> (u32, u32); }
// Frame 內含 ID3D11Texture2D（BGRA）與時間戳
```
- 主要：Windows.Graphics.Capture。`IGraphicsCaptureItemInterop::CreateForMonitor(MonitorFromPoint(0,0, MONITOR_DEFAULTTOPRIMARY))` → `Direct3D11CaptureFramePool::CreateFreeThreaded`（BGRA8，2 buffers）→ `GraphicsCaptureSession`；`IsCursorCaptureEnabled = true`；Win11 上 `IsBorderRequired = false`（Win10 會有黃框，屬已知限制）。
- 退路：WGC 不支援（`GraphicsCaptureSession::IsSupported() == false`）或建立失敗時，改用 DXGI Desktop Duplication（`IDXGIOutput1::DuplicateOutput`，`AcquireNextFrame`，自行以 `GetFramePointerShape` 疊游標）。`DXGI_ERROR_ACCESS_LOST`（解析度變更、UAC 桌面）時重建 duplication。
- 未來虛擬螢幕 change 只需新增一個以 HMONITOR 建構的來源，trait 不變。

### D6. 縮放與編碼

- 縮放 + 色彩轉換：`ID3D11VideoProcessor`（BGRA → NV12，超過 1920×1080 時等比縮小，寬高取偶數）。
- 主要編碼器：Media Foundation H.264 encoder MFT。`MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, …, MFVideoFormat_H264)` 取得硬體 MFT（NVENC/QSV/AMF 由驅動提供），以 `IMFDXGIDeviceManager` 綁定同一個 D3D11 device，非同步 MFT 事件模型（`METransformNeedInput` / `METransformHaveOutput`）。參數：`CODECAPI_AVLowLatencyMode = TRUE`、`CODECAPI_AVEncCommonRateControlMode = CBR`、8 Mbps、Constrained Baseline profile（WebView2 解碼相容）、`CODECAPI_AVEncMPVGOPSize = 0`（不定期 IDR）+ 收到 PLI 時 `CODECAPI_AVEncVideoForceKeyFrame`。
- 退路：硬體 MFT 列舉為空或 `ProcessInput` / 設定失敗 → `openh264` crate（從原始碼編譯，BSD 授權）。需把 NV12 texture 複製到 staging texture 讀回 CPU 轉 I420。
- `trait VideoEncoder { fn encode(&mut self, f: &Frame) -> Result<Vec<u8 /*Annex-B*/>>; fn request_keyframe(&mut self); fn kind(&self) -> EncoderKind; }`，`EncoderKind` 顯示在 Host 連線資訊。
- PLI：`transport` 讀取 RTPSender 的 RTCP，收到 `PictureLossIndication` / `FullIntraRequest` 時呼叫 `request_keyframe()`。

### D7. 設定

`%APPDATA%\RemoteCollab\config.toml`：`signaling_url`（預設 `ws://127.0.0.1:8787/ws`）、`stun_servers`（預設 `stun:stun.l.google.com:19302`）、`device_name`（預設電腦名稱）。區域網路離線時把 `signaling_url` 指向區網內執行信令伺服器的機器，`stun_servers` 可為空（只用 host candidates）。

## Risks / Trade-offs

- [webrtc-rs 與 Chromium 的 H.264 互通問題（profile、packetization-mode）] → 早期就做 2.x 的迴路整合測試，並在 4.x 做 WebView2 實機驗證；SDP 固定 42e01f。
- [WebView2 jitter buffer 造成額外延遲] → 設 `jitterBufferTarget=0`；若仍超過 150 ms，記錄量測結果，於後續 change 評估改為 Rust 解碼（D2 的替代方案）。
- [硬體 MFT 的非同步模型與各家驅動行為差異] → 編碼器初始化包在退路邏輯內，任何錯誤都降級為 openh264 並記 log；CI 只測 openh264 路徑。
- [Win10 的 WGC 黃色邊框] → 接受；Win11 可關閉。
- [對稱型 NAT 無法打洞] → 本 change 不做 TURN，明確顯示 `IceFailed` 原因；TURN 為後續 change。
- [信令伺服器為明文 ws://] → 區網/開發用預設；正式部署須放在 TLS 反向代理後（`wss://`），程式支援兩者。媒體本身恆為 DTLS 加密。

## Migration Plan

全新專案，無遷移。信令伺服器以單一執行檔部署，回滾即替換執行檔。

## Open Questions

- 公開部署的信令伺服器網域與主機 —— 不影響程式，部署時再決定。
