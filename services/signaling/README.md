# 信令伺服器

從專案根目錄執行下列命令。預設只接受本機連線。

```powershell
cargo run -p signaling -- --bind 127.0.0.1:8787
```

另開 PowerShell，用 Node.js 24 註冊一次。應收到 `host.registered`、六位數字碼及毫秒時間戳，關閉連線後該碼即失效。

```powershell
node -e "const ws=new WebSocket('ws://127.0.0.1:8787/ws'); ws.onopen=()=>ws.send(JSON.stringify({v:1,type:'host.register',deviceName:'test'})); ws.onmessage=e=>{console.log(e.data);ws.close()}; ws.onerror=()=>process.exit(1)"
```

## 離線區網

先在有網路時執行 `cargo build --release -p signaling`。在區網機器執行
`target\release\signaling.exe --bind 0.0.0.0:8787`，防火牆只允許受信任子網連入 TCP 8787。
雙方的信令位址都填入該機器的區網 IP，例如 `ws://192.168.1.20:8787/ws`，清空 STUN 清單。
兩端須允許 WebRTC 的點對點 UDP 流量。服務重啟後需重新配對。

## 公開部署

明文 ws 僅供本機或受信任區網使用。對外部署時只監聽回環位址，在有有效 TLS 憑證的反向代理轉送 WebSocket Upgrade，
例如使用以下 Caddyfile，將範例網域換成自己的網域並讓 DNS 指向代理。

```
share.example.com {
    reverse_proxy /ws 127.0.0.1:8787
}
```

兩端改填 `wss://share.example.com/ws`。伺服器以 TCP 來源 IP 限流，只有找不到 Host 的配對碼會計入每分鐘十次額度，經一般反向代理時同一代理的使用者共用額度。超額時回覆 `invalid_code` 並以 `message` 標示 `rate_limited`，有效碼仍可加入。
信令只交換配對與 SDP/ICE，無 TURN 中繼，部分 NAT 無法直連。
