use crate::error::AppError;
use chrono::{DateTime, Utc};
use regex::Regex;
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use url::Url;

/// 清洗路径片段，避免目录穿越和非法字符。
/// 与旧版 `SAFE_NAME` 一致：空白、控制字符与路径/URL 危险字符换成 `-`，中文等 Unicode 原样保留。
pub fn sanitize_segment(value: &str) -> String {
    let cleaned: String = value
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
    cleaned.trim_matches('-').trim_matches('.').to_string()
}

pub fn sanitize_path(value: &str) -> String {
    let segments = value.split(['/', '\\']);
    let safe: Vec<String> = segments
        .filter_map(|segment| {
            let s = sanitize_segment(segment);
            if s.is_empty() || s == "." || s == ".." {
                None
            } else {
                Some(s)
            }
        })
        .collect();
    if safe.is_empty() {
        "untitled".to_string()
    } else {
        format!("/{}", safe.join("/"))
    }
}

/// 规范化本地图片引用：去 URL 编码、file:// 前缀、开头的 ./ 与引号。
pub fn normalize_local_reference(value: &str) -> String {
    let value = value
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .to_string();
    let value = percent_encoding::percent_decode_str(&value)
        .decode_utf8_lossy()
        .replace("\\", "/");
    let value = Regex::new(r"^file:///")
        .unwrap()
        .replace(&value, "")
        .replace("'", "")
        .replace("\"", "");
    let mut value = value.trim_start_matches("./").to_string();
    while value.starts_with("../") {
        value = value[3..].to_string();
    }
    value.trim_matches('/').to_lowercase()
}

pub fn is_local_image_reference(url: &str) -> bool {
    let value = url.trim().to_lowercase();
    !value.is_empty()
        && !value.starts_with("http://")
        && !value.starts_with("https://")
        && !value.starts_with("data:")
}

pub fn stem_of(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("untitled")
        .to_string()
}

pub fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("png")
        .to_lowercase()
}

pub fn basename_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("image")
        .to_string()
}

/// 生成文件名，支持原 Python 版模板变量。
pub fn format_filename(template: &str, md_stem: &str, filename: &str, data: &[u8]) -> String {
    let template = if template.trim().is_empty() {
        "{y}/{m}/{d}/{md_stem}/{origin}{ext}"
    } else {
        template.trim()
    };
    let now: DateTime<Utc> = Utc::now();
    // 与旧版 os.path.splitext 对齐：{ext} 带点、{origin} 保留原始大小写。
    let ext = Path::new(filename)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_string();
    let ext = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    let origin = stem_of(filename);
    let file_hash = Sha1::digest(data);
    let hash = format!("{file_hash:x}");
    let random: String = (0..8).map(|_| rand_char()).collect();

    let mut replacements = std::collections::HashMap::new();
    replacements.insert("timestamp", now.timestamp().to_string());
    replacements.insert("y", now.format("%Y").to_string());
    replacements.insert("m", now.format("%m").to_string());
    replacements.insert("d", now.format("%d").to_string());
    replacements.insert("hash", hash);
    replacements.insert("origin", origin.clone());
    replacements.insert("random", random);
    replacements.insert("ext", ext);
    replacements.insert("name", origin);
    replacements.insert("filename", basename_of(filename));
    replacements.insert("md_stem", md_stem.to_string());

    // 旧版占位符是 {rand:N}，这里同时兼容 {random:N}。
    let random_re = Regex::new(r"\{(?:random|rand):(\d+)\}").unwrap();
    let mut result: String = random_re
        .replace_all(template, |caps: &regex::Captures| {
            let len: usize = caps
                .get(1)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(8);
            (0..len).map(|_| rand_char()).collect::<String>()
        })
        .into_owned();

    for (token, value) in replacements {
        result = result.replace(&format!("{{{token}}}"), &value);
    }

    let result = sanitize_path(&result);
    if result.is_empty() {
        basename_of(filename)
    } else {
        result.trim_start_matches('/').to_string()
    }
}

fn rand_char() -> char {
    const HEX: &[u8] = b"0123456789abcdef";
    let index = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as usize)
        .unwrap_or(0)
        + rand_char_counter())
        % HEX.len();
    HEX[index] as char
}

fn rand_char_counter() -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// 从 URL 提取文件名；缺少扩展名时按 Content-Type 推断。
pub fn extract_filename(url: &str, content_type: &str) -> String {
    let path = Url::parse(url)
        .ok()
        .and_then(|u| u.path().split('/').next_back().map(|s| s.to_string()))
        .unwrap_or_else(|| "image".to_string());
    let base = path.split('?').next().unwrap_or("image").to_string();
    let mut base = sanitize_segment(&base);
    if Path::new(&base).extension().is_some() {
        return base;
    }
    if base.is_empty() {
        base = "image".to_string();
    }
    if Path::new(&base).extension().is_none() {
        let ext = mime_guess::get_mime_extensions_str(content_type)
            .and_then(|exts| exts.first().copied())
            .unwrap_or("png");
        base = format!("{base}.{ext}");
    }
    base
}

pub fn ensure_parent(path: &Path) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
    }
    Ok(())
}

pub fn join_relative(base: &Path, relative: &str) -> PathBuf {
    base.join(relative.trim_start_matches('/').trim_start_matches('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_local_references() {
        assert_eq!(
            normalize_local_reference("file:///Images/Photo.png"),
            "images/photo.png"
        );
        assert_eq!(
            normalize_local_reference("./docs/a%20b.jpg"),
            "docs/a b.jpg"
        );
        assert_eq!(normalize_local_reference("../secret/c.png"), "secret/c.png");
    }

    #[test]
    fn distinguishes_local_network_and_data_urls() {
        assert!(is_local_image_reference("images/a.png"));
        assert!(!is_local_image_reference("https://example.com/a.png"));
        assert!(!is_local_image_reference("data:image/png;base64,AAAA"));
    }

    #[test]
    fn formats_template_and_extracts_file_parts() {
        let result = format_filename("{md_stem}/{origin}{ext}", "post", "Photo.JPG", b"abc");
        assert_eq!(result, "post/Photo.JPG");
        assert_eq!(extension_of("Photo.JPG"), "jpg");
        assert_eq!(stem_of("Photo.JPG"), "Photo");
        assert_eq!(basename_of("/tmp/Photo.JPG"), "Photo.JPG");
    }

    #[test]
    fn extracts_filename_from_url_and_infers_extension() {
        assert_eq!(
            extract_filename("https://example.com/path/logo?x=1", "image/png"),
            "logo.png"
        );
        assert_eq!(
            extract_filename("https://example.com/path/logo.webp", "image/webp"),
            "logo.webp"
        );
    }
}
