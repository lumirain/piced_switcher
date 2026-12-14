//! 打开文件管理器 / 默认程序的小工具。

use std::path::Path;
use std::process::Command;

/// 在系统文件管理器中打开目录（失败时返回错误，由调用方提示）。
pub fn open_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer").arg(path).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}
