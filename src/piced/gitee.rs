use crate::error::AppError;
use crate::piced::uploader::{remote_path_from_url, UploadResult, Uploader};
use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reqwest::Client;
use serde_json::json;
use std::collections::HashMap;

pub struct GiteeUploader {
    repository: String,
    branch: String,
    token: String,
    storage_path: String,
    client: Client,
}

impl GiteeUploader {
    pub fn new(config: HashMap<String, String>) -> Result<Self, AppError> {
        let repository = config.get("repository").cloned().unwrap_or_default();
        if repository.is_empty() {
            return Err(AppError::Config("Gitee 配置需要 repository".to_string()));
        }
        let repository = repository
            .trim()
            .trim_start_matches("https://gitee.com/")
            .trim_matches('/')
            .to_string();
        Ok(Self {
            repository,
            branch: config
                .get("branch")
                .cloned()
                .unwrap_or_else(|| "master".to_string()),
            token: config.get("token").cloned().unwrap_or_default(),
            storage_path: config.get("storage_path").cloned().unwrap_or_default(),
            client: Client::new(),
        })
    }

    fn object_path(&self, filename: &str) -> String {
        if self.storage_path.is_empty() {
            filename.to_string()
        } else {
            format!("{}/{}", self.storage_path.trim_matches('/'), filename)
        }
    }

    async fn file_sha(&self, object_path: &str) -> Option<String> {
        let url = format!(
            "https://gitee.com/api/v5/repos/{}/contents/{}",
            self.repository,
            urlencoding::encode(object_path)
        );
        let mut request = self
            .client
            .get(&url)
            .query(&[("ref", self.branch.as_str())]);
        if !self.token.is_empty() {
            request = request.query(&[("access_token", self.token.as_str())]);
        }
        let response = request.send().await.ok()?;
        if response.status().as_u16() == 200 {
            let body: serde_json::Value = response.json().await.ok()?;
            body.get("sha")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        } else {
            None
        }
    }
}

#[async_trait]
impl Uploader for GiteeUploader {
    async fn upload(&self, data: &[u8], remote_filename: &str) -> Result<UploadResult, AppError> {
        let object_path = self.object_path(remote_filename);
        let api_url = format!(
            "https://gitee.com/api/v5/repos/{}/contents/{}",
            self.repository,
            urlencoding::encode(&object_path)
        );
        let mut payload = json!({
            "message": format!("upload {remote_filename}"),
            "content": STANDARD.encode(data),
            "branch": self.branch,
        });
        if !self.token.is_empty() {
            payload["access_token"] = json!(self.token);
        }
        if let Some(sha) = self.file_sha(&object_path).await {
            payload["sha"] = json!(sha);
            let response = self.client.put(&api_url).json(&payload).send().await?;
            if response.status().as_u16() >= 400 {
                let text = response.text().await.unwrap_or_default();
                return Err(AppError::Upload(format!(
                    "Gitee 更新失败：{}",
                    text.chars().take(200).collect::<String>()
                )));
            }
        } else {
            let response = self.client.post(&api_url).json(&payload).send().await?;
            if response.status().as_u16() >= 400 {
                let text = response.text().await.unwrap_or_default();
                return Err(AppError::Upload(format!(
                    "Gitee 上传失败：{}",
                    text.chars().take(200).collect::<String>()
                )));
            }
        }

        let body: serde_json::Value = self.client.get(&api_url).send().await?.json().await?;
        let download_url = body
            .get("content")
            .and_then(|v| v.get("download_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                format!(
                    "https://gitee.com/{}/raw/{}/{}",
                    self.repository, self.branch, object_path
                )
            });
        Ok(UploadResult {
            url: download_url,
            remote_path: object_path,
        })
    }

    fn supports_delete(&self) -> bool {
        true
    }

    fn preview_url(&self, remote_filename: &str) -> Option<String> {
        Some(format!(
            "https://gitee.com/{}/raw/{}/{}",
            self.repository,
            self.branch,
            self.object_path(remote_filename.trim_start_matches('/'))
        ))
    }

    async fn delete(&self, image_url: &str) -> Result<(), AppError> {
        let object_path = remote_path_from_url(image_url, &self.branch)
            .ok_or_else(|| AppError::Upload(format!("无法从链接解析仓库路径：{image_url}")))?;
        let api_url = format!(
            "https://gitee.com/api/v5/repos/{}/contents/{}",
            self.repository,
            urlencoding::encode(&object_path)
        );
        let sha = self
            .file_sha(&object_path)
            .await
            .ok_or_else(|| AppError::Upload(format!("远端文件不存在：{object_path}")))?;
        let mut payload = json!({
            "message": format!("delete {object_path}"),
            "sha": sha,
            "branch": self.branch,
        });
        if !self.token.is_empty() {
            payload["access_token"] = json!(self.token);
        }
        let response = self.client.delete(&api_url).json(&payload).send().await?;
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "Gitee 删除失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        Ok(())
    }
}
