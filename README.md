# Piced Switcher

Markdown 图床切换器桌面端，Rust + eframe/egui 重构版本，支持网络图片、本地图片在图床与本地目录之间转换。

## 功能

- **网络 → 图床**：上传 Markdown 中的网络图片到目标图床，并替换 Markdown 链接；
- **本地 → 图床**：上传本地图片到目标图床，并把 Markdown 中的本地路径替换为新链接；
- **网络 → 本地**：下载网络图片到本地目录，并替换为相对路径引用；
- **链接整理**：统计 Markdown 里本地图片与网络图片的数量、网络图片来自哪个图床；同一篇文章混用多个图床时，先把所有网络图片下载回来，再与本地图片一起统一上传到目标图床，最后按图片来源图床清理旧图，避免图床上留下两份；
- 管理 GitHub、Gitee、GitLab、EasyImage、通用 API 五类图床配置；
- 并发上传、进度展示、任务取消、连接测试、文件名模板预览；
- 配置文件存放在程序目录 `config` 下并用 AES-256-GCM 加密，自动读取旧版 `~/.piced-switcher-desktop/config.json` 并迁移；
- 浅色 / 暗色双主题（顶栏图标一键切换），液态玻璃（Liquid Glass）界面：渐变光晕背景 + 半透明毛玻璃卡片；
- 中文 / English 界面实时切换，语言与主题偏好随配置保存。

## 界面预览

暗色主界面（网络 → 图床，目标图床自动选中默认配置）：

![暗色主界面](docs/screenshots/dark.png)

浅色主界面：

![浅色主界面](docs/screenshots/light.png)

图床配置页（暗色）：左侧配置列表 + 右侧表单，顶部展示配置目录与加密状态，Token 默认掩码显示：

![图床配置-暗色](docs/screenshots/config.png)

图床配置页（浅色）：

![图床配置-浅色](docs/screenshots/config-light.png)

链接整理页：统计本地 / 网络图片与来源图床，一键下载旧图后重新上传并清理：

![链接整理](docs/screenshots/refresh.png)

## 界面流程

1. 在左侧胶囊导航选择转换模式；
2. 点击“添加 Markdown”选择文件，或“添加目录”批量导入当前目录下的 `.md` 文件；
3. 选择目标图床配置；本地 → 图床模式下补充本地图片目录；网络 → 本地模式下选择输出目录；
4. 点击开始按钮，等待进度与日志更新；必要时可取消任务；
5. 转换完成后导出 Markdown，导出结果保留原文件路径结构。

链接整理（工具 → 链接整理）流程：

1. 添加 Markdown 文件或目录，界面自动统计「本地 / 网络」图片数量，并按图床分组（GitHub / Gitee / GitLab / EasyImage / 其他）；
2. 选择目标图床配置（默认按图片来源自动匹配同类型配置），必要时指定本地图片目录；
3. 点击“更新图片路径”：文件里的所有网络图片（不论来自哪个图床）先下载回来，再与本地图片一起统一上传到目标图床；链接替换完成后，按图片来源图床删除旧图；
4. 若新图与旧图落在同一路径（模板相同），会直接覆盖、无需删除；来源图床未配置、不支持删除或删除失败时，会在备注中提示手动清理。

## 支持的图床

| 类型 | 配置项 |
| --- | --- |
| GitHub | repository、branch、token、storage_path、concurrency |
| Gitee | repository、branch、token、storage_path、concurrency |
| GitLab | project_id、branch、token、base_url、storage_path、concurrency |
| EasyImage | api_url、token、concurrency |
| 通用 API | api_url、method、token、file_field、url_json_path、extra_headers、delete_url、delete_method、concurrency |

通用 API 的删除接口 `delete_url` 支持占位符 `{url}`（原始图片链接）、`{path}`（链接路径）、`{filename}`（文件名），`delete_method` 支持 `DELETE` / `POST` / `GET` / `PUT`；留空表示不支持删除，链接整理时会提示手动清理旧图。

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

## 配置目录与加密

配置文件固定放在「程序所在目录」下，方便便携使用与整体迁移：

| 版本 | 配置目录 |
| --- | --- |
| 安装版（NSIS） | `<安装目录>\config\`（默认 `%LOCALAPPDATA%\Programs\piced-switcher\config`） |
| 便携版（zip） | 与 `piced-switcher.exe` 同级的 `config\` |
| 开发态 | `target/debug/config` 或 `target/release/config` |

- 程序启动时自动创建目录；若程序目录不可写，则退回到 `%APPDATA%\piced-switcher\config`，配置页顶部会显示实际路径；
- 写入 `config.json` 前先用 AES-256-GCM 加密，文件内容为 `PICED-ENC-V1:<base64>` 信封，直接打开是乱码，不能明文读取 Token；
- 密钥优先保存在系统钥匙串（Windows 凭据管理器 / macOS Keychain / Secret Service）；钥匙串不可用时，降级为同目录下同样加密的 `secrets.json`；
- 密文损坏无法解密时，旧文件会被重命名为 `config.broken-<时间戳>.json`，程序以空配置启动并在界面提示，不会静默丢数据；
- 旧版本 `~/.piced-switcher-desktop/config.json` 会在首次启动时自动迁移到新位置；
- 配置页右上角提供「复制路径」「打开目录」，方便备份或排查；
- 卸载时不会删除 `config` 目录，密钥与配置随目录走。

## 配置页交互

- 左侧为配置列表，默认配置带徽标；右侧为当前配置表单，所有修改先进入草稿；
- 表单有未保存改动时，顶部出现「未保存」标记；存在改动时切换到其他配置会弹出「保存并切换 / 放弃改动 / 取消」确认条；
- 「保存」只在有改动且校验通过时可用；「还原」回到上次保存的状态；文件名模板可一键「恢复默认」，下方实时预览效果；
- 类型下拉切换后，连接参数区按该图床所需字段动态变化；Token 默认掩码，点击右侧眼睛图标显示；
- 「测试连接」在后台线程执行，界面不卡顿，结果直接显示在表单状态行；
- 「删除」需要二次确认，默认配置不能删除；新建配置名自动去重（新配置 1、新配置 2 …）；
- 旧版配置中的数值字段即使以字符串形式保存，也会按兼容方式解析。

## Windows 产物

GitHub Actions 会在 `main` 分支或 Tag 推送时构建：

- `piced-switcher-windows-x64-portable.zip`：解压即用；
- `piced-switcher-windows-x64-setup.exe`：NSIS 安装版本。

## 安全说明

上传失败、连接测试结果会在界面日志中展示摘要；代码不会在日志中完整输出敏感 Token。密钥优先进入系统钥匙串，仅在钥匙串不可用时写入配置目录内加密的 `secrets.json`；配置文件本身也整体加密，磁盘上不出现明文 Token。

## 测试覆盖

当前后端单元测试覆盖：

- Markdown 图片提取、URL 替换与图床来源识别；
- 本地引用规范化、本地 / 网络 / Data URL 分类；
- 文件名模板、扩展名与 URL 文件名提取；
- 旧版配置解析、默认值合并与密钥字段合并；
- 本地 / 网络图片计数与按图床分组的来源统计；
- 图床图片链接到仓库内路径的解析（用于删除旧图）；
- 配置加解密往返、错误密钥拒绝、密文损坏处理与原子写入；
- 配置目录解析、旧目录迁移、空 Token 不写入占位符、草稿脏比较与字段校验。
