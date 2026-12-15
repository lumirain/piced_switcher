use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

fn deserialize_number_or_string<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: std::str::FromStr + std::fmt::Display,
    <T as std::str::FromStr>::Err: std::fmt::Display,
{
    let value: serde_json::Value = Deserialize::deserialize(deserializer)?;
    match value {
        serde_json::Value::Number(n) => n.to_string().parse().map_err(serde::de::Error::custom),
        serde_json::Value::String(s) => s.parse().map_err(serde::de::Error::custom),
        other => Err(serde::de::Error::custom(format!(
            "expected number or string, got {other}"
        ))),
    }
}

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
    pub fn label(self, lang: crate::i18n::Lang) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitee => "Gitee",
            Self::Gitlab => "GitLab",
            Self::Easyimage => "EasyImage",
            Self::Generic => crate::i18n::t(lang, "通用 API", "Generic API"),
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

    /// 与 Markdown 解析出的图床键（detect_piced）对应，用于判断图片是否来自同一图床。
    pub fn host_key(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitee => "gitee",
            Self::Gitlab => "gitlab",
            Self::Easyimage => "easyimage",
            // 通用 API 面对的是自建/未知图床，解析结果记为 other。
            Self::Generic => "other",
        }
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
    "{y}/{m}/{d}/{md_stem}/{origin}{ext}".to_string()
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

/// v0.3.2 及更早版本保存下来的模板缺少 `{ext}`，会导致图片没有扩展名。
const LEGACY_FILENAME_FORMATS: [&str; 2] = ["{y}/{m}/{d}/{md_stem}/{origin}", "{md_stem}/{origin}"];

impl PicedProfile {
    /// 老配置里的模板没有 `{ext}`，读入时自动升级为新默认模板。
    pub fn normalize_filename_format(&mut self) {
        if LEGACY_FILENAME_FORMATS.contains(&self.filename_format.trim()) {
            self.filename_format = default_filename_format();
        }
    }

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
    #[serde(
        rename = "default_concurrency",
        default = "default_concurrency",
        deserialize_with = "deserialize_number_or_string"
    )]
    pub default_concurrency: u8,
    #[serde(
        rename = "request_timeout_seconds",
        default = "default_timeout",
        deserialize_with = "deserialize_number_or_string"
    )]
    pub request_timeout_seconds: u64,
    #[serde(rename = "ui_language", default = "default_ui_language")]
    pub ui_language: String,
    #[serde(rename = "ui_dark", default = "default_ui_dark")]
    pub ui_dark: bool,
}

fn default_ui_language() -> String {
    "zh".to_string()
}

fn default_ui_dark() -> bool {
    true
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
            ui_language: default_ui_language(),
            ui_dark: default_ui_dark(),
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
    #[serde(
        rename = "default_concurrency",
        default = "default_concurrency",
        deserialize_with = "deserialize_number_or_string"
    )]
    pub default_concurrency: u8,
    #[serde(
        rename = "request_timeout_seconds",
        default = "default_timeout",
        deserialize_with = "deserialize_number_or_string"
    )]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_config_defaults_and_profiles() {
        let legacy = r#"{
            "profiles": [
                {
                    "id": "old-1",
                    "name": "旧配置",
                    "piced_type": "gitee",
                    "config": {"repository": "a/b", "token": "secret"},
                    "filename_format": "{md_stem}/{origin}",
                    "is_default": true,
                    "notes": "迁移"
                }
            ],
            "github_proxy_enabled": false,
            "github_proxy_url": "https://proxy.example.com/",
            "default_concurrency": "5",
            "request_timeout_seconds": "45"
        }"#;
        let parsed: LegacyConfig = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.github_proxy_enabled);
        assert_eq!(parsed.github_proxy_url, "https://proxy.example.com/");
        assert_eq!(parsed.default_concurrency, 5);
        assert_eq!(parsed.request_timeout_seconds, 45);
        let profile = &parsed.profiles[0];
        assert_eq!(profile.piced_type, "gitee");
        assert_eq!(profile.config.get("token"), Some(&"secret".to_string()));
        assert_eq!(
            PicedType::from_str(&profile.piced_type),
            Some(PicedType::Gitee)
        );
    }

    #[test]
    fn effective_config_merges_secret_without_touching_normal_fields() {
        let mut config = HashMap::new();
        config.insert("repository".to_string(), "a/b".to_string());
        let profile = PicedProfile {
            id: "p1".to_string(),
            name: "GitHub".to_string(),
            piced_type: PicedType::Github,
            config,
            filename_format: String::new(),
            is_default: true,
            notes: String::new(),
        };
        let mut secrets = HashMap::new();
        secrets.insert("token".to_string(), "secret-token".to_string());
        let effective = profile.effective_config(&secrets);
        assert_eq!(effective.get("repository"), Some(&"a/b".to_string()));
        assert_eq!(effective.get("token"), Some(&"secret-token".to_string()));
    }
}
