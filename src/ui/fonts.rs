//! 中文字体加载。
//!
//! egui 自带字体不含中日韩字形，直接运行会出现方块乱码（豆腐块）。
//! 这里从系统字体目录中挑选一个可用的中文字体，作为比例字体与等宽字体的首选/回退。

use egui::{FontData, FontDefinitions, FontFamily};
use std::path::Path;

/// 候选字体路径与字体集合内的索引（.ttc 为字体集合，需要索引）。
const CANDIDATES: &[(&str, u32)] = &[
    // Windows
    ("C:/Windows/Fonts/msyh.ttc", 0), // 微软雅黑
    ("C:/Windows/Fonts/msyh.ttf", 0),
    ("C:/Windows/Fonts/msyhl.ttc", 0),  // 微软雅黑 Light
    ("C:/Windows/Fonts/Deng.ttf", 0),   // 等线
    ("C:/Windows/Fonts/simhei.ttf", 0), // 黑体
    ("C:/Windows/Fonts/simsun.ttc", 0), // 宋体
    // macOS
    ("/System/Library/Fonts/PingFang.ttc", 0),
    ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
    // Linux
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ("/usr/share/fonts/truetype/arphic/uming.ttc", 0),
];

/// 查找并安装中文字体，同时调整字号。
/// 返回被选用的字体路径，找不到时返回 `None`（此时保持 egui 默认字体）。
pub fn install(ctx: &egui::Context) -> Option<String> {
    let mut fonts = FontDefinitions::default();
    let mut used = None;

    for (path, index) in CANDIDATES {
        let file = Path::new(path);
        if !file.is_file() {
            continue;
        }
        let Ok(bytes) = std::fs::read(file) else {
            continue;
        };
        let mut data = FontData::from_owned(bytes);
        data.index = *index;

        fonts.font_data.insert("cjk".to_string(), data);
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                // 放在最前面，中英文都用同一套字形，避免字重/基线不一致。
                list.insert(0, "cjk".to_string());
            }
        }
        used = Some((*path).to_string());
        break;
    }

    ctx.set_fonts(fonts);

    let mut style = ctx.style().as_ref().clone();
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(15.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(22.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(14.0, FontFamily::Monospace),
    );
    ctx.set_style(style);

    used
}
