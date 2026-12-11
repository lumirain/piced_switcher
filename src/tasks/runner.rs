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

/// 更新图片路径：把旧图床图片下载回来后，与本地图片一起重新上传到同一图床，
/// 再删除旧图，保证图床上不会留下两份相同的图片。
pub async fn refresh_links(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    image_dir: &Path,
    lang: crate::i18n::Lang,
) -> Result<(), AppError> {
    use crate::i18n::t;
    use crate::util::path_name::basename_of;

    let uploader: SharedUploader = Arc::from(create_uploader(profile, secrets)?);
    let supports_delete = uploader.supports_delete();
    let client = http_client(config.request_timeout_seconds)?;
    let host_key = profile.piced_type.host_key();
    let files = state.files.lock().await.clone();
    let total = files.len();
    let mut uploaded_total = 0usize;
    let mut deleted_total = 0usize;
    let mut failed_total = 0usize;

    for (index, file) in files.into_iter().enumerate() {
        if state.is_cancelled().await {
            break;
        }
        state
            .push_event(TaskEvent::Log(
                t(
                    lang,
                    &format!("整理文件：{}", file.file_name),
                    &format!("Refreshing {}", file.file_name),
                )
                .to_string(),
            ))
            .await;

        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut old_remotes: Vec<String> = Vec::new();
        let mut per_file_failed = 0usize;
        let mut per_file_uploaded = 0usize;
        let mut foreign_skipped = 0usize;

        for image in &file.images {
            if state.is_cancelled().await {
                break;
            }
            let url = image.url.trim().to_string();
            let is_local = crate::util::path_name::is_local_image_reference(&url);
            let is_remote = url.to_lowercase().starts_with("http://")
                || url.to_lowercase().starts_with("https://");
            if !is_local && !is_remote {
                continue;
            }

            // 1) 取得图片字节：本地读取，或从旧图床下载
            let (data, filename) = if is_local {
                let normalized = normalize_local_reference(&url);
                let path = if Path::new(&normalized).is_absolute() {
                    PathBuf::from(&normalized)
                } else {
                    join_relative(image_dir, &normalized)
                };
                match std::fs::read(&path) {
                    Ok(bytes) => (bytes, basename_of(&normalized)),
                    Err(_) => {
                        per_file_failed += 1;
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("本地图片读取失败：{url}"),
                                    &format!("Failed to read local image: {url}"),
                                )
                                .to_string(),
                            ))
                            .await;
                        continue;
                    }
                }
            } else {
                if image.piced != host_key {
                    foreign_skipped += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("跳过来自其他图床的图片：{url}"),
                                &format!("Skipped image from another host: {url}"),
                            )
                            .to_string(),
                        ))
                        .await;
                    continue;
                }
                match download_image(&client, &url).await {
                    Ok((bytes, content_type)) => (bytes, extract_filename(&url, &content_type)),
                    Err(e) => {
                        per_file_failed += 1;
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("旧图下载失败：{url}，{e}"),
                                    &format!("Failed to download old image: {url}, {e}"),
                                )
                                .to_string(),
                            ))
                            .await;
                        continue;
                    }
                }
            };

            // 2) 重新上传到同一图床
            let remote_name =
                format_filename(&profile.filename_format, &file.file_name, &filename, &data);
            match uploader.upload(&data, &remote_name).await {
                Ok(uploaded) => {
                    per_file_uploaded += 1;
                    replacements.insert(url.clone(), uploaded.url.clone());
                    if is_remote {
                        old_remotes.push(url.clone());
                    }
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("上传成功：{url} → {}", uploaded.url),
                                &format!("Uploaded: {url} → {}", uploaded.url),
                            )
                            .to_string(),
                        ))
                        .await;
                }
                Err(e) => {
                    per_file_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("上传失败：{url}，{e}"),
                                &format!("Upload failed: {url}, {e}"),
                            )
                            .to_string(),
                        ))
                        .await;
                }
            }
        }

        // 3) 替换 Markdown 中的链接
        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| replacements.get(url).cloned());

        // 4) 删除旧图（仅删除已成功替换、且路径确实变了的旧文件）
        let mut per_file_deleted = 0usize;
        let mut delete_failed = 0usize;
        for old in &old_remotes {
            let Some(new_url) = replacements.get(old) else {
                continue;
            };
            if new_url == old {
                // 新图覆盖了同一个路径，图床本来就只有一份
                continue;
            }
            if !supports_delete {
                delete_failed += 1;
                continue;
            }
            match uploader.delete(old).await {
                Ok(_) => {
                    per_file_deleted += 1;
                    deleted_total += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("已删除旧图：{old}"),
                                &format!("Deleted old image: {old}"),
                            )
                            .to_string(),
                        ))
                        .await;
                }
                Err(e) => {
                    delete_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("旧图删除失败：{old}，{e}"),
                                &format!("Failed to delete old image: {old}, {e}"),
                            )
                            .to_string(),
                        ))
                        .await;
                }
            }
        }

        uploaded_total += per_file_uploaded;
        failed_total += per_file_failed;

        let status = if per_file_uploaded == 0 && per_file_failed == 0 && foreign_skipped == 0 {
            FileStatus::Skipped
        } else if per_file_failed == 0 {
            FileStatus::Success
        } else {
            FileStatus::Failed
        };
        let mut note = t(
            lang,
            &format!(
                "上传 {} 张，替换 {} 处，删除旧图 {} 张",
                per_file_uploaded, changed, per_file_deleted
            ),
            &format!(
                "{} uploaded, {} links replaced, {} old files deleted",
                per_file_uploaded, changed, per_file_deleted
            ),
        )
        .to_string();
        if delete_failed > 0 && !supports_delete {
            note.push_str(t(
                lang,
                "（该图床不支持删除，旧图需手动清理）",
                " (host has no delete API, clean up manually)",
            ));
        } else if delete_failed > 0 {
            note.push_str(t(
                lang,
                &format!("（{} 张旧图删除失败）", delete_failed),
                &format!(" ({} deletions failed)", delete_failed),
            ));
        }
        if foreign_skipped > 0 {
            note.push_str(t(
                lang,
                &format!("（跳过 {} 张其他图床图片）", foreign_skipped),
                &format!(" ({} images from other hosts skipped)", foreign_skipped),
            ));
        }

        update_file(&state, index, new_content, status, note).await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    state
        .push_event(TaskEvent::Log(
            t(
                lang,
                &format!(
                    "整理完成：上传 {uploaded_total} 张，删除旧图 {deleted_total} 张，失败 {failed_total} 张"
                ),
                &format!(
                    "Done: {uploaded_total} uploaded, {deleted_total} deleted, {failed_total} failed"
                ),
            )
            .to_string(),
        ))
        .await;
    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

async fn download_image(client: &Client, url: &str) -> Result<(Vec<u8>, String), AppError> {
    let response = client.get(url).send().await?;
    let response = response.error_for_status()?;
    let content_type = response
        .headers()
        .get("Content-Type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .split(';')
        .next()
        .unwrap_or("image/png")
        .to_string();
    let data = response.bytes().await?.to_vec();
    Ok((data, content_type))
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
    state
        .push_event(TaskEvent::FileUpdated {
            index,
            content,
            note,
            status,
        })
        .await;
    let mut files = state.files.lock().await;
    if let Some(file) = files.get_mut(index) {
        file.converted_content = String::new();
        file.status = status;
        file.note = String::new();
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
