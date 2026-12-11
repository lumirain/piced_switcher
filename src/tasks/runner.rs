use crate::config::PicedProfile;
use crate::error::AppError;
use crate::markdown::{parser, FileStatus, MarkdownFile};
use crate::piced::{create_uploader, Uploader};
use crate::tasks::model::{SharedTaskState, TaskEvent};
use crate::util::path_name::{
    extract_filename, format_filename, join_relative, normalize_local_reference,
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

/// 链接整理：先把一个文件里所有网络图片（不论来自哪个图床）下载回来，
/// 再与本地图片一起统一上传到目标图床；替换链接后按图片来源图床删除旧图。
pub async fn refresh_links(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    image_dir: &Path,
    lang: crate::i18n::Lang,
    others: &[(PicedProfile, std::collections::HashMap<String, String>)],
) -> Result<(), AppError> {
    use crate::i18n::t;
    use crate::util::path_name::basename_of;

    let target_uploader: SharedUploader = Arc::from(create_uploader(profile, secrets)?);
    let client = http_client(config.request_timeout_seconds)?;

    // 按来源图床准备上传器缓存：目标图床优先，其他图床从已配置的资料里匹配。
    let mut uploader_cache: HashMap<String, Result<SharedUploader, AppError>> = HashMap::new();
    uploader_cache.insert(
        profile.piced_type.host_key().to_string(),
        Ok(target_uploader.clone()),
    );
    for (other_profile, other_secrets) in others {
        let key = other_profile.piced_type.host_key().to_string();
        uploader_cache
            .entry(key)
            .or_insert_with(|| create_uploader(other_profile, other_secrets).map(Arc::from));
    }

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

        let mut prepared: Vec<PreparedItem> = Vec::new();
        let mut per_file_failed = 0usize;

        // 第一步：收集图片字节。本地直接读取；网络图片先下载回来（不区分来源图床）。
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

            if is_local {
                let normalized = normalize_local_reference(&url);
                let path = if Path::new(&normalized).is_absolute() {
                    PathBuf::from(&normalized)
                } else {
                    join_relative(image_dir, &normalized)
                };
                match std::fs::read(&path) {
                    Ok(bytes) => prepared.push(PreparedItem {
                        old_url: url,
                        source_host: None,
                        data: bytes,
                        filename: basename_of(&normalized),
                    }),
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
                    }
                }
            } else {
                match download_image(&client, &url).await {
                    Ok((bytes, content_type)) => prepared.push(PreparedItem {
                        old_url: url.clone(),
                        source_host: Some(image.piced.clone()),
                        data: bytes,
                        filename: extract_filename(&url, &content_type),
                    }),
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
                    }
                }
            }
        }

        // 第二步：统一上传到目标图床。
        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut old_remotes: Vec<(String, String)> = Vec::new();
        let mut per_file_uploaded = 0usize;
        for item in prepared {
            let remote_name = format_filename(
                &profile.filename_format,
                &file.file_name,
                &item.filename,
                &item.data,
            );
            match target_uploader.upload(&item.data, &remote_name).await {
                Ok(uploaded) => {
                    per_file_uploaded += 1;
                    replacements.insert(item.old_url.clone(), uploaded.url.clone());
                    if let Some(host) = item.source_host {
                        old_remotes.push((item.old_url.clone(), host));
                    }
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("上传成功：{} → {}", item.old_url, uploaded.url),
                                &format!("Uploaded: {} → {}", item.old_url, uploaded.url),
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
                                &format!("上传失败：{}，{e}", item.old_url),
                                &format!("Upload failed: {}, {e}", item.old_url),
                            )
                            .to_string(),
                        ))
                        .await;
                }
            }
        }

        // 第三步：替换 Markdown 中的链接。
        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| replacements.get(url).cloned());

        // 第四步：删除旧图。按图片来源图床匹配对应配置；新图覆盖同一路径时不删除。
        let mut per_file_deleted = 0usize;
        let mut delete_failed = 0usize;
        for (old, host) in old_remotes {
            let Some(new_url) = replacements.get(&old) else {
                continue;
            };
            if *new_url == old {
                continue;
            }
            match uploader_cache.get(&host) {
                Some(Ok(uploader)) => match uploader.delete(&old).await {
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
                },
                Some(Err(e)) => {
                    delete_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!(
                                    "来源图床（{}）不可用，旧图需手动清理：{old}，{e}",
                                    host_label(&host)
                                ),
                                &format!(
                                    "Source host ({}) unavailable, clean up manually: {old}, {e}",
                                    host_label(&host)
                                ),
                            )
                            .to_string(),
                        ))
                        .await;
                }
                None => {
                    delete_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!(
                                    "未配置来源图床（{}），旧图需手动清理：{old}",
                                    host_label(&host)
                                ),
                                &format!(
                                    "No profile for source host ({}), clean up manually: {old}",
                                    host_label(&host)
                                ),
                            )
                            .to_string(),
                        ))
                        .await;
                }
            }
        }

        uploaded_total += per_file_uploaded;
        failed_total += per_file_failed;

        let status = if per_file_uploaded == 0 && per_file_failed == 0 {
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
        if delete_failed > 0 {
            note.push_str(t(
                lang,
                &format!("（{} 张旧图删除失败，需手动清理）", delete_failed),
                &format!(" ({} old files could not be deleted)", delete_failed),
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

struct PreparedItem {
    old_url: String,
    /// 来源图床键；本地图片为 None。
    source_host: Option<String>,
    data: Vec<u8>,
    filename: String,
}

fn host_label(host: &str) -> &'static str {
    match host {
        "github" => "GitHub",
        "gitee" => "Gitee",
        "gitlab" => "GitLab",
        "easyimage" => "EasyImage",
        "other" => "Other",
        _ => "Unknown",
    }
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
    std::fs::create_dir_all(output_dir).map_err(|e| AppError::io(output_dir, e))?;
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

#[cfg(test)]
mod refresh_tests {
    use super::*;
    use crate::config::PicedType;
    use crate::i18n::Lang;

    #[tokio::test]
    async fn refresh_mixed_hosts_collects_all_images_and_finishes() {
        let dir = std::env::temp_dir().join(format!("piced-refresh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52,
        ];
        std::fs::write(dir.join("local.png"), png).unwrap();
        let content = concat!(
            "# doc\n\n",
            "![local](local.png)\n",
            "![gh](https://raw.githubusercontent.com/o/r/main/a.png)\n",
            "![gitee](https://gitee.com/o/r/raw/master/c.png)\n"
        );
        let file = MarkdownFile::from_path("mixed.md", content.to_string());
        assert_eq!(file.local_image_count(), 1);
        assert_eq!(file.remote_image_count(), 2);
        assert_eq!(file.uniform_remote_host(), None);

        let state = SharedTaskState::new(vec![file]);
        let mut config = HashMap::new();
        config.insert(
            "api_url".to_string(),
            "http://127.0.0.1:1/upload".to_string(),
        );
        let profile = PicedProfile {
            id: "p1".to_string(),
            name: "target".to_string(),
            piced_type: PicedType::Generic,
            config,
            filename_format: "{md_stem}/{origin}".to_string(),
            is_default: true,
            notes: String::new(),
        };
        let secrets = HashMap::new();
        let snapshot = ManagerSnapshot {
            default_concurrency: 1,
            request_timeout_seconds: 5,
        };
        let others: Vec<(PicedProfile, HashMap<String, String>)> = Vec::new();

        let result = refresh_links(
            state.clone(),
            &snapshot,
            &profile,
            &secrets,
            &dir,
            Lang::Zh,
            &others,
        )
        .await;
        assert!(result.is_ok());

        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        assert!(events
            .iter()
            .any(|e| matches!(e, TaskEvent::FileUpdated { .. })));
        let logs: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                TaskEvent::Log(m) => Some(m.clone()),
                _ => None,
            })
            .collect();
        // 沙箱内远端不可达：下载或上传失败必须被记录，而不是 panic / 静默。
        assert!(logs
            .iter()
            .any(|l| l.contains("下载失败") || l.contains("上传失败")));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::*;
    use crate::config::PicedType;

    fn generic_profile() -> PicedProfile {
        let mut config = HashMap::new();
        config.insert(
            "api_url".to_string(),
            "http://127.0.0.1:1/upload".to_string(),
        );
        PicedProfile {
            id: "p1".to_string(),
            name: "target".to_string(),
            piced_type: PicedType::Generic,
            config,
            filename_format: "{md_stem}/{origin}".to_string(),
            is_default: true,
            notes: String::new(),
        }
    }

    fn snapshot() -> ManagerSnapshot {
        ManagerSnapshot {
            default_concurrency: 1,
            request_timeout_seconds: 5,
        }
    }

    fn png_bytes() -> Vec<u8> {
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52,
        ]
    }

    #[tokio::test]
    async fn remote_to_piced_finishes_gracefully_on_unreachable_target() {
        let content = "![a](https://raw.githubusercontent.com/o/r/main/a.png)\n";
        let state =
            SharedTaskState::new(vec![MarkdownFile::from_path("a.md", content.to_string())]);
        let profile = generic_profile();
        let secrets = HashMap::new();

        let result = remote_to_piced(state.clone(), &snapshot(), &profile, &secrets).await;
        assert!(result.is_ok());
        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        assert!(events
            .iter()
            .any(|e| matches!(e, TaskEvent::FileUpdated { .. })));
    }

    #[tokio::test]
    async fn local_to_piced_finishes_gracefully_on_unreachable_target() {
        let dir = std::env::temp_dir().join(format!("piced-local-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("local.png"), png_bytes()).unwrap();
        let content = "![local](local.png)\n";
        let state =
            SharedTaskState::new(vec![MarkdownFile::from_path("b.md", content.to_string())]);
        let profile = generic_profile();
        let secrets = HashMap::new();

        let result = local_to_piced(state.clone(), &snapshot(), &profile, &secrets, &dir).await;
        assert!(result.is_ok());
        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        assert!(events
            .iter()
            .any(|e| matches!(e, TaskEvent::FileUpdated { .. })));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn remote_to_local_finishes_gracefully_on_unreachable_source() {
        let dir = std::env::temp_dir().join(format!("piced-r2l-{}", std::process::id()));
        let content = "![a](https://raw.githubusercontent.com/o/r/main/a.png)\n";
        let state =
            SharedTaskState::new(vec![MarkdownFile::from_path("c.md", content.to_string())]);

        let result = remote_to_local(state.clone(), &dir, 5).await;
        assert!(result.is_ok());
        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        assert!(events
            .iter()
            .any(|e| matches!(e, TaskEvent::FileUpdated { .. })));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn export_markdown_writes_original_content_when_unconverted() {
        let dir = std::env::temp_dir().join(format!("piced-export-{}", std::process::id()));
        let file = MarkdownFile::from_path("d.md", "# hello\n![a](local.png)\n".to_string());
        let count = export_markdown(std::slice::from_ref(&file), &dir)
            .await
            .unwrap();
        assert_eq!(count, 1);
        let written = std::fs::read_to_string(dir.join("d.md")).unwrap();
        assert!(written.contains("local.png"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
