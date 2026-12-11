use crate::config::{ConfigManager, PicedProfile, PicedType};
use crate::error::AppError;
use crate::piced::create_uploader;
use egui::Ui;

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
    pub fn render(&mut self, ui: &mut Ui, manager: &mut ConfigManager) {
        let p = crate::ui::theme::Palette::of(ui);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(250.0);
                {
                    crate::ui::glass::card(ui, |ui| {
                        ui.label(
                            egui::RichText::new("图床配置")
                                .size(16.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            egui::RichText::new("选择左侧配置进行编辑")
                                .size(11.5)
                                .color(p.weak),
                        );
                        ui.add_space(8.0);

                        let profiles = manager.profiles().to_vec();
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for profile in profiles {
                                    let label = if profile.is_default {
                                        format!("{}（默认）", profile.name)
                                    } else {
                                        profile.name.clone()
                                    };
                                    let selected = self.selected.as_deref() == Some(&profile.id);
                                    if crate::ui::glass::nav_item(
                                        ui,
                                        selected,
                                        &profile.name,
                                        if profile.is_default {
                                            "默认"
                                        } else {
                                            profile.piced_type.label()
                                        },
                                    ) {
                                        let _ = &label;
                                        self.select(&profile, manager);
                                    }
                                }
                            });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if crate::ui::glass::ghost_button(ui, "新增") {
                                let profile = manager.add_profile(PicedProfile {
                                    name: "新配置".to_string(),
                                    piced_type: PicedType::Github,
                                    ..Default::default()
                                });
                                self.select(&profile, manager);
                            }
                            if crate::ui::glass::ghost_button(ui, "删除") {
                                if let Some(id) = self.selected.clone() {
                                    let _ = manager.delete_profile(&id);
                                    self.selected = None;
                                }
                            }
                        });
                    });
                }
            });

            ui.add_space(14.0);

            ui.vertical(|ui| {
                crate::ui::glass::card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new("编辑配置")
                            .size(16.5)
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(8.0);

                    if self.selected.is_none() {
                        crate::ui::glass::empty_hint(
                            ui,
                            "还没有选中配置",
                            "在左侧选择已有配置，或点击「新增」创建",
                        );
                        return;
                    }

                    egui::Grid::new("profile-form")
                        .num_columns(2)
                        .spacing([14.0, 10.0])
                        .show(ui, |ui| {
                            ui.label("名称");
                            ui.add_sized(
                                [260.0, 28.0],
                                egui::TextEdit::singleline(&mut self.editing_name),
                            );
                            ui.end_row();

                            ui.label("类型");
                            egui::ComboBox::from_id_salt("piced-type")
                                .selected_text(self.editing_type.label())
                                .width(240.0)
                                .show_ui(ui, |ui| {
                                    for ty in PicedType::all() {
                                        ui.selectable_value(&mut self.editing_type, ty, ty.label());
                                    }
                                });
                            ui.end_row();

                            ui.label("文件名模板");
                            ui.add_sized(
                                [420.0, 28.0],
                                egui::TextEdit::singleline(&mut self.editing_format),
                            );
                            ui.end_row();

                            ui.label("");
                            ui.checkbox(&mut self.editing_default, "设为默认配置");
                            ui.end_row();
                        });

                    ui.add_space(10.0);

                    crate::ui::glass::inset(ui, |ui| {
                        self.render_dynamic_fields(ui);
                    });

                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        if crate::ui::glass::primary_button(ui, "保存配置") {
                            self.save(manager);
                        }
                        if crate::ui::glass::ghost_button(ui, "测试连接") {
                            self.test_connection(manager);
                        }
                        if crate::ui::glass::ghost_button(ui, "文件名预览") {
                            let preview = crate::util::path_name::format_filename(
                                &self.editing_format,
                                "SampleMarkdown",
                                "example.png",
                                b"preview",
                            );
                            self.message = Some((format!("预览：{preview}"), true));
                        }
                    });

                    if let Some((text, ok)) = &self.message {
                        let color = if *ok {
                            egui::Color32::from_rgb(52, 199, 89)
                        } else {
                            egui::Color32::from_rgb(255, 96, 92)
                        };
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(text).size(12.5).color(color));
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
    }

    fn render_dynamic_fields(&mut self, ui: &mut Ui) {
        let fields = fields_for_type(self.editing_type);
        egui::Grid::new("dynamic-fields")
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                for field in fields {
                    ui.label(field.label);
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
                    ui.text_edit_singleline(&mut value);
                    if field.secret {
                        self.secrets_input.insert(field.key.to_string(), value);
                    } else {
                        self.plain_config.insert(field.key.to_string(), value);
                    }
                    ui.end_row();
                }
            });
    }

    fn save(&mut self, manager: &mut ConfigManager) {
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
                self.message = Some(("配置已保存".to_string(), true));
            }
            Err(e) => self.message = Some((e.message(), false)),
        }
    }

    fn test_connection(&mut self, manager: &ConfigManager) {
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
                    Ok(_) => self.message = Some(("连接测试成功".to_string(), true)),
                    Err(e) => self.message = Some((e.message(), false)),
                }
            }
            Err(e) => self.message = Some((e.message(), false)),
        }
    }
}

struct FieldDef {
    key: &'static str,
    label: &'static str,
    secret: bool,
}

fn fields_for_type(ty: PicedType) -> Vec<FieldDef> {
    match ty {
        PicedType::Github => vec![
            FieldDef {
                key: "repository",
                label: "仓库 owner/repo",
                secret: false,
            },
            FieldDef {
                key: "branch",
                label: "分支",
                secret: false,
            },
            FieldDef {
                key: "token",
                label: "Token",
                secret: true,
            },
            FieldDef {
                key: "storage_path",
                label: "存储路径",
                secret: false,
            },
            FieldDef {
                key: "concurrency",
                label: "并发数",
                secret: false,
            },
        ],
        PicedType::Gitee => vec![
            FieldDef {
                key: "repository",
                label: "仓库 owner/repo",
                secret: false,
            },
            FieldDef {
                key: "branch",
                label: "分支",
                secret: false,
            },
            FieldDef {
                key: "token",
                label: "Token",
                secret: true,
            },
            FieldDef {
                key: "storage_path",
                label: "存储路径",
                secret: false,
            },
            FieldDef {
                key: "concurrency",
                label: "并发数",
                secret: false,
            },
        ],
        PicedType::Gitlab => vec![
            FieldDef {
                key: "project_id",
                label: "项目 ID",
                secret: false,
            },
            FieldDef {
                key: "branch",
                label: "分支",
                secret: false,
            },
            FieldDef {
                key: "token",
                label: "Token",
                secret: true,
            },
            FieldDef {
                key: "base_url",
                label: "站点地址",
                secret: false,
            },
            FieldDef {
                key: "storage_path",
                label: "存储路径",
                secret: false,
            },
            FieldDef {
                key: "concurrency",
                label: "并发数",
                secret: false,
            },
        ],
        PicedType::Easyimage => vec![
            FieldDef {
                key: "api_url",
                label: "API 地址",
                secret: false,
            },
            FieldDef {
                key: "token",
                label: "Token",
                secret: true,
            },
            FieldDef {
                key: "concurrency",
                label: "并发数",
                secret: false,
            },
        ],
        PicedType::Generic => vec![
            FieldDef {
                key: "api_url",
                label: "接口地址",
                secret: false,
            },
            FieldDef {
                key: "method",
                label: "请求方法",
                secret: false,
            },
            FieldDef {
                key: "token",
                label: "Bearer Token",
                secret: true,
            },
            FieldDef {
                key: "file_field",
                label: "文件字段",
                secret: false,
            },
            FieldDef {
                key: "url_json_path",
                label: "URL JSON 路径",
                secret: false,
            },
            FieldDef {
                key: "extra_headers",
                label: "额外请求头",
                secret: false,
            },
            FieldDef {
                key: "concurrency",
                label: "并发数",
                secret: false,
            },
        ],
    }
}

#[allow(dead_code)]
fn map_error(e: AppError) -> String {
    e.message()
}
