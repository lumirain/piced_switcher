use crate::error::AppError;
use crate::piced::uploader::{UploadResult, Uploader};
use async_trait::async_trait;
use reqwest::Client;
use std::collections::HashMap;

pub struct GenericUploader {
    api_url: String,
    method: String,
    token: String,
    file_field: String,
    url_json_path: String,
    extra_headers: String,
    delete_url: String,
    delete_method: String,
    client: Client,
}

impl GenericUploader {
    pub fn new(config: HashMap<String, String>) -> Result<Self, AppError> {
        let api_url = config.get("api_url").cloned().unwrap_or_default();
        if api_url.is_empty() {
            return Err(AppError::Config("通用 API 配置需要 api_url".to_string()));
        }
        Ok(Self {
            api_url,
            method: config
                .get("method")
                .cloned()
                .unwrap_or_else(|| "POST".to_string())
                .to_uppercase(),
            token: config.get("token").cloned().unwrap_or_default(),
            file_field: config
                .get("file_field")
                .cloned()
                .unwrap_or_else(|| "file".to_string()),
            url_json_path: config.get("url_json_path").cloned().unwrap_or_default(),
            extra_headers: config.get("extra_headers").cloned().unwrap_or_default(),
            delete_url: config.get("delete_url").cloned().unwrap_or_default(),
            delete_method: config
                .get("delete_method")
                .cloned()
                .unwrap_or_else(|| "DELETE".to_string())
                .to_uppercase(),
            client: Client::new(),
        })
    }

    fn build_headers(&self) -> Result<reqwest::header::HeaderMap, AppError> {
        let mut headers = reqwest::header::HeaderMap::new();
        if !self.token.is_empty() {
            headers.insert(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.token)
                    .parse()
                    .map_err(|_| AppError::Config("Authorization 头无效".to_string()))?,
            );
        }
        for line in self.extra_headers.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = reqwest::header::HeaderName::from_bytes(key.trim().as_bytes())
                .map_err(|_| AppError::Config(format!("自定义头名称无效：{line}")))?;
            let value = value
                .trim()
                .parse()
                .map_err(|_| AppError::Config(format!("自定义头值无效：{line}")))?;
            headers.insert(key, value);
        }
        Ok(headers)
    }

    fn extract_url(body: &serde_json::Value) -> Option<&str> {
        let candidates: &[&[&str]] = &[
            &["url"],
            &["data", "url"],
            &["result", "url"],
            &["image", "url"],
            &["data", "link"],
        ];
        for path in candidates {
            let mut current = body;
            let mut ok = true;
            for key in *path {
                match current.get(*key) {
                    Some(next) => current = next,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                if let Some(url) = current.as_str() {
                    return Some(url);
                }
            }
        }
        None
    }
}

#[async_trait]
impl Uploader for GenericUploader {
    async fn upload(&self, data: &[u8], remote_filename: &str) -> Result<UploadResult, AppError> {
        let part = reqwest::multipart::Part::bytes(data.to_vec())
            .file_name(remote_filename.to_string())
            .mime_str("image/png")
            .map_err(|e| AppError::Upload(e.to_string()))?;
        let form = reqwest::multipart::Form::new().part(self.file_field.clone(), part);
        let headers = self.build_headers()?;
        let request = match self.method.as_str() {
            "GET" => self.client.get(&self.api_url).headers(headers),
            _ => self
                .client
                .post(&self.api_url)
                .headers(headers)
                .multipart(form),
        };
        let response = request.send().await?;
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "通用 API 上传失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        let body: serde_json::Value = response.json().await?;
        let url = Self::extract_url(&body)
            .or_else(|| {
                self.url_json_path
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .fold(Some(&body), |current, key| current.and_then(|v| v.get(key)))
                    .and_then(|v| v.as_str())
            })
            .ok_or_else(|| AppError::Upload("通用 API 响应缺少 URL".to_string()))?;
        Ok(UploadResult {
            url: url.to_string(),
            remote_path: url
                .split('/')
                .next_back()
                .unwrap_or(remote_filename)
                .to_string(),
        })
    }

    fn supports_delete(&self) -> bool {
        !self.delete_url.trim().is_empty()
    }

    /// 通用 API 删除：支持 `{url}` / `{path}` / `{filename}` 占位符。
    async fn delete(&self, image_url: &str) -> Result<(), AppError> {
        if !self.supports_delete() {
            return Err(AppError::Config(
                "通用 API 未配置删除接口（delete_url）".to_string(),
            ));
        }
        let path = url::Url::parse(image_url)
            .map(|u| u.path().trim_start_matches('/').to_string())
            .unwrap_or_default();
        let filename = path.split('/').next_back().unwrap_or("").to_string();
        let target = self
            .delete_url
            .replace("{url}", image_url)
            .replace("{path}", &path)
            .replace("{filename}", &filename);
        let headers = self.build_headers()?;
        let request = match self.delete_method.as_str() {
            "GET" => self.client.get(&target),
            "POST" => self.client.post(&target),
            "PUT" => self.client.put(&target),
            _ => self.client.delete(&target),
        };
        let response = request.headers(headers).send().await?;
        if response.status().as_u16() >= 400 {
            let text = response.text().await.unwrap_or_default();
            return Err(AppError::Upload(format!(
                "通用 API 删除失败：{}",
                text.chars().take(200).collect::<String>()
            )));
        }
        Ok(())
    }
}
