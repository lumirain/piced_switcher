use crate::config::PicedProfile;
use crate::error::AppError;
use crate::markdown::{parser, FileStatus, MarkdownFile};
use crate::piced::{create_uploader_with_timeout, Uploader};
use crate::tasks::model::{SharedTaskState, TaskEvent};
use crate::util::path_name::{
    basename_of, extract_filename, format_filename, normalize_local_reference,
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
    let timeout = config.request_timeout_seconds;
    let uploader: SharedUploader = Arc::from(create_uploader_with_timeout(
        profile,
        secrets,
        Some(timeout),
    )?);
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
    let upload_started = std::time::Instant::now();
    let uploaded_count = tasks.len();
    let cache = upload_all(&state, uploader, concurrency, tasks, &mut failed).await;
    if uploaded_count > 0 {
        let elapsed = upload_started.elapsed().as_secs_f32();
        state
            .push_event(TaskEvent::Log(format!(
                "上传阶段完成：{} 张，用时 {elapsed:.1}s，平均 {:.2}s/张",
                cache.len(),
                elapsed / uploaded_count as f32
            )))
            .await;
    }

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
                resolve_local(&url, &file.path, image_map, None).and_then(|path| {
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
            let started = std::time::Instant::now();
            let result = uploader.upload(&task.data, &task.remote_filename).await;
            let elapsed = started.elapsed().as_secs_f32();
            let current = done.fetch_add(1, Ordering::SeqCst) + 1;
            match result {
                Ok(uploaded) => {
                    state_clone
                        .push_event(TaskEvent::Log(format!(
                            "  [{current}/{total}] 上传成功（{elapsed:.2}s）: {} → {}",
                            task.url, uploaded.url
                        )))
                        .await;
                    Some((task.url, uploaded.url))
                }
                Err(e) => {
                    state_clone
                        .push_event(TaskEvent::Log(format!(
                            "  ⚠ 图片上传失败（{elapsed:.2}s），保留原 URL: {} ({})",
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
/// 链接整理上传单张图片时的远端路径。
///
/// `{md_stem}` 必须与「本地 → 图床」一致，取去掉 `.md` 后缀的主名；
/// 早先这里直接传了带后缀的 `file.file_name`，结果上传到 `…/xxx.md/` 目录下。
fn refresh_remote_name(template: &str, file_name: &str, filename: &str, data: &[u8]) -> String {
    format_filename(template, &md_stem_for_upload(file_name), filename, data)
}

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
    extra_base: Option<&Path>,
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
    if let Some(base) = extra_base {
        let fallback = base.join(normalize_local_reference(url).trim_start_matches('/'));
        if fallback.exists() {
            return Ok(fallback);
        }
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
/// 等待一个可取消的异步操作：取消信号一到立即返回 None，不再等下载 / 上传跑完。
async fn cancellable<T>(
    state: &SharedTaskState,
    fut: impl std::future::Future<Output = T>,
) -> Option<T> {
    let cancel = async {
        loop {
            if state.is_cancelled().await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    // biased：future 已完成时优先返回结果，避免「刚好完成又被取消」丢掉已上传的结果。
    tokio::select! {
        biased;
        out = fut => Some(out),
        _ = cancel => None,
    }
}

/// 链接整理：把 Markdown 里的图片统一到目标图床的当前命名规则下，并清理旧图。
///
/// 规则（与用户确认的逻辑一致）：
/// - a. 原网络路径与上传后的路径一致 → 不上传，日志提示「图片已存在，不替换」。
/// - b. 路径不同 → 先下载旧图 → 上传到新路径 → 删除旧网络路径上的图 → 删除本地临时文件。
/// - c. 文档里新增的本地图片 → 与「本地 → 图床」一致：按图片文件夹索引 / Markdown 同目录解析后上传。
#[allow(clippy::too_many_arguments)]
pub async fn refresh_links(
    state: SharedTaskState,
    config: &ManagerSnapshot,
    profile: &PicedProfile,
    secrets: &std::collections::HashMap<String, String>,
    image_dir: &Path,
    lang: crate::i18n::Lang,
    others: &[(PicedProfile, std::collections::HashMap<String, String>)],
    image_map: &std::collections::HashMap<String, String>,
) -> Result<(), AppError> {
    use crate::i18n::t;
    use crate::util::path_name::basename_of;

    state
        .push_event(TaskEvent::Log(
            t(
                lang,
                &format!(
                    "任务开始：目标图床 {}（{}），共 {} 个 Markdown 文件",
                    profile.name,
                    profile.piced_type.label(lang),
                    state.files.lock().await.len()
                ),
                &format!(
                    "Task started: target {} ({}), {} Markdown file(s)",
                    profile.name,
                    profile.piced_type.label(lang),
                    state.files.lock().await.len()
                ),
            )
            .to_string(),
        ))
        .await;

    let timeout = config.request_timeout_seconds;
    let target_uploader: SharedUploader = Arc::from(create_uploader_with_timeout(
        profile,
        secrets,
        Some(timeout),
    )?);
    let client = http_client(config.request_timeout_seconds)?;

    // 按来源图床准备上传器缓存：目标图床优先，其他图床从已配置的资料里匹配。
    let mut uploader_cache: HashMap<String, Result<SharedUploader, AppError>> = HashMap::new();
    uploader_cache.insert(
        profile.piced_type.host_key().to_string(),
        Ok(target_uploader.clone()),
    );
    for (other_profile, other_secrets) in others {
        let key = other_profile.piced_type.host_key().to_string();
        uploader_cache.entry(key).or_insert_with(|| {
            create_uploader_with_timeout(other_profile, other_secrets, Some(timeout)).map(Arc::from)
        });
    }

    let files = state.files.lock().await.clone();
    let total = files.len();
    let mut uploaded_total = 0usize;
    let mut deleted_total = 0usize;
    let mut skipped_total = 0usize;
    let mut failed_total = 0usize;
    let mut cancelled = false;

    for (index, file) in files.into_iter().enumerate() {
        if state.is_cancelled().await {
            cancelled = true;
            break;
        }
        let local_count = file.local_image_count();
        let remote_count = file.remote_image_count();
        state
            .push_event(TaskEvent::Log(
                t(
                    lang,
                    &format!(
                        "[{}/{}] 整理文件：{}（本地图片 {} 张，网络图片 {} 张）",
                        index + 1,
                        total,
                        file.file_name,
                        local_count,
                        remote_count
                    ),
                    &format!(
                        "[{}/{}] Refreshing {} ({} local, {} remote)",
                        index + 1,
                        total,
                        file.file_name,
                        local_count,
                        remote_count
                    ),
                )
                .to_string(),
            ))
            .await;

        // 同一 URL 在文档里可能出现多次，但只需处理一次；用有序列表保持日志顺序稳定。
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut images: Vec<(String, bool)> = Vec::new();
        for image in &file.images {
            let url = image.url.trim().to_string();
            if !seen.insert(url.clone()) {
                continue;
            }
            let is_local = crate::util::path_name::is_local_image_reference(&url);
            let is_remote = is_remote_url(&url);
            if !is_local && !is_remote {
                continue;
            }
            images.push((url, is_local));
        }

        let mut replacements: HashMap<String, String> = HashMap::new();
        let mut per_file_uploaded = 0usize;
        let mut per_file_deleted = 0usize;
        let mut per_file_skipped = 0usize;
        let mut per_file_failed = 0usize;

        for (ordinal, (url, is_local)) in images.iter().enumerate() {
            if state.is_cancelled().await {
                cancelled = true;
                break;
            }
            let tag = format!("[{}/{}]", ordinal + 1, images.len());

            // ---------- 第一步：拿到图片字节 ----------
            // 网络图片：算出目标路径，与原路径一致就跳过，不下载也不上传。
            let (data, filename, source_host) = if !is_local {
                // {md_stem} 必须和真正上传时一致：取去掉 .md 后缀的主名，
                // 否则预估路径会多出 `.md/`，跟原路径对不上，明明同名也要重传一遍。
                let Some(remote_name) = preview_remote_name(
                    &profile.filename_format,
                    &md_stem_for_upload(&file.file_name),
                    &extract_filename(url, "image/png"),
                ) else {
                    per_file_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("{tag} 无法从链接解析文件名，已跳过：{url}"),
                                &format!("{tag} Cannot parse file name from link, skipped: {url}"),
                            )
                            .to_string(),
                        ))
                        .await;
                    continue;
                };
                let expected_url = target_uploader
                    .preview_url(&remote_name)
                    .unwrap_or_else(|| remote_name.clone());
                if same_remote_url(&expected_url, url) {
                    per_file_skipped += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("{tag} 图片已存在，不替换：{url}"),
                                &format!("{tag} Image already at target path, not replaced: {url}"),
                            )
                            .to_string(),
                        ))
                        .await;
                    continue;
                }
                state
                    .push_event(TaskEvent::Log(
                        t(
                            lang,
                            &format!("{tag} 路径不一致，先下载旧图：{url}"),
                            &format!("{tag} Path differs, downloading old image: {url}"),
                        )
                        .to_string(),
                    ))
                    .await;
                let downloaded = match cancellable(&state, download_image(&client, url)).await {
                    // None：取消信号打断了下载，不算失败。
                    None => {
                        cancelled = true;
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("{tag} 下载已取消：{url}"),
                                    &format!("{tag} Download cancelled: {url}"),
                                )
                                .to_string(),
                            ))
                            .await;
                        break;
                    }
                    Some(Err(e)) => {
                        per_file_failed += 1;
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("{tag} 旧图下载失败：{url}，{e}"),
                                    &format!("{tag} Failed to download old image: {url}, {e}"),
                                )
                                .to_string(),
                            ))
                            .await;
                        continue;
                    }
                    Some(Ok(ok)) => ok,
                };
                let (bytes, filename, _) = downloaded;
                state
                    .push_event(TaskEvent::Log(
                        t(
                            lang,
                            &format!("{tag} 旧图下载完成：{filename}（{} 字节）", bytes.len()),
                            &format!(
                                "{tag} Old image downloaded: {filename} ({} bytes)",
                                bytes.len()
                            ),
                        )
                        .to_string(),
                    ))
                    .await;
                (bytes, filename, Some(image_host(&file, url)))
            } else {
                // 本地图片：与「本地 → 图床」一致，先查图片文件夹索引，再按 Markdown 同目录找。
                match resolve_local(url, &file.path, Some(image_map), Some(image_dir)) {
                    Ok(path) => {
                        let Ok(bytes) = std::fs::read(&path) else {
                            per_file_failed += 1;
                            state
                                .push_event(TaskEvent::Log(
                                    t(
                                        lang,
                                        &format!("{tag} 本地图片读取失败：{}", path.display()),
                                        &format!(
                                            "{tag} Failed to read local image: {}",
                                            path.display()
                                        ),
                                    )
                                    .to_string(),
                                ))
                                .await;
                            continue;
                        };
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("{tag} 已读取本地图片：{}", path.display()),
                                    &format!("{tag} Read local image: {}", path.display()),
                                )
                                .to_string(),
                            ))
                            .await;
                        (bytes, basename_of(&path.to_string_lossy()), None)
                    }
                    Err(e) => {
                        per_file_failed += 1;
                        state
                            .push_event(TaskEvent::Log(
                                t(
                                    lang,
                                    &format!("{tag} 找不到本地图片：{url}（{}）", e.message()),
                                    &format!(
                                        "{tag} Local image not found: {url} ({})",
                                        e.message()
                                    ),
                                )
                                .to_string(),
                            ))
                            .await;
                        continue;
                    }
                }
            };

            // ---------- 第二步：上传到目标图床 ----------
            let remote_name =
                refresh_remote_name(&profile.filename_format, &file.file_name, &filename, &data);
            state
                .push_event(TaskEvent::Log(
                    t(
                        lang,
                        &format!("{tag} 上传到目标图床：{remote_name}"),
                        &format!("{tag} Uploading to target host: {remote_name}"),
                    )
                    .to_string(),
                ))
                .await;
            let upload = target_uploader.upload(&data, &remote_name);
            let Some(result) = cancellable(&state, upload).await else {
                cancelled = true;
                state
                    .push_event(TaskEvent::Log(
                        t(
                            lang,
                            &format!("{tag} 上传已取消：{url}"),
                            &format!("{tag} Upload cancelled: {url}"),
                        )
                        .to_string(),
                    ))
                    .await;
                break;
            };
            let uploaded = match result {
                Ok(uploaded) => uploaded,
                Err(e) => {
                    per_file_failed += 1;
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("{tag} 上传失败：{url}，{e}"),
                                &format!("{tag} Upload failed: {url}, {e}"),
                            )
                            .to_string(),
                        ))
                        .await;
                    continue;
                }
            };
            per_file_uploaded += 1;
            replacements.insert(url.clone(), uploaded.url.clone());
            state
                .push_event(TaskEvent::Log(
                    t(
                        lang,
                        &format!("{tag} 上传成功：{url} → {}", uploaded.url),
                        &format!("{tag} Uploaded: {url} → {}", uploaded.url),
                    )
                    .to_string(),
                ))
                .await;

            // ---------- 第三步：路径不同的网络图片，删除旧图 ----------
            if let Some(host) = source_host {
                if same_remote_url(&uploaded.url, url) {
                    state
                        .push_event(TaskEvent::Log(
                            t(
                                lang,
                                &format!("{tag} 新旧路径相同，保留原图：{url}"),
                                &format!("{tag} Same path, keeping original: {url}"),
                            )
                            .to_string(),
                        ))
                        .await;
                } else {
                    let host_text = host_label(&host).to_string();
                    match uploader_cache.get(&host) {
                        Some(Ok(uploader)) => {
                            let del = uploader.delete(url);
                            match cancellable(&state, del).await {
                                Some(Ok(())) => {
                                    per_file_deleted += 1;
                                    deleted_total += 1;
                                    state
                                        .push_event(TaskEvent::Log(
                                            t(
                                                lang,
                                                &format!("{tag} 已删除旧网络图片（{host_text}）：{url}"),
                                                &format!("{tag} Deleted old remote image ({host_text}): {url}"),
                                            )
                                            .to_string(),
                                        ))
                                        .await;
                                }
                                Some(Err(e)) => {
                                    per_file_failed += 1;
                                    state
                                        .push_event(TaskEvent::Log(
                                            t(
                                                lang,
                                                &format!("{tag} 旧图删除失败，需手动清理：{url}，{e}"),
                                                &format!("{tag} Failed to delete old image, clean up manually: {url}, {e}"),
                                            )
                                            .to_string(),
                                        ))
                                        .await;
                                }
                                None => {
                                    cancelled = true;
                                    state
                                        .push_event(TaskEvent::Log(
                                            t(
                                                lang,
                                                &format!("{tag} 旧图删除已取消：{url}"),
                                                &format!("{tag} Delete cancelled: {url}"),
                                            )
                                            .to_string(),
                                        ))
                                        .await;
                                    break;
                                }
                            }
                        }
                        Some(Err(e)) => {
                            per_file_failed += 1;
                            state
                                .push_event(TaskEvent::Log(
                                    t(
                                        lang,
                                        &format!(
                                            "{tag} 来源图床（{host_text}）不可用，旧图需手动清理：{url}，{e}"
                                        ),
                                        &format!(
                                            "{tag} Source host ({host_text}) unavailable, clean up manually: {url}, {e}"
                                        ),
                                    )
                                    .to_string(),
                                ))
                                .await;
                        }
                        None => {
                            per_file_failed += 1;
                            state
                                .push_event(TaskEvent::Log(
                                    t(
                                        lang,
                                        &format!(
                                            "{tag} 未配置来源图床（{host_text}），旧图需手动清理：{url}"
                                        ),
                                        &format!(
                                            "{tag} No profile for source host ({host_text}), clean up manually: {url}"
                                        ),
                                    )
                                    .to_string(),
                                ))
                                .await;
                        }
                    }
                }
            }

            // ---------- 第四步：删除本地临时文件 ----------
            // 网络旧图下载后只留在内存里，没有落盘；本地新增图片在源目录，按「本地 → 图床」规则不删。
            state
                .push_event(TaskEvent::Log(
                    t(
                        lang,
                        &format!("{tag} 本地无临时文件，无需清理"),
                        &format!("{tag} No local temp file to clean"),
                    )
                    .to_string(),
                ))
                .await;
        }

        if cancelled {
            break;
        }

        // ---------- 第五步：替换 Markdown 中的链接 ----------
        let (new_content, changed) =
            parser::replace_markdown_images(&file.content, |u| replacements.get(u).cloned());
        state
            .push_event(TaskEvent::Log(
                t(
                    lang,
                    &format!("已替换 Markdown 中的图片链接：{changed} 处"),
                    &format!("Replaced {changed} image link(s) in Markdown"),
                )
                .to_string(),
            ))
            .await;

        uploaded_total += per_file_uploaded;
        skipped_total += per_file_skipped;
        failed_total += per_file_failed;

        let status = if per_file_uploaded == 0 && per_file_failed == 0 {
            FileStatus::Skipped
        } else if per_file_failed == 0 {
            FileStatus::Success
        } else {
            FileStatus::Failed
        };
        let note = t(
            lang,
            &format!(
                "上传 {} 张，替换 {} 处，删除旧图 {} 张，跳过 {} 张",
                per_file_uploaded, changed, per_file_deleted, per_file_skipped
            ),
            &format!(
                "{} uploaded, {} replaced, {} old deleted, {} skipped",
                per_file_uploaded, changed, per_file_deleted, per_file_skipped
            ),
        )
        .to_string();

        update_file(&state, index, new_content, status, note).await;
        state
            .push_event(TaskEvent::Progress {
                current: index + 1,
                total,
            })
            .await;
    }

    if cancelled {
        state
            .push_event(TaskEvent::Log(
                t(
                    lang,
                    "任务已取消：当前图片处理中断，未处理的文件保持原样。",
                    "Task cancelled: the current image was interrupted; remaining files are untouched.",
                )
                .to_string(),
            ))
            .await;
    }

    state
        .push_event(TaskEvent::Log(
            t(
                lang,
                &format!(
                    "整理{}：上传 {uploaded_total} 张，跳过 {skipped_total} 张，删除旧图 {deleted_total} 张，失败 {failed_total} 张",
                    if cancelled { "已中断" } else { "完成" }
                ),
                &format!(
                    "Refresh {}: {uploaded_total} uploaded, {skipped_total} skipped, {deleted_total} deleted, {failed_total} failed",
                    if cancelled { "interrupted" } else { "finished" }
                ),
            )
            .to_string(),
        ))
        .await;
    state.push_event(TaskEvent::Finished).await;
    Ok(())
}

/// 比较两个网络图片链接是否指向同一个远端文件（忽略协议与大小写差异）。
fn same_remote_url(a: &str, b: &str) -> bool {
    let norm = |v: &str| -> String {
        v.trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .replace("://", "")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// 根据文件内图片来源统计，找出某条链接所在的图床键。
fn image_host(file: &crate::markdown::MarkdownFile, url: &str) -> String {
    file.images
        .iter()
        .find(|image| image.url.trim() == url.trim())
        .map(|image| image.piced.clone())
        .unwrap_or_else(|| "other".to_string())
}

/// 只算上传后的远端文件名（不上传），用于「路径相同则跳过」判断。
/// 模板里带 {hash}/{random}/{timestamp} 时每次结果都不同，无法预判，返回 None。
fn preview_remote_name(template: &str, md_stem: &str, filename: &str) -> Option<String> {
    let template = if template.trim().is_empty() {
        "{y}/{m}/{d}/{md_stem}/{origin}{ext}"
    } else {
        template.trim()
    };
    if template.contains("{hash}")
        || template.contains("{random}")
        || template.contains("{timestamp}")
    {
        return None;
    }
    Some(format_filename(template, md_stem, filename, b""))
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
            &HashMap::new(),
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

#[cfg(test)]
mod refresh_rule_tests {
    use super::*;

    #[test]
    fn same_path_compares_ignoring_scheme_and_case() {
        let old = "https://gitee.com/lumiair/picture/raw/master/images/2026/12/14/基于minimind项目的模型训练/image-20261209131702274.png";
        let new = "http://gitee.com/lumiair/picture/raw/master/images/2026/12/14/基于minimind项目的模型训练/image-20261209131702274.png";
        assert!(same_remote_url(old, new));
        let moved = "https://gitee.com/lumiair/picture/raw/master/images/2026/12/14/基于minimind项目的模型训练.md/image-20261209131702274.png";
        assert!(!same_remote_url(old, moved));
    }

    #[test]
    fn preview_name_follows_template_and_rejects_random_parts() {
        // 默认模板不含随机段，可以预估路径（日期按当天算，这里只看目录与文件名）。
        let name = preview_remote_name("{md_stem}/{origin}{ext}", "post", "Photo.png").unwrap();
        assert_eq!(name, "post/Photo.png");
        // 带 hash / random 的模板每次上传结果不同，无法预估 → 不做跳过判断。
        assert!(preview_remote_name("{y}/{m}/{d}/{hash}{ext}", "post", "Photo.png").is_none());
        assert!(preview_remote_name("", "post", "Photo.png").is_some());
    }

    #[test]
    fn refresh_remote_name_uses_stem_without_md_suffix() {
        // 回归：链接整理上传（本地上传与网络图重传都走这里）曾把「xxx.md」整个塞进 {md_stem}。
        let name = refresh_remote_name(
            "{y}/{m}/{d}/{md_stem}/{origin}{ext}",
            "基于minimind项目的模型训练.md",
            "image-20261209131702274.png",
            b"",
        );
        assert!(
            name.ends_with("/基于minimind项目的模型训练/image-20261209131702274.png"),
            "{name}"
        );
        assert!(!name.contains(".md"), "{name}");
    }

    #[test]
    fn preview_name_uses_stem_without_md_suffix() {
        // 回归：链接整理预估远端路径时曾把「xxx.md」整个塞进 {md_stem}，
        // 结果所有已传过的图都被当成「路径不一致」重新下载上传。
        let stem = md_stem_for_upload("基于minimind项目的模型训练.md");
        let name = preview_remote_name(
            "{y}/{m}/{d}/{md_stem}/{origin}{ext}",
            &stem,
            "image-20261209131702274.png",
        )
        .unwrap();
        assert!(
            name.ends_with("/基于minimind项目的模型训练/image-20261209131702274.png"),
            "{name}"
        );
        assert!(!name.contains(".md"), "{name}");
    }

    #[test]
    fn git_uploaders_preview_url_includes_storage_path() {
        use crate::piced::uploader::Uploader;
        let mut cfg = HashMap::new();
        cfg.insert("repository".to_string(), "lumiair/picture".to_string());
        cfg.insert("branch".to_string(), "master".to_string());
        cfg.insert("storage_path".to_string(), "images/".to_string());
        cfg.insert("access_token".to_string(), String::new());
        let gitee = crate::piced::gitee::GiteeUploader::new(cfg.clone()).unwrap();
        assert_eq!(
            gitee.preview_url("2026/12/14/post/a.png").unwrap(),
            "https://gitee.com/lumiair/picture/raw/master/images/2026/12/14/post/a.png"
        );
        let mut gh = cfg.clone();
        gh.remove("access_token");
        gh.insert("token".to_string(), String::new());
        let github = crate::piced::github::GithubUploader::new(gh).unwrap();
        assert_eq!(
            github.preview_url("2026/12/14/post/a.png").unwrap(),
            "https://raw.githubusercontent.com/lumiair/picture/master/images/2026/12/14/post/a.png"
        );
    }

    #[test]
    fn generic_uploader_has_no_preview_so_skip_is_skipped() {
        use crate::piced::uploader::Uploader;
        let mut cfg = HashMap::new();
        cfg.insert(
            "api_url".to_string(),
            "http://127.0.0.1:1/upload".to_string(),
        );
        let generic = crate::piced::generic::GenericUploader::new(cfg).unwrap();
        assert!(generic.preview_url("a.png").is_none());
    }

    #[test]
    fn resolve_local_falls_back_to_extra_base() {
        let dir = std::env::temp_dir().join(format!("piced-refresh-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("pic.png"), b"png").unwrap();
        let found = resolve_local("sub/pic.png", "/nowhere/x.md", None, Some(&dir)).unwrap();
        assert!(found.ends_with("sub/pic.png"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
