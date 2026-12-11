use crate::config::ConfigManager;
use crate::markdown::MarkdownFile;
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use crate::ui::glass;
use crate::ui::theme::Palette;
use egui::{RichText, Ui};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpsMode {
    RemoteToPiced,
    LocalToPiced,
    RemoteToLocal,
}

impl OpsMode {
    pub fn title(self) -> &'static str {
        match self {
            OpsMode::RemoteToPiced => "网络 → 图床",
            OpsMode::LocalToPiced => "本地 → 图床",
            OpsMode::RemoteToLocal => "网络 → 本地",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            OpsMode::RemoteToPiced => {
                "把 Markdown 里的网络图片上传到目标图床，并原地替换为新的图片链接。"
            }
            OpsMode::LocalToPiced => {
                "把本地图片上传到目标图床，并把 Markdown 中的本地路径替换为图床链接。"
            }
            OpsMode::RemoteToLocal => {
                "把网络图片下载到本地目录，并把 Markdown 中的链接替换为相对路径。"
            }
        }
    }

    fn action_label(self) -> &'static str {
        match self {
            OpsMode::RemoteToPiced | OpsMode::LocalToPiced => "开始上传",
            OpsMode::RemoteToLocal => "开始下载",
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
        }
    }
}

impl OpsTab {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, mode: OpsMode) {
        self.mode = mode;
        let p = Palette::of(ui);

        // ---------- 任务配置卡 ----------
        glass::card(ui, |ui| {
            ui.label(
                RichText::new(mode.title())
                    .size(17.5)
                    .strong()
                    .color(p.text),
            );
            ui.add_space(2.0);
            ui.label(RichText::new(mode.description()).size(12.0).color(p.weak));

            ui.add_space(12.0);

            ui.horizontal_wrapped(|ui| {
                if glass::primary_button(ui, "添加 Markdown") {
                    self.pick_files();
                }
                if glass::ghost_button(ui, "添加目录") {
                    self.pick_directory();
                }
                if glass::ghost_button(ui, "清空列表") {
                    self.files.clear();
                    self.progress = (0, 0);
                }
                ui.add_space(6.0);
                glass::pill(ui, &format!("{} 个文件", self.files.len()), p.accent);
            });

            ui.add_space(10.0);

            match mode {
                OpsMode::RemoteToLocal => {
                    self.directory_row(ui, "输出目录", true);
                }
                _ => {
                    self.profile_row(ui, manager);
                    if mode == OpsMode::LocalToPiced {
                        self.directory_row(ui, "本地图片目录", false);
                    }
                }
            }
        });

        ui.add_space(14.0);

        // ---------- 文件列表卡 ----------
        glass::card(ui, |ui| {
            glass::title(ui, "文件列表", Some("Markdown 文件与图片统计"));
            ui.add_space(8.0);
            if self.files.is_empty() {
                glass::empty_hint(
                    ui,
                    "还没有添加 Markdown 文件",
                    "点击上方「添加 Markdown」或「添加目录」开始",
                );
            } else {
                egui::ScrollArea::vertical()
                    .max_height(248.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        crate::ui::files_table::show_files_table(ui, &self.files);
                    });
            }
        });

        ui.add_space(14.0);

        // ---------- 执行与日志卡 ----------
        glass::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("任务").size(16.5).strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.running {
                        if glass::danger_button(ui, "取消任务") {
                            if let Some(state) = &self.state {
                                let state = state.clone();
                                tokio::spawn(async move { state.cancel().await });
                            }
                        }
                    } else if glass::primary_button(ui, mode.action_label()) {
                        self.start(manager);
                    }
                    if !self.running && glass::ghost_button(ui, "导出 Markdown") {
                        self.export(manager);
                    }
                });
            });

            ui.add_space(10.0);

            let total = self.progress.1.max(self.files.len());
            let done = self.progress.0.min(total);
            let ratio = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            ui.horizontal(|ui| {
                ui.add_sized(
                    [46.0, 16.0],
                    egui::Label::new(
                        RichText::new(format!("{:.0}%", ratio * 100.0))
                            .size(12.0)
                            .color(p.weak),
                    ),
                );
                glass::progress_bar(ui, ratio, p.dark);
                ui.label(
                    RichText::new(format!("{done} / {total}"))
                        .size(12.0)
                        .color(p.weak),
                );
            });

            ui.add_space(10.0);

            glass::inset(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(112.0)
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.logs.is_empty() {
                            ui.label(
                                RichText::new("日志会实时显示在这里。")
                                    .size(12.0)
                                    .color(p.weak),
                            );
                        }
                        for log in &self.logs {
                            ui.label(RichText::new(log).size(12.0).color(p.weak));
                        }
                    });
            });
        });

        self.poll_events();
    }

    fn profile_row(&mut self, ui: &mut Ui, manager: &ConfigManager) {
        let p = Palette::of(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("目标图床").size(12.5).color(p.weak));
            let profiles = manager.profiles().to_vec();
            egui::ComboBox::from_id_salt("target-profile")
                .selected_text(self.selected_profile_label(manager))
                .width(240.0)
                .show_ui(ui, |ui| {
                    for profile in profiles {
                        ui.selectable_value(
                            &mut self.profile_id,
                            Some(profile.id.clone()),
                            profile.name,
                        );
                    }
                });
            if let Some(profile) = self
                .profile_id
                .as_ref()
                .and_then(|id| manager.get_profile(id))
            {
                glass::pill(ui, profile.piced_type.label(), p.accent);
            }
        });
    }

    fn directory_row(&mut self, ui: &mut Ui, label: &str, is_output: bool) {
        let p = Palette::of(ui);
        let current = if is_output {
            self.output_dir.clone()
        } else {
            self.image_dir.clone()
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.5).color(p.weak));
            ui.add_space(2.0);
            let text = current
                .as_ref()
                .map(|dir| dir.to_string_lossy().to_string())
                .unwrap_or_else(|| "未选择".to_string());
            glass::inset(ui, |ui| {
                ui.add_sized(
                    [ui.available_width().min(420.0), 16.0],
                    egui::Label::new(RichText::new(text).size(12.0).color(p.weak)).truncate(),
                );
            });
            if glass::ghost_button(ui, "选择目录") {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    if is_output {
                        self.output_dir = Some(dir);
                    } else {
                        self.image_dir = Some(dir);
                    }
                }
            }
        });
    }

    fn selected_profile_label(&self, manager: &ConfigManager) -> String {
        self.profile_id
            .as_ref()
            .and_then(|id| manager.get_profile(id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "请选择配置".to_string())
    }

    fn pick_files(&mut self) {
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
        }
    }

    fn pick_directory(&mut self) {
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
            self.logs
                .push(format!("已从目录添加 {added} 个 Markdown 文件。"));
        }
    }

    fn start(&mut self, manager: &mut ConfigManager) {
        if self.files.is_empty() {
            self.logs.push("请先添加 Markdown 文件。".to_string());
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
                    self.logs.push("请选择目标图床配置。".to_string());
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
                    self.logs.push("请选择输出目录。".to_string());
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

    fn export(&mut self, _manager: &mut ConfigManager) {
        let Some(dir) = self
            .output_dir
            .clone()
            .or_else(|| rfd::FileDialog::new().pick_folder())
        else {
            self.logs.push("未选择导出目录。".to_string());
            return;
        };
        match tokio::runtime::Handle::current().block_on(runner::export_markdown(&self.files, &dir))
        {
            Ok(count) => self.logs.push(format!("已导出 {count} 个 Markdown 文件。")),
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
                TaskEvent::FileUpdated(index, content, note) => {
                    if let Some(file) = self.files.get_mut(index) {
                        file.converted_content = content;
                        file.note = note;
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
