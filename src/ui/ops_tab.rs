use crate::config::ConfigManager;
use crate::i18n::{t, Lang};
use crate::markdown::MarkdownFile;
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use crate::ui::glass;
use crate::ui::theme::Palette;
use egui::{Align2, Frame, Margin, RichText, Rounding, Stroke, Ui};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpsMode {
    RemoteToPiced,
    LocalToPiced,
    RemoteToLocal,
}

impl OpsMode {
    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            OpsMode::RemoteToPiced => t(lang, "网络 → 图床", "Remote → Image Host"),
            OpsMode::LocalToPiced => t(lang, "本地 → 图床", "Local → Image Host"),
            OpsMode::RemoteToLocal => t(lang, "网络 → 本地", "Remote → Local"),
        }
    }

    pub fn description(self, lang: Lang) -> &'static str {
        match self {
            OpsMode::RemoteToPiced => t(
                lang,
                "把 Markdown 里的网络图片上传到目标图床，并原地替换为新的图片链接。",
                "Upload remote images referenced by Markdown to the target host and replace the links in place.",
            ),
            OpsMode::LocalToPiced => t(
                lang,
                "把本地图片上传到目标图床，并把 Markdown 中的本地路径替换为图床链接。",
                "Upload local images to the target host and replace local paths with host links.",
            ),
            OpsMode::RemoteToLocal => t(
                lang,
                "把网络图片下载到本地目录，并把 Markdown 中的链接替换为相对路径。",
                "Download remote images into a local folder and replace links with relative paths.",
            ),
        }
    }

    fn action_label(self, lang: Lang) -> &'static str {
        match self {
            OpsMode::RemoteToPiced | OpsMode::LocalToPiced => t(lang, "开始上传", "Start upload"),
            OpsMode::RemoteToLocal => t(lang, "开始下载", "Start download"),
        }
    }
}

/// 导出完成后的提示（用于弹窗展示路径 + 一键打开）。
#[derive(Debug, Clone)]
pub struct ExportNotice {
    pub dir: PathBuf,
    pub count: usize,
}

pub struct OpsTab {
    pub mode: OpsMode,
    pub files: Vec<MarkdownFile>,
    pub image_dir: Option<PathBuf>,
    /// 本地图片索引：规范化全路径 / 小写文件名 → 绝对路径，与旧版 local_images 一致。
    pub image_map: std::collections::HashMap<String, String>,
    pub output_dir: Option<PathBuf>,
    pub logs: Vec<String>,
    pub progress: (usize, usize),
    pub running: bool,
    pub state: Option<SharedTaskState>,
    pub profile_id: Option<String>,
    pub show_logs: bool,
    export_notice: Option<ExportNotice>,
}

impl Default for OpsTab {
    fn default() -> Self {
        Self {
            mode: OpsMode::RemoteToPiced,
            files: Vec::new(),
            image_dir: None,
            image_map: std::collections::HashMap::new(),
            output_dir: None,
            logs: Vec::new(),
            progress: (0, 0),
            running: false,
            state: None,
            profile_id: None,
            show_logs: true,
            export_notice: None,
        }
    }
}

impl OpsTab {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, mode: OpsMode, lang: Lang) {
        self.mode = mode;
        // 首次进入时默认选中默认图床，减少一次手动选择。
        if self.profile_id.is_none() {
            self.profile_id = manager.get_default_profile().map(|p| p.id.clone());
        }
        let p = Palette::of(ui);

        // ---------- 页头 ----------
        ui.label(
            RichText::new(mode.title(lang))
                .size(20.0)
                .strong()
                .color(p.text),
        );
        ui.add_space(1.0);
        ui.label(
            RichText::new(mode.description(lang))
                .size(11.5)
                .color(p.weak),
        );
        ui.add_space(2.0);

        // ---------- 工具栏 + 文件列表（状态条 / 日志由 app 层的底部面板承载） ----------
        // 内容区只占「面板让出的这块」，并且自带裁剪：卡片再高也只会滚动，
        // 不会画到底部状态条 / 日志上面去。
        let content_h = ui.available_height().max(0.0);
        let content_w = ui.available_width();
        egui::ScrollArea::vertical()
            .max_height(content_h)
            .max_width(content_w)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.toolbar(ui, manager, mode, lang);
                let used = ui.min_rect().height();
                ui.add_space(12.0);

                // 卡片高度按实测的工具栏高度倒推，行数多了在卡片内部滚动；
                // 日志块的高度也预留下来，避免它把卡片挤到滚动区外面。
                // 状态条与日志都在外层面板里，这里只有一个卡片，直接吃掉剩余高度。
                let card_h = (content_h - used - 12.0).max(120.0);
                let list_h = (card_h - 64.0).max(0.0);
                glass::card_sized(ui, card_h, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t(lang, "文件列表", "Files"))
                                .size(14.0)
                                .strong()
                                .color(p.text),
                        );
                        glass::pill(ui, &format!("{}", self.files.len()), p.accent);
                        if mode == OpsMode::RemoteToLocal && !self.files.is_empty() {
                            let local: usize =
                                self.files.iter().map(|f| f.local_image_count()).sum();
                            let remote: usize =
                                self.files.iter().map(|f| f.remote_image_count()).sum();
                            ui.label(
                                RichText::new(t(lang, "本地图片", "Local"))
                                    .size(10.5)
                                    .color(p.hint),
                            );
                            glass::pill(ui, &format!("{local} 张"), p.badge_text);
                            ui.label(
                                RichText::new(t(lang, "网络图片", "Remote"))
                                    .size(10.5)
                                    .color(p.hint),
                            );
                            glass::pill(ui, &format!("{remote} 张"), p.badge_text);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(t(
                                    lang,
                                    "Markdown 文件与图片统计",
                                    "Markdown files and image stats",
                                ))
                                .size(10.5)
                                .color(p.hint),
                            );
                        });
                    });
                    ui.add_space(8.0);

                    if list_h < 40.0 {
                        // 连一行都放不下时，只留标题，避免出现半行。
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.files.is_empty() {
                                ui.add_space(((list_h - 96.0) * 0.5).max(0.0));
                                glass::empty_hint(
                                    ui,
                                    t(lang, "还没有添加 Markdown 文件", "No Markdown files yet"),
                                    t(
                                        lang,
                                        "点击上方「添加 Markdown」或「添加目录」开始",
                                        "Use “Add Markdown” or “Add folder” above to begin",
                                    ),
                                );
                            } else {
                                crate::ui::files_table::show_files_table(ui, &self.files, lang);
                            }
                        });
                });
            });

        self.poll_events();
        self.export_dialog(ui.ctx(), lang);
    }

    fn toolbar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, mode: OpsMode, lang: Lang) {
        let p = Palette::of(ui);
        glass::card(ui, |ui| {
            // 窄窗口下隐去「输出目录 / 目标图床」这类前缀标签，把宽度让给路径与按钮，
            // 否则右侧那组控件会互相压在一起。
            let narrow = ui.available_width() < 900.0;
            ui.horizontal(|ui| {
                if glass::primary_button(ui, t(lang, "添加 Markdown", "Add Markdown")) {
                    self.pick_files(lang);
                }
                if glass::ghost_button(ui, t(lang, "添加目录", "Add folder")) {
                    self.pick_directory(lang);
                }
                if glass::danger_ghost(ui, t(lang, "清空", "Clear")) {
                    let cleared_dirs = self.output_dir.is_some() || self.image_dir.is_some();
                    self.files.clear();
                    self.output_dir = None;
                    self.image_dir = None;
                    self.image_map.clear();
                    self.progress = (0, 0);
                    self.logs.push(
                        t(
                            lang,
                            if cleared_dirs {
                                "已清空文件列表与已选目录。"
                            } else {
                                "已清空文件列表。"
                            },
                            if cleared_dirs {
                                "Cleared the file list and selected folders."
                            } else {
                                "Cleared the file list."
                            },
                        )
                        .to_string(),
                    );
                }
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match mode {
                        OpsMode::RemoteToLocal => {
                            if glass::ghost_button(ui, t(lang, "选择目录", "Choose folder")) {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    self.logs.push(
                                        t(
                                            lang,
                                            &format!("输出目录已设为：{}", dir.display()),
                                            &format!("Output folder: {}", dir.display()),
                                        )
                                        .to_string(),
                                    );
                                    self.output_dir = Some(dir);
                                }
                            }
                            let has_dir = self.output_dir.is_some();
                            let text = self
                                .output_dir
                                .as_ref()
                                .map(|d| d.to_string_lossy().to_string())
                                .unwrap_or_else(|| {
                                    t(
                                        lang,
                                        "未选择（点右侧按钮选择）",
                                        "Not set (use the button on the right)",
                                    )
                                    .to_string()
                                });
                            let want = if narrow { 190.0 } else { 260.0 };
                            glass::inset(ui, |ui| {
                                ui.add_sized(
                                    [want, 16.0],
                                    egui::Label::new(
                                        RichText::new(text).size(11.0).color(if has_dir {
                                            p.text
                                        } else {
                                            p.hint
                                        }),
                                    )
                                    .truncate(),
                                );
                            });
                            if !narrow {
                                ui.label(
                                    RichText::new(t(lang, "输出目录", "Output folder"))
                                        .size(11.5)
                                        .color(p.weak),
                                );
                            }
                        }
                        _ => {
                            self.profile_picker(ui, manager, lang, narrow);
                        }
                    },
                );
            });

            if mode == OpsMode::LocalToPiced {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if !narrow {
                        ui.label(
                            RichText::new(t(lang, "本地图片文件夹", "Local image folder"))
                                .size(11.5)
                                .color(p.weak),
                        );
                    }
                    let has_dir = self.image_dir.is_some();
                    let text = self
                        .image_dir
                        .as_ref()
                        .map(|d| d.to_string_lossy().to_string())
                        .unwrap_or_else(|| {
                            t(
                                lang,
                                "未选择（按 Markdown 同目录查找）",
                                "Not set (look next to the Markdown)",
                            )
                            .to_string()
                        });
                    let want = if narrow { 240.0 } else { 340.0 };
                    glass::inset(ui, |ui| {
                        ui.add_sized(
                            [want, 16.0],
                            egui::Label::new(RichText::new(text).size(11.0).color(if has_dir {
                                p.text
                            } else {
                                p.hint
                            }))
                            .truncate(),
                        );
                    });
                    if glass::ghost_button(ui, t(lang, "添加图片文件夹", "Add image folder"))
                    {
                        self.pick_image_dir(lang);
                    }
                    if glass::ghost_button(ui, t(lang, "匹配图片", "Match images")) {
                        self.match_images(lang);
                    }
                    if self.image_map.is_empty() {
                        ui.label(
                            RichText::new(t(lang, "尚未收录图片", "No image collected"))
                                .size(10.5)
                                .color(p.hint),
                        );
                    } else {
                        let count = self.local_image_count();
                        let zh = format!("已收录 {count} 张");
                        let en = format!("{count} images");
                        glass::pill(ui, t(lang, &zh, &en), p.badge_text);
                    }
                });
            }
        });
    }

    fn profile_picker(&mut self, ui: &mut Ui, manager: &ConfigManager, lang: Lang, narrow: bool) {
        let p = Palette::of(ui);
        let profiles = manager.profiles().to_vec();
        let picked = self
            .profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id));
        let picked = picked.map(|profile| profile.piced_type.label(lang));
        // 右到左布局：先加的在最右，视觉顺序为「目标图床 · 下拉框 · 类型标签」。
        if let Some(label) = picked {
            glass::pill(ui, label, p.accent);
            ui.add_space(8.0);
        }
        egui::ComboBox::from_id_salt("target-profile")
            .selected_text(self.selected_profile_label(manager, lang))
            .width(180.0)
            .show_ui(ui, |ui| {
                for profile in profiles {
                    ui.selectable_value(
                        &mut self.profile_id,
                        Some(profile.id.clone()),
                        profile.name,
                    );
                }
            });
        if narrow {
            return;
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(t(lang, "目标图床", "Target host"))
                .size(11.5)
                .color(p.weak),
        );
    }

    /// 底部状态条（由 app 层的底部面板承载，尺寸由 egui 负责预留）。
    pub fn status_bar(
        &mut self,
        ui: &mut Ui,
        manager: &mut ConfigManager,
        mode: OpsMode,
        lang: Lang,
    ) {
        let p = Palette::of(ui);
        glass::card(ui, |ui| {
            ui.horizontal(|ui| {
                let total = self.progress.1.max(self.files.len());
                let done = self.progress.0.min(total);
                let ratio = if total == 0 {
                    0.0
                } else {
                    done as f32 / total as f32
                };

                // 给右侧按钮预留宽度，避免进度条把按钮挤出可视区。
                let actions_width = 430.0;
                let bar_width = (ui.available_width() - actions_width).clamp(110.0, 1200.0);

                ui.add_sized(
                    [42.0, 16.0],
                    egui::Label::new(
                        RichText::new(format!("{:.0}%", ratio * 100.0))
                            .size(11.5)
                            .color(p.text),
                    ),
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(bar_width, 14.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        glass::progress_bar(ui, ratio, p.dark);
                    },
                );
                ui.label(
                    RichText::new(format!("{done} / {total}"))
                        .size(11.0)
                        .color(p.weak),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.running {
                        if glass::danger_button(ui, t(lang, "取消任务", "Cancel")) {
                            if let Some(state) = &self.state {
                                let state = state.clone();
                                tokio::spawn(async move { state.cancel().await });
                            }
                        }
                    } else if glass::primary_button(ui, mode.action_label(lang)) {
                        self.start(manager, lang);
                    }
                    if !self.running && glass::ghost_button(ui, t(lang, "导出 Markdown", "Export"))
                    {
                        self.export(manager, lang);
                    }
                    let label = if self.show_logs {
                        t(lang, "隐藏日志", "Hide log")
                    } else {
                        t(lang, "显示日志", "Show log")
                    };
                    if glass::ghost_button(ui, label) {
                        self.show_logs = !self.show_logs;
                    }
                });
            });
        });
    }

    /// 运行日志卡片（同样由 app 层的底部面板承载）。
    pub fn log_panel(&mut self, ui: &mut Ui, lang: Lang) {
        let p = Palette::of(ui);
        glass::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "运行日志", "Runtime log"))
                        .size(12.5)
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !self.logs.is_empty() && glass::ghost_button(ui, t(lang, "清空", "Clear"))
                    {
                        self.logs.clear();
                    }
                });
            });
            ui.add_space(6.0);
            // 窗口矮的时候日志框收一收，把高度让给文件列表。
            let compact = ui.ctx().screen_rect().height() < 700.0;
            let log_height = match (self.logs.is_empty(), compact) {
                (true, _) => 46.0,
                (false, true) => 64.0,
                (false, false) => 108.0,
            };
            glass::inset(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(log_height)
                    .min_scrolled_height(log_height)
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        if self.logs.is_empty() {
                            ui.label(
                                RichText::new(t(
                                    lang,
                                    "日志会实时显示在这里。",
                                    "Logs will appear here in real time.",
                                ))
                                .size(11.5)
                                .color(p.hint),
                            );
                        }
                        for log in &self.logs {
                            ui.label(RichText::new(log).size(11.5).color(p.weak));
                        }
                    });
            });
        });
    }

    /// 已收录的本地图片数量。索引里每个文件存了两个键（全路径 + 小写文件名），
    /// 所以按去重后的路径统计，否则 12 张图会显示成 24 张。
    pub fn local_image_count(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.image_map
            .values()
            .filter(|path| seen.insert(path.as_str()))
            .count()
    }

    fn selected_profile_label(&self, manager: &ConfigManager, lang: Lang) -> String {
        self.profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| t(lang, "请选择配置", "Select a profile").to_string())
    }

    fn pick_files(&mut self, lang: Lang) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown"])
            .pick_files()
        {
            let mut added = 0;
            for path in paths {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    self.files
                        .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                    added += 1;
                }
            }
            if added > 0 {
                self.logs
                    .push(t(lang, "已添加 Markdown 文件。", "Markdown file added.").to_string());
            }
        }
    }

    /// 选择本地图片文件夹：递归收集常见图片扩展名，建立与旧版一致的索引。
    fn pick_image_dir(&mut self, lang: Lang) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        const EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];
        let mut added = 0usize;
        for entry in walkdir::WalkDir::new(&dir).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|v| v.to_str())
                .map(|v| v.to_lowercase())
                .unwrap_or_default();
            if !EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            let shown = path.to_string_lossy().to_string();
            let normalized = crate::util::path_name::normalize_local_reference(&shown);
            let base = path
                .file_name()
                .and_then(|v| v.to_str())
                .map(|v| v.to_lowercase())
                .unwrap_or_default();
            self.image_map.insert(normalized, shown.clone());
            self.image_map.insert(base, shown);
            added += 1;
        }
        self.image_dir = Some(dir.clone());
        self.logs.push(
            t(
                lang,
                &format!("已收录 {added} 张本地图片：{}", dir.display()),
                &format!("Collected {added} local image(s) from {}", dir.display()),
            )
            .to_string(),
        );
    }

    /// 对应旧版「匹配图片」：检查每个 Markdown 的本地引用能否在图片索引里找到。
    fn match_images(&mut self, lang: Lang) {
        if self.files.is_empty() {
            self.logs.push(
                t(
                    lang,
                    "请先添加 Markdown 文件。",
                    "Add a Markdown file first.",
                )
                .to_string(),
            );
            return;
        }
        let mut total_missing = 0usize;
        for file in self.files.iter_mut() {
            let mut missing = Vec::new();
            for reference in &file.refs {
                if reference.url.trim().to_lowercase().starts_with("http") {
                    continue;
                }
                let normalized = crate::util::path_name::normalize_local_reference(&reference.url);
                let base = normalized
                    .rsplit('/')
                    .next()
                    .unwrap_or(&normalized)
                    .to_lowercase();
                if !self.image_map.contains_key(&normalized) && !self.image_map.contains_key(&base)
                {
                    missing.push(reference.url.clone());
                }
            }
            total_missing += missing.len();
            file.note = if missing.is_empty() {
                t(lang, "匹配完成", "Matched").to_string()
            } else {
                t(
                    lang,
                    &format!("匹配完成，缺失 {}", missing.len()),
                    &format!("Matched, {} missing", missing.len()),
                )
                .to_string()
            };
            file.status = if missing.is_empty() {
                crate::markdown::FileStatus::Pending
            } else {
                crate::markdown::FileStatus::Skipped
            };
            for url in missing {
                self.logs.push(
                    t(
                        lang,
                        &format!("  缺失本地图片：{url}"),
                        &format!("  Missing: {url}"),
                    )
                    .to_string(),
                );
            }
        }
        self.logs.push(
            t(
                lang,
                &format!("本地图片匹配完成，共缺失 {total_missing} 张"),
                &format!("Matching finished, {total_missing} missing"),
            )
            .to_string(),
        );
    }

    fn pick_directory(&mut self, lang: Lang) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            // 递归收集：与旧版 `Path(d).rglob("*.md")` 对齐。
            let mut paths: Vec<PathBuf> = walkdir::WalkDir::new(&dir)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .map(|e| e.path().to_path_buf())
                .filter(|p| {
                    p.extension()
                        .and_then(|v| v.to_str())
                        .map(|v| v.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
                })
                .collect();
            paths.sort();
            let mut added = 0;
            for path in paths {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    self.files
                        .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                    added += 1;
                }
            }
            self.logs.push(
                t(
                    lang,
                    &format!("已从目录添加 {added} 个 Markdown 文件。"),
                    &format!("Added {added} Markdown file(s) from folder."),
                )
                .to_string(),
            );
        }
    }

    fn start(&mut self, manager: &mut ConfigManager, lang: Lang) {
        if self.files.is_empty() {
            self.logs.push(
                t(
                    lang,
                    "请先添加 Markdown 文件。",
                    "Add a Markdown file first.",
                )
                .to_string(),
            );
            return;
        }
        let state = SharedTaskState::new(self.files.clone());
        self.state = Some(state.clone());
        self.running = true;
        self.progress = (0, self.files.len());

        // 起跑前先把这次任务的参数落到日志里，出问题时能对着看。
        self.logs.push(
            t(
                lang,
                &format!("===== 任务开始：{} =====", self.mode.title(lang)),
                &format!("===== Task started: {} =====", self.mode.title(lang)),
            )
            .to_string(),
        );
        let local_total: usize = self.files.iter().map(|f| f.local_image_count()).sum();
        let remote_total: usize = self.files.iter().map(|f| f.remote_image_count()).sum();
        self.logs.push(
            t(
                lang,
                &format!(
                    "待处理文件 {} 个（本地图片 {local_total} 张、网络图片 {remote_total} 张）",
                    self.files.len()
                ),
                &format!(
                    "{} file(s) queued (local {local_total}, remote {remote_total})",
                    self.files.len()
                ),
            )
            .to_string(),
        );
        for file in &self.files {
            self.logs.push(format!(
                "  · {}（本地 {} / 网络 {}）",
                file.file_name,
                file.local_image_count(),
                file.remote_image_count()
            ));
        }

        let snapshot = manager_snapshot(manager);
        match self.mode {
            OpsMode::RemoteToPiced | OpsMode::LocalToPiced => {
                let Some(profile) = self
                    .profile_id
                    .as_ref()
                    .and_then(|id| manager.get_profile(id).cloned())
                else {
                    self.logs.push(
                        t(
                            lang,
                            "请选择目标图床配置。",
                            "Select a target host profile.",
                        )
                        .to_string(),
                    );
                    self.running = false;
                    return;
                };
                let secrets = manager.secrets().load_profile_secrets(&profile.id);
                self.logs.push(
                    t(
                        lang,
                        &format!(
                            "目标图床：{}（{}）",
                            profile.name,
                            profile.piced_type.label(lang)
                        ),
                        &format!(
                            "Target host: {} ({})",
                            profile.name,
                            profile.piced_type.label(lang)
                        ),
                    )
                    .to_string(),
                );
                let image_map = self.image_map.clone();
                let state_clone = state.clone();
                let mode = self.mode;
                tokio::spawn(async move {
                    let result = match mode {
                        OpsMode::RemoteToPiced => {
                            runner::remote_to_piced(state_clone, &snapshot, &profile, &secrets)
                                .await
                        }
                        OpsMode::LocalToPiced => {
                            runner::local_to_piced(
                                state_clone,
                                &snapshot,
                                &profile,
                                &secrets,
                                &image_map,
                            )
                            .await
                        }
                        OpsMode::RemoteToLocal => Ok(()),
                    };
                    if let Err(e) = result {
                        state.push_event(TaskEvent::Failed(e.message())).await;
                    }
                });
            }
            OpsMode::RemoteToLocal => {
                let Some(output_dir) = self.output_dir.clone() else {
                    self.logs
                        .push(t(lang, "请选择输出目录。", "Choose an output folder.").to_string());
                    self.running = false;
                    return;
                };
                let timeout = snapshot.request_timeout_seconds;
                self.logs.push(
                    t(
                        lang,
                        &format!("输出目录：{}", output_dir.display()),
                        &format!("Output folder: {}", output_dir.display()),
                    )
                    .to_string(),
                );
                tokio::spawn(async move {
                    let result = runner::remote_to_local(state.clone(), &output_dir, timeout).await;
                    if let Err(e) = result {
                        state.push_event(TaskEvent::Failed(e.message())).await;
                    }
                });
            }
        }
    }

    fn export(&mut self, _manager: &mut ConfigManager, lang: Lang) {
        if self.files.is_empty() {
            self.logs.push(
                t(
                    lang,
                    "没有可导出的 Markdown 文件。",
                    "No Markdown file to export.",
                )
                .to_string(),
            );
            return;
        }
        let unconverted: Vec<String> = self
            .files
            .iter()
            .filter(|f| f.converted_content.is_empty())
            .map(|f| f.file_name.clone())
            .collect();
        if !unconverted.is_empty() {
            let names = unconverted
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join("、");
            self.logs.push(
                t(
                    lang,
                    &format!(
                        "提示：以下文件尚未转换，将按原内容导出：{names}{}",
                        if unconverted.len() > 5 { " …" } else { "" }
                    ),
                    &format!(
                        "Note: not converted yet, exporting original content: {names}{}",
                        if unconverted.len() > 5 { " …" } else { "" }
                    ),
                )
                .to_string(),
            );
        }
        // 调试构建可用环境变量跳过目录选择框（无桌面环境做界面自测时使用）。
        #[cfg(debug_assertions)]
        let dev_dir = std::env::var("PICED_DEV_EXPORT_DIR")
            .ok()
            .map(PathBuf::from);
        #[cfg(not(debug_assertions))]
        let dev_dir: Option<PathBuf> = None;

        let dir = if let Some(dir) = dev_dir {
            dir
        } else {
            let mut dialog = rfd::FileDialog::new();
            if let Some(dir) = &self.output_dir {
                dialog = dialog.set_directory(dir);
            }
            let Some(dir) = dialog.pick_folder() else {
                self.logs
                    .push(t(lang, "未选择导出目录。", "No export folder selected.").to_string());
                return;
            };
            dir
        };
        self.logs.push(
            t(
                lang,
                &format!("开始导出 Markdown 到：{}", dir.display()),
                &format!("Exporting Markdown to: {}", dir.display()),
            )
            .to_string(),
        );
        match tokio::runtime::Handle::current().block_on(runner::export_markdown(&self.files, &dir))
        {
            Ok(count) => {
                self.logs.push(
                    t(
                        lang,
                        &format!("已导出 {count} 个 Markdown 文件到：{}", dir.display()),
                        &format!("Exported {count} Markdown file(s) to: {}", dir.display()),
                    )
                    .to_string(),
                );
                self.export_notice = Some(ExportNotice { dir, count });
            }
            Err(e) => self.logs.push(e.message()),
        }
    }

    /// 导出完成弹窗：显示目标路径，并支持一键打开文件夹。
    fn export_dialog(&mut self, ctx: &egui::Context, lang: Lang) {
        let Some(notice) = self.export_notice.clone() else {
            return;
        };
        let p = Palette::new(ctx.style().visuals.dark_mode);
        let mut close = false;
        let mut open_folder = false;
        let title = t(lang, "导出完成", "Export finished");
        egui::Window::new(title)
            .id(egui::Id::new("export-notice"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(430.0, 0.0))
            .frame(
                Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.stroke_control))
                    .rounding(Rounding::same(crate::ui::theme::radius::CARD))
                    .inner_margin(Margin::same(18.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 12.0),
                        blur: 30.0,
                        spread: 0.0,
                        color: p.shadow,
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(392.0);
                ui.label(RichText::new(title).size(14.0).strong().color(p.text));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(t(
                        lang,
                        &format!("已导出 {} 个 Markdown 文件，位置：", notice.count),
                        &format!("Exported {} Markdown file(s) to:", notice.count),
                    ))
                    .size(11.5)
                    .color(p.weak),
                );
                ui.add_space(6.0);
                let path_text = notice.dir.to_string_lossy().to_string();
                glass::inset(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width(), 18.0],
                        egui::Label::new(RichText::new(path_text).size(11.5).color(p.text))
                            .truncate(),
                    );
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(t(
                        lang,
                        "图片放在同级「<文件名>.images」目录，Markdown 里是 ./ 开头的相对路径。",
                        "Images live in a sibling “<file>.images” folder and are referenced relatively.",
                    ))
                    .size(10.5)
                    .color(p.hint),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if glass::primary_button(ui, t(lang, "打开文件夹", "Open folder")) {
                        open_folder = true;
                    }
                    if glass::ghost_button(ui, t(lang, "知道了", "Got it")) {
                        close = true;
                    }
                });
            });

        if open_folder {
            if let Err(e) = crate::util::shell::open_dir(&notice.dir) {
                self.logs.push(format!("打开导出目录失败：{e}"));
            }
            close = true;
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.export_notice = None;
        }
    }

    fn poll_events(&mut self) {
        let Some(state) = &self.state else { return };
        let events = tokio::runtime::Handle::current().block_on(state.drain_events());
        for event in events {
            match event {
                TaskEvent::Log(text) => self.logs.push(text),
                TaskEvent::Progress { current, total } => self.progress = (current, total),
                TaskEvent::FileUpdated {
                    index,
                    content,
                    note,
                    status,
                } => {
                    if let Some(file) = self.files.get_mut(index) {
                        file.converted_content = content;
                        file.note = note;
                        file.status = status;
                    }
                }
                TaskEvent::Finished => self.running = false,
                TaskEvent::Failed(text) => {
                    self.running = false;
                    self.logs.push(text);
                }
            }
        }
    }
}

fn manager_snapshot(manager: &ConfigManager) -> ManagerSnapshot {
    ManagerSnapshot {
        default_concurrency: manager.config.default_concurrency,
        request_timeout_seconds: manager.config.request_timeout_seconds,
    }
}
