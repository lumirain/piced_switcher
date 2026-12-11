use crate::config::{ConfigManager, PicedProfile, PicedType};
use crate::error::AppError;
use crate::i18n::{t, Lang};
use crate::piced::create_uploader;
use egui::{RichText, Ui};

pub struct ConfigPanel {
    pub selected: Option<String>,
    pub editing_name: String,
    pub editing_type: PicedType,
    pub editing_format: String,
    pub editing_default: bool,
    pub secrets_input: std::collections::HashMap<String, String>,
    pub plain_config: std::collections::HashMap<String, String>,
    pub message: Option<(String, bool)>,
}

impl Default for ConfigPanel {
    fn default() -> Self {
        Self {
            selected: None,
            editing_name: String::new(),
            editing_type: PicedType::Github,
            editing_format: "{y}/{m}/{d}/{md_stem}/{origin}".to_string(),
            editing_default: false,
            secrets_input: Default::default(),
            plain_config: Default::default(),
            message: None,
        }
    }
}

impl ConfigPanel {
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager, lang: Lang) {
        let p = crate::ui::theme::Palette::of(ui);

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
                "管理图床连接信息、密钥与文件名模板。",
                "Manage hosts, credentials and the filename template.",
            ))
            .size(11.5)
            .color(p.weak),
        );
        ui.add_space(2.0);

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(236.0);
                // 卡片自带上下内边距与描边，这里预留掉，避免底部被裁。
                let height = ui.available_height() - 42.0;
                crate::ui::glass::card(ui, |ui| {
                    ui.set_min_height(height.max(200.0));
                    ui.label(
                        RichText::new(t(lang, "配置列表", "Profiles"))
                            .size(11.0)
                            .color(p.weak),
                    );
                    ui.add_space(4.0);

                    let profiles = manager.profiles().to_vec();
                    let list_height = (ui.available_height() - 60.0).max(100.0);
                    egui::ScrollArea::vertical()
                        .id_salt("profile-list")
                        .max_height(list_height.max(120.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if profiles.is_empty() {
                                ui.label(
                                    RichText::new(t(lang, "暂无配置", "No profiles yet"))
                                        .size(11.5)
                                        .color(p.weak),
                                );
                            }
                            for profile in profiles {
                                let selected = self.selected.as_deref() == Some(&profile.id);
                                let subtitle = if profile.is_default {
                                    t(lang, "默认配置", "Default")
                                } else {
                                    profile.piced_type.label(lang)
                                };
                                if crate::ui::glass::nav_item(ui, selected, &profile.name, subtitle)
                                {
                                    self.select(&profile, manager);
                                }
                            }
                        });

                    ui.horizontal(|ui| {
                        if crate::ui::glass::ghost_button(ui, t(lang, "新增", "New")) {
                            let profile = manager.add_profile(PicedProfile {
                                name: t(lang, "新配置", "New profile").to_string(),
                                piced_type: PicedType::Github,
                                ..Default::default()
                            });
                            self.select(&profile, manager);
                        }
                        if crate::ui::glass::ghost_button(ui, t(lang, "删除", "Delete")) {
                            if let Some(id) = self.selected.clone() {
                                let _ = manager.delete_profile(&id);
                                self.selected = None;
                            }
                        }
                    });
                });
            });

            ui.add_space(14.0);

            ui.vertical(|ui| {
                let height = ui.available_height() - 42.0;
                crate::ui::glass::card(ui, |ui| {
                    ui.set_min_height(height.max(240.0));
                    ui.label(
                        RichText::new(t(lang, "编辑配置", "Edit profile"))
                            .size(14.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(8.0);

                    if self.selected.is_none() {
                        crate::ui::glass::empty_hint(
                            ui,
                            t(lang, "还没有选中配置", "No profile selected"),
                            t(
                                lang,
                                "在左侧选择已有配置，或点击「新增」创建",
                                "Pick a profile on the left, or press “New”",
                            ),
                        );
                        return;
                    }

                    let label_width = 96.0;
                    let fields_max = (ui.available_height() - 104.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt("profile-form")
                        .max_height(fields_max)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("profile-form")
                                .num_columns(2)
                                .spacing([12.0, 10.0])
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        [label_width, 26.0],
                                        egui::Label::new(
                                            RichText::new(t(lang, "名称", "Name"))
                                                .size(12.0)
                                                .color(p.weak),
                                        ),
                                    );
                                    ui.add_sized(
                                        [input_width(ui), 26.0],
                                        egui::TextEdit::singleline(&mut self.editing_name),
                                    );
                                    ui.end_row();

                                    ui.add_sized(
                                        [label_width, 26.0],
                                        egui::Label::new(
                                            RichText::new(t(lang, "类型", "Type"))
                                                .size(12.0)
                                                .color(p.weak),
                                        ),
                                    );
                                    egui::ComboBox::from_id_salt("piced-type")
                                        .selected_text(self.editing_type.label(lang))
                                        .width(input_width(ui) - 12.0)
                                        .show_ui(ui, |ui| {
                                            for ty in PicedType::all() {
                                                ui.selectable_value(
                                                    &mut self.editing_type,
                                                    ty,
                                                    ty.label(lang),
                                                );
                                            }
                                        });
                                    ui.end_row();

                                    ui.add_sized(
                                        [label_width, 26.0],
                                        egui::Label::new(
                                            RichText::new(t(lang, "文件名模板", "Template"))
                                                .size(12.0)
                                                .color(p.weak),
                                        ),
                                    );
                                    ui.add_sized(
                                        [input_width(ui), 26.0],
                                        egui::TextEdit::singleline(&mut self.editing_format),
                                    );
                                    ui.end_row();
                                });

                            ui.add_space(2.0);
                            ui.checkbox(
                                &mut self.editing_default,
                                RichText::new(t(lang, "设为默认配置", "Set as default")).size(12.0),
                            );

                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(t(lang, "连接参数", "Connection"))
                                    .size(11.0)
                                    .color(p.weak),
                            );
                            ui.add_space(4.0);

                            crate::ui::glass::inset(ui, |ui| {
                                self.render_dynamic_fields(ui, lang, label_width);
                            });
                        });

                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        if crate::ui::glass::primary_button(ui, t(lang, "保存配置", "Save")) {
                            self.save(manager, lang);
                        }
                        if crate::ui::glass::ghost_button(ui, t(lang, "测试连接", "Test")) {
                            self.test_connection(manager, lang);
                        }
                        if crate::ui::glass::ghost_button(ui, t(lang, "文件名预览", "Preview name"))
                        {
                            let preview = crate::util::path_name::format_filename(
                                &self.editing_format,
                                "SampleMarkdown",
                                "example.png",
                                b"preview",
                            );
                            self.message = Some((
                                t(
                                    lang,
                                    &format!("预览：{preview}"),
                                    &format!("Preview: {preview}"),
                                )
                                .to_string(),
                                true,
                            ));
                        }
                    });

                    if let Some((text, ok)) = &self.message {
                        let color = if *ok {
                            egui::Color32::from_rgb(52, 199, 89)
                        } else {
                            egui::Color32::from_rgb(255, 96, 92)
                        };
                        ui.add_space(6.0);
                        ui.label(RichText::new(text).size(12.0).color(color));
                    }
                });
            });
        });
    }

    fn select(&mut self, profile: &PicedProfile, manager: &ConfigManager) {
        self.selected = Some(profile.id.clone());
        self.editing_name = profile.name.clone();
        self.editing_type = profile.piced_type;
        self.editing_format = profile.filename_format.clone();
        self.editing_default = profile.is_default;
        self.plain_config = profile.config.clone();
        self.secrets_input = manager.secrets().load_profile_secrets(&profile.id);
        for key in profile.secret_keys() {
            self.plain_config.remove(key);
        }
        self.message = None;
    }

    fn render_dynamic_fields(&mut self, ui: &mut Ui, lang: Lang, label_width: f32) {
        let p = crate::ui::theme::Palette::of(ui);
        let fields = fields_for_type(self.editing_type);
        egui::Grid::new("dynamic-fields")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                for field in fields {
                    ui.add_sized(
                        [label_width, 24.0],
                        egui::Label::new(RichText::new(field.label(lang)).size(12.0).color(p.weak)),
                    );
                    let target = if field.secret {
                        self.secrets_input
                            .entry(field.key.to_string())
                            .or_default()
                            .clone()
                    } else {
                        self.plain_config
                            .entry(field.key.to_string())
                            .or_default()
                            .clone()
                    };
                    let mut value = target;
                    ui.add_sized(
                        [input_width(ui), 24.0],
                        egui::TextEdit::singleline(&mut value),
                    );
                    if field.secret {
                        self.secrets_input.insert(field.key.to_string(), value);
                    } else {
                        self.plain_config.insert(field.key.to_string(), value);
                    }
                    ui.end_row();
                }
            });
    }

    fn save(&mut self, manager: &mut ConfigManager, lang: Lang) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let mut config = self.plain_config.clone();
        for (key, value) in &self.secrets_input {
            if !value.is_empty() {
                config.insert(key.clone(), "__keyring__".to_string());
            }
        }
        let profile = PicedProfile {
            id: id.clone(),
            name: self.editing_name.trim().to_string(),
            piced_type: self.editing_type,
            config,
            filename_format: self.editing_format.trim().to_string(),
            is_default: self.editing_default,
            notes: String::new(),
        };
        match manager.update_profile(&id, profile) {
            Ok(_) => {
                for (key, value) in &self.secrets_input {
                    let _ = manager.secrets().set_secret(&id, key, value);
                }
                if self.editing_default {
                    let _ = manager.set_default(&id);
                }
                self.message = Some((t(lang, "配置已保存", "Profile saved").to_string(), true));
            }
            Err(e) => self.message = Some((e.message(), false)),
        }
    }

    fn test_connection(&mut self, manager: &ConfigManager, lang: Lang) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let Some(profile) = manager.get_profile(&id).cloned() else {
            return;
        };
        let secrets = manager.secrets().load_profile_secrets(&id);
        match create_uploader(&profile, &secrets) {
            Ok(uploader) => {
                let result = tokio::runtime::Handle::current().block_on(uploader.test_connection());
                match result {
                    Ok(_) => {
                        self.message =
                            Some((t(lang, "连接测试成功", "Connection OK").to_string(), true))
                    }
                    Err(e) => self.message = Some((e.message(), false)),
                }
            }
            Err(e) => self.message = Some((e.message(), false)),
        }
    }
}

fn input_width(ui: &Ui) -> f32 {
    (ui.available_width() - 8.0).clamp(160.0, 460.0)
}

struct FieldDef {
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    secret: bool,
}

impl FieldDef {
    fn label(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Zh => self.zh,
            Lang::En => self.en,
        }
    }
}

fn fields_for_type(ty: PicedType) -> Vec<FieldDef> {
    let repo = FieldDef {
        key: "repository",
        zh: "仓库 owner/repo",
        en: "Repository owner/repo",
        secret: false,
    };
    let project = FieldDef {
        key: "project_id",
        zh: "项目 ID",
        en: "Project ID",
        secret: false,
    };
    let branch = FieldDef {
        key: "branch",
        zh: "分支",
        en: "Branch",
        secret: false,
    };
    let token = FieldDef {
        key: "token",
        zh: "Token",
        en: "Token",
        secret: true,
    };
    let base_url = FieldDef {
        key: "base_url",
        zh: "站点地址",
        en: "Base URL",
        secret: false,
    };
    let api_url = FieldDef {
        key: "api_url",
        zh: "API 地址",
        en: "API URL",
        secret: false,
    };
    let storage = FieldDef {
        key: "storage_path",
        zh: "存储路径",
        en: "Storage path",
        secret: false,
    };
    let concurrency = FieldDef {
        key: "concurrency",
        zh: "并发数",
        en: "Concurrency",
        secret: false,
    };

    match ty {
        PicedType::Github | PicedType::Gitee => {
            vec![repo, branch, token, storage, concurrency]
        }
        PicedType::Gitlab => vec![project, branch, token, base_url, storage, concurrency],
        PicedType::Easyimage => vec![api_url, token, concurrency],
        PicedType::Generic => vec![
            FieldDef {
                key: "api_url",
                zh: "接口地址",
                en: "Endpoint URL",
                secret: false,
            },
            FieldDef {
                key: "method",
                zh: "请求方法",
                en: "HTTP method",
                secret: false,
            },
            token,
            FieldDef {
                key: "file_field",
                zh: "文件字段",
                en: "File field",
                secret: false,
            },
            FieldDef {
                key: "url_json_path",
                zh: "URL JSON 路径",
                en: "URL JSON path",
                secret: false,
            },
            FieldDef {
                key: "extra_headers",
                zh: "额外请求头",
                en: "Extra headers",
                secret: false,
            },
            FieldDef {
                key: "delete_url",
                zh: "删除接口地址",
                en: "Delete endpoint",
                secret: false,
            },
            FieldDef {
                key: "delete_method",
                zh: "删除方法",
                en: "Delete method",
                secret: false,
            },
            concurrency,
        ],
    }
}

#[allow(dead_code)]
fn map_error(e: AppError) -> String {
    e.message()
}
