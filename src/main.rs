#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod error;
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Piced Switcher Desktop",
        options,
        Box::new(|_cc| Ok(Box::new(PicedApp::new(manager)))),
    )
}
