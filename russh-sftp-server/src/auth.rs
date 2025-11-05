use anyhow::{bail, Context, Result};
use russh::keys::PublicKey;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const USERS_FILE: &str = "users.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub username: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserDatabase {
    users: Vec<User>,
}

impl UserDatabase {
    pub fn load(config_dir: &Path) -> Result<Self> {
        let path = config_dir.join(USERS_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(&path)?;
        let db = serde_json::from_str(&content)?;
        Ok(db)
    }

    pub fn save(&self, config_dir: &Path) -> Result<()> {
        fs::create_dir_all(config_dir)?;
        let path = config_dir.join(USERS_FILE);
        let content = serde_json::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }

    pub fn add_user(&mut self, username: String, public_key: String) -> Result<()> {
        if self.users.iter().any(|u| u.username == username) {
            bail!("User '{}' already exists", username);
        }
        self.users.push(User {
            username,
            public_key,
        });
        Ok(())
    }

    pub fn remove_user(&mut self, username: &str) -> Result<()> {
        let original_len = self.users.len();
        self.users.retain(|u| u.username != username);
        if self.users.len() == original_len {
            bail!("User '{}' not found", username);
        }
        Ok(())
    }

    pub fn verify_user(&self, username: &str, public_key: &PublicKey) -> bool {
        use log::debug;
        self.users.iter().any(|u| {
            if u.username != username {
                return false;
            }
            // Parse the stored public key and compare
            match PublicKey::from_openssh(&u.public_key) {
                Ok(stored_key) => {
                    // Compare only the key data, ignoring the comment
                    let matches = stored_key.key_data() == public_key.key_data();
                    debug!("Key comparison for user {}: matches={}", username, matches);
                    matches
                }
                Err(e) => {
                    debug!("Failed to parse stored key for user {}: {}", username, e);
                    false
                }
            }
        })
    }

    pub fn list_users(&self) -> &[User] {
        &self.users
    }
}
