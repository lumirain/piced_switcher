use egui::{Color32, Stroke, Style, Visuals};

pub fn apply_theme(ctx: &egui::Context, dark_mode: bool) {
    let mut visuals = if dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    let text = if dark_mode {
        Color32::from_rgb(226, 232, 240)
    } else {
        Color32::from_rgb(34, 38, 46)
    };
    let border = if dark_mode {
        Color32::from_rgb(51, 65, 85)
    } else {
        Color32::from_rgb(226, 232, 240)
    };
    let accent = Color32::from_rgb(37, 99, 235);

    visuals.override_text_color = Some(text);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, accent);

    let mut style = Style {
        visuals,
        ..ctx.style().as_ref().clone()
    };
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.menu_margin = egui::Margin::same(10.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    ctx.set_style(style);
}

pub fn status_color(status: &crate::markdown::FileStatus) -> Color32 {
    match status {
        crate::markdown::FileStatus::Success => Color32::from_rgb(22, 163, 74),
        crate::markdown::FileStatus::Failed => Color32::from_rgb(220, 38, 38),
        crate::markdown::FileStatus::Processing => Color32::from_rgb(37, 99, 235),
        crate::markdown::FileStatus::Skipped => Color32::from_rgb(107, 114, 128),
        crate::markdown::FileStatus::Pending => Color32::from_rgb(107, 114, 128),
    }
}
