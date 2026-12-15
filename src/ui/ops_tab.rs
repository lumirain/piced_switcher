use crate::config::ConfigManager;
use crate::i18n::{t, Lang};
use crate::markdown::MarkdownFile;
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use crate::ui::glass;
use crate::ui::theme::Palette;
use egui::{Frame, Margin, RichText, Ui};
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

pub struct OpsTab {
    pub mode: OpsMode,
    pub files: Vec<MarkdownFile>,
    pub image_dir: Option<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub logs: Vec<String>,
    pub progress: (usize, usize),
    pub running: bool,
    pub state: Option<SharedTaskState>,
    pub profile_id: Option<String>,
    pub show_logs: bool,
}

impl Default for OpsTab {
    fn default() -> Self {
        Self {
            mode: OpsMode::RemoteToPiced,
            files: Vec::new(),
            image_dir: None,
            output_dir: None,
            logs: Vec::new(),
            progress: (0, 0),
            running: false,
            state: None,
            profile_id: None,
            show_logs: true,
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

        // ---------- 底部状态条（贴底） ----------
        self.status_bar(ui, manager, mode, lang);

        // ---------- 可折叠日志（贴底，位于状态条之上） ----------
        if self.show_logs {
            self.log_panel(ui, lang);
        }

        // ---------- 工具栏 ----------
        self.toolbar(ui, manager, mode, lang);

        ui.add_space(12.0);

        // ---------- 文件列表（填满剩余高度） ----------
        let reserved = ui.available_height() - 36.0;
        glass::card(ui, |ui| {
            ui.set_min_height(reserved.max(140.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "文件列表", "Files"))
                        .size(14.0)
                        .strong()
                        .color(p.text),
                );
                glass::pill(ui, &format!("{}", self.files.len()), p.accent);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = self
                        .image_dir
                        .as_ref()
                        .or(self.output_dir.as_ref())
                        .map(|d| d.to_string_lossy().to_string());
                    if let Some(text) = text {
                        ui.label(
                            RichText::new(text)
                                .size(10.5)
                                .color(Palette::alpha(p.weak, 190)),
                        );
                    } else {
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Markdown 文件与图片统计",
                                "Markdown files and image stats",
                            ))
                            .size(10.5)
                            .color(Palette::alpha(p.weak, 170)),
                        );
                    }
                });
            });
            ui.add_space(8.0);

            if self.files.is_empty() {
                let rest = ui.available_height();
                ui.add_space((rest * 0.5 - 46.0).max(0.0));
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
                let body = ui.available_height() - 4.0;
                egui::ScrollArea::vertical()
                    .max_height(body.max(80.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        crate::ui::files_table::show_files_table(ui, &self.files, lang);
                    });
            }
        });

        self.poll_events();
    }

    fn toolbar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, mode: OpsMode, lang: Lang) {
        let p = Palette::of(ui);
        glass::card(ui, |ui| {
            ui.horizontal(|ui| {
                if glass::primary_button(ui, t(lang, "添加 Markdown", "Add Markdown")) {
                    self.pick_files(lang);
                }
                if glass::ghost_button(ui, t(lang, "添加目录", "Add folder")) {
                    self.pick_directory(lang);
                }
                if glass::danger_ghost(ui, t(lang, "清空", "Clear")) {
                    self.files.clear();
                    self.progress = (0, 0);
                }
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match mode {
                        OpsMode::RemoteToLocal => {
                            if glass::ghost_button(ui, t(lang, "选择目录", "Choose folder")) {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    self.output_dir = Some(dir);
                                }
                            }
                            ui.label(
                                RichText::new(t(lang, "输出目录", "Output folder"))
                                    .size(11.5)
                                    .color(p.weak),
                            );
                        }
                        _ => {
                            self.profile_picker(ui, manager, lang);
                        }
                    },
                );
            });

            if mode == OpsMode::LocalToPiced {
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
                            [ui.available_width().min(380.0), 16.0],
                            egui::Label::new(RichText::new(text).size(11.5).color(p.weak))
                                .truncate(),
                        );
                    });
                    if glass::ghost_button(ui, t(lang, "选择目录", "Choose")) {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.image_dir = Some(dir);
                        }
                    }
                });
            }
        });
    }

    fn profile_picker(&mut self, ui: &mut Ui, manager: &ConfigManager, lang: Lang) {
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
        ui.add_space(8.0);
        ui.label(
            RichText::new(t(lang, "目标图床", "Target host"))
                .size(11.5)
                .color(p.weak),
        );
    }

    fn status_bar(&mut self, ui: &mut Ui, manager: &mut ConfigManager, mode: OpsMode, lang: Lang) {
        let p = Palette::of(ui);
        egui::TopBottomPanel::bottom("ops-status")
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
                            if !self.running
                                && glass::ghost_button(ui, t(lang, "导出 Markdown", "Export"))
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
            });
    }

    fn log_panel(&mut self, ui: &mut Ui, lang: Lang) {
        let p = Palette::of(ui);
        egui::TopBottomPanel::bottom("ops-log")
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
                    let log_height = if self.logs.is_empty() { 58.0 } else { 108.0 };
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
            });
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

    fn pick_directory(&mut self, lang: Lang) {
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
                let image_dir = self
                    .image_dir
                    .clone()
                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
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
                                &image_dir,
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
        let Some(dir) = self
            .output_dir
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

fn manager_snapshot(manager: &ConfigManager) -> ManagerSnapshot {
    ManagerSnapshot {
        default_concurrency: manager.config.default_concurrency,
        request_timeout_seconds: manager.config.request_timeout_seconds,
    }
}
