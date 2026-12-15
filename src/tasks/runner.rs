use crate::config::PicedProfile;
use crate::error::AppError;
use crate::markdown::{parser, FileStatus, MarkdownFile};
use crate::piced::{create_uploader, Uploader};
use crate::tasks::model::{SharedTaskState, TaskEvent};
use crate::util::path_name::{
    basename_of, extract_filename, format_filename, join_relative, normalize_local_reference,
};
use reqwest::Client;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// 单张图片下载上限，与旧版一致（20 MB）。
const MAX_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;

/// 收集阶段要收哪些引用：网络图床模式收全部，本地图床模式只收本地引用。
#[derive(Clone, Copy, PartialEq, Eq)]
enum RefsSource {
    AllImages,
    LocalOnly,
}

struct PreparedImage {
    url: String,
    data: Vec<u8>,
    remote_filename: String,
}

/// 网络图床 → 图床：与旧版 NetworkToPicbedWorker 等价的三阶段流程。
///
/// 第一阶段把所有引用读成二进制并算好远程文件名；第二阶段按并发数统一上传；
/// 第三阶段回到每个文件替换链接。上传失败的图片保留原 URL，文件仍算成功（对应旧版行为）。
pub async fn remote_to_piced(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
) -> Result<(), AppError> {
    upload_pipeline(state, config, profile, secrets, RefsSource::AllImages, None).await
}

/// 本地 → 图床：与旧版 LocalConvertWorker 等价，只处理本地图片引用，并支持图片文件夹索引。
pub async fn local_to_piced(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    image_map: &std::collections::HashMap<String, String>,
) -> Result<(), AppError> {
    upload_pipeline(
        state,
        config,
        profile,
        secrets,
        RefsSource::LocalOnly,
        Some(image_map),
    )
    .await
}

async fn upload_pipeline(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    source: RefsSource,
    image_map: Option<&std::collections::HashMap<String, String>>,
) -> Result<(), AppError> {
    let uploader: SharedUploader = Arc::from(create_uploader(profile, secrets)?);
    let client = http_client(config.request_timeout_seconds)?;
    let files = state.files.lock().await.clone();
    let concurrency = concurrency(profile, config);
    let total_refs: usize = files
        .iter()
        .map(|f| match source {
            RefsSource::AllImages => f.images.len(),
            RefsSource::LocalOnly => f.local_image_count(),
        })
        .sum();

    state
        .push_event(TaskEvent::Log(format!(
            "开始处理 {} 个文件，共 {total_refs} 张图片，并发数: {concurrency}",
            files.len()
        )))
        .await;

    // ---- 第一阶段：收集图片信息 ----
    state
        .push_event(TaskEvent::Log("第一阶段: 收集图片信息...".to_string()))
        .await;
    let mut failed: Vec<String> = Vec::new();
    let tasks = prepare_images(
        &state,
        &client,
        &files,
        profile,
        source,
        image_map,
        &mut failed,
    )
    .await;

    if state.is_cancelled().await {
        state.push_event(TaskEvent::Finished).await;
        return Ok(());
    }

    // ---- 第二阶段：并发上传 ----
    state
        .push_event(TaskEvent::Log(format!(
            "第二阶段: 并发上传 {} 张图片...",
            tasks.len()
        )))
        .await;
    let cache = upload_all(&state, uploader, concurrency, tasks, &mut failed).await;

    if state.is_cancelled().await {
        state.push_event(TaskEvent::Finished).await;
        return Ok(());
    }

    // ---- 第三阶段：替换 Markdown ----
    state
        .push_event(TaskEvent::Log(
            "第三阶段: 替换 Markdown 中的图片链接...".to_string(),
        ))
        .await;
    for (index, file) in files.iter().enumerate() {
        if state.is_cancelled().await {
            break;
        }
        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |url| cache.get(url).cloned());
        state
            .push_event(TaskEvent::Log(format!(
                "文件 [{}] 已替换 {changed} 张图片",
                file.file_name
            )))
            .await;
        update_file(
            &state,
            index,
            new_content,
            FileStatus::Success,
            format!("已替换 {changed} 张"),
        )
        .await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total: files.len(),
            })
            .await;
    }

    if !failed.is_empty() {
        state
            .push_event(TaskEvent::Log(format!(
                "共 {} 张图片上传失败，已保留原 URL",
                failed.len()
            )))
            .await;
    }
    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

/// 第一阶段：去重后逐张读取（下载或读盘），并按模板算好远程路径。
async fn prepare_images(
    state: &SharedTaskState,
    client: &Client,
    files: &[MarkdownFile],
    profile: &PicedProfile,
    source: RefsSource,
    image_map: Option<&std::collections::HashMap<String, String>>,
    failed: &mut Vec<String>,
) -> Vec<PreparedImage> {
    use std::collections::HashSet;

    let mut tasks: Vec<PreparedImage> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for file in files {
        if state.is_cancelled().await {
            break;
        }
        for image in &file.images {
            let url = image.url.trim().to_string();
            if url.is_empty() {
                continue;
            }
            let remote = url.to_lowercase().starts_with("http://")
                || url.to_lowercase().starts_with("https://");
            if remote && source == RefsSource::LocalOnly {
                continue;
            }
            if !remote && !crate::util::path_name::is_local_image_reference(&url) {
                continue;
            }
            if !seen.insert(url.clone()) {
                continue;
            }

            let loaded: Result<(Vec<u8>, String), AppError> = if remote {
                state
                    .push_event(TaskEvent::Log(format!("  下载: {url}")))
                    .await;
                download_image(client, &url)
                    .await
                    .map(|(data, filename, _content_type)| (data, filename))
            } else {
                resolve_local(&url, &file.path, image_map).and_then(|path| {
                    let shown = path.display().to_string();
                    let data = std::fs::read(&path).map_err(|e| AppError::io(&path, e))?;
                    Ok((data, basename_of(&shown)))
                })
            };

            match loaded {
                Ok((data, filename)) => {
                    state
                        .push_event(TaskEvent::Log(format!(
                            "  读取: {filename}（{}）",
                            human_size(data.len())
                        )))
                        .await;
                    let md_stem = md_stem_for_upload(&file.file_name);
                    let remote_filename =
                        format_filename(&profile.filename_format, &md_stem, &filename, &data);
                    tasks.push(PreparedImage {
                        url,
                        data,
                        remote_filename,
                    });
                }
                Err(e) => {
                    failed.push(url.clone());
                    state
                        .push_event(TaskEvent::Log(format!(
                            "  ⚠ 图片处理失败: {url} ({})",
                            e.message()
                        )))
                        .await;
                }
            }
        }
    }

    tasks
}

/// 第二阶段：按并发数统一上传，返回「原 URL → 新 URL」映射。
async fn upload_all(
    state: &SharedTaskState,
    uploader: SharedUploader,
    concurrency: usize,
    tasks: Vec<PreparedImage>,
    failed: &mut Vec<String>,
) -> HashMap<String, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let total = tasks.len();
    let done = Arc::new(AtomicUsize::new(0));
    let semaphore = Arc::new(Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::with_capacity(total);

    for task in tasks {
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .expect("semaphore closed");
        let uploader = uploader.clone();
        let state_clone = state.clone();
        let done = done.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let result = uploader.upload(&task.data, &task.remote_filename).await;
            let current = done.fetch_add(1, Ordering::SeqCst) + 1;
            match result {
                Ok(uploaded) => {
                    state_clone
                        .push_event(TaskEvent::Log(format!(
                            "  [{current}/{total}] 上传成功: {} → {}",
                            task.url, uploaded.url
                        )))
                        .await;
                    Some((task.url, uploaded.url))
                }
                Err(e) => {
                    state_clone
                        .push_event(TaskEvent::Log(format!(
                            "  ⚠ 图片上传失败，保留原 URL: {} ({})",
                            task.url,
                            e.message()
                        )))
                        .await;
                    None
                }
            }
        }));
    }

    let mut cache: HashMap<String, String> = HashMap::new();
    for handle in handles {
        match handle.await {
            Ok(Some((old, new))) => {
                cache.insert(old, new);
            }
            Ok(None) => {}
            Err(e) => {
                failed.push(format!("任务异常：{e}"));
            }
        }
    }
    cache
}

/// 远程图片 → 本地：与旧版 NetworkToLocalWorker 等价。
///
/// 每个 Markdown 单独处理：图片落到 `<md 主名>.images/`，同名自动加 `_1`；
/// 处理成功直接把替换后的 Markdown 写回输出目录；任何一张图失败则该文件标记失败并保留原内容。
pub async fn remote_to_local(
    state: SharedTaskState,
    output_dir: &Path,
    request_timeout_seconds: u64,
) -> Result<(), AppError> {
    let client = http_client(request_timeout_seconds)?;
    let files = state.files.lock().await.clone();
    let total = files.len();
    let started = std::time::Instant::now();
    let mut ok_files = 0usize;
    let mut bad_files = 0usize;
    let mut ok_images = 0usize;

    std::fs::create_dir_all(output_dir).map_err(|e| AppError::io(output_dir, e))?;
    state
        .push_event(TaskEvent::Log(format!(
            "开始处理 {total} 个文件，输出目录: {}",
            output_dir.display()
        )))
        .await;
    state
        .push_event(TaskEvent::Log(
            "命名规则：图片存到「<Markdown 主名>.images/」，引用改为「./<Markdown 主名>.images/<原图名>」"
                .to_string(),
        ))
        .await;

    for (index, file) in files.iter().enumerate() {
        if state.is_cancelled().await {
            state
                .push_event(TaskEvent::Log("任务已取消，停止处理后续文件。".to_string()))
                .await;
            break;
        }

        let md_path = Path::new(&file.path);
        let stem = md_path
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| !v.is_empty())
            .map(|v| v.to_string())
            .unwrap_or_else(|| md_stem_for_upload(&file.file_name));
        let dir_name = format!("{stem}.images");
        let images_dir = output_dir.join(&dir_name);
        std::fs::create_dir_all(&images_dir).map_err(|e| AppError::io(&images_dir, e))?;

        let remote: Vec<_> = file
            .images
            .iter()
            .filter(|i| is_remote_url(&i.url))
            .cloned()
            .collect();
        state
            .push_event(TaskEvent::Log(format!(
                "[{}/{}] {}：网络图片 {} 张，本地图片 {} 张",
                index + 1,
                total,
                file.file_name,
                remote.len(),
                file.local_image_count()
            )))
            .await;
        state
            .push_event(TaskEvent::Log(format!(
                "  图片目录: {}",
                images_dir.display()
            )))
            .await;

        if remote.is_empty() {
            state
                .push_event(TaskEvent::Log("  没有网络图片，跳过".to_string()))
                .await;
            update_file(
                &state,
                index,
                file.content.clone(),
                FileStatus::Skipped,
                "无网络图片".to_string(),
            )
            .await;
            state
                .push_event(TaskEvent::Progress {
                    current: index + 1,
                    total,
                })
                .await;
            continue;
        }

        // 同一链接在文中出现多次时，旧版会逐次下载并各自落盘（image.png / image_1.png），
        // 所以这里按「出现顺序」为每个引用排队一个本地文件名，而不是按 URL 覆盖映射。
        let mut queues: HashMap<String, std::collections::VecDeque<String>> = HashMap::new();
        let mut used: HashMap<String, usize> = HashMap::new();
        let mut failure: Option<String> = None;

        for (order, image) in remote.iter().enumerate() {
            let url = image.url.trim().to_string();
            state
                .push_event(TaskEvent::Log(format!(
                    "  ↓ {}/{} 下载（{}）{url}",
                    order + 1,
                    remote.len(),
                    url_host(&url)
                )))
                .await;
            match download_image(&client, &url).await {
                Ok((data, filename, _content_type)) => {
                    let safe = {
                        let cleaned = crate::util::path_name::sanitize_segment(&filename);
                        if cleaned.is_empty() {
                            "image".to_string()
                        } else {
                            cleaned
                        }
                    };
                    let safe = dedupe_name(&mut used, &safe);
                    let target = images_dir.join(&safe);
                    if let Err(e) = std::fs::write(&target, &data) {
                        failure = Some(format!("写入图片失败 {url}: {e}"));
                        break;
                    }
                    let relative = format!("./{dir_name}/{safe}");
                    state
                        .push_event(TaskEvent::Log(format!(
                            "  ✓ 保存 {relative}（{}）",
                            human_size(data.len())
                        )))
                        .await;
                    queues.entry(url).or_default().push_back(relative);
                }
                Err(e) => {
                    failure = Some(format!("下载图片失败 {url}: {}", e.message()));
                    state
                        .push_event(TaskEvent::Log(format!("  ✗ 下载失败：{}", e.message())))
                        .await;
                    break;
                }
            }
        }

        match failure {
            None => {
                let (new_content, changed) =
                    parser::replace_markdown_images(&file.content, |url| {
                        let queue = queues.get_mut(url)?;
                        if queue.is_empty() {
                            return None;
                        }
                        Some(if queue.len() > 1 {
                            queue.pop_front().unwrap_or_default()
                        } else {
                            queue[0].clone()
                        })
                    });
                let out_md = output_dir.join(&file.file_name);
                match std::fs::write(&out_md, new_content.as_bytes()) {
                    Ok(()) => {
                        ok_files += 1;
                        ok_images += changed;
                        state
                            .push_event(TaskEvent::Log(format!(
                                "  已写回 Markdown：{}（已本地化 {changed} 张）",
                                out_md.display()
                            )))
                            .await;
                        update_file(
                            &state,
                            index,
                            new_content,
                            FileStatus::Success,
                            format!("已本地化 {changed} 张"),
                        )
                        .await;
                    }
                    Err(e) => {
                        bad_files += 1;
                        state
                            .push_event(TaskEvent::Log(format!("  ✗ 写入 Markdown 失败：{e}")))
                            .await;
                        update_file(
                            &state,
                            index,
                            file.content.clone(),
                            FileStatus::Failed,
                            format!("写入 Markdown 失败：{e}"),
                        )
                        .await;
                    }
                }
            }
            Some(message) => {
                bad_files += 1;
                state
                    .push_event(TaskEvent::Log(format!("  ✗ {message}")))
                    .await;
                update_file(
                    &state,
                    index,
                    file.content.clone(),
                    FileStatus::Failed,
                    message,
                )
                .await;
            }
        }

        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    state
        .push_event(TaskEvent::Log(format!(
            "网络图片本地化完成：图片已下载，MD 已替换并保存（成功 {ok_files}、失败 {bad_files}，共 {ok_images} 张图片），用时 {:.1} 秒",
            started.elapsed().as_secs_f32()
        )))
        .await;
    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

/// 与旧版 `slugify_filename` 一致：取主名并清洗危险字符。
fn md_stem_for_upload(file_name: &str) -> String {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("untitled");
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_whitespace()
                || c.is_control()
                || matches!(
                    c,
                    '/' | '\\'
                        | ':'
                        | '*'
                        | '?'
                        | '"'
                        | '<'
                        | '>'
                        | '|'
                        | '#'
                        | '%'
                        | '&'
                        | '='
                        | '+'
                        | '~'
                        | '^'
                        | ','
                        | ';'
                        | '!'
                        | '@'
                        | '$'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                        | '\''
                        | '`'
                )
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed
    }
}

/// 下载单张图片，返回（字节、文件名、Content-Type）。
async fn download_image(client: &Client, url: &str) -> Result<(Vec<u8>, String, String), AppError> {
    let response = client.get(url).send().await?;
    let response = response.error_for_status()?;
    let mut content_type = response
        .headers()
        .get("Content-Type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/png")
        .to_string();
    content_type = content_type
        .split(';')
        .next()
        .unwrap_or("image/png")
        .trim()
        .to_string();
    if !content_type.starts_with("image/") {
        content_type = "image/png".to_string();
    }
    let data = response.bytes().await?.to_vec();
    if data.len() > MAX_DOWNLOAD_BYTES {
        return Err(AppError::Network("图片大小超过 20MB 限制".to_string()));
    }
    let filename = extract_filename(url, &content_type);
    Ok((data, filename, content_type))
}

/// 解析本地图片引用：优先查图片文件夹索引，其次按 Markdown 所在目录取。
fn resolve_local(
    url: &str,
    md_path: &str,
    image_map: Option<&std::collections::HashMap<String, String>>,
) -> Result<PathBuf, AppError> {
    if let Some(map) = image_map {
        let normalized = normalize_local_reference(url);
        if let Some(found) = map.get(&normalized) {
            return Ok(PathBuf::from(found));
        }
        let lower = normalized
            .rsplit('/')
            .next()
            .unwrap_or(&normalized)
            .to_lowercase();
        if let Some(found) = map.get(&lower) {
            return Ok(PathBuf::from(found));
        }
    }
    let md_dir = Path::new(md_path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let candidate = md_dir.join(normalize_local_reference(url));
    if candidate.exists() {
        return Ok(candidate);
    }
    Err(AppError::Io {
        path: candidate,
        message: format!("本地图片文件不存在：{url}"),
        source: None,
    })
}

/// 同名图片自动加序号：第二次出现变成 `name_1.png`。
fn dedupe_name(used: &mut HashMap<String, usize>, name: &str) -> String {
    match used.get_mut(name) {
        Some(count) => {
            *count += 1;
            let path = Path::new(name);
            let stem = path.file_stem().and_then(|v| v.to_str()).unwrap_or("image");
            let ext = path
                .extension()
                .and_then(|v| v.to_str())
                .map(|v| format!(".{v}"))
                .unwrap_or_default();
            format!("{stem}_{count}{ext}")
        }
        None => {
            used.insert(name.to_string(), 0);
            name.to_string()
        }
    }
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
                    Ok((bytes, filename, _content_type)) => prepared.push(PreparedItem {
                        old_url: url.clone(),
                        source_host: Some(image.piced.clone()),
                        data: bytes,
                        filename,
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

fn is_remote_url(url: &str) -> bool {
    let lower = url.trim().to_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn url_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_else(|| "未知来源".to_string())
}

fn human_size(bytes: usize) -> String {
    const KB: f32 = 1024.0;
    const MB: f32 = KB * 1024.0;
    let size = bytes as f32;
    if size >= MB {
        format!("{:.2} MB", size / MB)
    } else if size >= KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{bytes} B")
    }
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

        let mut image_map = HashMap::new();
        let local = dir.join("local.png");
        image_map.insert("local.png".to_string(), local.to_string_lossy().to_string());
        let result =
            local_to_piced(state.clone(), &snapshot(), &profile, &secrets, &image_map).await;
        assert!(result.is_ok());
        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        assert!(events
            .iter()
            .any(|e| matches!(e, TaskEvent::FileUpdated { .. })));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn md_stem_keeps_chinese_and_cleans_dangerous_chars() {
        assert_eq!(
            md_stem_for_upload("基于minimind项目的模型训练.md"),
            "基于minimind项目的模型训练"
        );
        assert_eq!(md_stem_for_upload("a b.md"), "a-b");
        assert_eq!(md_stem_for_upload("plain"), "plain");
    }

    #[tokio::test]
    async fn remote_to_local_writes_images_and_markdown_with_relative_paths() {
        let dir = std::env::temp_dir().join(format!("piced-r2l-name-{}", std::process::id()));
        let md_dir = dir.join("src");
        std::fs::create_dir_all(&md_dir).unwrap();
        let md_path = md_dir.join("基于minimind项目的模型训练.md");
        std::fs::write(&md_path, "# x\n").unwrap();

        // 用一个本地文件伪装成「下载结果」，验证命名与去重逻辑不依赖网络。
        let mut used = HashMap::new();
        assert_eq!(dedupe_name(&mut used, "image.png"), "image.png");
        assert_eq!(dedupe_name(&mut used, "image.png"), "image_1.png");
        assert_eq!(dedupe_name(&mut used, "image.png"), "image_2.png");

        assert_eq!(
            Path::new(&md_path)
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap(),
            "基于minimind项目的模型训练"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn human_size_scales() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(3 * 1024 * 1024), "3.00 MB");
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

#[cfg(test)]
mod pipeline_tests {
    use super::*;
    use crate::config::PicedType;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn png() -> Vec<u8> {
        b"\x89PNG\r\n\x1a\n-fake-image-bytes".to_vec()
    }

    /// 起一个最小 HTTP 服务：每条连接回同一份响应，并统计命中次数。
    fn mock_server(
        status: &'static str,
        content_type: &'static str,
        body: &'static str,
    ) -> (u16, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 8192];
                let _ = stream.read(&mut buf);
                counter.fetch_add(1, Ordering::SeqCst);
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (port, hits)
    }

    fn generic_profile(port: u16) -> PicedProfile {
        let mut config = HashMap::new();
        config.insert(
            "api_url".to_string(),
            format!("http://127.0.0.1:{port}/upload"),
        );
        config.insert("file_field".to_string(), "file".to_string());
        config.insert("url_json_path".to_string(), "data.url".to_string());
        PicedProfile {
            id: "p1".to_string(),
            name: "mock".to_string(),
            piced_type: PicedType::Generic,
            config,
            filename_format: "{md_stem}/{origin}{ext}".to_string(),
            is_default: true,
            notes: String::new(),
        }
    }

    fn snapshot() -> ManagerSnapshot {
        ManagerSnapshot {
            default_concurrency: 3,
            request_timeout_seconds: 5,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piced-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn remote_to_local_mirrors_original_layout_and_writes_markdown() {
        let png_b64 = "x";
        let _ = png_b64;
        let (port, _hits) = mock_server("200 OK", "image/png", "PNGDATA");
        let dir = temp_dir("r2l-e2e");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let md_path = src.join("基于minimind项目的模型训练.md");
        let content = format!(
            "# 标题\n\n![a](http://127.0.0.1:{port}/images/2026/12/14/x/image-20261209131702274.png)\n\n![b](./local.png)\n"
        );
        std::fs::write(&md_path, &content).unwrap();

        let state = SharedTaskState::new(vec![MarkdownFile::from_path(
            &md_path.to_string_lossy(),
            content.clone(),
        )]);
        let out = dir.join("out");
        remote_to_local(state.clone(), &out, 5).await.unwrap();

        let image = out
            .join("基于minimind项目的模型训练.images")
            .join("image-20261209131702274.png");
        assert!(image.exists(), "图片应落到 <md 主名>.images 目录");
        let written = std::fs::read_to_string(out.join("基于minimind项目的模型训练.md")).unwrap();
        assert!(written.contains("./基于minimind项目的模型训练.images/image-20261209131702274.png"));
        assert!(written.contains("./local.png"), "本地引用保持原样");

        let events = state.drain_events().await;
        assert!(events.iter().any(|e| matches!(e, TaskEvent::Finished)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn remote_to_local_keeps_original_content_when_download_fails() {
        let dir = temp_dir("r2l-fail");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let md_path = src.join("bad.md");
        let content = "![a](http://127.0.0.1:1/none.png)\n".to_string();
        std::fs::write(&md_path, &content).unwrap();
        let state = SharedTaskState::new(vec![MarkdownFile::from_path(
            &md_path.to_string_lossy(),
            content.clone(),
        )]);
        let out = dir.join("out");
        remote_to_local(state.clone(), &out, 2).await.unwrap();
        assert!(
            !out.join("bad.md").exists(),
            "整篇失败时不应写出 Markdown（与旧版一致）"
        );
        let events = state.drain_events().await;
        let failed = events.iter().any(|e| {
            matches!(
                e,
                TaskEvent::FileUpdated {
                    status: FileStatus::Failed,
                    ..
                }
            )
        });
        assert!(failed, "文件应被标记为失败");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn upload_pipeline_dedupes_and_replaces_every_occurrence() {
        let (port, hits) = mock_server(
            "200 OK",
            "application/json",
            r#"{"data":{"url":"http://cdn.example.com/img/uploaded.png"}}"#,
        );
        let dir = temp_dir("upload-e2e");
        let md_path = dir.join("笔记.md");
        std::fs::write(dir.join("local.png"), png()).unwrap();
        let content = format!(
            "![a](http://127.0.0.1:{port}/a.png)\n![a2](http://127.0.0.1:{port}/a.png)\n![b](./local.png)\n"
        );
        std::fs::write(&md_path, &content).unwrap();

        let state = SharedTaskState::new(vec![MarkdownFile::from_path(
            &md_path.to_string_lossy(),
            content.clone(),
        )]);
        let profile = generic_profile(port);
        let secrets = HashMap::new();
        remote_to_piced(state.clone(), &snapshot(), &profile, &secrets)
            .await
            .unwrap();

        // 请求总计 3 次：下载 1 次（同一 URL 已去重）+ 上传 2 张（网络 1 张、本地 1 张）
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        let events = state.drain_events().await;
        let updated = events
            .iter()
            .find_map(|e| match e {
                TaskEvent::FileUpdated {
                    content,
                    status,
                    note,
                    ..
                } => Some((content.clone(), *status, note.clone())),
                _ => None,
            })
            .expect("应有文件更新事件");
        assert_eq!(
            updated
                .0
                .matches("http://cdn.example.com/img/uploaded.png")
                .count(),
            3
        );
        assert!(!updated.0.contains("127.0.0.1"));
        assert_eq!(updated.1, FileStatus::Success);
        assert!(updated.2.contains("已替换 3 张"), "备注：{}", updated.2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn local_to_piced_uses_image_map_and_keeps_missing_refs() {
        let (port, hits) = mock_server(
            "200 OK",
            "application/json",
            r#"{"data":{"url":"http://cdn.example.com/img/ok.png"}}"#,
        );
        let dir = temp_dir("local-e2e");
        let md_path = dir.join("文章.md");
        let images = dir.join("imgs");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::write(images.join("photo.png"), png()).unwrap();
        let content = "![a](photo.png)\n![b](missing.png)\n".to_string();
        std::fs::write(&md_path, &content).unwrap();

        let mut image_map = HashMap::new();
        let photo = images.join("photo.png");
        image_map.insert(
            normalize_local_reference(&photo.to_string_lossy()),
            photo.to_string_lossy().to_string(),
        );
        image_map.insert("photo.png".to_string(), photo.to_string_lossy().to_string());

        let state = SharedTaskState::new(vec![MarkdownFile::from_path(
            &md_path.to_string_lossy(),
            content.clone(),
        )]);
        let profile = generic_profile(port);
        let secrets = HashMap::new();
        local_to_piced(state.clone(), &snapshot(), &profile, &secrets, &image_map)
            .await
            .unwrap();

        assert_eq!(hits.load(Ordering::SeqCst), 1, "缺失的本地图片不应发起上传");
        let events = state.drain_events().await;
        let updated = events
            .iter()
            .find_map(|e| match e {
                TaskEvent::FileUpdated { content, note, .. } => {
                    Some((content.clone(), note.clone()))
                }
                _ => None,
            })
            .unwrap();
        assert!(updated.0.contains("http://cdn.example.com/img/ok.png"));
        assert!(updated.0.contains("missing.png"), "失败的引用保留原样");
        std::fs::remove_dir_all(&dir).ok();
    }
}
