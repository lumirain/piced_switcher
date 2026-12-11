use crate::i18n::t;
use crate::markdown::MarkdownFile;
use crate::ui::glass;
use crate::ui::theme::{status_color, Palette};
use egui::{Color32, Frame, Label, Margin, RichText, Rounding, Ui};

pub fn show_files_table(ui: &mut Ui, files: &[MarkdownFile], lang: crate::i18n::Lang) {
    let p = Palette::of(ui);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t(lang, "文件名", "File"))
                .size(11.0)
                .color(p.weak),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(t(lang, "备注", "Note"))
                    .size(11.0)
                    .color(p.weak),
            );
            ui.add_space(24.0);
            ui.label(
                RichText::new(t(lang, "状态", "Status"))
                    .size(11.0)
                    .color(p.weak),
            );
            ui.add_space(16.0);
            ui.label(
                RichText::new(t(lang, "图片", "Images"))
                    .size(11.0)
                    .color(p.weak),
            );
        });
    });

    ui.add_space(4.0);

    for (index, file) in files.iter().enumerate() {
        let fill = if index % 2 == 0 {
            if p.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 155)
            }
        } else {
            Color32::TRANSPARENT
        };

        Frame::none()
            .fill(fill)
            .rounding(Rounding::same(12.0))
            .inner_margin(Margin::symmetric(10.0, 7.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 330.0).max(140.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(name_width, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                Label::new(RichText::new(&file.file_name).size(13.0)).truncate(),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(52.0, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(file.images.len().to_string())
                                    .size(12.5)
                                    .color(p.weak),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(78.0, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            glass::pill(
                                ui,
                                file.status.label(lang),
                                status_color(&file.status, p.dark),
                            );
                        },
                    );
                    ui.add(
                        Label::new(RichText::new(&file.note).size(12.0).color(p.weak)).truncate(),
                    );
                });
            });
    }
}
