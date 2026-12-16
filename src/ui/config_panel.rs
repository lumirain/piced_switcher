//! 图床配置页：左侧配置列表 + 右侧表单。
//!
//! 交互按常见桌面软件的「编辑 → 保存」习惯组织：
//! - 表单编辑的是草稿，只有点「保存」才写入磁盘，右上角显示「未保存」；
//! - 切换配置时若有未保存改动，会先询问「保存并切换 / 放弃改动 / 取消」；
//! - Token 默认以圆点掩码显示，可用眼睛按钮临时查看；
//! - 「测试连接」使用当前草稿里的地址与 Token，不等保存，也不会卡住界面；
//! - 删除配置需要二次确认，避免误触。

use crate::config::{ConfigManager, PicedProfile, PicedType};
use crate::i18n::{t, Lang};
use crate::piced::create_uploader;
use crate::ui::glass;
use crate::ui::theme::Palette;
use egui::{Align, Color32, Layout, RichText, Ui};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const OK_GREEN: Color32 = Color32::from_rgb(52, 199, 89);
const ERR_RED: Color32 = Color32::from_rgb(255, 96, 92);
const WARN_AMBER: Color32 = Color32::from_rgb(255, 176, 32);
const TEMPLATE_PLACEHOLDER: &str = "{y}/{m}/{d}/{md_stem}/{origin}{ext}";

/// 表单草稿：把普通字段与密钥分开保存，避免 Token 混进明文配置。
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    name: String,
    piced_type: PicedType,
    filename_format: String,
    is_default: bool,
    plain: HashMap<String, String>,
    secrets: HashMap<String, String>,
}

impl Draft {
    fn from_profile(profile: &PicedProfile, mut secrets: HashMap<String, String>) -> Self {
        let mut plain = profile.config.clone();
        for key in profile.secret_keys() {
            plain.remove(key);
            secrets.entry(key.to_string()).or_default();
        }
        Self {
            name: profile.name.clone(),
            piced_type: profile.piced_type,
            filename_format: profile.filename_format.clone(),
            is_default: profile.is_default,
            plain,
            secrets,
        }
    }

    fn value(&self, key: &str, secret: bool) -> String {
        let map = if secret { &self.secrets } else { &self.plain };
        map.get(key).cloned().unwrap_or_default()
    }

    fn set_value(&mut self, key: &str, secret: bool, value: String) {
        let map = if secret {
            &mut self.secrets
        } else {
            &mut self.plain
        };
        if value.is_empty() {
            map.remove(key);
        } else {
            map.insert(key.to_string(), value);
        }
    }

    /// 生成待写入的配置对象；空值直接省略，让后端走默认值。
    fn to_profile(&self, id: &str) -> PicedProfile {
        let mut config = HashMap::new();
        for (key, value) in &self.plain {
            let value = value.trim();
            if !value.is_empty() {
                config.insert(key.clone(), value.to_string());
            }
        }
        for (key, value) in &self.secrets {
            if !value.trim().is_empty() {
                config.insert(key.clone(), "__keyring__".to_string());
            }
        }
        PicedProfile {
            id: id.to_string(),
            name: self.name.trim().to_string(),
            piced_type: self.piced_type,
            config,
            filename_format: self.filename_format.trim().to_string(),
            is_default: self.is_default,
            notes: String::new(),
        }
    }
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            piced_type: PicedType::Github,
            filename_format: TEMPLATE_PLACEHOLDER.to_string(),
            is_default: false,
            plain: HashMap::new(),
            secrets: HashMap::new(),
        }
    }
}

#[derive(Default)]
pub struct ConfigPanel {
    selected: Option<String>,
    draft: Draft,
    baseline: Draft,
    /// 有未保存改动时点击其他配置，暂存待切换目标。
    pending_switch: Option<String>,
    confirm_delete: bool,
    show_secret: bool,
    status: Option<(String, bool)>,
    testing: bool,
    test_rx: Option<Receiver<Result<(), String>>>,
    initialized: bool,
}

/// `glass::card` 的内边距合计（上下各 16px）。
const CARD_PADDING: f32 = 32.0;

impl ConfigPanel {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        self.poll_test(ui, lang);
        if !self.initialized {
            self.initialized = true;
            if let Some(profile) = manager.get_default_profile().cloned() {
                self.load(&profile, manager);
            }
        }
        let p = Palette::of(ui);

        self.header(ui, manager, lang);
        ui.add_space(8.0);

        if let Some(warning) = manager.warning.clone() {
            glass::card(ui, |ui| {
                ui.label(RichText::new(warning).size(12.0).color(WARN_AMBER));
            });
            ui.add_space(8.0);
        }

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                self.list_column(ui, manager, lang);
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                self.form_column(ui, manager, lang, p);
            });
        });
    }

    // ---------- 顶部：标题与配置位置 ----------

    fn header(&mut self, ui: &mut Ui, manager: &ConfigManager, lang: Lang) {
        let p = Palette::of(ui);
        let info = manager.info().clone();
        let mut open = false;
        let mut copy = false;

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(t(lang, "图床配置", "Image hosts"))
                        .size(20.0)
                        .strong()
                        .color(p.text),
                );
                ui.add_space(1.0);
                ui.label(
                    RichText::new(t(
                        lang,
                        "管理图床连接、访问令牌与文件名模板，配置加密保存在程序目录。",
                        "Manage hosts, tokens and filename templates. Secrets stay encrypted next to the app.",
                    ))
                    .size(11.5)
                    .color(p.weak),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if glass::ghost_button(ui, t(lang, "打开目录", "Open folder")) {
                    open = true;
                }
                if glass::ghost_button(ui, t(lang, "复制路径", "Copy path")) {
                    copy = true;
                }
                glass::pill(
                    ui,
                    if info.encrypted {
                        t(lang, "已加密", "Encrypted")
                    } else {
                        t(lang, "待加密", "Plain")
                    },
                    if info.encrypted { OK_GREEN } else { WARN_AMBER },
                );
                ui.label(
                    RichText::new(if info.beside_exe {
                        t(lang, "程序目录", "App folder")
                    } else {
                        t(lang, "用户目录", "User folder")
                    })
                    .size(11.0)
                    .color(p.weak),
                );
            });
        });

        ui.add_space(2.0);
        let path_text = info.path.display().to_string();
        ui.label(
            RichText::new(path_text.clone())
                .size(10.5)
                .color(Palette::alpha(p.weak, 200)),
        )
        .on_hover_text(path_text.clone());

        if !info.writable {
            ui.label(
                RichText::new(t(
                    lang,
                    "当前目录不可写，改动可能无法保存，请检查程序目录权限。",
                    "The config folder is not writable; changes may not be saved.",
                ))
                .size(11.0)
                .color(ERR_RED),
            );
        }

        if open {
            if let Err(err) = crate::util::shell::open_dir(manager.config_dir()) {
                self.status = Some((
                    t(
                        lang,
                        &format!("无法打开目录：{}", err),
                        &format!("Cannot open folder: {}", err),
                    )
                    .to_string(),
                    false,
                ));
            }
        }
        if copy {
            ui.ctx().copy_text(path_text);
            self.status = Some((
                t(lang, "配置路径已复制到剪贴板", "Config path copied").to_string(),
                true,
            ));
        }
    }

    // ---------- 左列：配置列表 ----------

    fn list_column(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        let p = Palette::of(ui);
        let profiles = manager.profiles().to_vec();
        let height = (ui.available_height() - 8.0 - CARD_PADDING).max(220.0);

        glass::card(ui, |ui| {
            ui.set_min_height(height);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "配置列表", "Profiles"))
                        .size(11.5)
                        .color(p.weak),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{}", profiles.len()))
                            .size(11.0)
                            .color(Palette::alpha(p.weak, 180)),
                    );
                });
            });
            ui.add_space(6.0);

            // 删除确认条展开时给列表少留一点高度，避免按钮被卡片裁掉。
            let reserve = if self.confirm_delete { 210.0 } else { 138.0 };
            let list_height = (ui.available_height() - reserve).max(100.0);
            egui::ScrollArea::vertical()
                .id_salt("profile-list")
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if profiles.is_empty() {
                        ui.label(
                            RichText::new(t(lang, "还没有配置", "No profiles yet"))
                                .size(12.0)
                                .color(p.weak),
                        );
                    }
                    for profile in &profiles {
                        let selected = self.selected.as_deref() == Some(profile.id.as_str());
                        let subtitle = if profile.is_default {
                            t(lang, "默认配置", "Default")
                        } else {
                            profile.piced_type.label(lang)
                        };
                        if glass::nav_item(ui, selected, &profile.name, subtitle) && !selected {
                            if self.dirty() {
                                self.pending_switch = Some(profile.id.clone());
                            } else {
                                self.load(profile, manager);
                            }
                        }
                        ui.add_space(4.0);
                    }
                });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if glass::ghost_button(ui, t(lang, "＋ 新增配置", "+ New profile")) {
                    let profile = self.new_profile(manager, lang);
                    let created = manager.add_profile(profile);
                    self.load(&created, manager);
                    self.status = Some((
                        t(
                            lang,
                            "已创建配置，填写参数后点保存",
                            "Created — fill it in and save",
                        )
                        .to_string(),
                        true,
                    ));
                }
                ui.add_enabled_ui(self.selected.is_some(), |ui| {
                    if glass::danger_button(ui, t(lang, "删除", "Delete")) {
                        self.confirm_delete = true;
                    }
                });
            });

            if self.confirm_delete {
                ui.add_space(6.0);
                let name = self.draft.name.clone();
                glass::inset(ui, |ui| {
                    ui.label(
                        RichText::new(t(
                            lang,
                            &format!("删除「{name}」？该操作不可撤销。"),
                            &format!("Delete “{name}”? This cannot be undone."),
                        ))
                        .size(11.5)
                        .color(ERR_RED),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if glass::danger_button(ui, t(lang, "确认删除", "Delete")) {
                            if let Some(id) = self.selected.clone() {
                                let _ = manager.delete_profile(&id);
                            }
                            self.after_delete(manager);
                        }
                        if glass::ghost_button(ui, t(lang, "取消", "Cancel")) {
                            self.confirm_delete = false;
                        }
                    });
                });
            }
        });
    }

    fn new_profile(&self, manager: &ConfigManager, lang: Lang) -> PicedProfile {
        let base = t(lang, "新配置", "New profile");
        let mut index = manager.profiles().len() + 1;
        let mut name = format!("{base} {index}");
        while manager.profiles().iter().any(|p| p.name == name) {
            index += 1;
            name = format!("{base} {index}");
        }
        PicedProfile {
            name,
            ..Default::default()
        }
    }

    fn after_delete(&mut self, manager: &ConfigManager) {
        self.confirm_delete = false;
        if let Some(next) = manager.profiles().first().cloned() {
            self.load(&next, manager);
        } else {
            self.selected = None;
            self.draft = Draft::default();
            self.baseline = Draft::default();
        }
    }

    // ---------- 右列：编辑表单 ----------

    fn form_column(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang, p: Palette) {
        // 卡片内边距上下各 16px：`set_min_height` 量的是卡片**内部**高度，
        // 必须把内边距先扣掉，否则卡片整体会顶出窗口底部，最后一行「已保存…」被裁掉。
        let height = (ui.available_height() - 8.0 - CARD_PADDING).max(220.0);
        let mut save = false;
        let mut discard = false;
        let mut test = false;
        let mut save_and_switch = false;
        let mut drop_and_switch = false;
        let mut cancel_switch = false;

        glass::card(ui, |ui| {
            ui.set_min_height(height);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(t(lang, "编辑配置", "Edit profile"))
                        .size(14.5)
                        .strong()
                        .color(p.text),
                );
                if self.dirty() {
                    glass::pill(ui, t(lang, "未保存", "Unsaved"), WARN_AMBER);
                }
                if self.draft.is_default {
                    glass::pill(ui, t(lang, "默认", "Default"), p.accent);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    save = glass::primary_button_enabled(
                        ui,
                        t(lang, "保存", "Save"),
                        self.selected.is_some() && self.dirty() && !self.testing,
                    );
                    discard = glass::ghost_button(ui, t(lang, "还原", "Revert"));
                    test = glass::ghost_button(
                        ui,
                        if self.testing {
                            t(lang, "测试中…", "Testing…")
                        } else {
                            t(lang, "测试连接", "Test")
                        },
                    );
                });
            });

            if self.selected.is_none() {
                ui.add_space(8.0);
                glass::empty_hint(
                    ui,
                    t(lang, "还没有选中配置", "No profile selected"),
                    t(
                        lang,
                        "在左侧选择已有配置，或点击「新增配置」",
                        "Pick one on the left, or create a new profile",
                    ),
                );
                return;
            }

            if let Some(target) = self.pending_switch.clone() {
                ui.add_space(6.0);
                let target_name = manager
                    .get_profile(&target)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                glass::inset(ui, |ui| {
                    ui.label(
                        RichText::new(t(
                            lang,
                            &format!(
                                "「{}」有未保存的修改，切换到「{target_name}」前要保存吗？",
                                self.draft.name
                            ),
                            &format!(
                                "“{}” has unsaved changes. Save before opening “{target_name}”?",
                                self.draft.name
                            ),
                        ))
                        .size(11.5)
                        .color(WARN_AMBER),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        save_and_switch =
                            glass::primary_button(ui, t(lang, "保存并切换", "Save & switch"));
                        drop_and_switch = glass::ghost_button(ui, t(lang, "放弃改动", "Discard"));
                        cancel_switch = glass::ghost_button(ui, t(lang, "取消", "Cancel"));
                    });
                });
            }

            // 底部固定区的「提示语 + 保存结果」先按实际宽度量出高度，滚动区只吃剩下的，
            // 这样窗口矮 / 提示语折成两行时，最后一行「已保存…」也不会被卡片底边裁掉。
            let hint_text = t(
                lang,
                "Token 等敏感字段会加密保存在程序的 config 目录，不会写入明文配置文件。",
                "Tokens are encrypted inside the app's config folder, never stored in plain text.",
            )
            .to_string();
            let wrap_width = ui.available_width();
            let row_gap = ui.spacing().item_spacing.y;
            let measure = |text: &str, size: f32| -> f32 {
                ui.fonts(|fonts| {
                    fonts
                        .layout(
                            text.to_string(),
                            egui::FontId::proportional(size),
                            p.weak,
                            wrap_width,
                        )
                        .size()
                        .y
                })
            };
            let hint_h = measure(&hint_text, 10.5);
            let status_h = match &self.status {
                Some((text, _)) => measure(text, 11.5) + row_gap,
                None => 0.0,
            };
            // 滚动区之后依次是：行距 + 6 + 提示 + 行距 + 2 + 状态，另留 2px 取整余量。
            let reserve = row_gap + 6.0 + hint_h + row_gap + 2.0 + status_h + 2.0;
            let form_height = (ui.available_height() - reserve).max(140.0);
            egui::ScrollArea::vertical()
                .id_salt("profile-form")
                .max_height(form_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.render_form(ui, lang, p);
                });

            ui.add_space(6.0);
            ui.label(
                RichText::new(&hint_text)
                    .size(10.5)
                    .color(Palette::alpha(p.weak, 200)),
            );
            ui.add_space(2.0);
            if let Some((text, ok)) = &self.status {
                ui.label(RichText::new(text).size(11.5).color(if *ok {
                    OK_GREEN
                } else {
                    ERR_RED
                }));
            }
        });

        if save {
            self.save(manager, lang);
        }
        if discard {
            self.discard();
            self.status = Some((
                t(lang, "已还原到上次保存的内容", "Reverted to last saved").to_string(),
                true,
            ));
        }
        if test {
            self.start_test(lang);
        }
        if save_and_switch {
            let target = self.pending_switch.clone();
            self.save(manager, lang);
            if !self.dirty() {
                if let Some(id) = target {
                    if let Some(profile) = manager.get_profile(&id).cloned() {
                        self.load(&profile, manager);
                    }
                }
            }
        }
        if drop_and_switch {
            let target = self.pending_switch.take();
            if let Some(id) = target {
                if let Some(profile) = manager.get_profile(&id).cloned() {
                    self.load(&profile, manager);
                    self.status = Some((
                        t(lang, "已放弃未保存的修改", "Unsaved changes discarded").to_string(),
                        true,
                    ));
                }
            }
        }
        if cancel_switch {
            self.pending_switch = None;
        }
    }

    fn render_form(&mut self, ui: &mut Ui, lang: Lang, p: Palette) {
        // 基础信息
        let label_width = 104.0;
        let basic_width = (ui.available_width() - label_width - 14.0).clamp(180.0, 680.0);
        ui.add_space(8.0);
        section_title(ui, p, t(lang, "基础信息", "Basics"));
        ui.add_space(4.0);
        egui::Grid::new("profile-basic")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                field_label(ui, p, label_width, t(lang, "名称", "Name"));
                ui.add_sized(
                    [basic_width, 26.0],
                    egui::TextEdit::singleline(&mut self.draft.name).hint_text(
                        RichText::new(t(lang, "例如：我的 GitHub 图床", "e.g. My GitHub host"))
                            .size(12.5)
                            .color(Palette::alpha(p.weak, 170)),
                    ),
                );
                ui.end_row();

                field_label(ui, p, label_width, t(lang, "类型", "Type"));
                egui::ComboBox::from_id_salt("piced-type")
                    .selected_text(self.draft.piced_type.label(lang))
                    .width(basic_width - 12.0)
                    .show_ui(ui, |ui| {
                        for ty in PicedType::all() {
                            ui.selectable_value(&mut self.draft.piced_type, ty, ty.label(lang));
                        }
                    });
                ui.end_row();

                field_label(ui, p, label_width, t(lang, "文件名模板", "Template"));
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [basic_width - 96.0, 26.0],
                        egui::TextEdit::singleline(&mut self.draft.filename_format).hint_text(
                            RichText::new(TEMPLATE_PLACEHOLDER)
                                .size(12.5)
                                .color(Palette::alpha(p.weak, 170)),
                        ),
                    );
                    if glass::ghost_button(ui, t(lang, "恢复默认", "Reset")) {
                        self.draft.filename_format = TEMPLATE_PLACEHOLDER.to_string();
                    }
                });
                ui.end_row();
            });

        let preview = crate::util::path_name::format_filename(
            &self.draft.filename_format,
            "SamplePost",
            "photo.png",
            b"preview",
        );
        ui.label(
            RichText::new(t(
                lang,
                &format!("预览：{preview}　可用变量 {{y}} {{m}} {{d}} {{md_stem}} {{origin}}"),
                &format!("Preview: {preview}　Variables {{y}} {{m}} {{d}} {{md_stem}} {{origin}}"),
            ))
            .size(10.5)
            .color(p.weak),
        );

        ui.add_space(4.0);
        ui.checkbox(
            &mut self.draft.is_default,
            RichText::new(t(
                lang,
                "设为默认配置（上传时自动选中）",
                "Use as default host",
            ))
            .size(12.0),
        );

        // 连接参数
        ui.add_space(10.0);
        section_title(ui, p, t(lang, "连接参数", "Connection"));
        ui.add_space(4.0);
        glass::inset(ui, |ui| {
            self.render_dynamic_fields(ui, lang, p, label_width);
        });
    }

    fn render_dynamic_fields(&mut self, ui: &mut Ui, lang: Lang, p: Palette, label_width: f32) {
        let fields = fields_for_type(self.draft.piced_type);
        let field_width = (ui.available_width() - label_width - 26.0 - 30.0).clamp(160.0, 640.0);
        let show_secret = self.show_secret;

        egui::Grid::new("dynamic-fields")
            .num_columns(3)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                for field in fields {
                    field_label(ui, p, label_width, field.label(lang));
                    // 只在用户真的改动时写回，避免「打开页面就有未保存改动」。
                    let current = self.draft.value(field.key, field.secret);
                    let mut value = current.clone();
                    let response = ui.add_sized(
                        [field_width, 26.0],
                        egui::TextEdit::singleline(&mut value)
                            .hint_text(
                                RichText::new(field.placeholder(lang))
                                    .size(12.5)
                                    .color(Palette::alpha(p.weak, 170)),
                            )
                            .password(field.secret && !show_secret),
                    );
                    if response.changed() {
                        self.draft.set_value(field.key, field.secret, value);
                    }
                    if field.secret {
                        if glass::eye_toggle(
                            ui,
                            show_secret,
                            t(lang, "显示 Token", "Show token"),
                            t(lang, "隐藏 Token", "Hide token"),
                        ) {
                            self.show_secret = !show_secret;
                        }
                    } else {
                        // Grid 内不能推进光标，用空标签占住「眼睛」列，保持列宽一致。
                        ui.add_sized([26.0, 26.0], egui::Label::new(""));
                    }
                    ui.end_row();
                }
            });

        if self.draft.piced_type == PicedType::Generic {
            ui.add_space(4.0);
            ui.label(
                RichText::new(t(
                    lang,
                    "删除接口可按需填写，支持占位符 {url}、{path}、{filename}；留空表示不清理旧图。",
                    "Delete endpoint is optional; supports {url}, {path}, {filename}. Leave empty to keep old files.",
                ))
                .size(10.5)
                .color(Palette::alpha(p.weak, 220)),
            );
        }
    }

    // ---------- 状态操作 ----------

    fn dirty(&self) -> bool {
        self.selected.is_some() && self.draft != self.baseline
    }

    fn discard(&mut self) {
        self.draft = self.baseline.clone();
    }

    fn load(&mut self, profile: &PicedProfile, manager: &ConfigManager) {
        let secrets = manager.secrets().load_profile_secrets(&profile.id);
        self.draft = Draft::from_profile(profile, secrets);
        self.baseline = self.draft.clone();
        self.selected = Some(profile.id.clone());
        self.pending_switch = None;
        self.confirm_delete = false;
        self.status = None;
        self.testing = false;
        self.test_rx = None;
    }

    fn validate(&self, lang: Lang) -> Result<(), String> {
        if self.draft.name.trim().is_empty() {
            return Err(t(lang, "请填写配置名称", "Profile name is required").to_string());
        }
        if self.draft.filename_format.trim().is_empty() {
            return Err(t(
                lang,
                "文件名模板不能为空，可点「恢复默认」",
                "Template cannot be empty — press Reset",
            )
            .to_string());
        }
        let required: &[(&str, &str, &str)] = match self.draft.piced_type {
            PicedType::Github | PicedType::Gitee => &[(
                "repository",
                "请填写仓库，格式 owner/repo",
                "Repository (owner/repo) is required",
            )],
            PicedType::Gitlab => &[(
                "project_id",
                "请填写 GitLab 项目 ID 或路径",
                "GitLab project ID is required",
            )],
            PicedType::Easyimage => &[(
                "api_url",
                "请填写 EasyImage 接口地址",
                "EasyImage API URL is required",
            )],
            PicedType::Generic => &[(
                "api_url",
                "请填写上传接口地址",
                "Upload endpoint is required",
            )],
        };
        for (key, zh, en) in required {
            let value = self.draft.plain.get(*key).map(String::as_str).unwrap_or("");
            if value.trim().is_empty() {
                return Err(t(lang, zh, en).to_string());
            }
        }
        Ok(())
    }

    fn save(&mut self, manager: &mut ConfigManager, lang: Lang) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if let Err(message) = self.validate(lang) {
            self.status = Some((message, false));
            return;
        }

        // 先把密钥写进密钥存储，再把占位符写进配置，避免明文落盘。
        for key in self.draft.piced_type_secret_keys() {
            let value = self.draft.secrets.get(key).cloned().unwrap_or_default();
            let _ = manager.secrets().set_secret(&id, key, value.trim());
        }

        let profile = self.draft.to_profile(&id);
        match manager.update_profile(&id, profile) {
            Ok(_) => {
                if self.draft.is_default {
                    let _ = manager.set_default(&id);
                }
                // 用保存后的真实状态刷新基线，脏标记随之消失。
                if let Some(saved) = manager.get_profile(&id).cloned() {
                    let secrets = manager.secrets().load_profile_secrets(&id);
                    self.baseline = Draft::from_profile(&saved, secrets);
                    self.draft = self.baseline.clone();
                }
                self.status = Some((
                    t(
                        lang,
                        "已保存，配置已加密写入 config 目录",
                        "Saved — config encrypted on disk",
                    )
                    .to_string(),
                    true,
                ));
            }
            Err(err) => self.status = Some((err.message(), false)),
        }
    }

    fn start_test(&mut self, lang: Lang) {
        if self.testing {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let profile = self.draft.to_profile(&id);
        let secrets = self.draft.secrets.clone();
        let (tx, rx) = channel();
        self.test_rx = Some(rx);
        self.testing = true;
        self.status = Some((
            t(lang, "正在测试连接…", "Testing connection…").to_string(),
            true,
        ));

        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                runtime.block_on(async {
                    let uploader = create_uploader(&profile, &secrets).map_err(|e| e.message())?;
                    uploader.test_connection().await.map_err(|e| e.message())
                })
            }))
            .unwrap_or_else(|_| Err("连接测试线程异常退出".to_string()));
            let _ = tx.send(result);
        });
    }

    fn poll_test(&mut self, ui: &Ui, lang: Lang) {
        let received = match self.test_rx.as_ref() {
            Some(rx) => rx.try_recv(),
            None => return,
        };
        match received {
            Ok(Ok(())) => {
                self.testing = false;
                self.test_rx = None;
                self.status = Some((
                    t(lang, "连接成功，图床可用", "Connection OK").to_string(),
                    true,
                ));
            }
            Ok(Err(message)) => {
                self.testing = false;
                self.test_rx = None;
                self.status = Some((message, false));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.ctx().request_repaint_after(Duration::from_millis(150));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.testing = false;
                self.test_rx = None;
                self.status = Some((
                    t(lang, "测试中断，请重试", "Test aborted, try again").to_string(),
                    false,
                ));
            }
        }
    }
}

impl Draft {
    /// 需要写入密钥存储的字段。新增图床类型时同步这里。
    fn piced_type_secret_keys(&self) -> Vec<&'static str> {
        vec!["token"]
    }
}

fn section_title(ui: &mut Ui, p: Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).strong().color(p.weak));
}

fn field_label(ui: &mut Ui, p: Palette, width: f32, text: &str) {
    ui.add_sized(
        [width, 26.0],
        egui::Label::new(RichText::new(text).size(12.0).color(p.weak)),
    );
}

fn input_width(ui: &Ui) -> f32 {
    (ui.available_width() - 8.0).clamp(160.0, 520.0)
}

struct FieldDef {
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    zh_hint: &'static str,
    en_hint: &'static str,
    secret: bool,
}

impl FieldDef {
    fn label(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Zh => self.zh,
            Lang::En => self.en,
        }
    }

    fn placeholder(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Zh => self.zh_hint,
            Lang::En => self.en_hint,
        }
    }
}

fn fields_for_type(ty: PicedType) -> Vec<FieldDef> {
    let repo = FieldDef {
        key: "repository",
        zh: "仓库",
        en: "Repository",
        zh_hint: "owner/repo，例如 lumirain/images",
        en_hint: "owner/repo, e.g. lumirain/images",
        secret: false,
    };
    let project = FieldDef {
        key: "project_id",
        zh: "项目 ID",
        en: "Project ID",
        zh_hint: "数字 ID 或 group/project",
        en_hint: "numeric ID or group/project",
        secret: false,
    };
    let branch = FieldDef {
        key: "branch",
        zh: "分支",
        en: "Branch",
        zh_hint: "main",
        en_hint: "main",
        secret: false,
    };
    let token = FieldDef {
        key: "token",
        zh: "访问令牌",
        en: "Access token",
        zh_hint: "粘贴 Token，保存后加密存放",
        en_hint: "Paste the token; stored encrypted",
        secret: true,
    };
    let base_url = FieldDef {
        key: "base_url",
        zh: "站点地址",
        en: "Base URL",
        zh_hint: "https://gitlab.com",
        en_hint: "https://gitlab.com",
        secret: false,
    };
    let api_url = FieldDef {
        key: "api_url",
        zh: "接口地址",
        en: "Endpoint",
        zh_hint: "https://example.com/api/upload",
        en_hint: "https://example.com/api/upload",
        secret: false,
    };
    let storage = FieldDef {
        key: "storage_path",
        zh: "存储路径",
        en: "Storage path",
        zh_hint: "images，可留空",
        en_hint: "images (optional)",
        secret: false,
    };
    let concurrency = FieldDef {
        key: "concurrency",
        zh: "并发数",
        en: "Concurrency",
        zh_hint: "3",
        en_hint: "3",
        secret: false,
    };

    match ty {
        PicedType::Github | PicedType::Gitee => vec![repo, branch, token, storage, concurrency],
        PicedType::Gitlab => vec![project, branch, token, base_url, storage, concurrency],
        PicedType::Easyimage => vec![api_url, token, concurrency],
        PicedType::Generic => vec![
            api_url,
            FieldDef {
                key: "method",
                zh: "请求方法",
                en: "HTTP method",
                zh_hint: "POST",
                en_hint: "POST",
                secret: false,
            },
            token,
            FieldDef {
                key: "file_field",
                zh: "文件字段",
                en: "File field",
                zh_hint: "file",
                en_hint: "file",
                secret: false,
            },
            FieldDef {
                key: "url_json_path",
                zh: "URL JSON 路径",
                en: "URL JSON path",
                zh_hint: "data.url",
                en_hint: "data.url",
                secret: false,
            },
            FieldDef {
                key: "extra_headers",
                zh: "额外请求头",
                en: "Extra headers",
                zh_hint: "Key: Value，多条用换行分隔",
                en_hint: "Key: Value, newline separated",
                secret: false,
            },
            FieldDef {
                key: "delete_url",
                zh: "删除接口",
                en: "Delete endpoint",
                zh_hint: "https://example.com/api/delete/{path}",
                en_hint: "https://example.com/api/delete/{path}",
                secret: false,
            },
            FieldDef {
                key: "delete_method",
                zh: "删除方法",
                en: "Delete method",
                zh_hint: "DELETE",
                en_hint: "DELETE",
                secret: false,
            },
            concurrency,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(ty: PicedType, config: &[(&str, &str)]) -> PicedProfile {
        PicedProfile {
            id: "p1".into(),
            name: "测试图床".into(),
            piced_type: ty,
            config: config
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            filename_format: TEMPLATE_PLACEHOLDER.to_string(),
            is_default: true,
            notes: String::new(),
        }
    }

    #[test]
    fn draft_keeps_secrets_out_of_plain_config() {
        let mut secrets = HashMap::new();
        secrets.insert("token".to_string(), "abc123".to_string());
        let p = profile(
            PicedType::Github,
            &[("repository", "o/r"), ("token", "abc123")],
        );
        let draft = Draft::from_profile(&p, secrets.clone());
        assert!(!draft.plain.contains_key("token"), "Token 不得进入明文字段");
        assert_eq!(
            draft.secrets.get("token").map(String::as_str),
            Some("abc123")
        );
        assert_eq!(
            draft,
            Draft::from_profile(&p, secrets),
            "同一配置应得到同一草稿"
        );
    }

    #[test]
    fn draft_to_profile_skips_empty_values_and_placeholder_only_when_secret_exists() {
        let mut draft = Draft::from_profile(&profile(PicedType::Github, &[]), HashMap::new());
        draft.plain.insert("branch".into(), "  ".into());
        draft.secrets.insert("token".into(), "  ".into());
        let built = draft.to_profile("p1");
        assert!(!built.config.contains_key("branch"), "纯空格字段应被忽略");
        assert!(
            !built.config.contains_key("token"),
            "空 Token 不应写入 __keyring__ 占位符"
        );

        draft.secrets.insert("token".into(), "real".into());
        let built = draft.to_profile("p1");
        assert_eq!(
            built.config.get("token").map(String::as_str),
            Some("__keyring__")
        );
    }

    #[test]
    fn dirty_is_false_until_a_field_changes() {
        let p = profile(PicedType::Gitee, &[("repository", "o/r")]);
        let draft = Draft::from_profile(&p, HashMap::new());
        let mut panel = ConfigPanel {
            selected: Some(p.id.clone()),
            baseline: draft.clone(),
            draft,
            ..Default::default()
        };
        assert!(!panel.dirty());
        panel.draft.name.push('x');
        assert!(panel.dirty());
        panel.discard();
        assert!(!panel.dirty());
    }
}
