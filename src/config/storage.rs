use crate::config::model::{AppConfig, LegacyConfig, PicedProfile, PicedType};
use crate::error::AppError;
use crate::util::secret_store::SecretStore;
use std::path::PathBuf;

const CONFIG_DIR_NAME: &str = ".piced-switcher-desktop";
const CONFIG_FILE_NAME: &str = "config.json";
const SERVICE_NAME: &str = "piced-switcher-desktop";

/// 配置读写与旧版迁移。
pub struct ConfigManager {
    config_dir: PathBuf,
    config_path: PathBuf,
    secrets: SecretStore,
    pub config: AppConfig,
}

impl ConfigManager {
    /// 配置目录不可用时的内存降级实例，避免启动即崩溃。
    pub fn default_fallback() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let config_dir = home.join(CONFIG_DIR_NAME);
        let config_path = config_dir.join(CONFIG_FILE_NAME);
        let secrets = SecretStore::new(SERVICE_NAME);
        Self {
            config_dir,
            config_path,
            secrets,
            config: AppConfig::default(),
        }
    }

    pub fn load() -> Result<Self, AppError> {
        let home =
            dirs::home_dir().ok_or_else(|| AppError::Config("无法定位用户主目录".to_string()))?;
        let config_dir = home.join(CONFIG_DIR_NAME);
        std::fs::create_dir_all(&config_dir).map_err(|e| AppError::io(&config_dir, e))?;
        let config_path = config_dir.join(CONFIG_FILE_NAME);
        let secrets = SecretStore::new(SERVICE_NAME);

        let mut manager = Self {
            config_dir: config_dir.clone(),
            config_path: config_path.clone(),
            secrets,
            config: AppConfig::default(),
        };

        if config_path.exists() {
            manager.load_current()?;
        } else {
            manager.migrate_legacy_if_exists()?;
        }

        if manager.config.profiles.is_empty() {
            manager.config.profiles.push(PicedProfile::default());
        }
        manager.save()?;
        Ok(manager)
    }

    pub fn config_dir(&self) -> &PathBuf {
        &self.config_dir
    }

    pub fn config_path(&self) -> &PathBuf {
        &self.config_path
    }

    pub fn secrets(&self) -> &SecretStore {
        &self.secrets
    }

    fn load_current(&mut self) -> Result<(), AppError> {
        let text = std::fs::read_to_string(&self.config_path)
            .map_err(|e| AppError::io(&self.config_path, e))?;
        self.config = serde_json::from_str::<AppConfig>(&text)?;
        Ok(())
    }

    /// 旧版配置迁移：普通字段直接转换，密钥原样保留在 config 中；
    /// 首次保存时再通过 SecretStore 隔离敏感字段。
    fn migrate_legacy_if_exists(&mut self) -> Result<(), AppError> {
        if !self.config_path.exists() {
            return Ok(());
        }
        let text = std::fs::read_to_string(&self.config_path)
            .map_err(|e| AppError::io(&self.config_path, e))?;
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
        Ok(())
    }

    pub fn save(&self) -> Result<(), AppError> {
        // 保存前把敏感字段从明文 config 中剥离，写入钥匙串；钥匙串不可用时降级本地配置。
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
                profile.config.insert(key, "__keyring__".to_string());
            }
            self.secrets.save_profile_secrets(&profile.id, &secrets)?;
        }

        let payload = serde_json::to_string_pretty(&AppConfig {
            profiles,
            ..self.config.clone()
        })?;
        std::fs::write(&self.config_path, payload)
            .map_err(|e| AppError::io(&self.config_path, e))?;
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
