use crate::config::ConfigManager;
use crate::ui::config_panel::ConfigPanel;
use crate::ui::glass;
use crate::ui::ops_tab::{OpsMode, OpsTab};
use crate::ui::theme::{apply_theme, Palette};
use egui::{CentralPanel, Frame, Margin, RichText, SidePanel, TopBottomPanel};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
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
    pub dark_mode: bool,
    icon: Option<egui::TextureHandle>,
    icon_tried: bool,
}

impl PicedApp {
    pub fn new(manager: ConfigManager) -> Self {
        Self {
            manager,
            ops: OpsTab::default(),
            config: ConfigPanel::default(),
            tab: Tab::default(),
            dark_mode: true,
            icon: None,
            icon_tried: false,
        }
    }

    fn ensure_icon(&mut self, ctx: &egui::Context) {
        if self.icon.is_some() || self.icon_tried {
            return;
        }
        self.icon_tried = true;
        let bytes = include_bytes!("../assets/icon-256.png");
        if let Ok(data) = eframe::icon_data::from_png_bytes(bytes) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [data.width as usize, data.height as usize],
                &data.rgba,
            );
            self.icon = Some(ctx.load_texture("app-icon", image, egui::TextureOptions::LINEAR));
        }
    }

    fn header(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark_mode);
        let icon = self.icon.clone();
        TopBottomPanel::top("header")
            .frame(Frame::none().inner_margin(Margin {
                left: 24.0,
                right: 24.0,
                top: 16.0,
                bottom: 6.0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    glass::logo(ui, icon.as_ref(), 34.0);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Piced Switcher")
                                .size(19.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new("Markdown 图床切换器")
                                .size(11.5)
                                .color(p.weak),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.dark_mode {
                            "浅色模式"
                        } else {
                            "暗色模式"
                        };
                        if glass::ghost_button(ui, label) {
                            self.dark_mode = !self.dark_mode;
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark_mode);
        SidePanel::left("nav")
            .resizable(false)
            .exact_width(244.0)
            .frame(Frame::none().inner_margin(Margin {
                left: 20.0,
                right: 4.0,
                top: 6.0,
                bottom: 18.0,
            }))
            .show(ctx, |ui| {
                glass::card(ui, |ui| {
                    ui.label(RichText::new("工作模式").size(11.5).color(p.weak));
                    ui.add_space(4.0);
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::RemoteToPiced,
                        "网络 → 图床",
                        "远程图片转存",
                    ) {
                        self.tab = Tab::RemoteToPiced;
                    }
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::LocalToPiced,
                        "本地 → 图床",
                        "本地图片上传",
                    ) {
                        self.tab = Tab::LocalToPiced;
                    }
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::RemoteToLocal,
                        "网络 → 本地",
                        "图片下载归档",
                    ) {
                        self.tab = Tab::RemoteToLocal;
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("设置").size(11.5).color(p.weak));
                    ui.add_space(4.0);
                    if glass::nav_item(ui, self.tab == Tab::Config, "图床配置", "仓库与密钥管理")
                    {
                        self.tab = Tab::Config;
                    }
                });
            });
    }
}

impl eframe::App for PicedApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        apply_theme(ctx, self.dark_mode);
        glass::paint_background(ctx, self.dark_mode);
        self.ensure_icon(ctx);
        self.header(ctx);
        self.sidebar(ctx);

        CentralPanel::default()
            .frame(Frame::none().inner_margin(Margin {
                left: 8.0,
                right: 20.0,
                top: 6.0,
                bottom: 18.0,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        match self.tab {
                            Tab::RemoteToPiced => {
                                self.ops
                                    .render(ui, &mut self.manager, OpsMode::RemoteToPiced)
                            }
                            Tab::LocalToPiced => {
                                self.ops
                                    .render(ui, &mut self.manager, OpsMode::LocalToPiced)
                            }
                            Tab::RemoteToLocal => {
                                self.ops
                                    .render(ui, &mut self.manager, OpsMode::RemoteToLocal)
                            }
                            Tab::Config => self.config.render(ui, &mut self.manager),
                        }
                    });
            });
    }
}
