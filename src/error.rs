use std::path::PathBuf;

/// 应用统一错误类型。
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("配置错误：{0}")]
    Config(String),

    #[error("文件操作失败：{path}，{message}")]
    Io {
        path: PathBuf,
        message: String,
        #[source]
        source: Option<std::io::Error>,
    },

    #[error("网络请求失败：{0}")]
    Network(String),

    #[error("上传失败：{0}")]
    Upload(String),

    #[error("Markdown 解析失败：{0}")]
    Markdown(String),

    #[error("密钥读取失败：{0}")]
    Secret(String),

    #[error("用户取消操作")]
    Cancelled,
}

impl AppError {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            message: source.to_string(),
            source: Some(source),
        }
    }

    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        Self::Config(value.to_string())
    }
}

impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        Self::Network(value.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self::Io {
            path: PathBuf::new(),
            message: value.to_string(),
            source: Some(value),
        }
    }
}
