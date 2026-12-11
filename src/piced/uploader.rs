use crate::config::PicedProfile;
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
}

pub fn create_uploader(
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
) -> Result<Box<dyn Uploader>, AppError> {
    let config = profile.effective_config(secrets);
    match profile.piced_type {
        crate::config::PicedType::Github => {
            Ok(Box::new(super::github::GithubUploader::new(config)?))
        }
        crate::config::PicedType::Gitee => Ok(Box::new(super::gitee::GiteeUploader::new(config)?)),
        crate::config::PicedType::Gitlab => {
            Ok(Box::new(super::gitlab::GitlabUploader::new(config)?))
        }
        crate::config::PicedType::Easyimage => {
            Ok(Box::new(super::easyimage::EasyImageUploader::new(config)?))
        }
        crate::config::PicedType::Generic => {
            Ok(Box::new(super::generic::GenericUploader::new(config)?))
        }
    }
}
