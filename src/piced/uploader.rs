use crate::config::{PicedProfile, PicedType};
use crate::error::AppError;
use async_trait::async_trait;

pub struct UploadResult {
    pub url: String,
    pub remote_path: String,
}

#[async_trait]
pub trait Uploader: Send + Sync {
    async fn upload(&self, data: &[u8], remote_filename: &str) -> Result<UploadResult, AppError>;

    async fn test_connection(&self) -> Result<(), AppError> {
        let test_png: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        self.upload(&test_png, "piced-switcher-test.png").await?;
        Ok(())
    }

    fn exists(&self, remote_filename: &str) -> bool {
        let _ = remote_filename;
        false
    }

    /// 预估某个远端文件名对应的下载链接（不上传）。用于「链接整理」里判断
    /// 原链接是否已经在目标位置：能预估的图床返回 Some，否则返回 None（不做跳过判断）。
    fn preview_url(&self, remote_filename: &str) -> Option<String> {
        let _ = remote_filename;
        None
    }

    /// 该图床是否支持删除远端图片。
    fn supports_delete(&self) -> bool {
        false
    }

    /// 按图片链接删除远端文件（用于"更新图片路径"时清理旧图）。
    async fn delete(&self, image_url: &str) -> Result<(), AppError> {
        let _ = image_url;
        Err(AppError::Config(
            "当前图床没有配置删除接口，无法清理旧图".to_string(),
        ))
    }
}

/// 从图床图片链接中解析仓库内路径：取 `{branch}` 之后的部分。
///
/// 兼容 `raw.githubusercontent.com/owner/repo/branch/path`、
/// `gitee.com/owner/repo/raw/branch/path`、`host/group/proj/-/raw/branch/path` 等形态。
pub fn remote_path_from_url(image_url: &str, branch: &str) -> Option<String> {
    let parsed = url::Url::parse(image_url).ok()?;
    let segments: Vec<String> = parsed
        .path()
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8_lossy()
                .to_string()
        })
        .collect();
    let position = segments.iter().position(|s| s == branch)?;
    let rest = segments.get(position + 1..)?;
    if rest.is_empty() {
        None
    } else {
        Some(rest.join("/"))
    }
}

pub fn create_uploader(
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
) -> Result<Box<dyn Uploader>, AppError> {
    create_uploader_with_timeout(profile, secrets, None)
}

/// 与 [`create_uploader`] 相同，但把全局「请求超时」透给上传器，
/// 避免上传请求不受超时约束而一直挂着。
pub fn create_uploader_with_timeout(
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    timeout_seconds: Option<u64>,
) -> Result<Box<dyn Uploader>, AppError> {
    let mut config = profile.effective_config(secrets);
    if let Some(seconds) = timeout_seconds {
        config.insert("timeout_seconds".to_string(), seconds.max(1).to_string());
    }
    match profile.piced_type {
        PicedType::Github => Ok(Box::new(super::github::GithubUploader::new(config)?)),
        PicedType::Gitee => Ok(Box::new(super::gitee::GiteeUploader::new(config)?)),
        PicedType::Gitlab => Ok(Box::new(super::gitlab::GitlabUploader::new(config)?)),
        PicedType::Easyimage => Ok(Box::new(super::easyimage::EasyImageUploader::new(config)?)),
        PicedType::Generic => Ok(Box::new(super::generic::GenericUploader::new(config)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::remote_path_from_url;

    #[test]
    fn parses_remote_path_from_common_hosts() {
        assert_eq!(
            remote_path_from_url(
                "https://raw.githubusercontent.com/o/r/main/2026/12/a.png",
                "main"
            )
            .as_deref(),
            Some("2026/12/a.png")
        );
        assert_eq!(
            remote_path_from_url("https://gitee.com/o/r/raw/master/img/b.png", "master").as_deref(),
            Some("img/b.png")
        );
        assert_eq!(
            remote_path_from_url("https://gitlab.com/g/p/-/raw/main/c.png", "main").as_deref(),
            Some("c.png")
        );
        assert_eq!(
            remote_path_from_url("https://example.com/d.png", "main"),
            None
        );
    }
}
