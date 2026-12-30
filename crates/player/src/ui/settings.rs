//! "Настройки" screen: Telegram, import, AI keys, appearance, player, data.

use eframe::egui::{
    vec2, Button, CentralPanel, ComboBox, Context, FontId, Frame, Margin, RichText, ScrollArea,
    Slider, Stroke, TextEdit, Ui,
};
use minispot_core::{
    mask_secret, provider_defaults, provider_label, AudioQuality, ThemeMode, TrackEndBehavior,
    AI_PROVIDERS,
};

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
    check_ai: bool,
    reset_recs: bool,
    tg_request: bool,
    tg_submit: bool,
    tg_cancel: bool,
    tg_logout: bool,
    tg_check: bool,
    tg_sync: bool,
    yt_check: bool,
    yt_update: bool,
    yt_download: bool,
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
                    ui.label(
                        RichText::new(
                            "Свой api_id и api_hash получите на https://my.telegram.org → API development tools. Без них плеер работает локально (библиотека + импорт).",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
                    ui.add_space(4.0);
                    row(ui, "api_id", &palette, |ui| {
                        input(ui, &mut app.settings.api_id, "например 1234567", &palette, 260.0);
                    });
                    row(ui, "api_hash", &palette, |ui| {
                        input(ui, &mut app.settings.api_hash, "32 hex-символа", &palette, 420.0);
                    });
                    row(ui, "Основной канал", &palette, |ui| {
                        input(ui, &mut app.settings.channel, "@music или t.me/...", &palette, 420.0);
                    });
                    row(ui, "Интервал, сек", &palette, |ui| {
                        input(ui, &mut app.settings.interval_sec, "900", &palette, 140.0);
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Дополнительные каналы/чаты")
                            .font(theme::bold(12.5))
                            .color(palette.text),
                    );
                    let mut remove_channel: Option<usize> = None;
                    for (index, channel) in app.settings.channels.clone().iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(channel).size(12.5).color(palette.muted));
                            if button(ui, "Удалить", false, &palette) {
                                remove_channel = Some(index);
                            }
                        });
                    }
                    if let Some(index) = remove_channel {
                        app.settings.channels.remove(index);
                    }
                    ui.horizontal(|ui| {
                        input(
                            ui,
                            &mut app.settings.new_channel,
                            "@channel или https://t.me/...",
                            &palette,
                            360.0,
                        );
                        if button(ui, "Добавить канал", false, &palette) {
                            let value = app.settings.new_channel.trim().to_string();
                            if !value.is_empty()
                                && !app.settings.channels.iter().any(|c| c == &value)
                                && app.settings.channel.trim() != value
                            {
                                app.settings.channels.push(value);
                            }
                            app.settings.new_channel.clear();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Вход в Telegram (аккаунт, не бот)")
                            .font(theme::bold(12.5))
                            .color(palette.text),
                    );
                    row(ui, "Телефон", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.tg_phone,
                            "+79991234567",
                            &palette,
                            260.0,
                        );
                    });
                    row(ui, "Код из Telegram", &palette, |ui| {
                        input(ui, &mut app.settings.tg_code, "12345", &palette, 140.0);
                    });
                    row(ui, "Пароль 2FA", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.tg_password,
                            "если включён в аккаунте",
                            &palette,
                            260.0,
                        );
                    });
                    let busy = app.telegram.busy();
                    let waiting = app.telegram.waiting_code;
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if !busy && button(ui, "Запросить код", false, &palette) {
                            pending.tg_request = true;
                        }
                        if !busy && waiting && button(ui, "Войти", true, &palette) {
                            pending.tg_submit = true;
                        }
                        if busy && button(ui, "Отмена", false, &palette) {
                            pending.tg_cancel = true;
                        }
                        if !busy && button(ui, "Проверить соединение", false, &palette) {
                            pending.tg_check = true;
                        }
                        if !busy && button(ui, "Синхронизировать сейчас", true, &palette) {
                            pending.tg_sync = true;
                        }
                        if !busy && button(ui, "Выйти", false, &palette) {
                            pending.tg_logout = true;
                        }
                    });
                    if let Some(kind) = app.telegram.current_kind() {
                        let stage = if kind == crate::telegram_ui::JobKind::Login && waiting {
                            " — ожидаю код из Telegram"
                        } else {
                            ""
                        };
                        ui.label(
                            RichText::new(format!("Выполняется: {}{stage}", kind.label()))
                                .size(12.5)
                                .color(palette.accent),
                        );
                    }
                    if let Some((message, is_error)) = &app.telegram.status {
                        let color = if *is_error {
                            palette.danger
                        } else {
                            palette.accent
                        };
                        ui.label(RichText::new(message).size(12.5).color(color));
                    }
                    if !app.telegram.log.is_empty() {
                        let lines: Vec<&String> = app.telegram.log.iter().rev().take(6).collect();
                        Frame::none()
                            .fill(palette.bg)
                            .rounding(7.0)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .inner_margin(Margin::symmetric(8.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for line in lines.into_iter().rev() {
                                    ui.label(
                                        RichText::new(line).size(11.0).color(palette.muted),
                                    );
                                }
                            });
                    }
                    ui.label(
                        RichText::new(
                            "Сессия хранится в файле с правами 600 в папке данных пользователя; api_hash и сессия не покидают ваш компьютер. «Синхронизировать сейчас» запускает sync в фоне.",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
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
                    row(ui, "yt-dlp", &palette, |ui| {
                        let status = if app.ai.yt_checking {
                            "проверяю…".to_string()
                        } else if app.ai.yt_updating {
                            "обновляю…".to_string()
                        } else {
                            match &app.ai.yt_version {
                                Some(Ok(version)) => format!("версия {version}"),
                                Some(Err(err)) => format!("не найден: {err}"),
                                None => "версия не проверена".to_string(),
                            }
                        };
                        ui.label(RichText::new(status).size(12.5).color(palette.muted));
                        if button(ui, "Проверить", false, &palette) {
                            pending.yt_check = true;
                        }
                        if button(ui, "Обновить yt-dlp", false, &palette) {
                            pending.yt_update = true;
                        }
                        if button(ui, "Скачать yt-dlp", false, &palette) {
                            pending.yt_download = true;
                        }
                    });
                    if let Some(result) = &app.ai.yt_update_result {
                        row(ui, "Обновление", &palette, |ui| {
                            let (text, color) = match result {
                                Ok(message) => (message.clone(), palette.accent),
                                Err(err) => (err.clone(), palette.danger),
                            };
                            ui.label(RichText::new(text).size(12.5).color(color));
                        });
                    }
                    if let Some(result) = &app.ai.yt_download_result {
                        row(ui, "Загрузка", &palette, |ui| {
                            let (text, color) = match result {
                                Ok(path) => (format!("сохранён: {path}"), palette.accent),
                                Err(err) => (err.clone(), palette.danger),
                            };
                            ui.label(RichText::new(text).size(12.5).color(color));
                        });
                    }
                    ui.label(
                        RichText::new(
                            "yt-dlp и JS-рантайм Deno не входят в сборку. Кнопка «Скачать yt-dlp» загружает официальные бинарники с GitHub в папку данных пользователя (data_dir/bin) только по вашему нажатию. Deno нужен YouTube для стабильного скачивания и быстрого онлайн-запуска (без него часть треков падает с HTTP 403).",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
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
                    row(ui, "Лимит кэша стримов, МБ", &palette, |ui| {
                        input(ui, &mut app.settings.cache_limit_mb, "2048", &palette, 120.0);
                        ui.label(
                            RichText::new("LRU-кэш онлайн-прослушивания (cache/)")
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
                    row(ui, "Провайдер", &palette, |ui| {
                        let mut provider = app.settings.ai_provider.clone();
                        ComboBox::from_id_salt("settings-ai-provider")
                            .selected_text(provider_label(&provider))
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                for (id, label, _, _) in AI_PROVIDERS {
                                    ui.selectable_value(&mut provider, (*id).to_string(), *label);
                                }
                            });
                        if provider != app.settings.ai_provider {
                            app.settings.ai_provider = provider.clone();
                            let (base_url, model) = provider_defaults(&provider);
                            app.settings.ai_base_url = base_url.to_string();
                            app.settings.ai_model = model.to_string();
                        }
                    });
                    row(ui, "Base URL", &palette, |ui| {
                        let (default_url, _) = provider_defaults(&app.settings.ai_provider);
                        input(
                            ui,
                            &mut app.settings.ai_base_url,
                            if default_url.is_empty() {
                                "https://example.com/v1"
                            } else {
                                default_url
                            },
                            &palette,
                            420.0,
                        );
                    });
                    let env_name = if app.settings.ai_api_key_env.trim().is_empty() {
                        minispot_core::DEFAULT_AI_KEY_ENV.to_string()
                    } else {
                        app.settings.ai_api_key_env.trim().to_string()
                    };
                    let env_key_set = std::env::var(&env_name)
                        .map(|v| !v.trim().is_empty())
                        .unwrap_or(false);
                    let draft_key = app.settings.ai_api_key.trim().to_string();
                    let key_state = if !draft_key.is_empty() {
                        format!("ключ задан: {}", mask_secret(&draft_key))
                    } else if env_key_set {
                        format!("ключ задан через env {env_name}")
                    } else if app.settings.ai_provider == "ollama" {
                        "ключ не требуется (Ollama)".to_string()
                    } else {
                        "ключ не задан".to_string()
                    };
                    row(ui, "API-ключ", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ai_api_key,
                            "ключ (хранится только в локальном config.toml)",
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Ключ (статус)", &palette, |ui| {
                        ui.label(RichText::new(key_state).size(12.5).color(palette.muted));
                    });
                    row(ui, "Переменная окружения", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.ai_api_key_env,
                            minispot_core::DEFAULT_AI_KEY_ENV,
                            &palette,
                            260.0,
                        );
                        ui.label(
                            RichText::new("env имеет приоритет над ключом из config.toml")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    });
                    row(ui, "Модель", &palette, |ui| {
                        let (_, default_model) = provider_defaults(&app.settings.ai_provider);
                        input(
                            ui,
                            &mut app.settings.ai_model,
                            if default_model.is_empty() {
                                "имя модели"
                            } else {
                                default_model
                            },
                            &palette,
                            420.0,
                        );
                    });
                    row(ui, "Функции", &palette, |ui| {
                        ui.checkbox(&mut app.settings.ai_categorize_enabled, "Категоризация включена");
                        ui.checkbox(&mut app.settings.ai_search_enabled, "ИИ-поиск включён");
                    });
                    row(ui, "Проверка", &palette, |ui| {
                        let checking = app.ai.checking;
                        let label = if checking { "Проверяю…" } else { "Проверить соединение" };
                        if ui
                            .add_enabled(!checking, Button::new(RichText::new(label).color(palette.text).size(13.0)).fill(palette.bg).stroke(Stroke::new(1.0_f32, palette.border)).rounding(8.0).min_size(vec2(0.0, 32.0)))
                            .clicked()
                        {
                            pending.check_ai = true;
                        }
                        if let Some(result) = &app.ai.check_result {
                            let (text, color) = match result {
                                Ok(message) => (message.clone(), palette.accent),
                                Err(message) => (message.clone(), palette.danger),
                            };
                            ui.label(RichText::new(text).size(12.5).color(color));
                        }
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

                // ----- Recommendations ------------------------------------
                section(ui, "Рекомендации", &palette, |ui| {
                    row(ui, "Рекомендации", &palette, |ui| {
                        ui.checkbox(&mut app.settings.recs_enabled, "Включить раздел «Рекомендации»");
                    });
                    row(ui, "Внешние кандидаты", &palette, |ui| {
                        ui.checkbox(
                            &mut app.settings.recs_external_enabled,
                            "Искать новое на YouTube через yt-dlp (нужна сеть)",
                        );
                    });
                    row(ui, "Обновлять, часов", &palette, |ui| {
                        input(
                            ui,
                            &mut app.settings.recs_refresh_hours,
                            "6",
                            &palette,
                            100.0,
                        );
                        ui.label(
                            RichText::new("кэш cache/recs.json (1–24 ч)")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    });
                    row(ui, "Сброс", &palette, |ui| {
                        if button(ui, "Сбросить рекомендации", false, &palette) {
                            pending.reset_recs = true;
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Наружу не отправляются история и лайки: внешние запросы — только анонимный поиск yt-dlp по артисту/жанру.",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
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
    if pending.check_ai {
        app.check_ai_connection();
    }
    if pending.yt_check {
        if let Err(err) = app.save_telegram_draft() {
            app.notice(err, true);
        }
        app.check_ytdlp_version();
    }
    if pending.yt_update {
        if let Err(err) = app.save_telegram_draft() {
            app.notice(err, true);
        }
        app.update_ytdlp();
    }
    if pending.yt_download {
        app.download_ytdlp();
    }
    if pending.reset_recs {
        app.reset_recommendations();
    }
    if pending.tg_cancel {
        app.telegram.cancel();
    }
    if pending.tg_request {
        match app.save_telegram_draft() {
            Ok(()) => {
                let phone = app.settings.tg_phone.clone();
                let config_path = app.config_path.clone();
                let library = app.library.root().to_path_buf();
                if let Err(err) = app
                    .telegram
                    .request_login_code(&config_path, &library, &phone)
                {
                    app.notice(err, true);
                }
            }
            Err(err) => app.notice(err, true),
        }
    }
    if pending.tg_submit {
        let code = app.settings.tg_code.clone();
        let password = app.settings.tg_password.clone();
        if let Err(err) = app.telegram.submit_login_code(&code, &password) {
            app.notice(err, true);
        }
    }
    if pending.tg_logout {
        let paths = app.config.resolve_paths(&app.config_dir);
        match std::fs::remove_file(&paths.session_path) {
            Ok(()) => app.notice("Сессия Telegram удалена (выход выполнен)", false),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                app.notice("Сессия Telegram не найдена — вы уже вышли", false)
            }
            Err(err) => app.notice(format!("Не удалось удалить сессию: {err}"), true),
        }
    }
    if pending.tg_check || pending.tg_sync {
        match app.save_telegram_draft() {
            Ok(()) => {
                let config_path = app.config_path.clone();
                let library = app.library.root().to_path_buf();
                let result = if pending.tg_check {
                    app.telegram.start_check(&config_path, &library)
                } else {
                    app.telegram.start_sync(&config_path, &library)
                };
                if let Err(err) = result {
                    app.notice(err, true);
                }
            }
            Err(err) => app.notice(err, true),
        }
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
