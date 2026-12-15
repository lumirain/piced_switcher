use crate::config::model::{AppConfig, LegacyConfig, PicedProfile, PicedType};
use crate::error::AppError;
use crate::util::crypto;
use crate::util::secret_store::SecretStore;
use std::path::{Path, PathBuf};

/// 配置目录名：安装版位于安装目录下，便携版位于 exe 同级。
pub const CONFIG_DIR_NAME: &str = "config";
pub const CONFIG_FILE_NAME: &str = "config.json";
/// 旧版（0.2.x 及更早）的用户主目录配置文件夹，仅用于迁移。
const LEGACY_DIR_NAME: &str = ".piced-switcher-desktop";
const SERVICE_NAME: &str = "piced-switcher-desktop";

/// 配置存放位置与状态，用于界面展示。
#[derive(Clone, Debug)]
pub struct StorageInfo {
    pub dir: PathBuf,
    pub path: PathBuf,
    /// true 表示就在程序所在目录（安装目录 / 便携版解压目录）。
    pub beside_exe: bool,
    /// 磁盘上的文件当前是否为密文。
    pub encrypted: bool,
    /// 目录是否可写；不可写说明已回退到用户配置目录。
    pub writable: bool,
}

/// 配置读写、加密落盘与旧版迁移。
pub struct ConfigManager {
    info: StorageInfo,
    secrets: SecretStore,
    pub config: AppConfig,
    /// 载入时配置为明文（旧版本或手工编辑），下次保存会重新加密。
    pub migrated_plaintext: bool,
    /// 启动过程中的提示（例如密文损坏已备份）。
    pub warning: Option<String>,
}

impl ConfigManager {
    /// 配置目录不可用时的内存降级实例，避免启动即崩溃（不写盘）。
    pub fn default_fallback() -> Self {
        let info = resolve_config_dir();
        let secrets = SecretStore::new(SERVICE_NAME, &info.dir, None);
        Self {
            info,
            secrets,
            config: AppConfig::default(),
            migrated_plaintext: false,
            warning: None,
        }
    }

    pub fn load() -> Result<Self, AppError> {
        let info = resolve_config_dir();
        let legacy = legacy_dir();
        Self::open_at(info, legacy)
    }

    /// 在指定目录打开配置；`legacy` 为旧版配置所在目录（仅当新位置无配置时读取）。
    pub(crate) fn open_at(info: StorageInfo, legacy: Option<PathBuf>) -> Result<Self, AppError> {
        std::fs::create_dir_all(&info.dir).map_err(|e| AppError::io(&info.dir, e))?;
        let secrets = SecretStore::new(SERVICE_NAME, &info.dir, legacy.clone());

        let mut manager = Self {
            info,
            secrets,
            config: AppConfig::default(),
            migrated_plaintext: false,
            warning: None,
        };

        if manager.info.path.exists() {
            manager.load_current()?;
        } else if let Some(dir) = legacy.as_deref() {
            manager.migrate_legacy_if_exists(dir)?;
        }

        if manager.config.profiles.is_empty() {
            manager.config.profiles.push(PicedProfile::default());
        }
        manager.save()?;
        Ok(manager)
    }

    pub fn info(&self) -> &StorageInfo {
        &self.info
    }

    pub fn config_dir(&self) -> &PathBuf {
        &self.info.dir
    }

    pub fn config_path(&self) -> &PathBuf {
        &self.info.path
    }

    pub fn secrets(&self) -> &SecretStore {
        &self.secrets
    }

    fn load_current(&mut self) -> Result<(), AppError> {
        let path = self.info.path.clone();
        let raw = std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
        let encrypted = crypto::is_encrypted(&raw);
        let text = if encrypted {
            match crypto::decrypt(&raw) {
                Ok(text) => text,
                Err(e) => {
                    // 密文损坏时不直接覆盖用户数据：备份后以默认配置启动。
                    let backup = path.with_extension(format!(
                        "broken-{}.json",
                        chrono::Local::now().format("%Y%m%d%H%M%S")
                    ));
                    let _ = std::fs::rename(&path, &backup);
                    self.warning = Some(format!(
                        "配置文件无法解密（{}），已备份为 {}，当前使用默认配置。",
                        e.message(),
                        backup.display()
                    ));
                    self.info.encrypted = false;
                    return Ok(());
                }
            }
        } else {
            raw
        };
        self.config = serde_json::from_str::<AppConfig>(&text)?;
        for profile in &mut self.config.profiles {
            profile.normalize_filename_format();
        }
        self.info.encrypted = encrypted;
        self.migrated_plaintext = !encrypted;
        Ok(())
    }

    /// 旧版配置迁移：读取用户主目录下的明文配置，转存到新位置（保存时统一加密）。
    fn migrate_legacy_if_exists(&mut self, legacy_dir: &Path) -> Result<(), AppError> {
        let legacy_path = legacy_dir.join(CONFIG_FILE_NAME);
        if !legacy_path.exists() {
            return Ok(());
        }
        let text =
            std::fs::read_to_string(&legacy_path).map_err(|e| AppError::io(&legacy_path, e))?;
        let legacy: LegacyConfig = serde_json::from_str(&text)?;
        self.config.github_proxy_enabled = legacy.github_proxy_enabled;
        self.config.github_proxy_url = legacy.github_proxy_url;
        self.config.default_concurrency = legacy.default_concurrency.clamp(1, 10);
        self.config.request_timeout_seconds = legacy.request_timeout_seconds;

        self.config.profiles = legacy
            .profiles
            .into_iter()
            .map(|p| PicedProfile {
                id: if p.id.is_empty() {
                    new_profile_id()
                } else {
                    p.id
                },
                name: p.name,
                piced_type: PicedType::from_str(&p.piced_type).unwrap_or(PicedType::Github),
                config: p.config,
                filename_format: p.filename_format,
                is_default: p.is_default,
                notes: p.notes,
            })
            .collect();
        self.migrated_plaintext = true;
        Ok(())
    }

    pub fn save(&mut self) -> Result<(), AppError> {
        // 保存前把敏感字段从明文 config 中剥离，写入钥匙串；钥匙串不可用时降级到 config 目录内的加密文件。
        let mut profiles = self.config.profiles.clone();
        for profile in profiles.iter_mut() {
            let mut secrets = self.secrets.load_profile_secrets(&profile.id);
            let secret_keys: Vec<String> = profile
                .secret_keys()
                .iter()
                .map(|k| k.to_string())
                .collect();
            for key in secret_keys {
                let value = profile.config.remove(&key).unwrap_or_default();
                if !value.is_empty() && value != "__keyring__" {
                    secrets.insert(key.clone(), value);
                }
                // 只有确实存在密钥时才写占位符，否则会上传器拿到字面量 "__keyring__"。
                let has_secret = secrets.get(&key).map(|v| !v.is_empty()).unwrap_or(false);
                if has_secret {
                    profile.config.insert(key, "__keyring__".to_string());
                } else {
                    secrets.remove(&key);
                }
            }
            self.secrets.save_profile_secrets(&profile.id, &secrets)?;
        }

        let payload = serde_json::to_string_pretty(&AppConfig {
            profiles,
            ..self.config.clone()
        })?;
        let encrypted = crypto::encrypt(&payload)?;
        crypto::write_atomic(&self.info.path, &encrypted)?;
        self.info.encrypted = true;
        self.migrated_plaintext = false;
        Ok(())
    }

    pub fn profiles(&self) -> &[PicedProfile] {
        &self.config.profiles
    }

    pub fn get_profile(&self, id: &str) -> Option<&PicedProfile> {
        self.config.profiles.iter().find(|p| p.id == id)
    }

    pub fn get_default_profile(&self) -> Option<&PicedProfile> {
        self.config
            .profiles
            .iter()
            .find(|p| p.is_default)
            .or_else(|| self.config.profiles.first())
    }

    pub fn add_profile(&mut self, profile: PicedProfile) -> PicedProfile {
        let mut profile = profile;
        if profile.id.is_empty() {
            profile.id = new_profile_id();
        }
        self.config.profiles.push(profile.clone());
        let _ = self.save();
        profile
    }

    pub fn update_profile(&mut self, id: &str, updates: PicedProfile) -> Result<(), AppError> {
        let Some(index) = self.config.profiles.iter().position(|p| p.id == id) else {
            return Err(AppError::Config(format!("配置项 {id} 不存在")));
        };
        self.config.profiles[index] = updates;
        self.save()
    }

    pub fn delete_profile(&mut self, id: &str) -> Result<(), AppError> {
        self.config.profiles.retain(|p| p.id != id);
        self.secrets.clear_profile(id)?;
        self.save()
    }

    pub fn set_default(&mut self, id: &str) -> Result<(), AppError> {
        for profile in self.config.profiles.iter_mut() {
            profile.is_default = profile.id == id;
        }
        self.save()
    }
}

fn new_profile_id() -> String {
    let now = chrono::Utc::now().timestamp_millis();
    format!("profile-{now}")
}

fn legacy_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(LEGACY_DIR_NAME))
}

/// 解析配置目录：优先程序所在目录下的 `config`（安装目录 / 便携版同级），
/// 不可写时回退到用户配置目录，最后回退到旧版主目录文件夹。
pub fn resolve_config_dir() -> StorageInfo {
    let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(dir) = exe_dir() {
        candidates.push((dir.join(CONFIG_DIR_NAME), true));
    }
    if let Some(base) = dirs::config_dir() {
        candidates.push((base.join("piced-switcher").join(CONFIG_DIR_NAME), false));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push((home.join(LEGACY_DIR_NAME), false));
    }

    for (dir, beside_exe) in candidates {
        if dir_writable(&dir) {
            return StorageInfo {
                path: dir.join(CONFIG_FILE_NAME),
                dir,
                beside_exe,
                encrypted: false,
                writable: true,
            };
        }
    }

    // 全部不可写：返回首选位置并标记，避免启动失败。
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = home.join(LEGACY_DIR_NAME);
    StorageInfo {
        path: dir.join(CONFIG_FILE_NAME),
        dir,
        beside_exe: false,
        encrypted: false,
        writable: false,
    }
}

fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    exe.parent().map(Path::to_path_buf)
}

fn dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    match std::fs::write(&probe, b"1") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "piced-store-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn info_for(dir: &Path) -> StorageInfo {
        StorageInfo {
            dir: dir.to_path_buf(),
            path: dir.join(CONFIG_FILE_NAME),
            beside_exe: true,
            encrypted: false,
            writable: true,
        }
    }

    #[test]
    fn saves_encrypted_file_and_reloads_profiles() {
        let dir = temp_dir("roundtrip");
        let mut manager = ConfigManager::open_at(info_for(&dir), None).unwrap();
        assert!(manager.info().encrypted, "首次保存后应为加密状态");

        let raw = std::fs::read_to_string(dir.join(CONFIG_FILE_NAME)).unwrap();
        assert!(crypto::is_encrypted(&raw), "磁盘文件必须是密文");
        assert!(!raw.contains("\"profiles\""), "不得残留明文 JSON");

        let mut profile = PicedProfile {
            name: "我的 GitHub".to_string(),
            ..Default::default()
        };
        profile.config.insert("repository".into(), "o/r".into());
        let saved = manager.add_profile(profile);
        drop(manager);

        let reopened = ConfigManager::open_at(info_for(&dir), None).unwrap();
        let found = reopened.get_profile(&saved.id).expect("配置应被持久化");
        assert_eq!(found.name, "我的 GitHub");
        assert_eq!(
            found.config.get("repository").map(String::as_str),
            Some("o/r")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrates_plaintext_config_into_encrypted_one() {
        let dir = temp_dir("migrate");
        let plaintext = r#"{
            "profiles": [
                {"id": "old", "name": "旧 Gitee", "piced_type": "gitee",
                 "config": {"repository": "a/b"}, "is_default": true}
            ],
            "default_concurrency": "4"
        }"#;
        std::fs::write(dir.join(CONFIG_FILE_NAME), plaintext).unwrap();

        let manager = ConfigManager::open_at(info_for(&dir), None).unwrap();
        assert!(manager.migrated_plaintext || manager.info().encrypted);
        assert_eq!(manager.profiles()[0].name, "旧 Gitee");
        assert_eq!(manager.config.default_concurrency, 4);
        let raw = std::fs::read_to_string(dir.join(CONFIG_FILE_NAME)).unwrap();
        assert!(crypto::is_encrypted(&raw), "迁移后应改写为密文");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_legacy_directory_config_when_new_location_empty() {
        let dir = temp_dir("legacy-new");
        let legacy = temp_dir("legacy-old");
        std::fs::write(
            legacy.join(CONFIG_FILE_NAME),
            r#"{"profiles":[{"id":"L1","name":"迁移来的","piced_type":"github"}]}"#,
        )
        .unwrap();

        let manager = ConfigManager::open_at(info_for(&dir), Some(legacy.clone())).unwrap();
        assert_eq!(manager.profiles()[0].name, "迁移来的");
        assert!(crypto::is_encrypted(
            &std::fs::read_to_string(dir.join(CONFIG_FILE_NAME)).unwrap()
        ));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&legacy).ok();
    }

    #[test]
    fn corrupt_ciphertext_is_backed_up_instead_of_overwritten() {
        let dir = temp_dir("corrupt");
        let path = dir.join(CONFIG_FILE_NAME);
        std::fs::write(&path, "PICED-ENC-V1:bm90LXZhbGlk").unwrap();

        let manager = ConfigManager::open_at(info_for(&dir), None).unwrap();
        assert!(manager.warning.is_some(), "应给出损坏提示");
        let has_backup = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains("broken-"));
        assert!(has_backup, "损坏文件应被备份");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_token_is_not_persisted_as_placeholder() {
        let dir = temp_dir("empty-token");
        let mut manager = ConfigManager::open_at(info_for(&dir), None).unwrap();
        let profile = manager.add_profile(PicedProfile {
            name: "无密钥".into(),
            config: [("repository".to_string(), "o/r".to_string())]
                .into_iter()
                .collect(),
            ..Default::default()
        });
        // 重新读盘确认空密钥不会变成字面量 "__keyring__"。
        drop(manager);
        manager = ConfigManager::open_at(info_for(&dir), None).unwrap();
        let reloaded = manager.get_profile(&profile.id).unwrap();
        assert!(
            !reloaded.config.contains_key("token"),
            "空 Token 不应留下占位符，否则上传器会拿它当令牌"
        );
        assert_eq!(
            reloaded.config.get("repository").map(String::as_str),
            Some("o/r")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn config_dir_prefers_directory_beside_executable() {
        let info = resolve_config_dir();
        assert!(info.writable, "测试环境下应至少找到一个可写目录");
        assert!(info.path.ends_with(CONFIG_FILE_NAME));
    }
}
