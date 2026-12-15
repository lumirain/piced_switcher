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
    /// API 根地址；默认 Gitee 官方，可在配置里覆盖（自建 / 本地联调用）。
    api_base: String,
    /// 图片直链根地址，与 api_base 搭配。
    raw_base: String,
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
        let api_base = config
            .get("api_base")
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://gitee.com/api/v5".to_string());
        let raw_base = config
            .get("raw_base")
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://gitee.com".to_string());
        let timeout = config
            .get("timeout_seconds")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(60)
            .max(1);
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(timeout))
            .build()
            .map_err(|e| AppError::Network(e.to_string()))?;
        Ok(Self {
            repository,
            branch: config
                .get("branch")
                .cloned()
                .unwrap_or_else(|| "master".to_string()),
            token: config.get("token").cloned().unwrap_or_default(),
            storage_path: config.get("storage_path").cloned().unwrap_or_default(),
            api_base,
            raw_base,
            client,
        })
    }

    fn contents_url(&self, object_path: &str) -> String {
        format!(
            "{}/repos/{}/contents/{}",
            self.api_base,
            self.repository,
            urlencoding::encode(object_path)
        )
    }

    /// 图片直链。Gitee 的下载地址是确定性的，不必再回查一次接口。
    fn raw_url(&self, object_path: &str) -> String {
        format!(
            "{}/{}/raw/{}/{}",
            self.raw_base, self.repository, self.branch, object_path
        )
    }

    fn object_path(&self, filename: &str) -> String {
        if self.storage_path.is_empty() {
            filename.to_string()
        } else {
            format!("{}/{}", self.storage_path.trim_matches('/'), filename)
        }
    }

    async fn file_sha(&self, object_path: &str) -> Option<String> {
        let url = self.contents_url(object_path);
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
        let api_url = self.contents_url(&object_path);
        let mut payload = json!({
            "message": format!("upload {remote_filename}"),
            "content": STANDARD.encode(data),
            "branch": self.branch,
        });
        if !self.token.is_empty() {
            payload["access_token"] = json!(self.token);
        }

        // 先按「新建文件」提交：命中率最高的路径只花一个来回。
        // 只有远端已存在同名文件时才回查 sha 再 PUT 覆盖，避免每张图都多一次探测请求。
        let response = self.client.post(&api_url).json(&payload).send().await?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        if status >= 400 {
            let Some(sha) = self.file_sha(&object_path).await else {
                // 不是「已存在」，直接把新建失败的原因报出来。
                return Err(AppError::Upload(format!(
                    "Gitee 上传失败：{}",
                    text.chars().take(200).collect::<String>()
                )));
            };
            payload["sha"] = json!(sha);
            let response = self.client.put(&api_url).json(&payload).send().await?;
            if response.status().as_u16() >= 400 {
                let text = response.text().await.unwrap_or_default();
                return Err(AppError::Upload(format!(
                    "Gitee 更新失败：{}",
                    text.chars().take(200).collect::<String>()
                )));
            }
        }

        // 直链是确定性的，用本地拼出来的地址；不再为拿 download_url 额外 GET 一次整份图片。
        Ok(UploadResult {
            url: self.raw_url(&object_path),
            remote_path: object_path,
        })
    }

    fn supports_delete(&self) -> bool {
        true
    }

    fn preview_url(&self, remote_filename: &str) -> Option<String> {
        Some(self.raw_url(&self.object_path(remote_filename.trim_start_matches('/'))))
    }

    async fn delete(&self, image_url: &str) -> Result<(), AppError> {
        let object_path = remote_path_from_url(image_url, &self.branch)
            .ok_or_else(|| AppError::Upload(format!("无法从链接解析仓库路径：{image_url}")))?;
        let api_url = self.contents_url(&object_path);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    struct MockGitee {
        base: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    /// 极简 Gitee Contents API 模拟：记录每个请求，按 statuses 依次回包。
    fn spawn_mock(responses: Vec<(u16, &'static str)>) -> MockGitee {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        std::thread::spawn(move || {
            let mut served = 0usize;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let mut head_len = 0usize;
                let mut content_len = 0usize;
                // 读到请求头结束 + 声明的 body 长度
                while let Ok(n) = stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if head_len == 0 {
                        if let Some(pos) = text.find("\r\n\r\n") {
                            head_len = pos;
                            content_len = text[..pos]
                                .lines()
                                .find_map(|l| {
                                    let lower = l.to_lowercase();
                                    lower
                                        .strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                        }
                    }
                    if head_len > 0 && raw.len() >= head_len + 4 + content_len {
                        break;
                    }
                }
                if head_len == 0 {
                    continue;
                }
                let text = String::from_utf8_lossy(&raw[..head_len]).to_string();
                let mut parts = text.lines().next().unwrap_or("").split(' ');
                let method = parts.next().unwrap_or("").to_string();
                let target = parts.next().unwrap_or("").to_string();
                recorded.lock().unwrap().push(format!("{method} {target}"));

                let (status, body) = responses
                    .get(served)
                    .copied()
                    .unwrap_or((500, "{\"message\":\"unexpected\"}"));
                served += 1;
                let response = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                if served >= responses.len() {
                    break;
                }
            }
        });
        MockGitee { base, requests }
    }

    fn uploader_for(mock: &MockGitee) -> GiteeUploader {
        let mut config = HashMap::new();
        config.insert("repository".to_string(), "lumiair/picture".to_string());
        config.insert("branch".to_string(), "master".to_string());
        config.insert("storage_path".to_string(), String::new());
        config.insert("api_base".to_string(), format!("{}/api/v5", mock.base));
        config.insert("raw_base".to_string(), mock.base.clone());
        GiteeUploader::new(config).unwrap()
    }

    #[tokio::test]
    async fn new_file_upload_uses_a_single_request() {
        let mock = spawn_mock(vec![(
            201,
            "{\"content\":{\"download_url\":\"http://127.0.0.1/x.png\"}}",
        )]);
        let uploader = uploader_for(&mock);
        let result = uploader
            .upload(b"png", "2026/12/15/a/image-1.png")
            .await
            .unwrap();
        assert_eq!(
            result.url,
            format!(
                "{}/lumiair/picture/raw/master/2026/12/15/a/image-1.png",
                mock.base
            )
        );
        let requests = mock.requests.lock().unwrap().clone();
        assert_eq!(
            requests.len(),
            1,
            "新建文件不应再多打一次接口：{requests:?}"
        );
        assert!(requests[0].starts_with("POST "), "{requests:?}");
    }

    #[tokio::test]
    async fn existing_file_falls_back_to_sha_then_put() {
        let mock = spawn_mock(vec![
            (400, "{\"message\":\"文件已存在\"}"),
            (200, "{\"sha\":\"abc123\"}"),
            (200, "{\"content\":{\"download_url\":\"http://x\"}}"),
        ]);
        let uploader = uploader_for(&mock);
        let result = uploader.upload(b"png", "a/image-1.png").await.unwrap();
        assert!(result.url.ends_with("/raw/master/a/image-1.png"));
        let requests = mock.requests.lock().unwrap().clone();
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(requests[0].starts_with("POST "), "{requests:?}");
        assert!(requests[1].starts_with("GET "), "{requests:?}");
        assert!(requests[2].starts_with("PUT "), "{requests:?}");
    }
}
