use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

// Replace the placeholder with the deployed workers.dev endpoint before release.
pub const PUBLIC_SIGNALING_URL: &str = "wss://remote-collab-signaling.w0327.workers.dev/ws";
const LEGACY_DEFAULT_URL: &str = "ws://127.0.0.1:8787/ws";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub signaling_url: String,
    pub stun_servers: Vec<String>,
    pub device_name: String,
    pub show_peer_cursor: bool,
    pub share_audio: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            signaling_url: PUBLIC_SIGNALING_URL.into(),
            stun_servers: vec!["stun:stun.l.google.com:19302".into()],
            show_peer_cursor: true,
            share_audio: true,
            device_name: env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".into()),
        }
    }
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        Ok(
            PathBuf::from(env::var_os("APPDATA").context("APPDATA unavailable")?)
                .join("RemoteCollab")
                .join("config.toml"),
        )
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(s) => {
                let mut config: Self = toml::from_str(&s)?;
                if config.signaling_url == LEGACY_DEFAULT_URL {
                    config.signaling_url = PUBLIC_SIGNALING_URL.into();
                }
                Ok(config)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
}

impl Config {
    pub fn save(&self, path: &Path) -> Result<()> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        anyhow::ensure!(!self.device_name.trim().is_empty(), "請輸入裝置名稱");
        anyhow::ensure!(
            self.signaling_url.starts_with("ws://") || self.signaling_url.starts_with("wss://"),
            "請使用 ws:// 或 wss:// 位址"
        );
        self.signaling_url
            .as_str()
            .into_client_request()
            .context("信令位址格式錯誤")?;
        anyhow::ensure!(
            self.stun_servers.iter().all(|s| s
                .strip_prefix("stun:")
                .is_some_and(|host| !host.is_empty() && !host.contains(char::is_whitespace))),
            "STUN 位址須以 stun: 開頭"
        );
        let contents = toml::to_string_pretty(self)?;
        let directory = path.parent().context("設定路徑錯誤")?;
        fs::create_dir_all(directory)?;
        let temp = directory.join(format!("{}.tmp", uuid::Uuid::new_v4()));
        fs::write(&temp, contents)?;
        if let Err(e) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(e.into());
        }
        Ok(())
    }
}

#[test]
fn legacy_config_shows_peer_cursor_by_default() {
    let config: Config = toml::from_str(r#"device_name = "舊裝置""#).unwrap();
    assert!(config.show_peer_cursor);
    assert!(Config::default().show_peer_cursor);
}

#[test]
fn legacy_audio_default_and_saved_preference() -> Result<()> {
    let file = env::temp_dir().join(format!("{}.toml", uuid::Uuid::new_v4()));
    fs::write(&file, r#"device_name = "舊裝置""#)?;
    let mut config = Config::load(&file)?;
    assert!(config.share_audio && Config::default().share_audio);
    for enabled in [false, true] {
        config.share_audio = enabled;
        config.save(&file)?;
        assert_eq!(Config::load(&file)?, config);
    }
    fs::remove_file(file)?;
    Ok(())
}

#[test]
fn missing_file_uses_public_signaling() -> Result<()> {
    let file = env::temp_dir()
        .join(uuid::Uuid::new_v4().to_string())
        .join("config.toml");
    assert!(PUBLIC_SIGNALING_URL.starts_with("wss://"));
    assert_eq!(Config::load(&file)?.signaling_url, PUBLIC_SIGNALING_URL);
    Ok(())
}

#[test]
fn legacy_default_migrates_only_in_memory() -> Result<()> {
    let file = env::temp_dir().join(format!("{}.toml", uuid::Uuid::new_v4()));
    let mut config = Config {
        device_name: "測試電腦".into(),
        show_peer_cursor: true,
        share_audio: true,
        signaling_url: LEGACY_DEFAULT_URL.into(),
        stun_servers: vec!["stun:custom.example".into()],
    };
    config.save(&file)?;
    let contents = fs::read(&file)?;
    config.signaling_url = PUBLIC_SIGNALING_URL.into();
    assert_eq!(Config::load(&file)?, config);
    assert_eq!(fs::read(&file)?, contents);
    fs::remove_file(file)?;
    Ok(())
}

#[test]
fn custom_lan_address_is_preserved() -> Result<()> {
    let file = env::temp_dir().join(format!("{}.toml", uuid::Uuid::new_v4()));
    let config = Config {
        signaling_url: "ws://192.168.1.20:8787/ws".into(),
        stun_servers: vec![],
        ..Config::default()
    };
    config.save(&file)?;
    assert_eq!(Config::load(&file)?, config);
    fs::remove_file(file)?;
    Ok(())
}

#[test]
fn defaults_and_round_trip() -> Result<()> {
    let dir = env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let file = dir.join("config.toml");
    let original = Config::load(&file)?;
    assert_eq!(original.signaling_url, PUBLIC_SIGNALING_URL);
    assert_eq!(original.stun_servers, ["stun:stun.l.google.com:19302"]);
    assert!(!original.device_name.is_empty());
    original.save(&file)?;
    let mut offline = Config {
        show_peer_cursor: false,
        share_audio: false,
        device_name: "測試電腦".into(),
        stun_servers: vec![],
        signaling_url: "ws://192.168.1.20:8787/ws".into(),
    };
    offline.save(&file)?;
    assert_eq!(offline, Config::load(&file)?);
    offline.signaling_url = "https://bad".into();
    assert!(offline.save(&file).is_err());
    assert_eq!(Config::load(&file)?.device_name, "測試電腦");
    fs::remove_file(file)?;
    fs::remove_dir(dir)?;
    Ok(())
}
