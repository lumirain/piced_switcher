use crate::markdown::MarkdownFile;
use crate::ui::theme::status_color;
use egui_extras::{Column, TableBuilder};

pub fn show_files_table(ui: &mut egui::Ui, files: &[MarkdownFile]) {
    TableBuilder::new(ui)
        .column(Column::remainder().resizable(true))
        .column(Column::exact(70.0).resizable(false))
        .column(Column::exact(80.0).resizable(false))
        .column(Column::remainder().resizable(true))
        .header(24.0, |mut header| {
            header.col(|ui| {
                ui.strong("文件名");
            });
            header.col(|ui| {
                ui.strong("图片数");
            });
            header.col(|ui| {
                ui.strong("状态");
            });
            header.col(|ui| {
                ui.strong("备注");
            });
        })
        .body(|mut body| {
            for file in files {
                body.row(28.0, |mut row| {
                    row.col(|ui| {
                        ui.label(&file.file_name);
                    });
                    row.col(|ui| {
                        ui.label(file.images.len().to_string());
                    });
                    row.col(|ui| {
                        ui.label(
                            egui::RichText::new(file.status.label())
                                .color(status_color(&file.status)),
                        );
                    });
                    row.col(|ui| {
                        ui.label(&file.note);
                    });
                });
            }
        });
}
