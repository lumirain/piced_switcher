use crate::config::{ConfigManager, PicedProfile};
use crate::i18n::{t, Lang};
use crate::markdown::{FileStatus, MarkdownFile};
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use crate::ui::glass;
use crate::ui::ops_tab::ExportNotice;
use crate::ui::theme::{radius, status_color, Palette};
use egui::{Align2, Color32, Frame, Label, Margin, RichText, Rounding, Stroke, Ui};
use std::collections::HashMap;
use std::path::PathBuf;

/// 链接整理：统计本地 / 网络图片来源，把图片统一到目标图床的当前命名规则下并清理旧图。
///
/// 版面与三个转换页一致：状态条与日志由 app 层的底部面板承载，
/// 这里的内容区只占中间剩余空间，所以窗口再窄也不会互相遮挡。
#[derive(Default)]
pub struct RefreshTab {
    pub files: Vec<MarkdownFile>,
    pub image_dir: Option<PathBuf>,
    /// 本地图片索引：规范化全路径 / 小写文件名 → 绝对路径（与「本地 → 图床」一致）。
    pub image_map: HashMap<String, String>,
    pub profile_id: Option<String>,
    pub logs: Vec<String>,
    pub progress: (usize, usize),
    pub running: bool,
    pub state: Option<SharedTaskState>,
    pub show_logs: bool,
    pub export_notice: Option<ExportNotice>,
}

impl RefreshTab {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        // 首次进入时默认选中默认图床。
        if self.profile_id.is_none() {
            self.profile_id = manager.get_default_profile().map(|p| p.id.clone());
        }
        let p = Palette::of(ui);

        // ---------- 页头 ----------
        ui.label(
            RichText::new(t(lang, "链接整理", "Refresh links"))
                .size(20.0)
                .strong()
                .color(p.text),
        );
        ui.add_space(1.0);
        ui.label(
            RichText::new(t(
                lang,
                "统计 Markdown 里的本地与网络图片来源；混合多个图床的图片会先全部下载，再统一上传到目标图床，并按来源清理旧图，避免出现两份。",
                "Inspect where images come from; mixed-host images are downloaded first, then uploaded to the target host, with old copies cleaned per source host.",
            ))
            .size(11.5)
            .color(p.weak),
        );
        ui.add_space(2.0);

        // ---------- 工具栏 + 文件列表（状态条 / 日志在 app 层的底部面板里） ----------
        let content_h = ui.available_height().max(0.0);
        let content_w = ui.available_width();
        egui::ScrollArea::vertical()
            .max_height(content_h)
            .max_width(content_w)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.toolbar(ui, manager, lang);
                let used = ui.min_rect().height();
                ui.add_space(12.0);

                let card_h = (content_h - used - 12.0).max(120.0);
                let list_h = (card_h - 64.0).max(0.0);
                glass::card_sized(ui, card_h, |ui| {
                    self.summary(ui, lang);
                    ui.add_space(6.0);

                    if list_h < 40.0 {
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
                                        "添加后会自动统计本地图片与各图床的网络图片数量",
                                        "Add a file and its local / remote image sources will be counted",
                                    ),
                                );
                            } else {
                                self.table(ui, lang);
                            }
                        });
                });
            });

        self.poll_events();
        self.export_dialog(ui.ctx(), lang);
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

    fn summary(&mut self, ui: &mut Ui, lang: Lang) {
        let p = Palette::of(ui);
        let local: usize = self.files.iter().map(|f| f.local_image_count()).sum();
        let remote: usize = self.files.iter().map(|f| f.remote_image_count()).sum();
        let mut hosts: HashMap<String, usize> = HashMap::new();
        for file in &self.files {
            for (host, count) in file.remote_host_counts() {
                *hosts.entry(host).or_insert(0) += count;
            }
        }
        let mut hosts: Vec<(String, usize)> = hosts.into_iter().collect();
        hosts.sort_by_key(|entry| std::cmp::Reverse(entry.1));

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "文件列表", "Files"))
                    .size(14.0)
                    .strong()
                    .color(p.text),
            );
            glass::pill(ui, &format!("{}", self.files.len()), p.accent);
            ui.add_space(4.0);
            ui.label(
                RichText::new(t(
                    lang,
                    &format!("本地图片 {local} 张"),
                    &format!("{local} local"),
                ))
                .size(11.5)
                .color(p.weak),
            );
            ui.label(
                RichText::new(t(
                    lang,
                    &format!("网络图片 {remote} 张"),
                    &format!("{remote} remote"),
                ))
                .size(11.5)
                .color(p.weak),
            );
            for (host, count) in &hosts {
                glass::pill(
                    ui,
                    &format!("{} {}", host_label(host, lang), count),
                    Palette::alpha(p.accent, 190),
                );
            }
        });
    }

    fn table(&mut self, ui: &mut Ui, lang: Lang) {
        let p = Palette::of(ui);
        // 可视角落太矮时省掉列头，优先把行留给文件本身。
        let show_header = ui.available_height() > 120.0;
        if show_header {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "文件", "File"))
                        .size(11.0)
                        .color(p.weak),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(t(lang, "备注", "Note"))
                            .size(11.0)
                            .color(p.weak),
                    );
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(72.0, 16.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(t(lang, "状态", "Status"))
                                    .size(11.0)
                                    .color(p.weak),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(120.0, 16.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(t(lang, "来源", "Source"))
                                    .size(11.0)
                                    .color(p.weak),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(96.0, 16.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(t(lang, "本地 / 网络", "Local / Remote"))
                                    .size(11.0)
                                    .color(p.weak),
                            );
                        },
                    );
                });
            });
            ui.add_space(4.0);
        }

        for (index, file) in self.files.iter().enumerate() {
            let fill = if index % 2 == 0 {
                p.row_alt
            } else {
                Color32::TRANSPARENT
            };
            Frame::none()
                .fill(fill)
                .rounding(Rounding::same(radius::CONTROL))
                .inner_margin(Margin::symmetric(10.0, 7.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        // 窄窗口下先把文件名区域收窄，保证右侧几列不互相挤压。
                        let name_width = (ui.available_width() - 300.0).max(140.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(name_width, 20.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add(
                                    Label::new(RichText::new(&file.file_name).size(13.0))
                                        .truncate(),
                                );
                            },
                        );

                        ui.allocate_ui_with_layout(
                            egui::vec2(96.0, 20.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let counts = format!(
                                    "{} / {}",
                                    file.local_image_count(),
                                    file.remote_image_count()
                                );
                                ui.label(RichText::new(counts).size(12.0).color(p.text));
                                ui.add_space(10.0);
                            },
                        );

                        ui.allocate_ui_with_layout(
                            egui::vec2(120.0, 20.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let host = file.uniform_remote_host();
                                let text = match host {
                                    Some(host) => host_label(&host, lang).to_string(),
                                    None if file.remote_image_count() == 0 => {
                                        t(lang, "无网络图片", "no remote").to_string()
                                    }
                                    None => t(lang, "多个图床", "mixed hosts").to_string(),
                                };
                                ui.label(RichText::new(text).size(11.5).color(p.weak));
                                ui.add_space(10.0);
                            },
                        );

                        ui.allocate_ui_with_layout(
                            egui::vec2(72.0, 20.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                glass::pill(
                                    ui,
                                    file.status.label(lang),
                                    status_color(&file.status, p.dark),
                                );
                                ui.add_space(6.0);
                            },
                        );

                        ui.add(
                            Label::new(RichText::new(&file.note).size(11.5).color(p.weak))
                                .truncate(),
                        );
                    });
                });
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        let p = Palette::of(ui);
        glass::card(ui, |ui| {
            // 窄窗口下隐去「本地图片目录 / 目标图床」这类前缀标签，把宽度让给路径与按钮。
            let narrow = ui.available_width() < 900.0;
            ui.horizontal(|ui| {
                if glass::primary_button(ui, t(lang, "添加 Markdown", "Add Markdown")) {
                    self.pick_files(manager, lang);
                }
                if glass::ghost_button(ui, t(lang, "添加目录", "Add folder")) {
                    self.pick_directory(manager, lang);
                }
                if glass::danger_ghost(ui, t(lang, "清空", "Clear")) {
                    let cleared_dirs = self.image_dir.is_some();
                    self.files.clear();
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.profile_picker(ui, manager, lang, narrow);
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if !narrow {
                    ui.label(
                        RichText::new(t(lang, "本地图片目录", "Local image folder"))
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
                let want = if narrow { 190.0 } else { 300.0 };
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
                if glass::ghost_button(ui, t(lang, "添加图片文件夹", "Add image folder")) {
                    self.pick_image_dir(lang);
                }
                // 与「本地 → 图床」一致：选完图片文件夹后可以检查引用是否能找到。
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
        });
    }

    fn profile_picker(&mut self, ui: &mut Ui, manager: &ConfigManager, lang: Lang, narrow: bool) {
        let p = Palette::of(ui);
        let profiles = manager.profiles().to_vec();
        if let Some(profile) = self
            .profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id))
        {
            glass::pill(ui, profile.piced_type.label(lang), p.accent);
            ui.add_space(8.0);
        }
        egui::ComboBox::from_id_salt("refresh-profile")
            .selected_text(self.selected_profile_label(manager, lang))
            .width(180.0)
            .show_ui(ui, |ui| {
                for profile in profiles {
                    ui.selectable_value(
                        &mut self.profile_id,
                        Some(profile.id.clone()),
                        format!("{} · {}", profile.name, profile.piced_type.label(lang)),
                    );
                }
            });
        if narrow {
            return;
        }
        ui.label(
            RichText::new(t(lang, "目标图床", "Target host"))
                .size(11.5)
                .color(p.weak),
        );
    }

    /// 底部状态条卡片（由 app 层的底部面板承载）。
    pub fn status_bar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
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
                            self.cancel_task(lang);
                        }
                    } else if glass::primary_button(ui, t(lang, "更新图片路径", "Refresh links"))
                    {
                        self.start(manager, lang);
                    }
                    if !self.running && glass::ghost_button(ui, t(lang, "导出 Markdown", "Export"))
                    {
                        self.export(lang);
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

    fn has_content(&self) -> bool {
        self.files.iter().any(|f| !f.converted_content.is_empty())
    }

    fn selected_profile_label(&self, manager: &ConfigManager, lang: Lang) -> String {
        self.profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id))
            .map(|profile| format!("{} · {}", profile.name, profile.piced_type.label(lang)))
            .unwrap_or_else(|| t(lang, "请选择配置", "Select a profile").to_string())
    }

    fn auto_select_profile(&mut self, manager: &ConfigManager) {
        if self.profile_id.is_some() {
            return;
        }
        let mut host = None;
        for file in &self.files {
            if let Some(found) = file.uniform_remote_host() {
                host = Some(found);
                break;
            }
        }
        let Some(host) = host else { return };
        let profiles = manager.profiles();
        let matched = profiles
            .iter()
            .find(|p| p.piced_type.host_key() == host && p.is_default)
            .or_else(|| profiles.iter().find(|p| p.piced_type.host_key() == host));
        if let Some(profile) = matched {
            self.profile_id = Some(profile.id.clone());
        }
    }

    fn pick_files(&mut self, manager: &ConfigManager, lang: Lang) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown"])
            .pick_files()
        {
            let mut added = 0usize;
            for path in paths {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    self.files
                        .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                    added += 1;
                }
            }
            self.auto_select_profile(manager);
            self.logs.push(
                t(
                    lang,
                    &format!("已添加 {added} 个 Markdown 文件。"),
                    &format!("Added {added} Markdown file(s)."),
                )
                .to_string(),
            );
        }
    }

    /// 添加目录：与「本地 → 图床」一致，递归收集 Markdown 文件。
    fn pick_directory(&mut self, manager: &ConfigManager, lang: Lang) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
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
            if ext != "md" && ext != "markdown" {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(path) {
                self.files
                    .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                added += 1;
            }
        }
        self.auto_select_profile(manager);
        self.logs.push(
            t(
                lang,
                &format!("已从目录添加 {added} 个 Markdown 文件：{}", dir.display()),
                &format!("Added {added} Markdown file(s) from {}", dir.display()),
            )
            .to_string(),
        );
    }

    /// 选择本地图片文件夹：递归收集常见图片扩展名，建立与「本地 → 图床」一致的索引。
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

    /// 对应「本地 → 图床」的「匹配图片」：检查每个 Markdown 的本地引用能否在图片索引里找到。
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
                FileStatus::Pending
            } else {
                FileStatus::Skipped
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
                &format!("Local image matching finished, {total_missing} missing"),
            )
            .to_string(),
        );
    }

    /// 点击「取消任务」：立即置取消位并写一条日志，后台任务在下一个检查点（下载 / 上传中也会）中断。
    fn cancel_task(&mut self, lang: Lang) {
        let Some(state) = self.state.clone() else {
            return;
        };
        // 直接在当前线程置位，不经 spawn，避免用户点了却要等下一帧才生效；
        // 锁被占用时退回后台置位。
        let set_inline = match state.cancelled.try_lock() {
            Ok(mut flag) => {
                *flag = true;
                true
            }
            Err(_) => false,
        };
        if !set_inline {
            tokio::spawn(async move { state.cancel().await });
        }
        self.logs.push(
            t(
                lang,
                "已发送取消请求，正在中断当前任务……",
                "Cancel requested, stopping the current task…",
            )
            .to_string(),
        );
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
            return;
        };
        if !self
            .files
            .iter()
            .any(|f| f.remote_image_count() > 0 || f.local_image_count() > 0)
        {
            self.logs.push(
                t(
                    lang,
                    "这些文件里没有图片，无需更新路径。",
                    "No images in these files, nothing to refresh.",
                )
                .to_string(),
            );
            return;
        }

        let multi_host = self
            .files
            .iter()
            .filter(|f| f.uniform_remote_host().is_none() && f.remote_image_count() > 0)
            .count();
        if multi_host > 0 {
            self.logs.push(
                t(
                    lang,
                    &format!(
                        "{multi_host} 个文件混合了多个图床的图片：将先全部下载，再统一上传到目标图床，旧图按来源图床清理。"
                    ),
                    &format!(
                        "{multi_host} file(s) mix hosts: all images are downloaded first, then uploaded to the target host; old images are cleaned per source host."
                    ),
                )
                .to_string(),
            );
        }

        let state = SharedTaskState::new(self.files.clone());
        self.state = Some(state.clone());
        self.running = true;
        self.progress = (0, self.files.len());

        let snapshot: ManagerSnapshot = ManagerSnapshot {
            default_concurrency: manager.config.default_concurrency,
            request_timeout_seconds: manager.config.request_timeout_seconds,
        };
        let secrets = manager.secrets().load_profile_secrets(&profile.id);
        let others: Vec<(PicedProfile, HashMap<String, String>)> = manager
            .profiles()
            .iter()
            .filter(|p| p.id != profile.id)
            .map(|p| {
                let s = manager.secrets().load_profile_secrets(&p.id);
                (p.clone(), s)
            })
            .collect();
        let image_dir = self
            .image_dir
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let image_map = self.image_map.clone();

        tokio::spawn(async move {
            let result = runner::refresh_links(
                state.clone(),
                &snapshot,
                &profile,
                &secrets,
                &image_dir,
                lang,
                &others,
                &image_map,
            )
            .await;
            if let Err(e) = result {
                state.push_event(TaskEvent::Failed(e.message())).await;
            }
        });
    }

    fn export(&mut self, lang: Lang) {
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
                        "提示：以下文件尚未整理，将按原内容导出：{names}{}",
                        if unconverted.len() > 5 { " …" } else { "" }
                    ),
                    &format!(
                        "Note: not refreshed yet, exporting original content: {names}{}",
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
            if let Some(dir) = &self.image_dir {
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
            .id(egui::Id::new("refresh-export-notice"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::vec2(430.0, 0.0))
            .frame(
                Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.stroke_control))
                    .rounding(Rounding::same(radius::CARD))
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
                        "图片链接已替换为整理后的地址，可直接覆盖原 Markdown。",
                        "Image links are replaced with the refreshed addresses; overwrite the original Markdown directly.",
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

fn host_label(host: &str, lang: Lang) -> &'static str {
    match host {
        "github" => "GitHub",
        "gitee" => "Gitee",
        "gitlab" => "GitLab",
        "easyimage" => "EasyImage",
        "other" => t(lang, "其他", "Other"),
        _ => t(lang, "未知", "Unknown"),
    }
}
