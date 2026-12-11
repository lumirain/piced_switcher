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
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "待处理",
            Self::Processing => "处理中",
            Self::Success => "成功",
            Self::Failed => "失败",
            Self::Skipped => "已跳过",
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
        self.images.len() - self.local_image_count()
    }
}
