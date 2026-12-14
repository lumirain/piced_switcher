use egui::{Color32, Margin, Rounding, Stroke, Style, Visuals};

/// 整套液态玻璃配色。深色 / 浅色各一套。
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub accent: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub glass: Color32,
    pub glass_strong: Color32,
    pub stroke: Color32,
    pub shadow: Color32,
    pub bg_top: Color32,
    pub bg_bottom: Color32,
    pub inset: Color32,
    pub glow_a: Color32,
    pub glow_b: Color32,
    pub glow_c: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                accent: Color32::from_rgb(94, 162, 255),
                text: Color32::from_rgb(233, 238, 249),
                weak: Color32::from_rgb(150, 162, 186),
                glass: Color32::from_rgba_unmultiplied(16, 22, 38, 185),
                glass_strong: Color32::from_rgba_unmultiplied(28, 34, 52, 235),
                stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 46),
                shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 90),
                bg_top: Color32::from_rgb(10, 14, 28),
                bg_bottom: Color32::from_rgb(21, 27, 46),
                inset: Color32::from_rgba_unmultiplied(255, 255, 255, 2),
                glow_a: Color32::from_rgba_unmultiplied(74, 122, 255, 70),
                glow_b: Color32::from_rgba_unmultiplied(150, 92, 255, 62),
                glow_c: Color32::from_rgba_unmultiplied(38, 198, 218, 55),
            }
        } else {
            Self {
                dark,
                accent: Color32::from_rgb(12, 108, 240),
                text: Color32::from_rgb(24, 31, 48),
                weak: Color32::from_rgb(96, 107, 130),
                glass: Color32::from_rgba_unmultiplied(255, 255, 255, 222),
                glass_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 225),
                stroke: Color32::from_rgba_unmultiplied(120, 150, 200, 70),
                shadow: Color32::from_rgba_unmultiplied(38, 56, 92, 44),
                bg_top: Color32::from_rgb(228, 236, 252),
                bg_bottom: Color32::from_rgb(249, 251, 255),
                inset: Color32::from_rgba_unmultiplied(255, 255, 255, 235),
                glow_a: Color32::from_rgba_unmultiplied(120, 170, 255, 110),
                glow_b: Color32::from_rgba_unmultiplied(186, 150, 255, 95),
                glow_c: Color32::from_rgba_unmultiplied(130, 226, 232, 90),
            }
        }
    }

    pub fn of(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    /// 保留色相，替换透明度。
    pub fn alpha(color: Color32, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = Palette::new(dark);
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = Color32::TRANSPARENT;
    // 弹出层（下拉框、菜单）用不透明底色，避免半透明时透出下层文字。
    visuals.window_fill = if dark {
        Color32::from_rgb(30, 36, 54)
    } else {
        Color32::from_rgb(250, 252, 255)
    };
    visuals.window_stroke = Stroke::new(1.0_f32, p.stroke);
    visuals.extreme_bg_color = p.inset;
    visuals.faint_bg_color = Palette::alpha(Color32::WHITE, if dark { 8 } else { 90 });
    visuals.code_bg_color = p.inset;

    visuals.selection.bg_fill = Palette::alpha(p.accent, if dark { 80 } else { 60 });
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    let inactive_fill = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 170)
    };
    let hover_fill = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 235)
    };
    let active_fill = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    } else {
        Color32::from_rgba_unmultiplied(240, 246, 255, 255)
    };
    let outline = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        Color32::from_rgba_unmultiplied(24, 46, 84, 28)
    };

    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, outline);
    visuals.widgets.noninteractive.rounding = Rounding::same(14.0);

    visuals.widgets.inactive.bg_fill = inactive_fill;
    visuals.widgets.inactive.weak_bg_fill = inactive_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, outline);
    visuals.widgets.inactive.rounding = Rounding::same(12.0);

    visuals.widgets.hovered.bg_fill = hover_fill;
    visuals.widgets.hovered.weak_bg_fill = hover_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::alpha(p.accent, 150));
    visuals.widgets.hovered.rounding = Rounding::same(12.0);

    visuals.widgets.active.bg_fill = active_fill;
    visuals.widgets.active.weak_bg_fill = active_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.rounding = Rounding::same(12.0);

    visuals.widgets.open.bg_fill = active_fill;
    visuals.widgets.open.weak_bg_fill = active_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.rounding = Rounding::same(12.0);

    visuals.window_rounding = Rounding::same(20.0);
    visuals.menu_rounding = Rounding::same(14.0);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 14.0),
        blur: 36.0,
        spread: 0.0,
        color: p.shadow,
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 26.0,
        spread: 0.0,
        color: p.shadow,
    };

    let mut style = Style {
        visuals,
        ..ctx.style().as_ref().clone()
    };
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.window_margin = Margin::same(14.0);
    style.spacing.scroll.bar_width = 8.0;
    ctx.set_style(style);
}

pub fn status_color(status: &crate::markdown::FileStatus, dark: bool) -> Color32 {
    match status {
        crate::markdown::FileStatus::Success => Color32::from_rgb(52, 199, 89),
        crate::markdown::FileStatus::Failed => Color32::from_rgb(255, 69, 58),
        crate::markdown::FileStatus::Processing => Color32::from_rgb(94, 162, 255),
        crate::markdown::FileStatus::Skipped | crate::markdown::FileStatus::Pending => {
            if dark {
                Color32::from_rgb(150, 162, 186)
            } else {
                Color32::from_rgb(120, 130, 150)
            }
        }
    }
}
