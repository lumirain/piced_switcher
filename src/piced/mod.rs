pub mod easyimage;
pub mod generic;
pub mod gitee;
pub mod github;
pub mod gitlab;
pub mod uploader;

pub use uploader::{create_uploader, create_uploader_with_timeout, Uploader};
