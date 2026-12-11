use crate::config::ConfigManager;
use crate::markdown::MarkdownFile;
use crate::tasks::runner::ManagerSnapshot;
use crate::tasks::{runner, SharedTaskState, TaskEvent};
use egui::Ui;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpsMode {
    RemoteToPiced,
    LocalToPiced,
    RemoteToLocal,
}

impl OpsMode {
    pub fn description(self) -> &'static str {
        match self {
            OpsMode::RemoteToPiced => "将 Markdown 中的网络图片上传到目标图床，并替换链接。",
            OpsMode::LocalToPiced => {
                "将本地图片上传到目标图床，并把 Markdown 中的本地路径替换为新链接。"
            }
            OpsMode::RemoteToLocal => "将网络图片下载到本地目录，并替换为相对路径引用。",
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
        ui.label(egui::RichText::new(mode.description()).weak());

        ui.horizontal(|ui| {
            if ui.button("添加 Markdown").clicked() {
                self.pick_files();
            }
            if ui.button("添加目录").clicked() {
                self.pick_directory();
            }
            if ui.button("清空列表").clicked() {
                self.files.clear();
            }
        });

        if self.mode == OpsMode::LocalToPiced {
            ui.horizontal(|ui| {
                ui.label("本地图片目录：");
                if let Some(dir) = &self.image_dir {
                    ui.label(dir.to_string_lossy());
                }
                if ui.button("选择图片目录").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.image_dir = Some(dir);
                    }
                }
            });
        }

        if self.mode != OpsMode::RemoteToLocal {
            ui.horizontal(|ui| {
                ui.label("目标配置：");
                let profiles = manager.profiles().to_vec();
                egui::ComboBox::from_id_salt("target-profile")
                    .selected_text(self.selected_profile_label(manager))
                    .show_ui(ui, |ui| {
                        for profile in profiles {
                            ui.selectable_value(
                                &mut self.profile_id,
                                Some(profile.id.clone()),
                                profile.name,
                            );
                        }
                    });
            });
        } else {
            ui.horizontal(|ui| {
                ui.label("输出目录：");
                if let Some(dir) = &self.output_dir {
                    ui.label(dir.to_string_lossy());
                }
                if ui.button("选择输出目录").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.output_dir = Some(dir);
                    }
                }
            });
        }

        crate::ui::files_table::show_files_table(ui, &self.files);

        ui.horizontal(|ui| {
            let start = match self.mode {
                OpsMode::RemoteToPiced => "开始上传",
                OpsMode::LocalToPiced => "上传本地图片",
                OpsMode::RemoteToLocal => "下载到本地",
            };
            if !self.running && crate::ui::common::primary_button(ui, start) {
                self.start(manager);
            }
            if self.running && ui.button("取消").clicked() {
                if let Some(state) = &self.state {
                    tokio::spawn({
                        let state = state.clone();
                        async move { state.cancel().await }
                    });
                }
            }
            if !self.running && ui.button("导出 Markdown").clicked() {
                self.export(manager);
            }
        });

        ui.add(
            egui::ProgressBar::new(self.progress.0 as f32 / self.progress.1.max(1) as f32)
                .show_percentage()
                .animate(self.running),
        );

        ui.label("日志");
        egui::ScrollArea::vertical()
            .max_height(160.0)
            .show(ui, |ui| {
                for log in &self.logs {
                    ui.label(log);
                }
            });

        self.poll_events();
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
