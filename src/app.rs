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

/// 日志面板的最小高度（默认高度按窗口高度换算，见 `update`）。
const LOG_MIN_H: f32 = 130.0;

/// 日志面板的高度上限：给它上面的文件列表留出足够高度，
/// 否则列表只剩一条缝，看着像界面坏了。
fn log_max_height(ctx: &egui::Context) -> f32 {
    (ctx.screen_rect().height() - 420.0).max(180.0)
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
    /// 首帧按显示器大小调整一次窗口，之后交给用户自己拖。
    fit_window_pending: bool,
}

impl PicedApp {
    pub fn new(manager: ConfigManager) -> Self {
        let dark_mode = manager.config.ui_dark;
        let lang = Lang::from_code(&manager.config.ui_language);
        let mut ops = OpsTab::default();
        // 调试构建下可用环境变量预置输入，方便无文件对话框的环境里做界面自测。
        #[cfg(debug_assertions)]
        seed_dev_inputs(&mut ops);
        let mut refresh = RefreshTab::default();
        #[cfg(debug_assertions)]
        seed_dev_refresh_inputs(&mut refresh);
        Self {
            manager,
            ops,
            refresh,
            config: ConfigPanel::default(),
            tab: dev_start_tab(),
            dark_mode,
            lang,
            icon: None,
            icon_tried: false,
            system_theme: None,
            fit_window_pending: true,
        }
    }

    /// 首帧按显示器尺寸定窗口：大屏保持 1224×856 的顺手比例，小屏按比例缩小并留出
    /// 标题栏与任务栏的空间，避免一开就被系统裁掉一截。
    fn fit_window_to_monitor(&mut self, ctx: &egui::Context) {
        let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) else {
            return;
        };
        if monitor.x <= 1.0 || monitor.y <= 1.0 {
            return;
        }
        self.fit_window_pending = false;
        let size = initial_window_size(monitor);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        if let Some(cmd) = ViewportCommand::center_on_screen(ctx) {
            ctx.send_viewport_cmd(cmd);
        }
    }

    fn ops_mode(&self) -> Option<OpsMode> {
        match self.tab {
            Tab::RemoteToPiced => Some(OpsMode::RemoteToPiced),
            Tab::LocalToPiced => Some(OpsMode::LocalToPiced),
            Tab::RemoteToLocal => Some(OpsMode::RemoteToLocal),
            Tab::Refresh | Tab::Config => None,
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
        // 后台任务在跑时主动请求重绘：否则用户不动鼠标，进度与日志就不会刷新，
        // 看起来像「卡住了 / 传得特别慢」。
        if self.ops.running || self.refresh.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if self.fit_window_pending {
            self.fit_window_to_monitor(ctx);
        }
        apply_theme(ctx, self.dark_mode);
        glass::paint_background(ctx, self.dark_mode);
        self.sync_titlebar(ctx, frame);
        self.ensure_icon(ctx);
        self.top_bar(ctx);
        self.sidebar(ctx);
        let lang = self.lang;

        // 三个转换页的底部状态条与日志改成真正的底部面板：位置由 egui 预留，
        // 中间内容再也不会盖到它们上面。
        if let Some(mode) = self.ops_mode() {
            TopBottomPanel::bottom("ops-status")
                .frame(Frame::none().inner_margin(Margin {
                    left: 6.0,
                    right: 16.0,
                    top: 0.0,
                    bottom: 12.0,
                }))
                .show(ctx, |ui| {
                    self.ops.status_bar(ui, &mut self.manager, mode, lang)
                });
            if self.ops.show_logs {
                let max_h = log_max_height(ctx);
                TopBottomPanel::bottom("ops-log")
                    .resizable(true)
                    .default_height((ctx.screen_rect().height() * 0.20).clamp(130.0, 220.0))
                    .height_range(LOG_MIN_H..=max_h)
                    .frame(Frame::none().inner_margin(Margin {
                        left: 6.0,
                        right: 16.0,
                        top: 0.0,
                        bottom: 8.0,
                    }))
                    .show(ctx, |ui| self.ops.log_panel(ui, self.lang));
            }
        }

        // 链接整理页同样把状态条 / 日志放到真正的底部面板，内容区只占中间空间。
        if self.tab == Tab::Refresh {
            TopBottomPanel::bottom("refresh-status")
                .frame(Frame::none().inner_margin(Margin {
                    left: 6.0,
                    right: 16.0,
                    top: 0.0,
                    bottom: 12.0,
                }))
                .show(ctx, |ui| {
                    self.refresh.status_bar(ui, &mut self.manager, lang)
                });
            if self.refresh.show_logs {
                let max_h = log_max_height(ctx);
                TopBottomPanel::bottom("refresh-log")
                    .resizable(true)
                    .default_height((ctx.screen_rect().height() * 0.20).clamp(130.0, 220.0))
                    .height_range(LOG_MIN_H..=max_h)
                    .frame(Frame::none().inner_margin(Margin {
                        left: 6.0,
                        right: 16.0,
                        top: 0.0,
                        bottom: 8.0,
                    }))
                    .show(ctx, |ui| self.refresh.log_panel(ui, lang));
            }
        }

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

/// 仅调试构建可用：`PICED_DEV_TAB=refresh` 让程序直接打开链接整理页。
#[cfg(debug_assertions)]
fn dev_start_tab() -> Tab {
    match std::env::var("PICED_DEV_TAB").as_deref() {
        Ok("refresh") => Tab::Refresh,
        Ok("config") => Tab::Config,
        Ok("local") => Tab::LocalToPiced,
        Ok("download") => Tab::RemoteToLocal,
        _ => Tab::default(),
    }
}

#[cfg(not(debug_assertions))]
fn dev_start_tab() -> Tab {
    Tab::default()
}

/// 仅调试构建可用：`PICED_DEV_REFRESH_MD` / `PICED_DEV_REFRESH_IMAGE_DIR`
/// 预置链接整理页的 Markdown 与图片文件夹，方便无文件对话框的环境做界面自测。
#[cfg(debug_assertions)]
fn seed_dev_refresh_inputs(refresh: &mut RefreshTab) {
    if let Ok(path) = std::env::var("PICED_DEV_REFRESH_MD") {
        if let Ok(content) = std::fs::read_to_string(&path) {
            refresh.files.push(MarkdownFile::from_path(&path, content));
        }
    }
    if let Ok(dir) = std::env::var("PICED_DEV_REFRESH_IMAGE_DIR") {
        let root = std::path::PathBuf::from(&dir);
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
            refresh.image_map.insert(normalized, shown.clone());
            refresh.image_map.insert(base, shown);
        }
        refresh.image_dir = Some(root);
    }
}

/// 按显示器尺寸算初始窗口大小（单位是 egui 的逻辑点）。
///
/// 4K / 高分屏上留一点放大余地，小屏（1366×768 这类）则按屏宽收缩，
/// 高度至少留出 130pt 给标题栏与任务栏。
pub fn initial_window_size(monitor: egui::Vec2) -> egui::Vec2 {
    const PREFERRED: egui::Vec2 = egui::vec2(1224.0, 856.0);
    const MIN: egui::Vec2 = egui::vec2(920.0, 600.0);

    let room_x = (monitor.x - 80.0).max(MIN.x);
    let room_y = (monitor.y - 130.0).max(MIN.y);
    let want_x = PREFERRED.x.max(monitor.x * 0.42);
    let want_y = PREFERRED.y.max(monitor.y * 0.60);

    egui::vec2(want_x.min(room_x), want_y.min(room_y))
}

#[cfg(test)]
mod window_size_tests {
    use super::initial_window_size;
    use egui::vec2;

    fn assert_size(actual: egui::Vec2, expected: egui::Vec2) {
        assert!(
            (actual.x - expected.x).abs() < 0.5 && (actual.y - expected.y).abs() < 0.5,
            "实际 {actual:?}，期望 {expected:?}"
        );
    }

    #[test]
    fn keeps_preferred_size_on_common_screens() {
        assert_size(
            initial_window_size(vec2(1920.0, 1080.0)),
            vec2(1224.0, 856.0),
        );
        // 1080p@150% 这类逻辑 1720×960 的屏幕：高度得让出标题栏和任务栏。
        assert_size(
            initial_window_size(vec2(1720.0, 960.0)),
            vec2(1224.0, 830.0),
        );
        assert_size(
            initial_window_size(vec2(2560.0, 1440.0)),
            vec2(1224.0, 864.0),
        );
    }

    #[test]
    fn shrinks_on_small_screens() {
        let laptop = initial_window_size(vec2(1366.0, 768.0));
        assert!(
            laptop.x <= 1286.0 && laptop.y <= 638.0,
            "笔记本尺寸 {laptop:?}"
        );
        assert_size(initial_window_size(vec2(1024.0, 600.0)), vec2(944.0, 600.0));
    }
}
