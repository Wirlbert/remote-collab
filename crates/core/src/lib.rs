pub mod client;
pub mod config;
pub mod protocol;
pub mod session;

/// 安裝 rustls 的行程級加密後端（ring）。任何 `wss://` 連線前呼叫；可重複呼叫。
pub fn install_tls_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // ring 因缺少後量子演算法被標為 deprecated；aws-lc-rs 在 Windows 需要 CMake/NASM。
        // 信令通道只交換配對與 SDP，ring 也已因 WebRTC 在依賴樹中，故沿用。
        // 已有其他後端被安裝時會回 Err，屬正常情況。
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(test)]
mod tls_tests {
    #[test]
    fn provider_is_installed_and_idempotent() {
        super::install_tls_provider();
        super::install_tls_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
