use egui::{Color32, Stroke, Style, Visuals};

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = if ctx.style().visuals.dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.override_text_color = Some(Color32::from_rgb(34, 38, 46));
    visuals.widgets.noninteractive.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(226, 232, 240));
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(59, 130, 246));
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, Color32::from_rgb(37, 99, 235));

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
