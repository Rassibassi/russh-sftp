use anyhow::{Context, Result};
use russh::keys::PrivateKey;
use russh::keys::ssh_key::rand_core::OsRng;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const HOST_KEY_FILE: &str = "host_key";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_config_dir")]
    pub config_dir: PathBuf,
    #[serde(default = "default_data_dir")]
    pub data_dir: PathBuf,
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}

fn default_port() -> u16 {
    2222
}

fn default_config_dir() -> PathBuf {
    PathBuf::from(".sftp_server")
}

fn default_data_dir() -> PathBuf {
    PathBuf::from("sftp_data")
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            config_dir: default_config_dir(),
            data_dir: default_data_dir(),
        }
    }
}

impl ServerConfig {
    pub fn from_file(path: &Path) -> Result<Self> {
        let content = fs::read_to_string(path)
            .context("Failed to read config file")?;

        if path.extension().and_then(|s| s.to_str()) == Some("toml") {
            toml::from_str(&content).context("Failed to parse TOML config")
        } else {
            serde_json::from_str(&content).context("Failed to parse JSON config")
        }
    }

    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        let content = if path.extension().and_then(|s| s.to_str()) == Some("toml") {
            toml::to_string_pretty(self)?
        } else {
            serde_json::to_string_pretty(self)?
        };
        fs::write(path, content)?;
        Ok(())
    }

    pub fn get_or_create_host_key(&self) -> Result<PrivateKey> {
        let key_path = self.config_dir.join(HOST_KEY_FILE);

        if key_path.exists() {
            log::info!("Loading existing host key from {:?}", key_path);
            let key_data = fs::read(&key_path)?;
            let key = russh::keys::decode_secret_key(&String::from_utf8(key_data)?, None)?;
            Ok(key)
        } else {
            log::info!("Generating new host key");
            fs::create_dir_all(&self.config_dir)?;
            let key = PrivateKey::random(&mut OsRng, russh::keys::Algorithm::Ed25519)?;
            let key_str = key.to_openssh(russh::keys::ssh_key::LineEnding::LF)?;
            fs::write(&key_path, key_str.as_bytes())?;
            Ok(key)
        }
    }

    pub fn pid_file(&self) -> PathBuf {
        self.config_dir.join("server.pid")
    }
}
