use crate::config::ConfigManager;
use crate::i18n::{t, Lang};
use crate::markdown::MarkdownFile;
use crate::ui::config_panel::ConfigPanel;
use crate::ui::glass::{self, IconKind};
use crate::ui::ops_tab::{OpsMode, OpsTab};
use crate::ui::refresh_tab::RefreshTab;
use crate::ui::theme::{apply_theme, Palette};
use egui::{
    CentralPanel, Frame, Margin, RichText, SidePanel, SystemTheme, TopBottomPanel, ViewportCommand,
};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
    #[default]
    RemoteToPiced,
    LocalToPiced,
    RemoteToLocal,
    Refresh,
    Config,
}

pub struct PicedApp {
    pub manager: ConfigManager,
    pub ops: OpsTab,
    pub refresh: RefreshTab,
    pub config: ConfigPanel,
    tab: Tab,
    dark_mode: bool,
    lang: Lang,
    icon: Option<egui::TextureHandle>,
    icon_tried: bool,
    /// 已下发给系统的标题栏主题，避免每帧重复发送。
    system_theme: Option<bool>,
}

impl PicedApp {
    pub fn new(manager: ConfigManager) -> Self {
        let dark_mode = manager.config.ui_dark;
        let lang = Lang::from_code(&manager.config.ui_language);
        let mut ops = OpsTab::default();
        // 调试构建下可用环境变量预置输入，方便无文件对话框的环境里做界面自测。
        #[cfg(debug_assertions)]
        seed_dev_inputs(&mut ops);
        Self {
            manager,
            ops,
            refresh: RefreshTab::default(),
            config: ConfigPanel::default(),
            tab: Tab::default(),
            dark_mode,
            lang,
            icon: None,
            icon_tried: false,
            system_theme: None,
        }
    }

    fn persist_ui(&mut self) {
        self.manager.config.ui_dark = self.dark_mode;
        self.manager.config.ui_language = self.lang.code().to_string();
        let _ = self.manager.save();
    }

    /// 让系统标题栏跟随界面主题，避免暗色内容配白底标题栏。
    fn sync_titlebar(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.system_theme == Some(self.dark_mode) {
            return;
        }
        self.system_theme = Some(self.dark_mode);
        let theme = if self.dark_mode {
            SystemTheme::Dark
        } else {
            SystemTheme::Light
        };
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(theme));
        // eframe 0.29 会丢弃上面那条命令，Windows 上另外直接改窗口的深色标题栏属性。
        crate::ui::titlebar::apply(frame, self.dark_mode);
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

    fn top_bar(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark_mode);
        let icon = self.icon.clone();
        let lang = self.lang;
        TopBottomPanel::top("top")
            .frame(Frame::none().inner_margin(Margin {
                left: 18.0,
                right: 18.0,
                top: 12.0,
                bottom: 4.0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    glass::logo(ui, icon.as_ref(), 30.0);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.add_space(1.0);
                        ui.label(
                            RichText::new("Piced Switcher")
                                .size(15.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Markdown 图床切换器",
                                "Markdown image host switcher",
                            ))
                            .size(10.5)
                            .color(p.weak),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let tip = if self.dark_mode {
                            t(lang, "切换到浅色", "Switch to light")
                        } else {
                            t(lang, "切换到暗色", "Switch to dark")
                        };
                        let kind = if self.dark_mode {
                            IconKind::Sun
                        } else {
                            IconKind::Moon
                        };
                        if glass::icon_button(ui, kind, tip) {
                            self.dark_mode = !self.dark_mode;
                            self.persist_ui();
                            // 主题在下一帧才重新套用，强制刷一帧，避免个别平台停在旧配色。
                            ctx.request_repaint();
                        }
                        ui.add_space(6.0);
                        if let Some(new_lang) = glass::lang_switch(ui, lang) {
                            self.lang = new_lang;
                            self.persist_ui();
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = Palette::new(self.dark_mode);
        let lang = self.lang;
        SidePanel::left("nav")
            .resizable(false)
            .exact_width(212.0)
            .frame(Frame::none().inner_margin(Margin {
                left: 16.0,
                right: 2.0,
                top: 8.0,
                bottom: 14.0,
            }))
            .show(ctx, |ui| {
                glass::card(ui, |ui| {
                    ui.label(
                        RichText::new(t(lang, "工作模式", "WORKFLOW"))
                            .size(10.5)
                            .strong()
                            .color(p.weak),
                    );
                    ui.add_space(2.0);
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::RemoteToPiced,
                        t(lang, "网络 → 图床", "Remote → Host"),
                        t(lang, "远程图片转存", "Remote image transfer"),
                    ) {
                        self.tab = Tab::RemoteToPiced;
                    }
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::LocalToPiced,
                        t(lang, "本地 → 图床", "Local → Host"),
                        t(lang, "本地图片上传", "Upload local images"),
                    ) {
                        self.tab = Tab::LocalToPiced;
                    }
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::RemoteToLocal,
                        t(lang, "网络 → 本地", "Remote → Local"),
                        t(lang, "图片下载归档", "Download and archive"),
                    ) {
                        self.tab = Tab::RemoteToLocal;
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new(t(lang, "工具", "TOOLS"))
                            .size(10.5)
                            .strong()
                            .color(p.weak),
                    );
                    ui.add_space(2.0);
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::Refresh,
                        t(lang, "链接整理", "Refresh links"),
                        t(lang, "旧图转存与清理", "Migrate and clean up"),
                    ) {
                        self.tab = Tab::Refresh;
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.label(
                        RichText::new(t(lang, "设置", "SETTINGS"))
                            .size(10.5)
                            .strong()
                            .color(p.weak),
                    );
                    ui.add_space(2.0);
                    if glass::nav_item(
                        ui,
                        self.tab == Tab::Config,
                        t(lang, "图床配置", "Image hosts"),
                        t(lang, "仓库与密钥管理", "Repositories and tokens"),
                    ) {
                        self.tab = Tab::Config;
                    }

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(10.0)
                            .color(Palette::alpha(p.weak, 150)),
                    );
                });
            });
    }
}

impl eframe::App for PicedApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        apply_theme(ctx, self.dark_mode);
        glass::paint_background(ctx, self.dark_mode);
        self.sync_titlebar(ctx, frame);
        self.ensure_icon(ctx);
        self.top_bar(ctx);
        self.sidebar(ctx);

        CentralPanel::default()
            .frame(Frame::none().inner_margin(Margin {
                left: 6.0,
                right: 16.0,
                top: 4.0,
                bottom: 14.0,
            }))
            .show(ctx, |ui| match self.tab {
                Tab::RemoteToPiced => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::RemoteToPiced, self.lang)
                }
                Tab::LocalToPiced => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::LocalToPiced, self.lang)
                }
                Tab::RemoteToLocal => {
                    self.ops
                        .render(ui, &mut self.manager, OpsMode::RemoteToLocal, self.lang)
                }
                Tab::Refresh => self.refresh.render(ui, &mut self.manager, self.lang),
                Tab::Config => self.config.render(ui, &mut self.manager, self.lang),
            });
    }
}

/// 仅调试构建可用：`PICED_DEV_MARKDOWN` 预置一个 Markdown 文件、`PICED_DEV_OUTPUT` 预置输出目录。
#[cfg(debug_assertions)]
fn seed_dev_inputs(ops: &mut OpsTab) {
    if let Ok(path) = std::env::var("PICED_DEV_MARKDOWN") {
        if let Ok(content) = std::fs::read_to_string(&path) {
            ops.files.push(MarkdownFile::from_path(&path, content));
        }
    }
    if let Ok(dir) = std::env::var("PICED_DEV_OUTPUT") {
        ops.output_dir = Some(std::path::PathBuf::from(dir));
    }
    if let Ok(dir) = std::env::var("PICED_DEV_IMAGE_DIR") {
        let root = std::path::PathBuf::from(dir);
        for entry in walkdir::WalkDir::new(&root).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|v| v.to_str())
                .map(|v| v.to_lowercase())
                .unwrap_or_default();
            if !["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"].contains(&ext.as_str())
            {
                continue;
            }
            let shown = path.to_string_lossy().to_string();
            let normalized = crate::util::path_name::normalize_local_reference(&shown);
            let base = path
                .file_name()
                .and_then(|v| v.to_str())
                .map(|v| v.to_lowercase())
                .unwrap_or_default();
            ops.image_map.insert(normalized, shown.clone());
            ops.image_map.insert(base, shown);
        }
        ops.image_dir = Some(root);
    }
}
