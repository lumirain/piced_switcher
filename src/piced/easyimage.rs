use crate::error::AppError;
use crate::piced::uploader::{UploadResult, Uploader};
use async_trait::async_trait;
use reqwest::Client;
use std::collections::HashMap;

pub struct EasyImageUploader {
    api_url: String,
    token: String,
    client: Client,
}

impl EasyImageUploader {
    pub fn new(config: HashMap<String, String>) -> Result<Self, AppError> {
        let api_url = config.get("api_url").cloned().unwrap_or_default();
        let token = config.get("token").cloned().unwrap_or_default();
        if api_url.is_empty() || token.is_empty() {
            return Err(AppError::Config(
                "EasyImage 需要 api_url 和 token".to_string(),
            ));
        }
        Ok(Self {
            api_url,
            token,
            client: Client::new(),
        })
    }
}

#[async_trait]
impl Uploader for EasyImageUploader {
    async fn upload(&self, data: &[u8], remote_filename: &str) -> Result<UploadResult, AppError> {
        let part = reqwest::multipart::Part::bytes(data.to_vec())
            .file_name(remote_filename.to_string())
            .mime_str("image/png")
            .map_err(|e| AppError::Upload(e.to_string()))?;
        let form = reqwest::multipart::Form::new().part("image", part);
        let response = self
            .client
            .post(&self.api_url)
            .bearer_auth(&self.token)
            .multipart(form)
            .send()
            .await?;
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "EasyImage 上传失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let body: serde_json::Value = response.json().await?;
        let url = body
            .get("url")
            .or_else(|| body.get("result").and_then(|v| v.get("url")))
            .or_else(|| body.get("data").and_then(|v| v.get("url")))
            .and_then(|v| v.as_str())
            .ok_or_else(|| AppError::Upload("EasyImage 响应缺少 URL".to_string()))?;
        Ok(UploadResult {
            url: url.to_string(),
            remote_path: url
                .split('/')
                .next_back()
                .unwrap_or(remote_filename)
                .to_string(),
        })
    }
}
