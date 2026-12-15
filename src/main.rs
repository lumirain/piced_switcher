#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod error;
mod i18n;
mod markdown;
mod piced;
mod tasks;
mod ui;
mod util;

use app::PicedApp;
use config::ConfigManager;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let rt = tokio::runtime::Runtime::new().expect("创建 Tokio 运行时失败");
    let _guard = rt.enter();

    let manager = match ConfigManager::load() {
        Ok(manager) => manager,
        Err(e) => {
            eprintln!("配置初始化失败：{e}");
            ConfigManager::default_fallback()
        }
    };

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")).ok();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // 首帧会按当前显示器大小重新算一次尺寸（见 `PicedApp::fit_window_to_monitor`），
            // 这里的值只是拿不到显示器信息时的兜底。
            .with_inner_size([1224.0, 856.0])
            .with_min_inner_size([920.0, 600.0])
            .with_icon(icon.unwrap_or_else(|| egui::IconData {
                rgba: vec![0; 4],
                width: 1,
                height: 1,
            })),
        // 不记忆上一次窗口尺寸/位置，避免下次启动宽度漂移。
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Piced Switcher Desktop",
        options,
        Box::new(|cc| {
            crate::ui::fonts::install(&cc.egui_ctx);
            Ok(Box::new(PicedApp::new(manager)))
        }),
    )
}
