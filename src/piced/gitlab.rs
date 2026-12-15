use crate::error::AppError;
use crate::piced::uploader::{remote_path_from_url, UploadResult, Uploader};
use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reqwest::Client;
use serde_json::json;
use std::collections::HashMap;

pub struct GitlabUploader {
    project_id: String,
    branch: String,
    token: String,
    base_url: String,
    storage_path: String,
    client: Client,
}

impl GitlabUploader {
    pub fn new(config: HashMap<String, String>) -> Result<Self, AppError> {
        let project_id = config.get("project_id").cloned().unwrap_or_default();
        let token = config.get("token").cloned().unwrap_or_default();
        if project_id.is_empty() {
            return Err(AppError::Config("GitLab 配置需要 project_id".to_string()));
        }
        if token.is_empty() {
            return Err(AppError::Config("GitLab 配置需要 token".to_string()));
        }
        Ok(Self {
            project_id: project_id.replace('/', "%2F"),
            branch: config
                .get("branch")
                .cloned()
                .unwrap_or_else(|| "main".to_string()),
            token,
            base_url: config
                .get("base_url")
                .cloned()
                .unwrap_or_else(|| "https://gitlab.com".to_string())
                .trim_end_matches('/')
                .to_string(),
            storage_path: config.get("storage_path").cloned().unwrap_or_default(),
            client: Client::new(),
        })
    }

    fn file_path(&self, filename: &str) -> String {
        if self.storage_path.is_empty() {
            filename.to_string()
        } else {
            format!("{}/{}", self.storage_path.trim_matches('/'), filename)
        }
    }

    async fn file_exists(&self, file_path: &str) -> bool {
        let url = format!(
            "{}/api/v4/projects/{}/repository/files/{}",
            self.base_url,
            self.project_id,
            urlencoding::encode(file_path)
        );
        let request = self
            .client
            .get(&url)
            .query(&[("ref", self.branch.as_str())])
            .header("PRIVATE-TOKEN", &self.token);
        request
            .send()
            .await
            .map(|r| r.status().as_u16() == 200)
            .unwrap_or(false)
    }
}

#[async_trait]
impl Uploader for GitlabUploader {
    async fn upload(&self, data: &[u8], remote_filename: &str) -> Result<UploadResult, AppError> {
        let file_path = self.file_path(remote_filename);
        let url = format!(
            "{}/api/v4/projects/{}/repository/files/{}",
            self.base_url,
            self.project_id,
            urlencoding::encode(&file_path)
        );
        let payload = json!({
            "branch": self.branch,
            "commit_message": format!("upload {remote_filename}"),
            "content": STANDARD.encode(data),
        });
        let exists = self.file_exists(&file_path).await;
        let response = if exists {
            self.client
                .put(&url)
                .header("PRIVATE-TOKEN", &self.token)
                .json(&payload)
                .send()
                .await?
        } else {
            self.client
                .post(&url)
                .header("PRIVATE-TOKEN", &self.token)
                .json(&payload)
                .send()
                .await?
        };
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "GitLab 上传失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let raw_url = format!("{}/-/raw/{}/{}", self.base_url, self.branch, file_path);
        Ok(UploadResult {
            url: raw_url,
            remote_path: file_path,
        })
    }

    async fn test_connection(&self) -> Result<(), AppError> {
        let url = format!("{}/api/v4/projects/{}", self.base_url, self.project_id);
        let response = self
            .client
            .get(&url)
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await?;
        if response.status().as_u16() >= 400 {
            return Err(AppError::Upload("GitLab 连接测试失败".to_string()));
        }
        Ok(())
    }

    fn supports_delete(&self) -> bool {
        true
    }

    fn preview_url(&self, remote_filename: &str) -> Option<String> {
        Some(format!(
            "{}/-/raw/{}/{}",
            self.base_url,
            self.branch,
            self.file_path(remote_filename.trim_start_matches('/'))
        ))
    }

    async fn delete(&self, image_url: &str) -> Result<(), AppError> {
        let file_path = remote_path_from_url(image_url, &self.branch)
            .ok_or_else(|| AppError::Upload(format!("无法从链接解析仓库路径：{image_url}")))?;
        let url = format!(
            "{}/api/v4/projects/{}/repository/files/{}",
            self.base_url,
            self.project_id,
            urlencoding::encode(&file_path)
        );
        let response = self
            .client
            .delete(&url)
            .query(&[
                ("branch", self.branch.as_str()),
                ("commit_message", "delete image"),
            ])
            .header("PRIVATE-TOKEN", &self.token)
            .send()
            .await?;
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "GitLab 删除失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        Ok(())
    }
}
