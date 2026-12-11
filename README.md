# Piced Switcher

Markdown 图床切换器桌面端，Rust + eframe/egui 重构版本，支持网络图片、本地图片在图床与本地目录之间转换。

## 功能

- **网络 → 图床**：上传 Markdown 中的网络图片到目标图床，并替换 Markdown 链接；
- **本地 → 图床**：上传本地图片到目标图床，并把 Markdown 中的本地路径替换为新链接；
- **网络 → 本地**：下载网络图片到本地目录，并替换为相对路径引用；
- 管理 GitHub、Gitee、GitLab、EasyImage、通用 API 五类图床配置；
- 并发上传、进度展示、任务取消、连接测试、文件名模板预览；
- 自动读取旧版 `~/.piced-switcher-desktop/config.json` 并迁移配置；
- 浅色 / 暗色双主题（顶栏图标一键切换），液态玻璃（Liquid Glass）界面：渐变光晕背景 + 半透明毛玻璃卡片；
- 中文 / English 界面实时切换，语言与主题偏好随配置保存。

## 界面预览

暗色主题（中文）：

![暗色主题](docs/screenshots/dark.png)

浅色主题（English）：

![浅色主题](docs/screenshots/light.png)

图床配置页：

![配置](docs/screenshots/config.png)

## 界面流程

1. 在左侧胶囊导航选择转换模式；
2. 点击“添加 Markdown”选择文件，或“添加目录”批量导入当前目录下的 `.md` 文件；
3. 选择目标图床配置；本地 → 图床模式下补充本地图片目录；网络 → 本地模式下选择输出目录；
4. 点击开始按钮，等待进度与日志更新；必要时可取消任务；
5. 转换完成后导出 Markdown，导出结果保留原文件路径结构。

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

前置条件：Rust stable；构建 Windows 产物时使用 Windows MSVC 工具链。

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

## 配置说明

- 普通配置保存在 `~/.piced-switcher-desktop/config.json`；
- Token 等敏感字段优先写入系统钥匙串；钥匙串不可用时降级到本地 `secrets.json`；
- 旧版配置中的数值字段即使以字符串形式保存，也会按兼容方式解析；
- 请勿在仓库中提交真实 token、密钥或私有配置。

## Windows 产物

GitHub Actions 会在 `main` 分支或 Tag 推送时构建：

- `piced-switcher-windows-x64-portable.zip`：解压即用；
- `piced-switcher-windows-x64-setup.exe`：NSIS 安装版本。

## 安全说明

上传失败、连接测试结果会在界面日志中展示摘要；代码不会在日志中完整输出敏感 Token。密钥优先进入系统钥匙串，仅在钥匙串不可用时写入本地降级文件。

## 测试覆盖

当前后端单元测试覆盖：

- Markdown 图片提取、URL 替换与图床来源识别；
- 本地引用规范化、本地 / 网络 / Data URL 分类；
- 文件名模板、扩展名与 URL 文件名提取；
- 旧版配置解析、默认值合并与密钥字段合并。
