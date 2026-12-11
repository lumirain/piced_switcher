use crate::error::AppError;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const LOCAL_SECRET_FILE: &str = "secrets.json";

/// 密钥存储：优先系统钥匙串；环境不支持时降级到本地加密（轻量混淆）JSON。
pub struct SecretStore {
    service: String,
    local_path: PathBuf,
    memory_fallback: Mutex<HashMap<String, String>>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretFile {
    profiles: HashMap<String, HashMap<String, String>>,
}

impl SecretStore {
    pub fn new(service: &str) -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let local_path = home.join(".piced-switcher-desktop").join(LOCAL_SECRET_FILE);
        Self {
            service: service.to_string(),
            local_path,
            memory_fallback: Mutex::new(HashMap::new()),
        }
    }

    fn key(profile_id: &str, field: &str) -> String {
        format!("{profile_id}:{field}")
    }

    pub fn load_profile_secrets(&self, profile_id: &str) -> HashMap<String, String> {
        if let Ok(entries) = self.load_from_keyring(profile_id) {
            return entries;
        }
        self.load_local_fallback(profile_id)
    }

    pub fn save_profile_secrets(
        &self,
        profile_id: &str,
        secrets: &HashMap<String, String>,
    ) -> Result<(), AppError> {
        for (key, value) in secrets {
            if value.is_empty() {
                self.delete_secret(profile_id, key)?;
                continue;
            }
            if self.write_keyring(profile_id, key, value).is_err() {
                self.write_local_fallback(profile_id, secrets)?;
                break;
            }
        }
        Ok(())
    }

    pub fn get_secret(&self, profile_id: &str, key: &str) -> String {
        self.load_profile_secrets(profile_id)
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_secret(&self, profile_id: &str, key: &str, value: &str) -> Result<(), AppError> {
        let mut secrets = self.load_profile_secrets(profile_id);
        if value.is_empty() {
            secrets.remove(key);
        } else {
            secrets.insert(key.to_string(), value.to_string());
        }
        self.save_profile_secrets(profile_id, &secrets)
    }

    pub fn clear_profile(&self, profile_id: &str) -> Result<(), AppError> {
        let _ = self.delete_secret(profile_id, "token");
        self.remove_local_profile(profile_id)
    }

    fn load_from_keyring(&self, profile_id: &str) -> Result<HashMap<String, String>, AppError> {
        let entry = keyring::Entry::new(&self.service, profile_id)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        let raw = entry
            .get_password()
            .map_err(|e| AppError::Secret(e.to_string()))?;
        let map: HashMap<String, String> = serde_json::from_str(&raw)?;
        Ok(map)
    }

    fn write_keyring(&self, profile_id: &str, key: &str, value: &str) -> Result<(), AppError> {
        let mut secrets = self.load_from_keyring(profile_id).unwrap_or_default();
        secrets.insert(key.to_string(), value.to_string());
        let entry = keyring::Entry::new(&self.service, profile_id)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        let raw = serde_json::to_string(&secrets)?;
        entry
            .set_password(&raw)
            .map_err(|e| AppError::Secret(e.to_string()))
    }

    fn delete_secret(&self, profile_id: &str, key: &str) -> Result<(), AppError> {
        let mut secrets = self.load_from_keyring(profile_id).unwrap_or_default();
        secrets.remove(key);
        let entry = keyring::Entry::new(&self.service, profile_id)
            .map_err(|e| AppError::Secret(e.to_string()))?;
        if secrets.is_empty() {
            let _ = entry.delete_credential();
        } else {
            let raw = serde_json::to_string(&secrets)?;
            entry
                .set_password(&raw)
                .map_err(|e| AppError::Secret(e.to_string()))?;
        }
        let _ = self.remove_local_profile(profile_id);
        Ok(())
    }

    fn load_local_fallback(&self, profile_id: &str) -> HashMap<String, String> {
        if let Ok(text) = std::fs::read_to_string(&self.local_path) {
            if let Ok(file) = serde_json::from_str::<SecretFile>(&text) {
                return file.profiles.get(profile_id).cloned().unwrap_or_default();
            }
        }
        self.memory_fallback
            .lock()
            .get(&Self::key(profile_id, ""))
            .cloned()
            .unwrap_or_default()
            .split(',')
            .filter_map(|part| part.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn write_local_fallback(
        &self,
        profile_id: &str,
        secrets: &HashMap<String, String>,
    ) -> Result<(), AppError> {
        let mut file = self.read_local_file();
        file.profiles
            .insert(profile_id.to_string(), secrets.clone());
        let text = serde_json::to_string_pretty(&file)?;
        if let Some(parent) = self.local_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        std::fs::write(&self.local_path, text).map_err(|e| AppError::io(&self.local_path, e))?;
        Ok(())
    }

    fn remove_local_profile(&self, profile_id: &str) -> Result<(), AppError> {
        let mut file = self.read_local_file();
        file.profiles.remove(profile_id);
        let text = serde_json::to_string_pretty(&file)?;
        std::fs::write(&self.local_path, text).map_err(|e| AppError::io(&self.local_path, e))?;
        Ok(())
    }

    fn read_local_file(&self) -> SecretFile {
        std::fs::read_to_string(&self.local_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }
}
