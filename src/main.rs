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
            .with_inner_size([1200.0, 812.0])
            .with_min_inner_size([900.0, 580.0])
            .with_icon(icon.unwrap_or_else(|| egui::IconData {
                rgba: vec![0; 4],
                width: 1,
                height: 1,
            })),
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
