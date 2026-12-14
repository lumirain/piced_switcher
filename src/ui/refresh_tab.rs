use crate::config::{ConfigManager, PicedProfile};
use crate::i18n::{t, Lang};
use crate::markdown::{FileStatus, MarkdownFile};
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use crate::ui::glass;
use crate::ui::theme::{status_color, Palette};
use egui::{Color32, Frame, Label, Margin, RichText, Rounding, Ui};
use std::collections::HashMap;
use std::path::PathBuf;

/// 链接整理：统计本地 / 网络图片来源，并把旧图床图片转存回同一图床后清理旧图。
#[derive(Default)]
pub struct RefreshTab {
    pub files: Vec<MarkdownFile>,
    pub image_dir: Option<PathBuf>,
    pub profile_id: Option<String>,
    pub logs: Vec<String>,
    pub progress: (usize, usize),
    pub running: bool,
    pub state: Option<SharedTaskState>,
    pub show_logs: bool,
}

impl RefreshTab {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        // 首次进入时默认选中默认图床。
        if self.profile_id.is_none() {
            self.profile_id = manager.get_default_profile().map(|p| p.id.clone());
        }
        let p = Palette::of(ui);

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

        self.status_bar(ui, manager, lang);
        if self.show_logs {
            self.log_panel(ui, lang);
        }

        self.toolbar(ui, manager, lang);
        ui.add_space(12.0);

        let reserved = ui.available_height() - 36.0;
        glass::card(ui, |ui| {
            ui.set_min_height(reserved.max(140.0));
            self.summary(ui, lang);
            ui.add_space(6.0);

            if self.files.is_empty() {
                let rest = ui.available_height();
                ui.add_space((rest * 0.5 - 46.0).max(0.0));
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
                let body = ui.available_height() - 4.0;
                egui::ScrollArea::vertical()
                    .id_salt("refresh-files")
                    .max_height(body.max(80.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.table(ui, lang);
                    });
            }
        });

        self.poll_events();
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

        for (index, file) in self.files.iter().enumerate() {
            let fill = if index % 2 == 0 {
                if p.dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 155)
                }
            } else {
                Color32::TRANSPARENT
            };
            Frame::none()
                .fill(fill)
                .rounding(Rounding::same(12.0))
                .inner_margin(Margin::symmetric(10.0, 7.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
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
            ui.horizontal(|ui| {
                if glass::primary_button(ui, t(lang, "添加 Markdown", "Add Markdown")) {
                    self.pick_files(manager, lang);
                }
                if glass::ghost_button(ui, t(lang, "添加目录", "Add folder")) {
                    self.pick_directory(manager, lang);
                }
                if glass::ghost_button(ui, t(lang, "清空", "Clear")) {
                    self.files.clear();
                    self.progress = (0, 0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.profile_picker(ui, manager, lang);
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "本地图片目录", "Local image folder"))
                        .size(11.5)
                        .color(p.weak),
                );
                let text = self
                    .image_dir
                    .as_ref()
                    .map(|d| d.to_string_lossy().to_string())
                    .unwrap_or_else(|| {
                        t(
                            lang,
                            "未选择（默认当前目录）",
                            "Not set (current directory)",
                        )
                        .to_string()
                    });
                glass::inset(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width().min(360.0), 16.0],
                        egui::Label::new(RichText::new(text).size(11.5).color(p.weak)).truncate(),
                    );
                });
                if glass::ghost_button(ui, t(lang, "选择目录", "Choose")) {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.image_dir = Some(dir);
                    }
                }
            });
        });
    }

    fn profile_picker(&mut self, ui: &mut Ui, manager: &ConfigManager, lang: Lang) {
        let p = Palette::of(ui);
        let profiles = manager.profiles().to_vec();
        if let Some(profile) = self
            .profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id))
        {
            glass::pill(ui, profile.piced_type.label(lang), p.accent);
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
        ui.label(
            RichText::new(t(lang, "目标图床", "Target host"))
                .size(11.5)
                .color(p.weak),
        );
    }

    fn status_bar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        let p = Palette::of(ui);
        egui::TopBottomPanel::bottom("refresh-status")
            .frame(Frame::none().inner_margin(Margin {
                left: 0.0,
                right: 0.0,
                top: 8.0,
                bottom: 10.0,
            }))
            .show_inside(ui, |ui| {
                glass::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let total = self.progress.1.max(self.files.len());
                        let done = self.progress.0.min(total);
                        let ratio = if total == 0 {
                            0.0
                        } else {
                            done as f32 / total as f32
                        };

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
                            } else if glass::primary_button(
                                ui,
                                t(lang, "更新图片路径", "Refresh links"),
                            ) {
                                self.start(manager, lang);
                            }
                            if !self.running
                                && self.has_content()
                                && glass::ghost_button(ui, t(lang, "导出 Markdown", "Export"))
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
            });
    }

    fn log_panel(&mut self, ui: &mut Ui, lang: Lang) {
        let p = Palette::of(ui);
        egui::TopBottomPanel::bottom("refresh-log")
            .frame(Frame::none().inner_margin(Margin {
                left: 0.0,
                right: 0.0,
                top: 8.0,
                bottom: 0.0,
            }))
            .show_inside(ui, |ui| {
                glass::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t(lang, "运行日志", "Runtime log"))
                                .size(12.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !self.logs.is_empty()
                                && glass::ghost_button(ui, t(lang, "清空", "Clear"))
                            {
                                self.logs.clear();
                            }
                        });
                    });
                    ui.add_space(6.0);
                    glass::inset(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(96.0)
                            .min_scrolled_height(96.0)
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if self.logs.is_empty() {
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "日志会实时显示在这里。",
                                            "Logs will appear here in real time.",
                                        ))
                                        .size(11.5)
                                        .color(p.weak),
                                    );
                                }
                                for log in &self.logs {
                                    ui.label(RichText::new(log).size(11.5).color(p.weak));
                                }
                            });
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
            for path in paths {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    self.files
                        .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                }
            }
            self.auto_select_profile(manager);
            self.logs
                .push(t(lang, "已添加 Markdown 文件。", "Markdown file added.").to_string());
        }
    }

    fn pick_directory(&mut self, manager: &ConfigManager, lang: Lang) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            let mut added = 0;
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|v| v.to_str()) == Some("md") {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            self.files
                                .push(MarkdownFile::from_path(&path.to_string_lossy(), content));
                            added += 1;
                        }
                    }
                }
            }
            self.auto_select_profile(manager);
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
        if !self.files.iter().any(|f| f.remote_image_count() > 0) {
            self.logs.push(
                t(
                    lang,
                    "这些文件里没有网络图片，无需更新路径。",
                    "No remote images in these files, nothing to refresh.",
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

        tokio::spawn(async move {
            let result = runner::refresh_links(
                state.clone(),
                &snapshot,
                &profile,
                &secrets,
                &image_dir,
                lang,
                &others,
            )
            .await;
            if let Err(e) = result {
                state.push_event(TaskEvent::Failed(e.message())).await;
            }
        });
    }

    fn export(&mut self, lang: Lang) {
        let Some(dir) = self
            .image_dir
            .clone()
            .or_else(|| rfd::FileDialog::new().pick_folder())
        else {
            self.logs
                .push(t(lang, "未选择导出目录。", "No export folder selected.").to_string());
            return;
        };
        match tokio::runtime::Handle::current().block_on(runner::export_markdown(&self.files, &dir))
        {
            Ok(count) => self.logs.push(
                t(
                    lang,
                    &format!("已导出 {count} 个 Markdown 文件。"),
                    &format!("Exported {count} Markdown file(s)."),
                )
                .to_string(),
            ),
            Err(e) => self.logs.push(e.message()),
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

#[allow(dead_code)]
fn profile_type_label(profile: &PicedProfile, lang: Lang) -> &'static str {
    profile.piced_type.label(lang)
}

#[allow(dead_code)]
fn status_text(status: FileStatus, lang: Lang) -> &'static str {
    status.label(lang)
}
