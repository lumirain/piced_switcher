//! 液态玻璃视觉组件：渐变光晕背景、玻璃卡片、胶囊导航、胶囊按钮与进度条。

use crate::ui::theme::Palette;
use egui::{
    Align2, Color32, FontId, Margin, Pos2, Rect, Response, Rounding, Sense, Stroke, Ui, Vec2,
};

/// 绘制整窗背景：竖向渐变 + 三团彩色光晕，形成玻璃背后的“折射层”。
pub fn paint_background(ctx: &egui::Context, dark: bool) {
    let p = Palette::new(dark);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = ctx.screen_rect();

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), p.bg_top);
    mesh.colored_vertex(rect.right_top(), p.bg_top);
    mesh.colored_vertex(rect.left_bottom(), p.bg_bottom);
    mesh.colored_vertex(rect.right_bottom(), p.bg_bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.add(egui::Shape::mesh(mesh));

    let w = rect.width();
    let h = rect.height();
    glow(
        &painter,
        Pos2::new(rect.left() + w * 0.16, rect.top() + h * 0.02),
        w * 0.42,
        p.glow_a,
    );
    glow(
        &painter,
        Pos2::new(rect.right() - w * 0.02, rect.top() + h * 0.34),
        w * 0.36,
        p.glow_b,
    );
    glow(
        &painter,
        Pos2::new(rect.left() + w * 0.44, rect.bottom() + h * 0.06),
        w * 0.5,
        p.glow_c,
    );
}

/// 径向柔和光晕（中心有色、边缘完全透明）。
fn glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    const SEGMENTS: usize = 72;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=SEGMENTS {
        let angle = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
        mesh.colored_vertex(
            center + Vec2::new(angle.cos(), angle.sin()) * radius,
            Color32::TRANSPARENT,
        );
    }
    for i in 1..=SEGMENTS {
        mesh.add_triangle(0, i as u32, i as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 玻璃卡片容器。
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    let inner = egui::Frame::none()
        .fill(p.glass)
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .rounding(Rounding::same(20.0))
        .inner_margin(Margin::same(16.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 10.0),
            blur: 26.0,
            spread: 0.0,
            color: p.shadow,
        })
        .show(ui, |ui| {
            // 卡片统一铺满可用宽度，避免每张卡宽度参差。
            ui.set_min_width(ui.available_width());
            add(ui)
        });

    // 顶部高光：液态玻璃的“反光边”。
    let rect = inner.response.rect;
    let inset = 18.0;
    let y = rect.top() + 0.6;
    let sheen = Palette::alpha(Color32::WHITE, if p.dark { 70 } else { 200 });
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + inset, y),
            egui::pos2(rect.right() - inset, y),
        ],
        Stroke::new(1.0_f32, sheen),
    );

    inner.inner
}

/// 顶栏图标按钮（太阳 / 月亮）。
#[derive(Clone, Copy)]
pub enum IconKind {
    Sun,
    Moon,
}

pub fn icon_button(ui: &mut Ui, kind: IconKind, tooltip: &str) -> bool {
    let p = Palette::of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.to_string());

    let fill = if resp.hovered() {
        if p.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 240)
        }
    } else if p.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 200)
    };
    ui.painter().rect_filled(rect, Rounding::same(10.0), fill);
    ui.painter()
        .rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.stroke));

    let color = if resp.hovered() { p.accent } else { p.text };
    let c = rect.center();
    match kind {
        IconKind::Sun => paint_sun(ui.painter(), c, color),
        IconKind::Moon => paint_moon(ui.painter(), c, color),
    }
    resp.clicked()
}

fn paint_sun(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.circle_filled(center, 4.4, color);
    let stroke = Stroke::new(1.6_f32, color);
    for i in 0..8 {
        let angle = std::f32::consts::TAU * i as f32 / 8.0;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment([center + dir * 7.0, center + dir * 9.6], stroke);
    }
}

fn paint_moon(painter: &egui::Painter, center: Pos2, color: Color32) {
    // 用一段圆弧勾出月牙轮廓。
    let mut points = Vec::with_capacity(20);
    for i in 0..=18 {
        let t = i as f32 / 18.0;
        let angle = 60.0_f32.to_radians() + t * 240.0_f32.to_radians();
        points.push(center + Vec2::new(angle.cos(), angle.sin()) * 7.6);
    }
    painter.add(egui::Shape::line(points, Stroke::new(2.0_f32, color)));
}

/// 中 / EN 语言切换。
pub fn lang_switch(ui: &mut Ui, lang: crate::i18n::Lang) -> Option<crate::i18n::Lang> {
    use crate::i18n::Lang;
    let p = Palette::of(ui);
    let mut chosen = None;
    egui::Frame::none()
        .fill(if p.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 14)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 205)
        })
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(3.0, 3.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (value, label) in [(Lang::Zh, "中"), (Lang::En, "EN")] {
                    let selected = lang == value;
                    let text = egui::RichText::new(label).size(11.5).color(if selected {
                        Color32::WHITE
                    } else {
                        p.weak
                    });
                    let button = egui::Button::new(text)
                        .fill(if selected {
                            p.accent
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(7.0))
                        .min_size(Vec2::new(28.0, 22.0));
                    if ui.add(button).clicked() && !selected {
                        chosen = Some(value);
                    }
                }
            });
        });
    chosen
}

/// 卡内凹陷区域（日志、路径、表格底）。
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    egui::Frame::none()
        .fill(p.inset)
        .stroke(Stroke::new(1.0_f32, Palette::alpha(p.stroke, 90)))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, add)
        .inner
}

pub fn primary_button(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).size(14.5))
            .fill(p.accent)
            .stroke(Stroke::new(1.0_f32, Palette::alpha(Color32::WHITE, 70)))
            .rounding(Rounding::same(12.0))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

/// 主按钮，可禁用（例如没有改动时的「保存」）。
pub fn primary_button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let p = Palette::of(ui);
    let (fill, text_color, stroke_color) = if enabled {
        (p.accent, Color32::WHITE, Palette::alpha(Color32::WHITE, 60))
    } else {
        // 禁用态用中性灰，保证浅色主题下文字依然可读。
        let fill = if p.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 18)
        };
        (
            fill,
            Palette::alpha(p.weak, 190),
            Palette::alpha(p.weak, 70),
        )
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(text).color(text_color).size(14.5))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, stroke_color))
            .rounding(Rounding::same(12.0))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

/// 密码框旁的「显示 / 隐藏」眼睛按钮。
pub fn eye_toggle(ui: &mut Ui, visible: bool, show_tip: &str, hide_tip: &str) -> bool {
    let p = Palette::of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if visible { hide_tip } else { show_tip });

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), Palette::alpha(p.accent, 30));
    }
    let color = if resp.hovered() { p.accent } else { p.weak };
    let c = rect.center();
    let stroke = Stroke::new(1.4_f32, color);

    let mut upper = Vec::with_capacity(13);
    let mut lower = Vec::with_capacity(13);
    for i in 0..=12 {
        let t = i as f32 / 12.0;
        let x = -7.5 + 15.0 * t;
        let y = 4.6 * (1.0 - (x / 7.5).powi(2)).max(0.0).sqrt();
        upper.push(c + Vec2::new(x, -y));
        lower.push(c + Vec2::new(x, y));
    }
    ui.painter().add(egui::Shape::line(upper, stroke));
    ui.painter().add(egui::Shape::line(lower, stroke));
    ui.painter().circle_filled(c, 2.2, color);
    if !visible {
        ui.painter()
            .line_segment([c + Vec2::new(-7.0, 6.0), c + Vec2::new(7.0, -6.0)], stroke);
    }
    resp.clicked()
}

pub fn ghost_button(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    let (fill, border) = if p.dark {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            Color32::from_rgba_unmultiplied(255, 255, 255, 42),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 245),
            Color32::from_rgba_unmultiplied(70, 100, 150, 80),
        )
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(p.text).size(14.0))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .rounding(Rounding::same(12.0))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

pub fn danger_button(ui: &mut Ui, text: &str) -> bool {
    let red = Color32::from_rgb(255, 96, 92);
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(red).size(14.0))
            .fill(Palette::alpha(red, 34))
            .stroke(Stroke::new(1.0_f32, Palette::alpha(red, 110)))
            .rounding(Rounding::same(12.0))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .clicked()
}

/// 侧栏胶囊导航项：圆点指示 + 主标题 + 副标题。
pub fn nav_item(ui: &mut Ui, selected: bool, title: &str, subtitle: &str) -> bool {
    let p = Palette::of(ui);
    let size = Vec2::new(ui.available_width(), 54.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let bg = if selected {
        Palette::alpha(p.accent, if p.dark { 52 } else { 34 })
    } else if resp.hovered() {
        if p.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 200)
        }
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(14.0), bg);
    }
    if selected {
        painter.rect_stroke(
            rect,
            Rounding::same(14.0),
            Stroke::new(1.0_f32, Palette::alpha(p.accent, 150)),
        );
    }

    let dot = Pos2::new(rect.left() + 18.0, rect.center().y);
    painter.circle_filled(
        dot,
        4.5,
        if selected {
            p.accent
        } else {
            Palette::alpha(p.weak, 130)
        },
    );
    if selected {
        painter.circle_filled(dot, 8.0, Palette::alpha(p.accent, 60));
    }

    painter.text(
        Pos2::new(rect.left() + 34.0, rect.center().y - 10.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.5),
        p.text,
    );
    painter.text(
        Pos2::new(rect.left() + 34.0, rect.center().y + 11.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(11.0),
        if selected {
            if p.dark {
                Palette::alpha(Color32::WHITE, 205)
            } else {
                Palette::alpha(p.accent, 235)
            }
        } else {
            p.weak
        },
    );

    resp.clicked()
}

/// 卡片标题 + 可选副标题。
pub fn title(ui: &mut Ui, text: &str, subtitle: Option<&str>) {
    let p = Palette::of(ui);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(text).size(16.5).strong().color(p.text));
        if let Some(sub) = subtitle {
            ui.label(egui::RichText::new(sub).size(12.0).color(p.weak));
        }
    });
}

/// 圆角进度条。
pub fn progress_bar(ui: &mut Ui, ratio: f32, dark: bool) {
    let p = Palette::new(dark);
    let height = 10.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let track = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        Color32::from_rgba_unmultiplied(24, 46, 84, 26)
    };
    ui.painter()
        .rect_filled(rect, Rounding::same(height / 2.0), track);
    let ratio = ratio.clamp(0.0, 1.0);
    if ratio > 0.0 {
        let width = (rect.width() * ratio).max(height);
        let fill = Rect::from_min_size(rect.min, Vec2::new(width, height));
        ui.painter()
            .rect_filled(fill, Rounding::same(height / 2.0), p.accent);
    }
}

/// 胶囊标签（状态、数量）。
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = galley.size() + Vec2::new(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(9.0), Palette::alpha(color, 40));
    ui.painter()
        .galley(rect.min + Vec2::new(8.0, 4.0), galley, color);
    resp
}

/// 应用图标（带圆角）。
pub fn logo(ui: &mut Ui, texture: Option<&egui::TextureHandle>, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = Palette::of(ui);
    if let Some(tex) = texture {
        ui.painter().image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        return;
    }
    ui.painter()
        .rect_filled(rect, Rounding::same(size * 0.28), p.accent);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "P",
        FontId::proportional(size * 0.55),
        Color32::WHITE,
    );
}

/// 空状态提示。
pub fn empty_hint(ui: &mut Ui, text: &str, hint: &str) {
    let p = Palette::of(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(text).size(14.0).color(p.text));
        ui.label(egui::RichText::new(hint).size(12.0).color(p.weak));
        ui.add_space(10.0);
    });
}
