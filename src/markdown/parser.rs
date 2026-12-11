use crate::markdown::model::ImageRef;
use regex::Regex;
use std::sync::LazyLock;

static IMAGE_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"!\[([^\]]*)\]\(([^)\s]+)(?:\s+"([^"]*)")?\)"#).unwrap());

/// 提取 Markdown 中的 `![alt](url)` 图片。
pub fn extract_markdown_images(content: &str) -> Vec<ImageRef> {
    IMAGE_PATTERN
        .captures_iter(content)
        .map(|caps| ImageRef {
            raw: caps
                .get(0)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            url: caps
                .get(2)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            alt: caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_default(),
            piced: detect_piced(caps.get(2).map(|m| m.as_str()).unwrap_or_default()),
        })
        .collect()
}

/// 按 URL 映射表替换 Markdown 图片地址；返回新内容与替换数量。
pub fn replace_markdown_images<F>(content: &str, replacer: F) -> (String, usize)
where
    F: Fn(&str) -> Option<String>,
{
    let mut changed = 0usize;
    let result = IMAGE_PATTERN.replace_all(content, |caps: &regex::Captures| {
        let raw = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
        let url = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
        let Some(new_url) = replacer(url) else {
            return raw.to_string();
        };
        if new_url == url {
            return raw.to_string();
        }
        changed += 1;
        raw.replacen(url, &new_url, 1)
    });
    (result.into_owned(), changed)
}

/// 识别图床来源，与旧版后端逻辑保持一致。
pub fn detect_piced(raw_url: &str) -> String {
    let value = raw_url.trim();
    if value.is_empty() {
        return "unknown".to_string();
    }
    let parsed =
        url::Url::parse(value).unwrap_or_else(|_| url::Url::parse("http://localhost/").unwrap());
    let host = parsed.host_str().unwrap_or_default().to_lowercase();
    let path = parsed.path().to_lowercase();

    if host.contains("githubusercontent.com") || host.contains("github.com") {
        return "github".to_string();
    }
    if host.contains("gitee.com") {
        return "gitee".to_string();
    }
    if host.contains("gitlab") {
        return "gitlab".to_string();
    }
    if host.contains("easyimage") || path.contains("/i/") {
        return "easyimage".to_string();
    }

    let embedded = extract_embedded_url(&parsed);
    if embedded.is_empty() {
        "other".to_string()
    } else {
        detect_piced(&embedded)
    }
}

fn extract_embedded_url(parsed: &url::Url) -> String {
    let candidates = [
        parsed.path().to_string(),
        parsed.query().unwrap_or_default().to_string(),
    ];
    for candidate in candidates {
        if let Some(found) = first_http_url(&candidate) {
            return found;
        }
    }
    String::new()
}

fn first_http_url(value: &str) -> Option<String> {
    let lower = value.to_lowercase();
    for prefix in ["https://", "http://"] {
        if let Some(index) = lower.find(prefix) {
            let candidate = &value[index..];
            let end = candidate
                .find(|c: char| {
                    c == ' ' || c == '\t' || c == '"' || c == '\'' || c == ')' || c == '>'
                })
                .unwrap_or(candidate.len());
            return Some(candidate[..end].trim().to_string());
        }
    }
    None
}
