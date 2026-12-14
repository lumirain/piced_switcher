use crate::error::AppError;
use crate::util::crypto;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const LOCAL_SECRET_FILE: &str = "secrets.json";

/// 密钥存储：优先系统钥匙串；环境不支持时降级到配置目录内的加密文件。
pub struct SecretStore {
    service: String,
    path: PathBuf,
    legacy_path: Option<PathBuf>,
    /// 钥匙串与磁盘都不可用时的内存备份，保证本次运行不丢密钥。
    memory: Mutex<HashMap<String, HashMap<String, String>>>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct SecretFile {
    profiles: HashMap<String, HashMap<String, String>>,
}

impl SecretStore {
    pub fn new(service: &str, config_dir: &Path, legacy_dir: Option<PathBuf>) -> Self {
        Self {
            service: service.to_string(),
            path: config_dir.join(LOCAL_SECRET_FILE),
            legacy_path: legacy_dir.map(|dir| dir.join(LOCAL_SECRET_FILE)),
            memory: Mutex::new(HashMap::new()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn key(profile_id: &str) -> String {
        format!("{profile_id}:secrets")
    }

    pub fn load_profile_secrets(&self, profile_id: &str) -> HashMap<String, String> {
        if let Ok(entries) = self.load_from_keyring(profile_id) {
            if !entries.is_empty() {
                return entries;
            }
        }
        let local = self.read_local_file();
        if let Some(entries) = local.profiles.get(profile_id) {
            return entries.clone();
        }
        self.memory
            .lock()
            .get(&Self::key(profile_id))
            .cloned()
            .unwrap_or_default()
    }

    pub fn save_profile_secrets(
        &self,
        profile_id: &str,
        secrets: &HashMap<String, String>,
    ) -> Result<(), AppError> {
        self.memory
            .lock()
            .insert(Self::key(profile_id), secrets.clone());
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
        if let Ok(entry) = keyring::Entry::new(&self.service, profile_id) {
            if secrets.is_empty() {
                let _ = entry.delete_credential();
            } else if let Ok(raw) = serde_json::to_string(&secrets) {
                let _ = entry.set_password(&raw);
            }
        }
        let _ = self.remove_local_profile(profile_id);
        Ok(())
    }

    fn write_local_fallback(
        &self,
        profile_id: &str,
        secrets: &HashMap<String, String>,
    ) -> Result<(), AppError> {
        let mut file = self.read_local_file();
        file.profiles
            .insert(profile_id.to_string(), secrets.clone());
        self.write_file(&file)
    }

    fn remove_local_profile(&self, profile_id: &str) -> Result<(), AppError> {
        let mut file = self.read_local_file();
        file.profiles.remove(profile_id);
        self.write_file(&file)?;
        self.memory.lock().remove(&Self::key(profile_id));
        Ok(())
    }

    fn read_local_file(&self) -> SecretFile {
        if let Ok(text) = std::fs::read_to_string(&self.path) {
            if let Some(parsed) = parse_secret_file(&text) {
                return parsed;
            }
        }
        // 旧版本把 secrets.json 放在用户主目录，首次读取时迁移到新位置并加密。
        if let Some(legacy) = self.legacy_path.as_ref() {
            if legacy.exists() {
                if let Ok(text) = std::fs::read_to_string(legacy) {
                    if let Some(parsed) = parse_secret_file(&text) {
                        let _ = self.write_file(&parsed);
                        return parsed;
                    }
                }
            }
        }
        SecretFile::default()
    }

    fn write_file(&self, file: &SecretFile) -> Result<(), AppError> {
        let payload = serde_json::to_string_pretty(file)?;
        let encrypted = crypto::encrypt(&payload)?;
        crypto::write_atomic(&self.path, &encrypted)
    }

    /// 仅读取磁盘降级文件中的某个配置（不含钥匙串），用于测试与排错。
    pub fn local_only(&self, profile_id: &str) -> HashMap<String, String> {
        self.read_local_file()
            .profiles
            .get(profile_id)
            .cloned()
            .unwrap_or_default()
    }
}

fn parse_secret_file(text: &str) -> Option<SecretFile> {
    if crypto::is_encrypted(text) {
        let plain = crypto::decrypt(text).ok()?;
        serde_json::from_str(&plain).ok()
    } else {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "piced-secrets-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn local_secret_file_is_encrypted_and_reloadable() {
        let dir = temp_dir("roundtrip");
        let store = SecretStore::new("piced-test-unavailable-service", &dir, None);

        // 直接验证降级文件的加密契约（不依赖本机钥匙串是否可用）。
        let mut file = SecretFile::default();
        let mut secrets = HashMap::new();
        secrets.insert("token".to_string(), "ghp_secret_value".to_string());
        file.profiles.insert("p1".to_string(), secrets);
        store.write_file(&file).unwrap();

        let raw = std::fs::read_to_string(store.path()).unwrap();
        assert!(crypto::is_encrypted(&raw), "降级文件必须加密");
        assert!(!raw.contains("ghp_secret_value"), "不得明文保存 token");

        // 换一个实例重新解码，验证可往返。
        let reopened = SecretStore::new("piced-test-unavailable-service", &dir, None);
        assert_eq!(
            reopened.local_only("p1").get("token").map(String::as_str),
            Some("ghp_secret_value")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrates_plaintext_legacy_secrets_file() {
        let dir = temp_dir("migrate");
        let legacy = temp_dir("migrate-old");
        std::fs::write(
            legacy.join(LOCAL_SECRET_FILE),
            r#"{"profiles":{"p9":{"token":"legacy-token"}}}"#,
        )
        .unwrap();

        let store = SecretStore::new("piced-test-unavailable-service", &dir, Some(legacy.clone()));
        assert_eq!(
            store.local_only("p9").get("token").map(String::as_str),
            Some("legacy-token")
        );
        let migrated = dir.join(LOCAL_SECRET_FILE);
        assert!(migrated.exists(), "应迁移到新配置目录");
        let raw = std::fs::read_to_string(migrated).unwrap();
        assert!(crypto::is_encrypted(&raw));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&legacy).ok();
    }
}
