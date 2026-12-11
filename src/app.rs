use crate::config::ConfigManager;
use crate::ui::config_panel::ConfigPanel;
use crate::ui::ops_tab::OpsTab;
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
}

impl PicedApp {
    pub fn new(manager: ConfigManager) -> Self {
        Self {
            manager,
            ops: OpsTab::default(),
            config: ConfigPanel::default(),
            tab: Tab::default(),
        }
    }
}

impl eframe::App for PicedApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        apply_theme(ctx);

        TopBottomPanel::top("top-bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Piced Switcher");
                ui.label(egui::RichText::new("Markdown 图床切换器").weak());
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
                Tab::RemoteToPiced | Tab::LocalToPiced | Tab::RemoteToLocal => {
                    self.ops.render(ui, &mut self.manager);
                }
                Tab::Config => {
                    self.config.render(ui, &mut self.manager);
                }
            }
        });
    }
}
