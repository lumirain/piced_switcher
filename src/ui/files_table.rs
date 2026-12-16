use crate::i18n::t;
use crate::markdown::MarkdownFile;
use crate::ui::glass;
use crate::ui::theme::{radius, status_color, Palette};
use egui::{Color32, Frame, Label, Margin, RichText, Rounding, Ui};

/// 表格列宽。表头与数据行共用同一组宽度，避免「列头靠右、内容靠左」的错位。
pub const COL_IMAGES: f32 = 56.0;
pub const COL_LOCAL_REMOTE: f32 = 96.0;
pub const COL_SOURCE: f32 = 104.0;
pub const COL_STATUS: f32 = 78.0;
/// 行左右内边距，表头必须与之相同，否则整体会偏移。
const ROW_PAD: f32 = 10.0;
/// 备注列宽度；窄窗口放不下时整列隐藏。
pub const COL_NOTE: f32 = 150.0;
/// 单元格高度（与行内最高控件对齐）。
const CELL_H: f32 = 22.0;

/// 链接整理页的备注较长（「上传 13 张，替换 13 处，删除旧图 12 张…」），
/// 给文件名列设个上限，把右侧各列整体往左拉，备注列拿到剩余宽度，不再被截断。
pub const COL_NAME_MAX: f32 = 340.0;

/// 计算「首列宽度 + 备注列宽度」：总宽减去定宽列与列间距，剩下的给文件名和备注。
/// 表头与数据行都调用它，两边的列线才会完全重合。
///
/// `name_max` 限制首列最多占多宽：`f32::INFINITY` 表示首列吃掉全部剩余宽度（备注固定 150）。
pub fn columns_plan(ui: &Ui, fixed: &[f32], name_max: f32) -> (f32, f32) {
    let gaps = (fixed.len() + 1) as f32 * ui.spacing().item_spacing.x;
    let remaining = ui.available_width() - fixed.iter().sum::<f32>() - gaps;
    if remaining - COL_NOTE < 140.0 {
        return (remaining.max(140.0), 0.0);
    }
    let name_w = (remaining - COL_NOTE).min(name_max).max(140.0);
    (name_w, (remaining - name_w).max(COL_NOTE))
}

/// 一个定宽单元格：`right` 为真时内容靠右。
///
/// 必须先用 `allocate_exact_size` 占位：`allocate_ui_with_layout` 只按内容大小回填所占空间，
/// 定宽会在父级水平布局里被压缩，列宽随之失效（表头与数据行一起挤到左边）。
pub fn cell(ui: &mut Ui, width: f32, right: bool, add: impl FnOnce(&mut Ui)) {
    let layout = if right {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, CELL_H), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut child);
}

/// 表头行：与数据行完全相同的列宽、内边距与对齐方式。
pub fn header(ui: &mut Ui, first: &str, columns: &[(&str, f32, bool)], last: &str, name_max: f32) {
    let p = Palette::of(ui);
    let fixed: Vec<f32> = columns.iter().map(|c| c.1).collect();
    Frame::none()
        .inner_margin(Margin::symmetric(ROW_PAD, 0.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (name_w, note_w) = columns_plan(ui, &fixed, name_max);
                cell(ui, name_w, false, |ui| {
                    ui.label(RichText::new(first).size(11.0).color(p.weak));
                });
                for (text, width, right) in columns {
                    cell(ui, *width, *right, |ui| {
                        ui.label(RichText::new(*text).size(11.0).color(p.weak));
                    });
                }
                if note_w > 0.0 {
                    cell(ui, note_w, false, |ui| {
                        ui.label(RichText::new(last).size(11.0).color(p.weak));
                    });
                }
            });
        });
}

pub fn show_files_table(ui: &mut Ui, files: &[MarkdownFile], lang: crate::i18n::Lang) {
    let p = Palette::of(ui);

    // 可视角落太矮时省掉列头，优先把行留给文件本身。
    if ui.available_height() > 120.0 {
        header(
            ui,
            t(lang, "文件名", "File"),
            &[
                (t(lang, "图片", "Images"), COL_IMAGES, true),
                (t(lang, "状态", "Status"), COL_STATUS, true),
            ],
            t(lang, "备注", "Note"),
            f32::INFINITY,
        );
        ui.add_space(4.0);
    }

    for (index, file) in files.iter().enumerate() {
        let fill = if index % 2 == 0 {
            p.row_alt
        } else {
            Color32::TRANSPARENT
        };

        Frame::none()
            .fill(fill)
            .rounding(Rounding::same(radius::CONTROL))
            .inner_margin(Margin::symmetric(ROW_PAD, 7.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (name_width, note_w) =
                        columns_plan(ui, &[COL_IMAGES, COL_STATUS], f32::INFINITY);
                    cell(ui, name_width, false, |ui| {
                        ui.add(Label::new(RichText::new(&file.file_name).size(13.0)).truncate());
                    });
                    cell(ui, COL_IMAGES, true, |ui| {
                        ui.label(
                            RichText::new(file.images.len().to_string())
                                .size(12.5)
                                .color(p.weak),
                        );
                    });
                    cell(ui, COL_STATUS, true, |ui| {
                        glass::pill(
                            ui,
                            file.status.label(lang),
                            status_color(&file.status, p.dark),
                        );
                    });
                    if note_w > 0.0 {
                        cell(ui, note_w, false, |ui| {
                            let resp = ui.add(
                                Label::new(RichText::new(&file.note).size(12.0).color(p.weak))
                                    .truncate(),
                            );
                            if !file.note.is_empty() {
                                resp.on_hover_text(&file.note);
                            }
                        });
                    }
                });
            });
    }
}
