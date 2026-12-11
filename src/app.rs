use crate::config::ConfigManager;
use crate::ui::config_panel::ConfigPanel;
use crate::ui::ops_tab::{OpsMode, OpsTab};
use crate::ui::theme::apply_theme;
use egui::{CentralPanel, TopBottomPanel};

#[derive(Default, PartialEq, Eq)]
enum Tab {
    #[default]
    RemoteToPiced,
    LocalToPiced,
    RemoteToLocal,
    Config,
}

pub struct PicedApp {
    pub manager: ConfigManager,
    pub ops: OpsTab,
    pub config: ConfigPanel,
    tab: Tab,
    dark_mode: bool,
}

impl PicedApp {
    pub fn new(manager: ConfigManager) -> Self {
        Self {
            manager,
            ops: OpsTab::default(),
            config: ConfigPanel::default(),
            tab: Tab::default(),
            dark_mode: false,
        }
    }
}

impl eframe::App for PicedApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        apply_theme(ctx, self.dark_mode);

        TopBottomPanel::top("top-bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Piced Switcher");
                ui.label(egui::RichText::new("Markdown 图床切换器").weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.dark_mode {
                        "切换到浅色"
                    } else {
                        "切换到暗色"
                    };
                    if ui.button(label).clicked() {
                        self.dark_mode = !self.dark_mode;
                    }
                });
            });
        });

        CentralPanel::default().show(ctx, |ui| {
            egui::TopBottomPanel::top("tab-panel").show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::RemoteToPiced, "网络 → 图床");
                    ui.selectable_value(&mut self.tab, Tab::LocalToPiced, "本地 → 图床");
                    ui.selectable_value(&mut self.tab, Tab::RemoteToLocal, "网络 → 本地");
                    ui.selectable_value(&mut self.tab, Tab::Config, "图床配置");
                });
            });

            ui.separator();

            match self.tab {
                Tab::RemoteToPiced => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::RemoteToPiced);
                }
                Tab::LocalToPiced => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::LocalToPiced);
                }
                Tab::RemoteToLocal => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::RemoteToLocal);
                }
                Tab::Config => {
                    self.config.render(ui, &mut self.manager);
                }
            }
        });
    }
}
