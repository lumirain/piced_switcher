use crate::config::PicedProfile;
use crate::error::AppError;
use crate::markdown::{parser, FileStatus, MarkdownFile};
use crate::piced::{create_uploader, Uploader};
use crate::tasks::model::{SharedTaskState, TaskEvent};
use crate::util::path_name::{
    ensure_parent, extract_filename, format_filename, join_relative, normalize_local_reference,
};
use reqwest::Client;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// 网络图床 → 图床：下载网络图片后上传到目标图床，并替换 Markdown。
pub async fn remote_to_piced(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
) -> Result<(), AppError> {
    let uploader: SharedUploader = Arc::from(create_uploader(profile, secrets)?);
    let semaphore = ArcSemaphore::new(concurrency(profile, config));
    let semaphore = Arc::new(semaphore);
    let client = http_client(config.request_timeout_seconds)?;
    let files = state.files.lock().await.clone();
    let total = files.len();
    let mut success_count = 0usize;

    for (index, file) in files.into_iter().enumerate() {
        if state.is_cancelled().await {
            break;
        }
        state
            .push_event(TaskEvent::Log(format!("处理文件：{}", file.file_name)))
            .await;
        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut failed = Vec::new();

        for image in &file.images {
            if state.is_cancelled().await {
                break;
            }
            if !image.url.starts_with("http://") && !image.url.starts_with("https://") {
                continue;
            }
            let semaphore = semaphore.clone();
            let permit = semaphore.acquire_owned().await;
            let client = client.clone();
            let url = image.url.clone();
            let file_name = file.file_name.clone();
            let uploader = uploader.clone();
            let profile = profile.clone();
            let state_clone = state.clone();
            let result = tokio::spawn(async move {
                let _permit = permit;
                let response = client.get(&url).send().await?;
                response.error_for_status_ref()?;
                let content_type = response
                    .headers()
                    .get("Content-Type")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("image/png")
                    .split(';')
                    .next()
                    .unwrap_or("image/png")
                    .to_string();
                let data = response.bytes().await?;
                let filename = extract_filename(&url, &content_type);
                let remote_name =
                    format_filename(&profile.filename_format, &file_name, &filename, &data);
                let uploaded = uploader.upload(&data, &remote_name).await?;
                Ok::<_, AppError>((url, uploaded.url))
            })
            .await;

            match result {
                Ok(Ok((old, new))) => {
                    replacements.insert(old.clone(), new.clone());
                    success_count += 1;
                    state_clone
                        .push_event(TaskEvent::Log(format!("上传成功：{old} → {new}")))
                        .await;
                }
                Ok(Err(e)) => {
                    failed.push(image.url.clone());
                    state
                        .push_event(TaskEvent::Log(format!("上传失败：{}，{e}", image.url)))
                        .await;
                }
                Err(e) => {
                    failed.push(image.url.clone());
                    state
                        .push_event(TaskEvent::Log(format!("任务异常：{e}")))
                        .await;
                }
            }
        }

        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| replacements.get(url).cloned());
        let status = if failed.is_empty() {
            FileStatus::Success
        } else {
            FileStatus::Failed
        };
        let note = if failed.is_empty() {
            format!("替换 {changed} 处")
        } else {
            format!("失败 {} 张，替换 {changed} 处", failed.len())
        };
        update_file(&state, index, new_content, status, note).await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    state
        .push_event(TaskEvent::Log(format!(
            "网络图床转换完成，成功 {success_count} 张"
        )))
        .await;
    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

/// 本地 → 图床：读取本地图片并上传，替换 Markdown。
pub async fn local_to_piced(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    image_dir: &Path,
) -> Result<(), AppError> {
    let uploader: SharedUploader = Arc::from(create_uploader(profile, secrets)?);
    let semaphore = ArcSemaphore::new(concurrency(profile, config));
    let semaphore = Arc::new(semaphore);
    let files = state.files.lock().await.clone();
    let total = files.len();

    for (index, file) in files.into_iter().enumerate() {
        if state.is_cancelled().await {
            break;
        }
        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut failed = Vec::new();

        for image in &file.images {
            if !crate::util::path_name::is_local_image_reference(&image.url) {
                continue;
            }
            let normalized = normalize_local_reference(&image.url);
            let local_path = if Path::new(&normalized).is_absolute() {
                PathBuf::from(&normalized)
            } else {
                join_relative(image_dir, &normalized)
            };
            let Ok(data) = std::fs::read(&local_path) else {
                failed.push(image.url.clone());
                continue;
            };
            let semaphore = semaphore.clone();
            let permit = semaphore.acquire_owned().await;
            let uploader = uploader.clone();
            let profile = profile.clone();
            let state_clone = state.clone();
            let url = image.url.clone();
            let failed_url = url.clone();
            let file_name = file.file_name.clone();
            let result = tokio::spawn(async move {
                let _permit = permit;
                let local_name = local_path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or("image.png")
                    .to_string();
                let remote_name =
                    format_filename(&profile.filename_format, &file_name, &local_name, &data);
                let uploaded = uploader.upload(&data, &remote_name).await?;
                Ok::<_, AppError>((url, uploaded.url))
            })
            .await;
            match result {
                Ok(Ok((old, new))) => {
                    replacements.insert(old.clone(), new.clone());
                    state_clone
                        .push_event(TaskEvent::Log(format!("本地图片上传成功：{old} → {new}")))
                        .await;
                }
                Ok(Err(e)) => {
                    failed.push(failed_url.clone());
                    state
                        .push_event(TaskEvent::Log(format!("本地图片上传失败：{e}")))
                        .await;
                }
                Err(e) => {
                    failed.push(failed_url);
                    state
                        .push_event(TaskEvent::Log(format!("任务异常：{e}")))
                        .await;
                }
            }
        }

        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| replacements.get(url).cloned());
        let status = if failed.is_empty() {
            FileStatus::Success
        } else {
            FileStatus::Failed
        };
        let note = if failed.is_empty() {
            format!("替换 {changed} 处")
        } else {
            format!("缺失/失败 {} 张，替换 {changed} 处", failed.len())
        };
        update_file(&state, index, new_content, status, note).await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

/// 网络 → 本地：下载网络图片到输出目录，并生成相对路径。
pub async fn remote_to_local(
    state: SharedTaskState,
    output_dir: &Path,
    request_timeout_seconds: u64,
) -> Result<(), AppError> {
    let client = http_client(request_timeout_seconds)?;
    let files = state.files.lock().await.clone();
    let total = files.len();

    for (index, file) in files.into_iter().enumerate() {
        if state.is_cancelled().await {
            break;
        }
        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut failed = Vec::new();
        let images_dir = output_dir
            .join(file.file_name.replace(".md", ""))
            .join("images");
        std::fs::create_dir_all(&images_dir).map_err(|e| AppError::io(&images_dir, e))?;

        for image in &file.images {
            if !image.url.starts_with("http://") && !image.url.starts_with("https://") {
                continue;
            }
            let response = match client.get(&image.url).send().await {
                Ok(r) => r,
                Err(e) => {
                    failed.push(image.url.clone());
                    state
                        .push_event(TaskEvent::Log(format!("下载失败：{e}")))
                        .await;
                    continue;
                }
            };
            let Ok(response) = response.error_for_status() else {
                failed.push(image.url.clone());
                continue;
            };
            let content_type = response
                .headers()
                .get("Content-Type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("image/png")
                .split(';')
                .next()
                .unwrap_or("image/png")
                .to_string();
            let data = match response.bytes().await {
                Ok(d) => d.to_vec(),
                Err(e) => {
                    failed.push(image.url.clone());
                    state
                        .push_event(TaskEvent::Log(format!("读取图片失败：{e}")))
                        .await;
                    continue;
                }
            };
            let filename = extract_filename(&image.url, &content_type);
            let target = images_dir.join(&filename);
            if let Err(e) = std::fs::write(&target, &data) {
                failed.push(image.url.clone());
                state
                    .push_event(TaskEvent::Log(format!("写入图片失败：{e}")))
                    .await;
                continue;
            }
            let dir_name = images_dir
                .file_name()
                .and_then(|v| v.to_str())
                .unwrap_or("images")
                .to_string();
            let relative = format!("{dir_name}/{filename}");
            replacements.insert(image.url.clone(), relative);
        }

        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| replacements.get(url).cloned());
        let status = if failed.is_empty() {
            FileStatus::Success
        } else {
            FileStatus::Failed
        };
        let note = if failed.is_empty() {
            format!("下载并替换 {changed} 处")
        } else {
            format!("失败 {} 张，替换 {changed} 处", failed.len())
        };
        update_file(&state, index, new_content, status, note).await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

pub async fn export_markdown(files: &[MarkdownFile], output_dir: &Path) -> Result<usize, AppError> {
    let mut count = 0;
    ensure_parent(output_dir)?;
    for file in files {
        let content = if file.converted_content.is_empty() {
            &file.content
        } else {
            &file.converted_content
        };
        if content.is_empty() {
            continue;
        }
        let target = output_dir.join(&file.file_name);
        std::fs::write(&target, content).map_err(|e| AppError::io(&target, e))?;
        count += 1;
    }
    Ok(count)
}

async fn update_file(
    state: &SharedTaskState,
    index: usize,
    content: String,
    status: FileStatus,
    note: String,
) {
    let mut files = state.files.lock().await;
    if let Some(file) = files.get_mut(index) {
        file.converted_content = content;
        file.status = status;
        file.note = note;
    }
}

fn http_client(timeout_seconds: u64) -> Result<Client, AppError> {
    Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_seconds.max(1)))
        .build()
        .map_err(|e| AppError::Network(e.to_string()))
}

fn concurrency(profile: &PicedProfile, config: &ManagerSnapshot) -> usize {
    let value = profile
        .config
        .get("concurrency")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(config.default_concurrency as usize);
    value.clamp(1, 10)
}

struct ArcSemaphore(std::sync::Arc<Semaphore>);

impl ArcSemaphore {
    fn new(permits: usize) -> Self {
        Self(std::sync::Arc::new(Semaphore::new(permits.max(1))))
    }

    async fn acquire_owned(&self) -> tokio::sync::OwnedSemaphorePermit {
        self.0
            .clone()
            .acquire_owned()
            .await
            .expect("semaphore closed")
    }
}

#[derive(Clone)]
pub struct ManagerSnapshot {
    pub default_concurrency: u8,
    pub request_timeout_seconds: u64,
}

/// 无状态上传器可安全按引用跨任务使用；这里用 Arc 包装 trait object。
type SharedUploader = Arc<dyn Uploader>;
