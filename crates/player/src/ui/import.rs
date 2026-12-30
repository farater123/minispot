//! "Импорт" and "Импорт библиотеки" screens.

use eframe::egui::{
    self, vec2, Align, Button, CentralPanel, ComboBox, Context, FontId, Frame, Margin, RichText,
    ScrollArea, Stroke, TextEdit, Ui,
};
use minispot_core::ManifestEntry;

use crate::app::{Action, App, View};
use crate::imports::{spawn_library_preview, spawn_resolve_url, JobStatus, LibrarySource};
use crate::theme::{self, Palette};
use crate::ui;

fn panel(app: &App) -> Frame {
    Frame::none().fill(app.palette.bg).inner_margin(Margin {
        left: 24.0,
        right: 24.0,
        top: 18.0,
        bottom: 10.0,
    })
}

fn heading(ui: &mut Ui, title: &str, subtitle: &str, palette: &Palette) {
    ui.label(
        RichText::new(title)
            .font(theme::bold(26.0))
            .color(palette.text),
    );
    ui.label(RichText::new(subtitle).size(13.0).color(palette.muted));
    ui.add_space(10.0);
}

fn text_field(ui: &mut Ui, value: &mut String, hint: &str, palette: &Palette, width: f32) {
    let frame = Frame::none()
        .fill(palette.input_bg)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10.0, 8.0));
    frame.show(ui, |ui| {
        ui.set_width((width - 22.0).max(80.0));
        ui.add(
            TextEdit::singleline(value)
                .frame(false)
                .hint_text(RichText::new(hint).size(13.0).color(palette.muted))
                .text_color(palette.text)
                .font(FontId::proportional(13.0))
                .desired_width(ui.available_width())
                .vertical_align(Align::Center),
        );
    });
}

fn error_box(ui: &mut Ui, text: &str, palette: &Palette) {
    Frame::none()
        .fill(palette.accent_soft(24))
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, palette.danger))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(13.0).color(palette.danger));
        });
}

fn warning_box(ui: &mut Ui, text: &str, palette: &Palette) {
    Frame::none()
        .fill(palette.card)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, palette.accent))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(13.0).color(palette.text));
        });
}

fn progress_bar(ui: &mut Ui, fraction: f32, palette: &Palette) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 8.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, palette.track);
    let filled_w = width * fraction.clamp(0.0, 1.0);
    if filled_w > 0.0 {
        let filled = egui::Rect::from_min_size(rect.min, vec2(filled_w, rect.height()));
        ui.painter().rect_filled(filled, 4.0, palette.accent);
    }
}

fn job_status_text(status: &JobStatus) -> (String, bool) {
    match status {
        JobStatus::Pending => ("в очереди".to_string(), false),
        JobStatus::Running(percent) => (format!("скачивается… {percent}%"), false),
        JobStatus::Done => ("готово".to_string(), false),
        JobStatus::Skipped(reason) => (reason.clone(), false),
        JobStatus::Failed(err) => (format!("ошибка: {err}"), true),
    }
}

fn queue_section(ui: &mut Ui, app: &App, palette: &Palette) {
    let jobs = &app.import.jobs;
    if jobs.is_empty() {
        return;
    }
    ui.add_space(14.0);
    let done = jobs
        .iter()
        .filter(|j| !matches!(j.status, JobStatus::Pending | JobStatus::Running(_)))
        .count();
    let total = jobs.len();
    let running = app.import.queue_running;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if running {
                format!("Очередь импорта: {done} из {total}")
            } else {
                format!("Очередь импорта: завершено ({done} из {total})")
            })
            .font(theme::bold(15.0))
            .color(palette.text),
        );
    });
    progress_bar(ui, done as f32 / total.max(1) as f32, palette);
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("import-queue")
        .max_height(240.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for job in jobs {
                let (status_text, is_error) = job_status_text(&job.status);
                ui.horizontal(|ui| {
                    let color = if is_error {
                        palette.danger
                    } else {
                        palette.muted
                    };
                    ui.label(
                        RichText::new(format!("{} — {}", job.artist, job.title))
                            .size(13.0)
                            .color(palette.text),
                    );
                    ui.label(RichText::new(status_text).size(12.0).color(color));
                });
                if let JobStatus::Running(percent) = job.status {
                    progress_bar(ui, percent as f32 / 100.0, palette);
                }
            }
        });
}

fn tab_bar(ui: &mut Ui, app: &mut App, actions: &mut Vec<Action>, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (label, view) in [
            ("Ссылка", View::Import),
            ("Импорт библиотеки", View::ImportLibrary),
        ] {
            let active = app.view == view;
            let button = Button::new(RichText::new(label).size(13.0).color(if active {
                palette.on_accent
            } else {
                palette.text
            }))
            .fill(if active { palette.accent } else { palette.card })
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(8.0)
            .min_size(vec2(0.0, 30.0));
            if ui.add(button).clicked() && !active {
                actions.push(Action::SetView(view));
            }
        }
    });
    ui.add_space(8.0);
}

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        heading(
            ui,
            "Импорт по ссылке",
            "YouTube / YouTube Music, SoundCloud, VK, Яндекс.Музыка, Spotify — аудио скачивается через yt-dlp",
            &palette,
        );
        tab_bar(ui, app, actions, &palette);
        link_tab(ui, app, &palette);
    });
}

pub fn show_library(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        heading(
            ui,
            "Импорт библиотеки",
            "Перенос треков и плейлистов из Spotify, YouTube Music, SoundCloud, ВК и Яндекс.Музыки",
            &palette,
        );
        tab_bar(ui, app, actions, &palette);
        library_tab(ui, app, &palette);
    });
}

fn link_tab(ui: &mut Ui, app: &mut App, palette: &Palette) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 160.0).max(200.0);
        text_field(
            ui,
            &mut app.import.url_input,
            "https://… ссылка на трек, плейлист или альбом",
            palette,
            width,
        );
        let busy = app.import.resolving;
        let label = if busy {
            "Загрузка…"
        } else {
            "Проверить"
        };
        let clicked = ui
            .add_enabled(
                !busy && !app.import.url_input.trim().is_empty(),
                Button::new(
                    RichText::new(label)
                        .color(palette.on_accent)
                        .font(theme::bold(13.0)),
                )
                .fill(palette.accent)
                .stroke(Stroke::NONE)
                .rounding(8.0)
                .min_size(vec2(120.0, 34.0)),
            )
            .clicked();
        if clicked {
            let url = app.import.url_input.trim().to_string();
            app.import.resolving = true;
            app.import.resolve_error = None;
            app.import.resolved = None;
            let config = minispot_importers::ImporterConfig::from_import_config(&app.config.import);
            spawn_resolve_url(url, config, app.import_tx.clone(), app.ctx.clone());
        }
    });
    ui.add_space(8.0);

    if let Some(error) = app.import.resolve_error.clone() {
        error_box(ui, &error, palette);
        ui.add_space(8.0);
    }

    let resolved = app.import.resolved.clone();
    if let Some(resolved) = resolved {
        let is_collection = resolved.is_collection();
        let leaves: Vec<_> = if is_collection {
            resolved.entries.clone()
        } else {
            vec![resolved.clone()]
        };
        if app.import.selected.len() != leaves.len() {
            app.import.selected = vec![true; leaves.len()];
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} — {}",
                    resolved.display_artist(),
                    resolved.title
                ))
                .font(theme::bold(16.0))
                .color(palette.text),
            );
            ui.label(
                RichText::new(format!("· {} трек(ов)", leaves.len()))
                    .size(13.0)
                    .color(palette.muted),
            );
        });
        if resolved.is_match() {
            ui.add_space(4.0);
            warning_box(
                ui,
                "Spotify не отдаёт аудио: треки будут найдены и скачаны с YouTube по запросу «исполнитель — название» (match). Качество и версия могут отличаться от оригинала.",
                palette,
            );
        }
        if is_collection {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui::secondary_button(ui, "Выбрать все", palette).clicked() {
                    app.import.selected.iter_mut().for_each(|s| *s = true);
                }
                if ui::secondary_button(ui, "Снять все", palette).clicked() {
                    app.import.selected.iter_mut().for_each(|s| *s = false);
                }
            });
        }
        ui.add_space(6.0);
        ScrollArea::vertical()
            .id_salt("import-preview")
            .max_height(300.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, leaf) in leaves.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if let Some(selected) = app.import.selected.get_mut(index) {
                            ui.checkbox(selected, "");
                        }
                        let marker = if leaf.is_match() { " [match]" } else { "" };
                        let duration = if leaf.duration > 0 {
                            format!(" · {}", minispot_core::format_duration(leaf.duration))
                        } else {
                            String::new()
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} — {}{}{}",
                                leaf.display_artist(),
                                leaf.title,
                                duration,
                                marker
                            ))
                            .size(13.0)
                            .color(palette.text),
                        );
                    });
                }
            });
        ui.add_space(8.0);
        let selected_count = app.import.selected.iter().filter(|s| **s).count();
        let label = format!("Скачать выбранные ({selected_count})");
        if ui
            .add_enabled(
                selected_count > 0,
                Button::new(
                    RichText::new(label)
                        .color(palette.on_accent)
                        .font(theme::bold(13.0)),
                )
                .fill(palette.accent)
                .stroke(Stroke::NONE)
                .rounding(8.0)
                .min_size(vec2(0.0, 34.0)),
            )
            .clicked()
        {
            let selected = app.import.selected.clone();
            app.enqueue_resolved(&resolved, &selected, None);
        }
    } else if !app.import.resolving && app.import.resolve_error.is_none() {
        ui.add_space(6.0);
        warning_box(
            ui,
            "Вставьте ссылку и нажмите «Проверить». Плейлисты и альбомы показываются списком с чекбоксами. Аудио скачивается через yt-dlp; путь к нему задаётся в Настройках → Импорт.",
            palette,
        );
    }

    queue_section(ui, app, palette);
}

fn library_tab(ui: &mut Ui, app: &mut App, palette: &Palette) {
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("library-source")
            .selected_text(app.import.lib_source.label())
            .width(210.0)
            .show_ui(ui, |ui| {
                for source in LibrarySource::ALL {
                    ui.selectable_value(&mut app.import.lib_source, source, source.label());
                }
            });
        let width = (ui.available_width() - 160.0).max(200.0);
        let hint = app.import.lib_source.hint().to_string();
        text_field(ui, &mut app.import.lib_input, &hint, palette, width);
        let busy = app.import.lib_resolving;
        let label = if busy {
            "Загрузка…"
        } else {
            "Проверить"
        };
        let clicked = ui
            .add_enabled(
                !busy && !app.import.lib_input.trim().is_empty(),
                Button::new(
                    RichText::new(label)
                        .color(palette.on_accent)
                        .font(theme::bold(13.0)),
                )
                .fill(palette.accent)
                .stroke(Stroke::NONE)
                .rounding(8.0)
                .min_size(vec2(120.0, 34.0)),
            )
            .clicked();
        if clicked {
            let source = app.import.lib_source;
            let input = app.import.lib_input.trim().to_string();
            let playlist = app.import.lib_playlist.trim().to_string();
            app.import.lib_resolving = true;
            app.import.lib_error = None;
            app.import.lib_preview.clear();
            app.import.lib_selected.clear();
            let config = minispot_importers::ImporterConfig::from_import_config(&app.config.import);
            spawn_library_preview(
                source,
                input,
                playlist,
                config,
                app.config_dir.clone(),
                app.import_tx.clone(),
                app.ctx.clone(),
            );
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Плейлист:").size(13.0).color(palette.muted));
        let width = (ui.available_width() - 20.0).max(160.0);
        text_field(
            ui,
            &mut app.import.lib_playlist,
            "необязательно: имя плейлиста для импортируемых треков",
            palette,
            width,
        );
    });
    ui.add_space(8.0);

    if let Some(error) = app.import.lib_error.clone() {
        error_box(ui, &error, palette);
        ui.add_space(8.0);
    }

    if !app.import.lib_preview.is_empty() {
        let source_is_spotify = app.import.lib_source.is_spotify();
        if app.import.lib_selected.len() != app.import.lib_preview.len() {
            app.import.lib_selected = vec![true; app.import.lib_preview.len()];
        }
        ui.label(
            RichText::new(format!(
                "{} · {} трек(ов)",
                app.import.lib_preview_title,
                app.import.lib_preview.len()
            ))
            .font(theme::bold(16.0))
            .color(palette.text),
        );
        if source_is_spotify {
            ui.add_space(4.0);
            warning_box(
                ui,
                "Аудио со Spotify не скачивается: каждый трек ищется на YouTube через yt-dlp (match). Проверьте список перед импортом.",
                palette,
            );
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui::secondary_button(ui, "Выбрать все", palette).clicked() {
                app.import.lib_selected.iter_mut().for_each(|s| *s = true);
            }
            if ui::secondary_button(ui, "Снять все", palette).clicked() {
                app.import.lib_selected.iter_mut().for_each(|s| *s = false);
            }
        });
        ui.add_space(6.0);
        ScrollArea::vertical()
            .id_salt("library-preview")
            .max_height(300.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, entry) in app.import.lib_preview.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if let Some(selected) = app.import.lib_selected.get_mut(index) {
                            ui.checkbox(selected, "");
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} — {}",
                                if entry.artist.trim().is_empty() {
                                    "Неизвестный исполнитель"
                                } else {
                                    entry.artist.trim()
                                },
                                entry.title.trim()
                            ))
                            .size(13.0)
                            .color(palette.text),
                        );
                        if let Some(playlist) = entry.playlist_name() {
                            ui.label(
                                RichText::new(format!("· {playlist}"))
                                    .size(12.0)
                                    .color(palette.muted),
                            );
                        }
                    });
                }
            });
        ui.add_space(8.0);
        let selected_count = app.import.lib_selected.iter().filter(|s| **s).count();
        ui.horizontal(|ui| {
            let all_label = format!("Импортировать всё ({})", app.import.lib_preview.len());
            if ui
                .add(
                    Button::new(
                        RichText::new(all_label)
                            .color(palette.on_accent)
                            .font(theme::bold(13.0)),
                    )
                    .fill(palette.accent)
                    .stroke(Stroke::NONE)
                    .rounding(8.0)
                    .min_size(vec2(0.0, 34.0)),
                )
                .clicked()
            {
                let entries: Vec<ManifestEntry> = app.import.lib_preview.clone();
                let selected = vec![true; entries.len()];
                app.enqueue_manifest(&entries, &selected);
            }
            let sel_label = format!("Выбрать ({selected_count})");
            if ui
                .add_enabled(
                    selected_count > 0,
                    Button::new(RichText::new(sel_label).color(palette.text).size(13.0))
                        .fill(palette.card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(8.0)
                        .min_size(vec2(0.0, 34.0)),
                )
                .clicked()
            {
                let entries: Vec<ManifestEntry> = app.import.lib_preview.clone();
                let selected = app.import.lib_selected.clone();
                app.enqueue_manifest(&entries, &selected);
            }
        });
    } else if !app.import.lib_resolving && app.import.lib_error.is_none() {
        ui.add_space(6.0);
        warning_box(
            ui,
            "Выберите источник, укажите путь к файлу (Exportify CSV или import_manifest.json) либо вставьте ссылку на плейлист/альбом и нажмите «Проверить». Затем нажмите «Импортировать всё» или отметьте нужные треки и нажмите «Выбрать».",
            palette,
        );
    }

    queue_section(ui, app, palette);
}
