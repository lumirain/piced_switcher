use egui::{Color32, Margin, Rounding, Stroke, Style, Visuals};

/// 主题 token：暗色 / 浅色各一份，角色命名与界面语义一一对应。
///
/// 约定：
/// - 表面由深到亮：`bg_*` < `surface` < `inset`，卡片永远比页面亮、控件永远比卡片亮；
/// - 描边只做“分层提示”，暗色下的 `stroke` 几乎不可见，层次靠明度差建立；
/// - 全界面只有一个强调色 `accent`，次控件与徽章都从它或中性半透明白派生。
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,

    // ---- 文字三档 ----
    /// 正文与标题。
    pub text: Color32,
    /// 次要文字：描述行、副标题、未选中项。
    pub weak: Color32,
    /// 占位符、分组小标题。
    pub muted: Color32,

    // ---- 表面三档 ----
    /// 页面背景（渐变上端）。
    pub bg_top: Color32,
    /// 页面背景（渐变下端）。
    pub bg_bottom: Color32,
    /// 卡片 / 侧栏。
    pub surface: Color32,
    /// 卡片内的次级表面（悬停、斑马纹）。
    pub surface_alt: Color32,
    /// 内嵌控件（日志框、输入框、下拉框、路径条）。
    pub inset: Color32,
    /// 内嵌控件悬停态。
    pub inset_hover: Color32,

    // ---- 描边 ----
    /// 卡片描边，极弱。
    pub stroke: Color32,
    /// 控件描边。
    pub stroke_control: Color32,

    // ---- 强调色 ----
    pub accent: Color32,
    pub accent_hover: Color32,
    /// 强调色 12~16% 透明底（徽章、选中导航）。
    pub accent_soft: Color32,
    /// 强调色系文字（徽章文字、选中导航标题）。
    pub accent_text: Color32,
    pub on_accent: Color32,

    // ---- 次控件 ----
    pub control: Color32,
    pub control_hover: Color32,
    /// 次按钮文字（不用近黑）。
    pub control_text: Color32,

    // ---- 导航 ----
    /// 未选中导航主标题。
    pub nav_text: Color32,
    /// 未选中导航副标题。
    pub nav_sub: Color32,
    /// 选中导航副标题。
    pub nav_sel_sub: Color32,

    // ---- 徽章 / 提示 ----
    /// 中性徽章底色（待处理、跳过）。
    pub badge_bg: Color32,
    /// 中性徽章文字。
    pub badge_text: Color32,
    /// 占位与说明文字（日志空态等）。
    pub hint: Color32,

    // ---- 其他 ----
    pub shadow: Color32,
    /// 角落氛围光：主色相。
    pub glow_a: Color32,
    /// 角落氛围光：点缀色相（面积极小）。
    pub glow_b: Color32,
    pub track: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    /// 斑马纹 / 行悬停底色。
    pub row_alt: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// 把 `top` 以 `alpha`（0~255）叠到不透明底色 `base` 上，返回不透明结果。
///
/// 全界面都用不透明色而不是半透明叠加：这样界面上看到的颜色就是 token 里写的颜色，
/// 不受渲染后端 gamma/混合方式影响，也避免暗色下“半透明白”被放大成灰紫实色块。
fn mix(base: Color32, top: Color32, alpha: u8) -> Color32 {
    let a = alpha as u32;
    let inv = 255 - a;
    let ch = |b: u8, t: u8| -> u8 { (((b as u32) * inv + (t as u32) * a + 127) / 255) as u8 };
    Color32::from_rgb(
        ch(base.r(), top.r()),
        ch(base.g(), top.g()),
        ch(base.b(), top.b()),
    )
}

/// 近似透明叠加的写法：`mix` 的简写，语义上仍是“叠一层”。
fn overlay(base: Color32, top: Color32, alpha: u8) -> Color32 {
    mix(base, top, alpha)
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            let surface = rgb(0x15, 0x1E, 0x2E);
            let accent = rgb(0x3B, 0x82, 0xF6);
            let danger = rgb(0xF8, 0x71, 0x71);
            Self {
                dark,
                text: rgb(0xED, 0xF1, 0xF8),
                weak: rgb(0x9A, 0xA7, 0xBC),
                muted: rgb(0x64, 0x74, 0x8B),
                bg_top: rgb(0x0D, 0x14, 0x20),
                bg_bottom: rgb(0x0A, 0x0F, 0x19),
                surface,
                surface_alt: rgb(0x1A, 0x24, 0x37),
                inset: rgb(0x1F, 0x2A, 0x3C),
                inset_hover: rgb(0x26, 0x33, 0x48),
                stroke: overlay(surface, Color32::WHITE, 12),
                stroke_control: overlay(surface, Color32::WHITE, 20),
                accent,
                accent_hover: rgb(0x50, 0x8F, 0xF8),
                accent_soft: overlay(surface, accent, 38),
                accent_text: rgb(0x7C, 0xB3, 0xFF),
                on_accent: Color32::WHITE,
                control: overlay(surface, Color32::WHITE, 18),
                control_hover: overlay(surface, Color32::WHITE, 28),
                control_text: rgb(0xE5, 0xEA, 0xF3),
                nav_text: rgb(0xED, 0xF1, 0xF8),
                nav_sub: rgb(0x9A, 0xA7, 0xBC),
                nav_sel_sub: rgb(0xA8, 0xBD, 0xD9),
                badge_bg: rgb(0x1F, 0x2A, 0x3C),
                badge_text: rgb(0x9A, 0xA7, 0xBC),
                hint: rgb(0x6B, 0x7A, 0x8D),
                shadow: rgba(0, 0, 0, 96),
                glow_a: rgba(59, 130, 246, 20),
                glow_b: rgba(139, 92, 246, 8),
                track: overlay(surface, Color32::WHITE, 26),
                danger,
                danger_soft: overlay(surface, danger, 30),
                row_alt: overlay(surface, Color32::WHITE, 9),
            }
        } else {
            let surface = Color32::WHITE;
            Self {
                dark,
                // 文字三档都往下压一档，白底上不再出现近黑字。
                text: rgb(0x26, 0x30, 0x3F),
                weak: rgb(0x55, 0x62, 0x74),
                muted: rgb(0x8B, 0x98, 0xAB),
                // 背景去青，改成中性微灰。
                bg_top: rgb(0xF7, 0xF8, 0xFA),
                bg_bottom: rgb(0xFA, 0xFB, 0xFC),
                surface,
                surface_alt: rgb(0xF5, 0xF7, 0xFA),
                inset: rgb(0xF1, 0xF4, 0xF8),
                inset_hover: rgb(0xE9, 0xED, 0xF3),
                stroke: rgb(0xEF, 0xF1, 0xF4),
                stroke_control: rgb(0xE2, 0xE8, 0xF0),
                // 品牌蓝收到沉稳的 #2563EB，不用亮天蓝。
                accent: rgb(0x25, 0x63, 0xEB),
                accent_hover: rgb(0x3B, 0x78, 0xF0),
                accent_soft: rgb(0xEA, 0xF2, 0xFE),
                accent_text: rgb(0x1D, 0x4E, 0xD8),
                on_accent: Color32::WHITE,
                control: surface,
                control_hover: rgb(0xF5, 0xF7, 0xFA),
                control_text: rgb(0x3A, 0x46, 0x58),
                nav_text: rgb(0x3D, 0x4A, 0x5C),
                nav_sub: rgb(0x8B, 0x98, 0xAB),
                nav_sel_sub: rgb(0x64, 0x74, 0x8B),
                badge_bg: rgb(0xF1, 0xF4, 0xF8),
                badge_text: rgb(0x64, 0x74, 0x8B),
                hint: rgb(0x94, 0xA3, 0xB8),
                shadow: rgba(15, 23, 42, 26),
                // 极低饱和的灰蓝氛围光，不铺色。
                glow_a: rgba(148, 163, 184, 28),
                glow_b: Color32::TRANSPARENT,
                track: rgb(0xE8, 0xEB, 0xF0),
                danger: rgb(0xD6, 0x45, 0x45),
                danger_soft: rgb(0xFC, 0xEF, 0xEF),
                row_alt: rgb(0xF5, 0xF7, 0xFA),
            }
        }
    }

    pub fn of(ui: &egui::Ui) -> Self {
        Self::new(ui.visuals().dark_mode)
    }

    /// 把强调色 / 状态色按比例叠到当前主题的卡片底色上，返回不透明结果。
    pub fn mix(base: Color32, top: Color32, alpha: u8) -> Color32 {
        mix(base, top, alpha)
    }

    /// 保留色相，替换透明度。
    pub fn alpha(color: Color32, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
    }
}

/// 圆角三档：卡片 / 控件 / 标签。
pub mod radius {
    pub const CARD: f32 = 12.0;
    pub const CONTROL: f32 = 8.0;
    pub const TAG: f32 = 6.0;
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
    // 弹出层（下拉框、菜单）必须不透明，否则会透出下层文字。
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, p.stroke_control);
    visuals.extreme_bg_color = p.inset;
    visuals.faint_bg_color = p.surface_alt;
    visuals.code_bg_color = p.inset;
    visuals.hyperlink_color = p.accent_text;

    visuals.selection.bg_fill = mix(p.surface_alt, p.accent, if dark { 90 } else { 60 });
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    // 分隔线、非交互边框：只留最弱的一档。
    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.stroke);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.rounding = Rounding::same(radius::CONTROL);

    // 次控件统一半透明白（浅色为白底），不再用灰紫实色。
    for widget in [&mut visuals.widgets.inactive, &mut visuals.widgets.hovered] {
        widget.rounding = Rounding::same(radius::CONTROL);
        widget.expansion = 0.0;
    }
    visuals.widgets.inactive.bg_fill = p.inset;
    visuals.widgets.inactive.weak_bg_fill = p.inset;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.stroke_control);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.hovered.bg_fill = p.inset_hover;
    visuals.widgets.hovered.weak_bg_fill = p.inset_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, mix(p.surface_alt, p.accent, 110));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);

    visuals.widgets.active.bg_fill = mix(p.surface, p.accent, if dark { 70 } else { 40 });
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, mix(p.surface, p.accent, 150));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.active.rounding = Rounding::same(radius::CONTROL);

    visuals.widgets.open.bg_fill = p.surface_alt;
    visuals.widgets.open.weak_bg_fill = p.surface_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.stroke_control);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.open.rounding = Rounding::same(radius::CONTROL);

    visuals.window_rounding = Rounding::same(radius::CARD);
    visuals.menu_rounding = Rounding::same(10.0);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 28.0,
        spread: 0.0,
        color: p.shadow,
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 22.0,
        spread: 0.0,
        color: p.shadow,
    };

    let mut style = Style {
        visuals,
        ..ctx.style().as_ref().clone()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size.y = 32.0;
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.window_margin = Margin::same(12.0);
    style.spacing.scroll.bar_width = 8.0;
    // 面板分隔条加宽抓取范围：日志卡顶部的拖动手柄有 12px 高，够得着才好拉。
    style.interaction.resize_grab_radius_side = 10.0;
    ctx.set_style(style);
}

pub fn status_color(status: &crate::markdown::FileStatus, dark: bool) -> Color32 {
    let p = Palette::new(dark);
    match status {
        crate::markdown::FileStatus::Success => Color32::from_rgb(0x2F, 0xB3, 0x7A),
        crate::markdown::FileStatus::Failed => p.danger,
        crate::markdown::FileStatus::Processing => p.accent_text,
        crate::markdown::FileStatus::Skipped | crate::markdown::FileStatus::Pending => p.badge_text,
    }
}
