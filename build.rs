//! 构建脚本：仅在编译 Windows 目标时编译资源文件，
//! 将 assets/icon.ico 及 Cargo.toml 中 [package.metadata.winres] 的版本信息嵌入 exe。

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "Piced Switcher");
    res.set("FileDescription", "Markdown 图床切换器");
    res.set("OriginalFilename", "piced-switcher.exe");
    res.set("LegalCopyright", "MIT License");
    if let Err(err) = res.compile() {
        // 资源编译失败不应直接中断构建，但要能明显看到原因。
        println!("cargo:warning=编译 Windows 资源失败: {err}");
    }
}
