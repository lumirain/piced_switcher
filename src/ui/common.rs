use egui::{Color32, RichText, Ui};

pub fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).strong().size(15.0));
}

pub fn primary_button(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).color(Color32::WHITE)))
        .on_hover_text(text)
        .clicked()
}

pub fn secondary_button(ui: &mut Ui, text: &str) -> bool {
    ui.button(text).clicked()
}
