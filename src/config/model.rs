use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 支持的图床类型，字段值与旧 Python 版保持一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PicedType {
    Github,
    Gitee,
    Gitlab,
    Easyimage,
    Generic,
}

impl PicedType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitee => "Gitee",
            Self::Gitlab => "GitLab",
            Self::Easyimage => "EasyImage",
            Self::Generic => "通用 API",
        }
    }

    pub fn all() -> Vec<Self> {
        vec![
            Self::Github,
            Self::Gitee,
            Self::Gitlab,
            Self::Easyimage,
            Self::Generic,
        ]
    }

    pub fn from_str(value: &str) -> Option<Self> {
        Some(match value.to_ascii_lowercase().as_str() {
            "github" => Self::Github,
            "gitee" => Self::Gitee,
            "gitlab" => Self::Gitlab,
            "easyimage" => Self::Easyimage,
            "generic" => Self::Generic,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitee => "gitee",
            Self::Gitlab => "gitlab",
            Self::Easyimage => "easyimage",
            Self::Generic => "generic",
        }
    }
}

/// 单个图床配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PicedProfile {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(rename = "piced_type")]
    pub piced_type: PicedType,
    /// 普通配置项；token/key/secret 字段优先写入系统钥匙串，这里只保留占位标记。
    #[serde(default)]
    pub config: HashMap<String, String>,
    #[serde(rename = "filename_format", default = "default_filename_format")]
    pub filename_format: String,
    #[serde(rename = "is_default", default)]
    pub is_default: bool,
    #[serde(default)]
    pub notes: String,
}

fn default_filename_format() -> String {
    "{y}/{m}/{d}/{md_stem}/{origin}".to_string()
}

impl Default for PicedProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Default GitHub".to_string(),
            piced_type: PicedType::Github,
            config: HashMap::new(),
            filename_format: default_filename_format(),
            is_default: false,
            notes: String::new(),
        }
    }
}

impl PicedProfile {
    pub fn secret_keys(&self) -> Vec<&str> {
        match self.piced_type {
            PicedType::Github | PicedType::Gitee | PicedType::Gitlab | PicedType::Easyimage => {
                vec!["token"]
            }
            PicedType::Generic => vec!["token"],
        }
    }

    pub fn is_secret_key(key: &str) -> bool {
        let lower = key.to_ascii_lowercase();
        lower.contains("token") || lower.contains("key") || lower.contains("secret")
    }

    /// 合并普通配置与密钥，生成上传器实际使用的配置副本。
    pub fn effective_config(&self, secrets: &HashMap<String, String>) -> HashMap<String, String> {
        let mut result = self.config.clone();
        for key in self.secret_keys() {
            if let Some(secret) = secrets.get(key) {
                result.insert(key.to_string(), secret.clone());
            }
        }
        result
    }
}

/// 应用持久化配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub profiles: Vec<PicedProfile>,
    #[serde(rename = "github_proxy_enabled", default = "default_true")]
    pub github_proxy_enabled: bool,
    #[serde(rename = "github_proxy_url", default = "default_proxy_url")]
    pub github_proxy_url: String,
    #[serde(rename = "default_concurrency", default = "default_concurrency")]
    pub default_concurrency: u8,
    #[serde(rename = "request_timeout_seconds", default = "default_timeout")]
    pub request_timeout_seconds: u64,
}

fn default_true() -> bool {
    true
}

fn default_proxy_url() -> String {
    "https://gh-proxy.com/".to_string()
}

fn default_concurrency() -> u8 {
    3
}

fn default_timeout() -> u64 {
    30
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            github_proxy_enabled: true,
            github_proxy_url: default_proxy_url(),
            default_concurrency: default_concurrency(),
            request_timeout_seconds: default_timeout(),
        }
    }
}

/// 旧版 Python 配置的兼容反序列化结构。
#[derive(Debug, Deserialize)]
pub struct LegacyConfig {
    #[serde(default)]
    pub profiles: Vec<LegacyProfile>,
    #[serde(rename = "github_proxy_enabled", default = "default_true")]
    pub github_proxy_enabled: bool,
    #[serde(rename = "github_proxy_url", default = "default_proxy_url")]
    pub github_proxy_url: String,
    #[serde(rename = "default_concurrency", default = "default_concurrency")]
    pub default_concurrency: u8,
    #[serde(rename = "request_timeout_seconds", default = "default_timeout")]
    pub request_timeout_seconds: u64,
}

#[derive(Debug, Deserialize)]
pub struct LegacyProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default = "legacy_default_name")]
    pub name: String,
    #[serde(rename = "piced_type", default = "legacy_default_type")]
    pub piced_type: String,
    #[serde(default)]
    pub config: HashMap<String, String>,
    #[serde(rename = "filename_format", default = "default_filename_format")]
    pub filename_format: String,
    #[serde(rename = "is_default", default)]
    pub is_default: bool,
    #[serde(default)]
    pub notes: String,
}

fn legacy_default_name() -> String {
    "Default".to_string()
}

fn legacy_default_type() -> String {
    "github".to_string()
}
