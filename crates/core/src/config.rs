use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub signaling_url: String,
    pub stun_servers: Vec<String>,
    pub device_name: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            signaling_url: "ws://127.0.0.1:8787/ws".into(),
            stun_servers: vec!["stun:stun.l.google.com:19302".into()],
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
            Ok(s) => Ok(toml::from_str(&s)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
}
