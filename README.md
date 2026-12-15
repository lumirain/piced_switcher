# Piced Switcher

<img src="assets/icon-256.png" width="72" align="right" alt="Piced Switcher 图标">

Markdown 图床切换器桌面端，Rust + eframe/egui 重构版本，支持网络图片、本地图片在图床与本地目录之间转换。

## 功能

- **网络 → 图床**：分三阶段处理——先把所有 Markdown 里的图片引用收集起来（网络链接直接下载，本地路径按同名 Markdown 所在目录读取），按 URL 去重；再按并发数上传并记录「原链接 → 新链接」；最后逐个文件替换文本。上传失败的图片保留原链接并在日志里报出来，文件本身仍算处理完成；
- **本地 → 图床**：独立页签，可先「添加图片文件夹」递归收录本地图片（png/jpg/jpeg/gif/webp/bmp/svg/avif），再「匹配图片」把 Markdown 里的本地引用对上号；转换时只处理本地引用，解析顺序是图片索引 → Markdown 同目录 → 报「本地图片文件不存在」；
- **网络 → 本地**：按文件串行下载，图片落到输出目录下 `<Markdown 主体名>.images/`，同名文件自动加 `_1`、`_2`，引用改写为 `./<Markdown 主体名>.images/<文件名>`；处理成功后直接把改写好的 Markdown 写进输出目录，任意一张图失败则整篇保留原内容、不落盘；
- **链接整理**：统计 Markdown 里本地图片与网络图片的数量、网络图片来自哪个图床；同一篇文章混用多个图床时，先把所有网络图片下载回来，再与本地图片一起统一上传到目标图床，最后按图片来源图床清理旧图，避免图床上留下两份；
- 管理 GitHub、Gitee、GitLab、EasyImage、通用 API 五类图床配置；
- 并发上传、进度展示、任务取消、连接测试、文件名模板预览；
- 配置文件存放在程序目录 `config` 下并用 AES-256-GCM 加密，自动读取旧版 `~/.piced-switcher-desktop/config.json` 并迁移；
- 浅色 / 暗色双主题（顶栏太阳 / 月亮图标一键切换），整套配色由主题 token 驱动：暗色靠表面明度差分层次、单一色相背景，浅色为白卡 + 柔和投影 + 低对比文字三档，系统标题栏跟随主题；
- 窗口每次启动都是同一尺寸（1224×856，最小 1000×640），不记忆上次的拖动结果，避免打开后宽度跑偏；
- 中文 / English 界面实时切换，语言与主题偏好随配置保存。

## 界面预览

暗色主界面（网络 → 图床，目标图床自动选中默认配置）：

![暗色主界面](docs/screenshots/dark.png)

浅色主界面：

![浅色主界面](docs/screenshots/light.png)

本地 → 图床（浅色）：工具栏第二行是本地图片文件夹与「匹配图片」，跑完匹配会在右侧提示收录了多少张：

![本地转图床](docs/screenshots/local-to-piced.png)

网络 → 本地（暗色）：输出目录就显示在工具栏里，日志逐行记录每张图的下载与落盘：

![网络转本地](docs/screenshots/remote-to-local.png)

图床配置页（暗色）：左侧配置列表 + 右侧表单，顶部展示配置目录与加密状态，Token 默认掩码显示：

![图床配置-暗色](docs/screenshots/config.png)

图床配置页（浅色）：

![图床配置-浅色](docs/screenshots/config-light.png)

链接整理页：统计本地 / 网络图片与来源图床，一键下载旧图后重新上传并清理：

![链接整理](docs/screenshots/refresh.png)


## 主题与配色

界面所有颜色来自 `src/ui/theme.rs` 的 `Palette`，只有一套强调色（品牌蓝），次控件与徽章都从它派生。暗色下卡片与背景只差一档明度，1px 描边几乎不可见；浅色下靠白卡 + 柔和投影浮起。

| Token | 角色 | 暗色 | 浅色 |
| --- | --- | --- | --- |
| `bg_top` / `bg_bottom` | 页面背景渐变 | `#0D1420` → `#0A0F19` | `#F7F8FA` → `#FAFBFC` |
| `surface` | 卡片 / 侧栏 | `#151E2E` | `#FFFFFF` |
| `surface_alt` | 次级表面 / 悬停 / 列表行 | `#1A2437` | `#F5F7FA` |
| `inset` / `inset_hover` | 输入框、下拉框、日志框 | `#1F2A3C` / `#263348` | `#F1F4F8` / `#E9EDF3` |
| `stroke` / `stroke_control` | 卡片描边 / 控件描边 | `#202938` / `#27303E` | `#EFF1F4` / `#E2E8F0` |
| `text` / `weak` / `muted` | 文字三档 | `#EDF1F8` / `#9AA7BC` / `#64748B` | `#26303F` / `#556274` / `#8B98AB` |
| `accent` / `accent_hover` | 主按钮、进度条 | `#3B82F6` | `#2563EB` / `#3B78F0` |
| `accent_soft` / `accent_text` | 徽章、选中导航 | `#1B2D4C` / `#7CB3FF` | `#EAF2FE` / `#1D4ED8` |
| `control` / `control_hover` | 次按钮 | `#262E3D` / `#2F3745` | `#FFFFFF` / `#F5F7FA` |
| `control_text` | 次按钮文字 | `#E5EAF3` | `#3A4658` |
| `nav_text` / `nav_sub` / `nav_sel_sub` | 导航未选中主标题 / 副标题、选中副标题 | `#EDF1F8` / `#9AA7BC` / `#A8BDD9` | `#3D4A5C` / `#8B98AB` / `#64748B` |
| `badge_bg` / `badge_text` | 中性徽章（待处理、跳过） | `#1F2A3C` / `#9AA7BC` | `#F1F4F8` / `#64748B` |
| `hint` | 日志占位、说明文字 | `#6B7A8D` | `#94A3B8` |
| `track` | 进度条轨道 | `#2D3543` | `#E8EBF0` |
| `danger` / `danger_soft` | 清空、删除 | `#F87171` / `#302836` | `#D64545` / `#FCEFEF` |

圆角分三档：卡片 12px、按钮与输入框 8px、标签与徽章 6px。所有色块都是**不透明色**（由 `Palette::mix` 预先混合），避免半透明叠加在不同渲染后端被放大成“灰紫块”。

按控件看：

- 卡片：暗色 `surface` + 1px 近乎不可见的描边 + 极弱投影；浅色白底 + 18px 柔和投影，不再有顶部高光条；
- 主按钮：两个主按钮统一品牌蓝实色 + 白字，去掉了双层描边，hover 提亮一档；
- 次按钮：`control` 底色 + `stroke_control` 细描边 + `control_text` 文字（浅色下是白底、`#E2E8F0` 边框、`#3A4658` 文字，不用近黑字），hover 只提亮填充；下拉框与输入框统一用更深的 `inset`，不再出现“一个灰块一个白框”；
- 徽章与类型标签：强调色 16% 底 + 亮蓝文字，`GitHub`、文件计数都按这套；待处理 / 跳过这类中性状态走 `badge_bg` + `badge_text`，浅色下是 `#F1F4F8` 底 + `#64748B` 字；
- 左侧导航：选中项为强调色淡底（浅色 `#EAF2FE`）+ 品牌蓝主标题 + `#64748B` 副标题 + 左侧 3px 指示条，不再整行文字全蓝；未选中项主标题用 `nav_text`（浅色 `#3D4A5C`）、副标题用 `nav_sub`；
- 「清空」：次要底色 + `danger` 文字，两个主题都做了危险态区分，浅色下用 `#D64545` 而不是亮红；
- 进度条：轨道压低到几乎不抢视线，填充走品牌蓝；
- 日志框：空态只留 58px 高、占位文字走 `hint`（浅色 `#94A3B8`）且行距放松，有日志才撑到 108px。

浅色模式专门做过一轮「去刺眼」处理：文字三档整体下压（`#26303F` / `#556274` / `#8B98AB`，白底对比约 13.3:1 / 6.2:1 / 2.9:1，后一档只用于占位与说明），背景从偏青的降为中性微灰 `#F7F8FA`，品牌蓝从亮天蓝收到 `#2563EB`，卡片保持纯白、列表行 `#F5F7FA`、日志框 `#F1F4F8`，整屏不再出现大面积纯黑字或明显青蓝偏色。想再柔一档，只改 `theme.rs` 浅色分支的 `text` 一个 token 即可（例如 `#2E3743` 约为 12:1）。

### 系统标题栏跟随主题

暗色界面配白底标题栏会显得割裂，所以切主题时会同步改窗口的非客户区颜色。这里有个坑：eframe 0.29 虽然在 `egui::ViewportCommand` 里定义了 `SetTheme`，但内部并没有处理这条命令，发出去会被静默丢弃——所以 Windows 上额外直接调 DWM 的 `DWMWA_USE_IMMERSIVE_DARK_MODE`（属性号 20，老版 Win10 回退到 19），实现见 `src/ui/titlebar.rs`；其他平台的标题栏交给窗口管理器。

## 界面流程

1. 在左侧胶囊导航选择转换模式；
2. 点击“添加 Markdown”选择文件，或“添加目录”递归导入目录下的 `.md` 文件（按路径排序）；
3. 按模式补齐参数：网络 → 本地选输出目录，本地 → 图床可先添加图片文件夹并匹配；目标图床在下拉框里选，带默认标记的配置会自动选中；
4. 点击开始按钮，日志逐行输出每一步（阶段、逐图下载 / 上传、替换结果、耗时汇总），随时可取消；
5. 网络 → 本地会直接把改写后的 Markdown 写到输出目录；另外两种模式用「导出 Markdown」选择目录导出，导出后弹窗显示落盘路径，可一键在资源管理器中打开。

网络 → 本地 的输出结构（示例）：

```text
输出目录/
├─ 基于minimind项目的模型训练.md
└─ 基于minimind项目的模型训练.images/
   ├─ image-20261209131702274.png
   └─ image-20261209131702274_1.png
```

原文里的

```markdown
![训练流程](https://gitee.com/lumiair/picture/raw/master/images/2026/12/14/基于minimind项目的模型训练/image-20261209131702274.png)
```

会被改写成：

```markdown
![训练流程](./基于minimind项目的模型训练.images/image-20261209131702274.png)
```

同一个链接在文中出现多次时，按出现次数各存一份（`_1`、`_2`…），与 Python 原版行为一致，不会让两处引用指向同一个文件；
图片下载单张上限 20 MB，服务端返回非 `image/*` 时按 `image/png` 落盘；
「清空」会同时清掉文件列表、输出目录、图片目录与图片索引，日志也会留一行记录。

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

`{ext}` 自带点号（`.png`），`{origin}` 保留原始大小写，`{filename}` 原样输出；模板里出现的 `{rand:N}` 也会生成 N 位随机串。

默认模板：

```text
{y}/{m}/{d}/{md_stem}/{origin}{ext}
```

v0.3.2 及更早版本保存的旧模板缺少 `{ext}`，读入配置时会自动升级为新默认值。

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
- `piced-switcher-windows-x64-setup.exe`：NSIS 安装版本，安装界面中文 / English 双语可选。

安装脚本 `installer/installer.nsi` 必须以 **UTF-8 with BOM** 保存：NSIS 只有看到 BOM 才按 UTF-8 解析脚本，否则会按系统 ANSI 代码页读取，自定义中文文案（完成页「运行 Piced Switcher」勾选项、卸载提示等）会显示成乱码。CI 里加了 `Verify installer encoding` 步骤做硬校验。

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
- 配置目录解析、旧目录迁移、空 Token 不写入占位符、草稿脏比较与字段校验；
- 三个转换流程的端到端测试（起一个本地 mock HTTP 服务）：网络 → 本地生成 `<主体名>.images/` 并写回相对路径、下载失败时保留原文不落盘、上传流程按 URL 去重且每处引用都替换、本地 → 图床走图片索引并保留缺失引用。
