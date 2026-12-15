//! 视觉组件：背景、卡片、按钮、导航、进度条等。
//!
//! 所有颜色都从 [`Palette`] 取，避免各处硬编码；圆角统一走 [`radius`] 三档。

use crate::ui::theme::{radius, Palette};
use egui::{
    Align2, Color32, FontId, Margin, Pos2, Rect, Response, Rounding, Sense, Stroke, Ui, Vec2,
};

/// 绘制整窗背景：单一色相的极弱竖向渐变 + 两团低透明度柔光。
///
/// 暗色下不再铺蓝 / 紫 / 青三色，只在左上留主色相、右下角留一点点点缀色。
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
        Pos2::new(rect.left() + w * 0.10, rect.top() - h * 0.06),
        w * 0.40,
        p.glow_a,
    );
    glow(
        &painter,
        Pos2::new(rect.right() - w * 0.04, rect.bottom() + h * 0.02),
        w * 0.18,
        p.glow_b,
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

/// 卡片容器：暗色靠表面明度差，浅色靠白底 + 柔和投影。
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    let shadow = if p.dark {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 2.0),
            blur: 10.0,
            spread: 0.0,
            color: Palette::alpha(Color32::BLACK, 70),
        }
    } else {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: p.shadow,
        }
    };
    egui::Frame::none()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .rounding(Rounding::same(radius::CARD))
        .inner_margin(Margin::same(16.0))
        .shadow(shadow)
        .show(ui, |ui| {
            // 卡片统一铺满可用宽度，避免每张卡宽度参差。
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// 固定高度的卡片：内部按 `height` 精确排版，避免内容把卡片撑高、盖住底部面板。
pub fn card_sized<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    let shadow = if p.dark {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 2.0),
            blur: 10.0,
            spread: 0.0,
            color: Palette::alpha(Color32::BLACK, 70),
        }
    } else {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 6.0),
            blur: 18.0,
            spread: 0.0,
            color: p.shadow,
        }
    };
    let inner_h = (height - 32.0).max(0.0);
    egui::Frame::none()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.stroke))
        .rounding(Rounding::same(radius::CARD))
        .inner_margin(Margin::same(16.0))
        .shadow(shadow)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(inner_h);
            ui.set_max_height(inner_h);
            // 卡片高度被窗口压到很小时，内容不许画到卡片外面去。
            ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
            add(ui)
        })
        .inner
}

/// 卡内凹陷区域（日志、路径、表格底）。
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui);
    egui::Frame::none()
        .fill(p.inset)
        .stroke(Stroke::new(1.0_f32, p.stroke_control))
        .rounding(Rounding::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, add)
        .inner
}

/// 统一按钮：同一套几何，只换填充 / 文字 / 描边。
fn button_with(
    ui: &mut Ui,
    text: &str,
    fill: Color32,
    hover: Color32,
    text_color: Color32,
    stroke: Stroke,
) -> bool {
    let mut clicked = false;
    ui.scope(|ui| {
        {
            let widgets = &mut ui.style_mut().visuals.widgets;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                state.weak_bg_fill = fill;
                state.bg_fill = fill;
                state.bg_stroke = stroke;
                state.expansion = 0.0;
                state.rounding = Rounding::same(radius::CONTROL);
            }
            widgets.hovered.weak_bg_fill = hover;
            widgets.hovered.bg_fill = hover;
            widgets.active.weak_bg_fill = hover;
            widgets.active.bg_fill = hover;
        }
        let response = ui.add(
            egui::Button::new(egui::RichText::new(text).color(text_color).size(14.0))
                .stroke(stroke)
                .rounding(Rounding::same(radius::CONTROL))
                .min_size(Vec2::new(0.0, 34.0)),
        );
        clicked = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
    });
    clicked
}

/// 主按钮：全界面统一品牌蓝 + 白字。
pub fn primary_button(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    button_with(
        ui,
        text,
        p.accent,
        p.accent_hover,
        p.on_accent,
        Stroke::NONE,
    )
}

/// 主按钮，可禁用（例如没有改动时的「保存」）。
pub fn primary_button_enabled(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    if enabled {
        return primary_button(ui, text);
    }
    let p = Palette::of(ui);
    ui.add_enabled(
        false,
        egui::Button::new(egui::RichText::new(text).color(p.muted).size(14.0))
            .fill(Palette::alpha(p.text, if p.dark { 10 } else { 12 }))
            .stroke(Stroke::new(1.0_f32, p.stroke))
            .rounding(Rounding::same(radius::CONTROL))
            .min_size(Vec2::new(0.0, 34.0)),
    )
    .clicked()
}

/// 次按钮：半透明白（浅色为白底）。
pub fn ghost_button(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    button_with(
        ui,
        text,
        p.control,
        p.control_hover,
        p.control_text,
        Stroke::new(1.0_f32, p.stroke_control),
    )
}

/// 破坏性但不需要强烈强调的操作（如「清空」）：次要底色 + 警示文字。
pub fn danger_ghost(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    button_with(
        ui,
        text,
        p.control,
        Palette::mix(p.surface, p.danger, if p.dark { 26 } else { 14 }),
        p.danger,
        Stroke::new(1.0_f32, p.stroke_control),
    )
}

/// 危险操作按钮（删除、取消任务）。
pub fn danger_button(ui: &mut Ui, text: &str) -> bool {
    let p = Palette::of(ui);
    button_with(
        ui,
        text,
        p.danger_soft,
        Palette::alpha(p.danger, if p.dark { 48 } else { 36 }),
        p.danger,
        Stroke::new(
            1.0_f32,
            Palette::alpha(p.danger, if p.dark { 90 } else { 70 }),
        ),
    )
}

/// 顶栏图标按钮（太阳 / 月亮）。
#[derive(Clone, Copy)]
pub enum IconKind {
    Sun,
    Moon,
}

pub fn icon_button(ui: &mut Ui, kind: IconKind, tooltip: &str) -> bool {
    let p = Palette::of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.to_string());

    let fill = if resp.hovered() {
        p.control_hover
    } else {
        p.control
    };
    ui.painter()
        .rect_filled(rect, Rounding::same(radius::CONTROL), fill);
    ui.painter().rect_stroke(
        rect,
        Rounding::same(radius::CONTROL),
        Stroke::new(1.0_f32, p.stroke_control),
    );

    let color = if resp.hovered() {
        p.accent_text
    } else {
        p.text
    };
    let c = rect.center();
    match kind {
        IconKind::Sun => paint_sun(ui.painter(), c, color),
        IconKind::Moon => paint_moon(ui.painter(), c, color, fill),
    }
    resp.clicked()
}

fn paint_sun(painter: &egui::Painter, center: Pos2, color: Color32) {
    painter.circle_filled(center, 4.2, color);
    let stroke = Stroke::new(1.5_f32, color);
    for i in 0..8 {
        let angle = std::f32::consts::TAU * i as f32 / 8.0;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment([center + dir * 6.6, center + dir * 9.2], stroke);
    }
}

fn paint_moon(painter: &egui::Painter, center: Pos2, color: Color32, bg: Color32) {
    // 实心圆挖掉一个偏移圆，得到一眼可辨的月牙，而不是一段像字母 C 的圆弧。
    painter.circle_filled(center, 6.6, color);
    painter.circle_filled(center + Vec2::new(3.0, -2.6), 5.7, bg);
}

/// 中 / EN 语言切换。
pub fn lang_switch(ui: &mut Ui, lang: crate::i18n::Lang) -> Option<crate::i18n::Lang> {
    use crate::i18n::Lang;
    let p = Palette::of(ui);
    let mut chosen = None;
    egui::Frame::none()
        .fill(p.control)
        .stroke(Stroke::new(1.0_f32, p.stroke_control))
        .rounding(Rounding::same(radius::CONTROL))
        .inner_margin(Margin::symmetric(3.0, 3.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (value, label) in [(Lang::Zh, "中"), (Lang::En, "EN")] {
                    let selected = lang == value;
                    let text = egui::RichText::new(label).size(11.5).color(if selected {
                        p.on_accent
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
                        .rounding(Rounding::same(radius::TAG))
                        .min_size(Vec2::new(28.0, 22.0));
                    if ui.add(button).clicked() && !selected {
                        chosen = Some(value);
                    }
                }
            });
        });
    chosen
}

/// 密码框旁的「显示 / 隐藏」眼睛按钮。
pub fn eye_toggle(ui: &mut Ui, visible: bool, show_tip: &str, hide_tip: &str) -> bool {
    let p = Palette::of(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if visible { hide_tip } else { show_tip });

    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            Rounding::same(radius::TAG),
            Palette::alpha(p.accent, 30),
        );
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

/// 侧栏导航项：未选中为纯文字，选中为强调色 12~16% 底 + 左侧 3px 指示条。
pub fn nav_item(ui: &mut Ui, selected: bool, title: &str, subtitle: &str) -> bool {
    let p = Palette::of(ui);
    let size = Vec2::new(ui.available_width(), 52.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let bg = if selected {
        p.accent_soft
    } else if resp.hovered() {
        p.surface_alt
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, Rounding::same(radius::CONTROL), bg);
    }
    if selected {
        // 左侧指示条，比圆点更安静也更易读。
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 1.0, rect.top() + 12.0),
            Vec2::new(3.0, rect.height() - 24.0),
        );
        painter.rect_filled(bar, Rounding::same(2.0), p.accent);
    }

    painter.text(
        Pos2::new(rect.left() + 14.0, rect.center().y - 9.5),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.0),
        if selected { p.accent } else { p.nav_text },
    );
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.center().y + 10.5),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(10.8),
        if selected { p.nav_sel_sub } else { p.nav_sub },
    );

    resp.clicked()
}

/// 卡片标题 + 可选副标题。
pub fn title(ui: &mut Ui, text: &str, subtitle: Option<&str>) {
    let p = Palette::of(ui);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(text).size(16.0).strong().color(p.text));
        if let Some(sub) = subtitle {
            ui.label(egui::RichText::new(sub).size(12.0).color(p.weak));
        }
    });
}

/// 圆角进度条：轨道永远比填充安静。
pub fn progress_bar(ui: &mut Ui, ratio: f32, dark: bool) {
    let p = Palette::new(dark);
    let height = 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let rounding = Rounding::same(height / 2.0);
    ui.painter().rect_filled(rect, rounding, p.track);
    let ratio = ratio.clamp(0.0, 1.0);
    if ratio > 0.0 {
        let width = (rect.width() * ratio).max(height);
        let fill = Rect::from_min_size(rect.min, Vec2::new(width, height));
        ui.painter().rect_filled(fill, rounding, p.accent);
    }
}

/// 胶囊标签（状态、数量）。强调色标签自动走「淡蓝底 + 亮蓝字」。
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let p = Palette::of(ui);
    let (bg, fg) = if color == p.accent {
        (p.accent_soft, p.accent_text)
    } else if color == p.badge_text || color == p.weak || color == p.muted {
        (p.badge_bg, p.badge_text)
    } else {
        (Palette::mix(p.surface, color, 30), color)
    };
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = galley.size() + Vec2::new(15.0, 7.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(radius::TAG), bg);
    ui.painter()
        .galley(rect.min + Vec2::new(7.5, 3.5), galley, fg);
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
        .rect_filled(rect, Rounding::same(size * 0.24), p.accent);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "P",
        FontId::proportional(size * 0.55),
        p.on_accent,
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

/// 面板顶部的手柄条：纯视觉提示（真正的拖动由 egui 面板自带的边界拖动处理）。
pub fn log_grip(ui: &mut Ui, p: Palette) {
    let top = ui.max_rect().top();
    let center = egui::pos2(ui.max_rect().center().x, top + 5.0);
    let bar = Rect::from_center_size(center, egui::vec2(48.0, 4.0));
    let band = Rect::from_min_max(
        egui::pos2(ui.max_rect().left(), top),
        egui::pos2(ui.max_rect().right(), top + 12.0),
    );
    let hot = ui.rect_contains_pointer(band);
    let alpha = if hot { 210 } else { 120 };
    ui.painter()
        .rect_filled(bar, 2.0, Palette::alpha(p.weak, alpha));
    ui.add_space(12.0);
}
