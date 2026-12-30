//! "Настройки" screen: Telegram, import, AI keys, appearance, player, data.

use eframe::egui::{
    vec2, Button, CentralPanel, ComboBox, Context, FontId, Frame, Margin, RichText, ScrollArea,
    Slider, Stroke, TextEdit, Ui,
};
use minispot_core::{AudioQuality, ThemeMode, TrackEndBehavior};

use crate::app::{Action, App};
use crate::theme::{self, Palette};

fn panel(app: &App) -> Frame {
    Frame::none().fill(app.palette.bg).inner_margin(Margin {
        left: 24.0,
        right: 24.0,
        top: 18.0,
        bottom: 10.0,
    })
}

fn section(ui: &mut Ui, title: &str, palette: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::none()
        .fill(palette.card)
        .rounding(10.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .font(theme::bold(15.0))
                    .color(palette.text),
            );
            ui.add_space(6.0);
            add(ui);
        });
    ui.add_space(10.0);
}

fn row(ui: &mut Ui, label: &str, palette: &Palette, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(170.0, 28.0), eframe::egui::Sense::hover());
        crate::ui::text_left(
            &ui.painter_at(rect),
            rect,
            label,
            FontId::proportional(13.0),
            palette.muted,
        );
        add(ui);
    });
}

fn input(ui: &mut Ui, value: &mut String, hint: &str, palette: &Palette, width: f32) {
    let frame = Frame::none()
        .fill(palette.input_bg)
        .rounding(7.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(9.0, 6.0));
    frame.show(ui, |ui| {
        ui.set_width((width - 20.0).max(60.0));
        ui.add(
            TextEdit::singleline(value)
                .frame(false)
                .hint_text(RichText::new(hint).size(12.0).color(palette.muted))
                .text_color(palette.text)
                .font(FontId::proportional(12.5))
                .desired_width(ui.available_width()),
        );
    });
}

fn button(ui: &mut Ui, label: &str, primary: bool, palette: &Palette) -> bool {
    let button = if primary {
        Button::new(
            RichText::new(label)
                .color(palette.on_accent)
                .font(theme::bold(13.0)),
        )
        .fill(palette.accent)
        .stroke(Stroke::NONE)
    } else {
        Button::new(RichText::new(label).color(palette.text).size(13.0))
            .fill(palette.bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
    };
    ui.add(button.rounding(8.0).min_size(vec2(0.0, 32.0)))
        .clicked()
}

fn message_box(ui: &mut Ui, text: &str, color: eframe::egui::Color32, palette: &Palette) {
    Frame::none()
        .fill(palette.bg)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, color))
        .inner_margin(Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(13.0).color(palette.text));
        });
}

#[derive(Default)]
struct Pending {
    apply: bool,
    reset: bool,
    clear_cache: bool,
    rebuild_index: bool,
    export_data: bool,
    import_data: bool,
    login_hint: bool,
}

pub fn show(app: &mut App, ctx: &Context, _actions: &mut Vec<Action>) {
    let palette = app.palette;
    let mut pending = Pending::default();
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Настройки")
                    .font(theme::bold(26.0))
                    .color(palette.text),
            );
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if button(ui, "Применить", true, &palette) {
                        pending.apply = true;
                    }
                    if button(ui, "Сбросить", false, &palette) {
                        pending.reset = true;
                    }
                },
            );
        });
        ui.label(
            RichText::new(format!(
                "Файл настроек: {} · изменения применяются кнопкой «Применить»",
                app.config_path.display()
            ))
            .size(12.0)
            .color(palette.muted),
        );
        ui.add_space(8.0);

        if let Some(balance) = app.ai.balance_error.clone() {
            message_box(ui, &balance, palette.danger, &palette);
            ui.add_space(8.0);
        }

        ScrollArea::vertical()
            .id_salt("settings-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // ----- Telegram -------------------------------------------
                section(ui, "Telegram", &palette, |ui| {
                    row(ui, "api_id", &palette, |ui| {
                        input(ui, &mut app.settings.api_id, "например 1234567", &palette, 260.0);
                    });
                    row(ui, "api_hash", &palette, |ui| {
                        input(ui, &mut app.settings.api_hash, "32 hex-символа", &palette, 420.0);
                    });
                    row(ui, "Канал", &palette, |ui| {
                        input(ui, &mut app.settings.channel, "@music или ссылка", &palette, 420.0);
                    });
                    row(ui, "Интервал, сек", &palette, |ui| {
                        input(ui, &mut app.settings.interval_sec, "900", &palette, 140.0);
                    });
                    ui.add_space(4.0);
                    if button(ui, "Переавторизоваться", false, &palette) {
                        pending.login_hint = true;
                    }
                });

                // ----- Import ---------------------------------------------
                section(ui, "Импорт", &palette, |ui| {
                    row(ui, "Путь к yt-dlp", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.yt_dlp,
                            "yt-dlp или /home/user/.local/bin/yt-dlp",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Путь к ffmpeg", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ffmpeg,
                            "необязательно; нужен для mp3 128/192/320",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Качество", &palette, |ui| {
                        ComboBox::from_id_salt("settings-quality")
                            .selected_text(app.settings.quality.label())
                            .width(140.0)
                            .show_ui(ui, |ui| {
                                for quality in AudioQuality::ALL {
                                    ui.selectable_value(
                                        &mut app.settings.quality,
                                        quality,
                                        quality.label(),
                                    );
                                }
                            });
                        ui.label(
                            RichText::new("128/192/320 требуют ffmpeg; без него — лучший поток")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    });
                    row(ui, "Папка библиотеки", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.library_dir,
                            "library",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Spotify Client ID", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.spotify_client_id,
                            "для ссылок Spotify (Web API)",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Spotify Client Secret", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.spotify_client_secret,
                            "для ссылок Spotify (Web API)",
                            &palette,
                            420.0,
                        );
                    });
                });

                // ----- AI --------------------------------------------------
                section(ui, "ИИ", &palette, |ui| {
                    row(ui, "Base URL", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ai_base_url,
                            minispot_core::DEFAULT_AI_BASE_URL,
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "API-ключ", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ai_api_key,
                            "вставьте свой ключ (хранится только в config.toml)",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Модель", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ai_model,
                            minispot_core::DEFAULT_AI_MODEL,
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Температура", &palette, |ui| {
                        ui.add(
                            Slider::new(&mut app.settings.ai_temperature, 0.0..=1.5)
                                .fixed_decimals(2)
                                .show_value(true),
                        );
                    });
                    row(ui, "Треков на батч", &palette, |ui| {
                        input(ui, &mut app.settings.ai_batch_size, "20–50", &palette, 120.0);
                        ui.label(
                            RichText::new("отправляется в одном запросе (20–50)")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Сохранённые API-ключи")
                            .font(theme::bold(13.0))
                            .color(palette.text),
                    );
                    ui.add_space(4.0);
                    let keys = app.settings.ai_keys.clone();
                    if keys.is_empty() {
                        ui.label(
                            RichText::new("Дополнительных ключей нет — используется ключ выше")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    }
                    for (index, key) in keys.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let name = if key.name.trim().is_empty() {
                                format!("Ключ {}", index + 1)
                            } else {
                                key.name.clone()
                            };
                            ui.label(
                                RichText::new(name)
                                    .font(theme::bold(12.5))
                                    .color(palette.text),
                            );
                            ui.label(
                                RichText::new(mask_key(&key.api_key))
                                    .size(12.0)
                                    .color(palette.muted),
                            );
                            if let Some(status) = &key.status {
                                ui.label(
                                    RichText::new(format!("⚠ {status}"))
                                        .size(12.0)
                                        .color(palette.danger),
                                );
                            }
                            if button(ui, "Использовать", false, &palette) {
                                app.settings.ai_api_key = key.api_key.clone();
                                if let Some(url) = &key.base_url {
                                    app.settings.ai_base_url = url.clone();
                                }
                                if let Some(model) = &key.model {
                                    app.settings.ai_model = model.clone();
                                }
                            }
                            if button(ui, "Удалить", false, &palette) {
                                app.settings.ai_keys.remove(index);
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        input(
                            ui,
                            &mut app.settings.new_key_name,
                            "название (например «Основной»)",
                            &palette,
                            220.0,
                        );
                        input(
                            ui,
                            &mut app.settings.new_key_value,
                            "новый API-ключ",
                            &palette,
                            300.0,
                        );
                        if button(ui, "Добавить ключ", true, &palette) {
                            let value = app.settings.new_key_value.trim().to_string();
                            if value.is_empty() {
                                app.notice("Введите API-ключ", true);
                            } else {
                                let name = app.settings.new_key_name.trim().to_string();
                                let name = if name.is_empty() {
                                    format!("Ключ {}", app.settings.ai_keys.len() + 1)
                                } else {
                                    name
                                };
                                app.settings.ai_keys.push(minispot_core::AiKey {
                                    name,
                                    api_key: value.clone(),
                                    base_url: None,
                                    model: None,
                                    status: None,
                                });
                                if app.settings.ai_api_key.trim().is_empty() {
                                    app.settings.ai_api_key = value;
                                }
                                app.settings.new_key_name.clear();
                                app.settings.new_key_value.clear();
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Ключи хранятся только в локальном config.toml (не в исходниках и не в git). При ошибке баланса ключ помечается статусом «баланс закончился» и показывается уведомление.",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
                });

                // ----- Appearance -----------------------------------------
                section(ui, "Внешний вид", &palette, |ui| {
                    row(ui, "Тема", &palette, |ui| {
                        ComboBox::from_id_salt("settings-theme")
                            .selected_text(theme_label(app.settings.theme))
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for mode in [ThemeMode::Dark, ThemeMode::Light, ThemeMode::System] {
                                    ui.selectable_value(
                                        &mut app.settings.theme,
                                        mode,
                                        theme_label(mode),
                                    );
                                }
                            });
                    });
                    row(ui, "Акцент", &palette, |ui| {
                        input(ui, &mut app.settings.accent, "#1DB954", &palette, 140.0);
                        for (name, hex) in theme::ACCENT_PRESETS.iter() {
                            if button(ui, name, false, &palette) {
                                app.settings.accent = (*hex).to_string();
                            }
                        }
                    });
                    row(ui, "Масштаб шрифта", &palette, |ui| {
                        ui.add(
                            Slider::new(&mut app.settings.font_scale, 0.8..=1.4)
                                .fixed_decimals(2)
                                .show_value(true),
                        );
                    });
                    row(ui, "Обложки", &palette, |ui| {
                        ui.checkbox(&mut app.settings.show_covers, "Показывать обложки");
                    });
                });

                // ----- Player ---------------------------------------------
                section(ui, "Плеер", &palette, |ui| {
                    row(ui, "Конец трека", &palette, |ui| {
                        ComboBox::from_id_salt("settings-track-end")
                            .selected_text(match app.settings.track_end {
                                TrackEndBehavior::Next => "Переходить к следующему",
                                TrackEndBehavior::Stop => "Останавливаться",
                            })
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut app.settings.track_end,
                                    TrackEndBehavior::Next,
                                    "Переходить к следующему",
                                );
                                ui.selectable_value(
                                    &mut app.settings.track_end,
                                    TrackEndBehavior::Stop,
                                    "Останавливаться",
                                );
                            });
                    });
                    row(ui, "Кроссфейд", &palette, |ui| {
                        ui.checkbox(
                            &mut app.settings.crossfade,
                            "Плавное появление/затухание (1.5 с / 3 с)",
                        );
                    });
                    row(ui, "Громкость", &palette, |ui| {
                        ui.checkbox(
                            &mut app.settings.normalize_volume,
                            "Нормализация громкости (ReplayGain/R128 теги)",
                        );
                    });
                });

                // ----- Data -----------------------------------------------
                section(ui, "Данные", &palette, |ui| {
                    ui.horizontal(|ui| {
                        if button(ui, "Очистить кэш категорий", false, &palette) {
                            pending.clear_cache = true;
                        }
                        if button(ui, "Пересоздать index.json", false, &palette) {
                            pending.rebuild_index = true;
                        }
                    });
                    ui.add_space(6.0);
                    row(ui, "Экспорт user_data.json", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.export_path,
                            "куда сохранить, например backup/user_data.json",
                            &palette,
                            360.0,
                        );
                        if button(ui, "Экспорт", false, &palette) {
                            pending.export_data = true;
                        }
                    });
                    row(ui, "Импорт user_data.json", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.import_path,
                            "путь к резервной копии user_data.json",
                            &palette,
                            360.0,
                        );
                        if button(ui, "Импорт", false, &palette) {
                            pending.import_data = true;
                        }
                    });
                });
            });
    });

    if pending.apply {
        app.apply_settings();
    }
    if pending.reset {
        app.reset_settings_draft();
    }
    if pending.clear_cache {
        app.clear_category_cache();
    }
    if pending.rebuild_index {
        app.rebuild_library_index();
    }
    if pending.export_data {
        app.export_user_data();
    }
    if pending.import_data {
        app.import_user_data();
    }
    if pending.login_hint {
        app.notice(
            "Для переавторизации Telegram запустите в терминале: sync --config config.toml --login (телефон, код и 2FA вводятся в терминале)",
            false,
        );
    }
}

fn theme_label(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Dark => "Тёмная",
        ThemeMode::Light => "Светлая",
        ThemeMode::System => "Системная",
    }
}

fn mask_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.len() <= 8 {
        "••••".to_string()
    } else {
        format!("{}…{}", &trimmed[..4], &trimmed[trimmed.len() - 4..])
    }
}
