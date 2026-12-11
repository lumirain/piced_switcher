# Piced Switcher Desktop

Markdown 图床切换器桌面端，Rust + eframe/egui 重构版本。

## 功能

- 网络图床图片上传到目标图床并替换 Markdown 链接；
- 本地图片上传到目标图床并替换 Markdown 链接；
- 网络图片下载到本地并生成相对路径；
- 管理 GitHub、Gitee、GitLab、EasyImage、通用 API 五类图床配置；
- 并发上传、进度展示、任务取消、连接测试、文件名模板预览；
- 自动读取旧版 `~/.piced-switcher-desktop/config.json` 并迁移配置。

## 支持的图床

| 类型 | 配置项 |
| --- | --- |
| GitHub | repository、branch、token、storage_path、concurrency |
| Gitee | repository、branch、token、storage_path、concurrency |
| GitLab | project_id、branch、token、base_url、storage_path、concurrency |
| EasyImage | api_url、token、concurrency |
| 通用 API | api_url、method、token、file_field、url_json_path、extra_headers、concurrency |

## 文件名模板

支持变量：

- `{y}` `{m}` `{d}`：年月日；
- `{timestamp}`：时间戳；
- `{origin}`：原图文件名主体；
- `{name}`：原图文件名主体；
- `{filename}`：原图完整文件名；
- `{ext}`：扩展名；
- `{hash}`：图片 SHA1；
- `{random}`：8 位随机串；
- `{random:N}`：N 位随机串；
- `{md_stem}`：当前 Markdown 文件主体名。

默认模板：

```text
{y}/{m}/{d}/{md_stem}/{origin}
```

## 本地构建

前置条件：Rust stable、Windows MSVC 工具链。

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release
cargo build --release
```

可执行文件位于：

```text
target/release/piced-switcher.exe
```

## Windows 产物

GitHub Actions 会在 `main` 分支或 Tag 推送时构建：

- `piced-switcher-windows-x64-portable.zip`：解压即用；
- `piced-switcher-windows-x64-setup.exe`：NSIS 安装版本。

## 配置与密钥

- 普通配置保存在 `~/.piced-switcher-desktop/config.json`；
- Token 等敏感字段优先写入系统钥匙串；钥匙串不可用时降级到本地 secrets 文件；
- 请勿在仓库中提交真实 token、密钥或私有配置。

## 安全说明

上传失败、连接测试结果会在界面日志中展示摘要；代码不会在日志中完整输出敏感 Token。
