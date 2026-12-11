use serde::Serialize;

/// Markdown 中的单张图片引用。
#[derive(Debug, Clone, Serialize)]
pub struct ImageRef {
    pub raw: String,
    pub url: String,
    pub alt: String,
    pub piced: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Pending,
    Processing,
    Success,
    Failed,
    Skipped,
}

impl FileStatus {
    pub fn label(self, lang: crate::i18n::Lang) -> &'static str {
        use crate::i18n::t;
        match self {
            Self::Pending => t(lang, "待处理", "Pending"),
            Self::Processing => t(lang, "处理中", "Working"),
            Self::Success => t(lang, "成功", "Done"),
            Self::Failed => t(lang, "失败", "Failed"),
            Self::Skipped => t(lang, "已跳过", "Skipped"),
        }
    }
}

/// 界面中展示的 Markdown 文件任务。
#[derive(Debug, Clone)]
pub struct MarkdownFile {
    pub file_name: String,
    pub path: String,
    pub content: String,
    pub images: Vec<ImageRef>,
    pub converted_content: String,
    pub status: FileStatus,
    pub note: String,
    pub refs: Vec<ImageRef>,
}

impl MarkdownFile {
    pub fn from_path(path: &str, content: String) -> Self {
        let images = crate::markdown::parser::extract_markdown_images(&content);
        let file_name = std::path::Path::new(path)
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or(path)
            .to_string();
        Self {
            file_name,
            path: path.to_string(),
            content,
            images: images.clone(),
            converted_content: String::new(),
            status: FileStatus::Pending,
            note: String::new(),
            refs: images,
        }
    }

    pub fn local_image_count(&self) -> usize {
        self.images
            .iter()
            .filter(|i| crate::util::path_name::is_local_image_reference(&i.url))
            .count()
    }

    pub fn remote_image_count(&self) -> usize {
        self.images
            .iter()
            .filter(|i| i.url.trim().to_lowercase().starts_with("http"))
            .count()
    }

    /// 远端图片按图床分组统计，数量多的排前面。
    pub fn remote_host_counts(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for image in &self.images {
            if !image.url.trim().to_lowercase().starts_with("http") {
                continue;
            }
            match counts.iter_mut().find(|(host, _)| host == &image.piced) {
                Some((_, count)) => *count += 1,
                None => counts.push((image.piced.clone(), 1)),
            }
        }
        counts.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        counts
    }

    /// 当全部远端图片都来自同一图床时返回该图床键。
    pub fn uniform_remote_host(&self) -> Option<String> {
        let counts = self.remote_host_counts();
        if counts.len() == 1 {
            Some(counts[0].0.clone())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MarkdownFile;

    fn file(content: &str) -> MarkdownFile {
        MarkdownFile::from_path("demo.md", content.to_string())
    }

    #[test]
    fn counts_local_and_remote_images_by_host() {
        let doc = file(
            "![a](images/a.png)\n\
             ![b](https://raw.githubusercontent.com/o/r/main/a.png)\n\
             ![c](https://raw.githubusercontent.com/o/r/main/b.png)\n\
             ![d](https://gitee.com/o/r/raw/master/c.png)",
        );
        assert_eq!(doc.local_image_count(), 1);
        assert_eq!(doc.remote_image_count(), 3);
        let counts = doc.remote_host_counts();
        assert_eq!(counts[0], ("github".to_string(), 2));
        assert_eq!(counts[1], ("gitee".to_string(), 1));
        // 多个图床时无法判定唯一来源
        assert_eq!(doc.uniform_remote_host(), None);
    }

    #[test]
    fn detects_single_remote_host() {
        let doc = file("![a](images/a.png)\n![b](https://gitee.com/o/r/raw/master/c.png)");
        assert_eq!(doc.uniform_remote_host().as_deref(), Some("gitee"));
        assert_eq!(doc.local_image_count(), 1);
        assert_eq!(doc.remote_image_count(), 1);
    }
}
