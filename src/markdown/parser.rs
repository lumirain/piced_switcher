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
pub fn replace_markdown_images<F>(content: &str, mut replacer: F) -> (String, usize)
where
    F: FnMut(&str) -> Option<String>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_markdown_images_with_alt_and_url() {
        let markdown = "说明 ![原图](https://example.com/a.png) 文字\n![本地](images/b.jpg)";
        let images = extract_markdown_images(markdown);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].alt, "原图");
        assert_eq!(images[0].url, "https://example.com/a.png");
        assert_eq!(images[1].url, "images/b.jpg");
    }

    #[test]
    fn replaces_matched_image_urls_only_once() {
        let markdown = "![a](https://example.com/a.png) ![b](https://example.com/b.png)";
        let (content, changed) = replace_markdown_images(markdown, |url| {
            Some(url.replace("example.com", "cdn.example.com"))
        });
        assert_eq!(changed, 2);
        assert!(content.contains("https://cdn.example.com/a.png"));
        assert!(content.contains("https://cdn.example.com/b.png"));
    }

    #[test]
    fn detects_known_piced_hosts() {
        assert_eq!(
            detect_piced("https://raw.githubusercontent.com/a/b/main/a.png"),
            "github"
        );
        assert_eq!(
            detect_piced("https://gitee.com/a/b/raw/main/b.png"),
            "gitee"
        );
        assert_eq!(
            detect_piced("https://gitlab.com/a/b/-/raw/main/c.png"),
            "gitlab"
        );
        assert_eq!(
            detect_piced("https://easyimage.example.com/i/d.png"),
            "easyimage"
        );
        assert_eq!(detect_piced("https://example.com/e.png"), "other");
    }
}
