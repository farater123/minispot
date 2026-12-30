//! "Рекомендации" screen: local shelves built from the user's own signals and
//! online YouTube shelves (anonymous search queries via yt-dlp, cached for
//! 6–12 h in `cache/recs.json`).

use eframe::egui::{
    pos2, vec2, Button, CentralPanel, Context, CursorIcon, FontId, Frame, Margin, Rect, RichText,
    ScrollArea, Sense, Spinner, Stroke, Ui,
};

use crate::ai_state::resolved_from_rec_candidate;
use crate::app::{Action, App, View};
use crate::icons::Icon;
use crate::theme::{self, Palette};
use crate::ui::{self, Row};
use minispot_core::{format_duration, RecCandidate, Shelf};

fn panel(app: &App) -> Frame {
    Frame::none().fill(app.palette.bg).inner_margin(Margin {
        left: 24.0,
        right: 24.0,
        top: 18.0,
        bottom: 10.0,
    })
}

fn message_box(ui: &mut Ui, text: &str, color: eframe::egui::Color32, palette: &Palette) {
    Frame::none()
        .fill(palette.card)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, color))
        .inner_margin(Margin::symmetric(12.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(13.0).color(palette.text));
        });
}

fn relative_age(now: i64, ts: i64) -> String {
    let secs = now.saturating_sub(ts);
    if ts <= 0 {
        "ещё не обновлялось".to_string()
    } else if secs < 60 {
        "только что".to_string()
    } else if secs < 3600 {
        format!("{} мин назад", secs / 60)
    } else if secs < 86_400 {
        format!("{} ч назад", secs / 3600)
    } else {
        format!("{} дн назад", secs / 86_400)
    }
}

/// A local-library shelf card. The whole row is clickable and starts playback
/// from this shelf; action buttons inside the row do not trigger the row.
fn local_card(
    ui: &mut Ui,
    app: &mut App,
    actions: &mut Vec<Action>,
    shelf_ids: &[String],
    index: usize,
    row: &Row,
    palette: &Palette,
) {
    let height = 58.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row_id = ui.make_persistent_id(("recs-local-row", &row.id));
    let response = ui
        .interact(rect, row_id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.contains_pointer();
    let row_rect = rect.shrink2(vec2(0.0, 1.0));
    if hovered {
        ui.painter().rect_filled(row_rect, 8.0, palette.hover);
    } else {
        ui.painter().rect_filled(row_rect, 8.0, palette.card);
    }

    let mut x = rect.left() + 10.0;
    let cover_rect = Rect::from_center_size(pos2(x + 20.0, rect.center().y), vec2(40.0, 40.0));
    x += 40.0 + 12.0;
    let actions_w = 2.0 * 32.0 + 8.0;
    let actions_x = rect.right() - 10.0 - actions_w;
    let title_rect = Rect::from_min_size(
        pos2(x, rect.top() + 11.0),
        vec2((actions_x - x - 8.0).max(60.0), 20.0),
    );
    let artist_rect = Rect::from_min_size(
        pos2(x, rect.top() + 31.0),
        vec2((actions_x - x - 8.0).max(60.0), 18.0),
    );

    let cover_key = format!("s:{}", row.id);
    let tex = app.covers.thumb(cover_key, row.cover_path.clone());
    ui::rounded_image(ui, cover_rect, tex, 6.0);

    let painter = ui.painter_at(rect);
    ui::text_left(
        &painter,
        title_rect,
        &row.title,
        theme::bold(14.0),
        palette.text,
    );
    let mut subtitle = row.artist.clone();
    if row.duration > 0 {
        subtitle.push_str(&format!(" · {}", format_duration(row.duration)));
    }
    ui::text_left(
        &painter,
        artist_rect,
        &subtitle,
        FontId::proportional(12.0),
        palette.muted,
    );

    let btn_y = rect.center().y;
    let like_rect = Rect::from_center_size(pos2(actions_x + 16.0, btn_y), vec2(32.0, 32.0));
    let queue_rect = Rect::from_center_size(pos2(actions_x + 48.0, btn_y), vec2(32.0, 32.0));
    let like_clicked = ui::icon_button(
        ui,
        like_rect,
        ("recs-like", &row.id),
        if row.liked {
            Icon::HeartFilled
        } else {
            Icon::Heart
        },
        if row.liked {
            palette.accent
        } else {
            palette.muted
        },
        palette,
        if row.liked {
            "Убрать из избранного"
        } else {
            "В избранное"
        },
        false,
    )
    .clicked();
    if like_clicked {
        actions.push(Action::ToggleLike(row.id.clone()));
    }
    let queue_clicked = ui::icon_button(
        ui,
        queue_rect,
        ("recs-queue", &row.id),
        Icon::Plus,
        palette.muted,
        palette,
        "Добавить в очередь",
        false,
    )
    .clicked();
    if queue_clicked {
        actions.push(Action::Enqueue(row.id.clone()));
    }

    let ids = shelf_ids.to_vec();
    let id = row.id.clone();
    let actions_ref = &mut *actions;
    response.context_menu(|ui| {
        if ui.button("Играть").clicked() {
            actions_ref.push(Action::PlayList {
                ids: ids.clone(),
                start: index,
            });
            ui.close_menu();
        }
        if ui.button("Сыграть следующим").clicked() {
            actions_ref.push(Action::PlayNext(id.clone()));
            ui.close_menu();
        }
        if ui.button("Добавить в очередь").clicked() {
            actions_ref.push(Action::Enqueue(id.clone()));
            ui.close_menu();
        }
        if ui.button("В избранное / убрать").clicked() {
            actions_ref.push(Action::ToggleLike(id.clone()));
            ui.close_menu();
        }
        if ui.button("Добавить в плейлист…").clicked() {
            actions_ref.push(Action::OpenAddToPlaylist(id.clone()));
            ui.close_menu();
        }
    });

    if response.clicked() && !like_clicked && !queue_clicked {
        actions.push(Action::PlayList {
            ids: shelf_ids.to_vec(),
            start: index,
        });
    }
}

/// An online YouTube candidate card. Clicking the row streams the track;
/// the download button enqueues it into the import queue.
fn external_card(ui: &mut Ui, app: &mut App, candidate: &RecCandidate, palette: &Palette) {
    let height = 58.0;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row_id = ui.make_persistent_id(("recs-ext-row", &candidate.url));
    let response = ui
        .interact(rect, row_id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.contains_pointer();
    let row_rect = rect.shrink2(vec2(0.0, 1.0));
    if hovered {
        ui.painter().rect_filled(row_rect, 8.0, palette.hover);
    } else {
        ui.painter().rect_filled(row_rect, 8.0, palette.card);
    }

    let mut x = rect.left() + 10.0;
    let cover_rect = Rect::from_center_size(pos2(x + 20.0, rect.center().y), vec2(40.0, 40.0));
    x += 40.0 + 12.0;
    let download_w = 92.0;
    let actions_x = rect.right() - 10.0 - download_w;
    let title_rect = Rect::from_min_size(
        pos2(x, rect.top() + 11.0),
        vec2((actions_x - x - 8.0).max(60.0), 20.0),
    );
    let artist_rect = Rect::from_min_size(
        pos2(x, rect.top() + 31.0),
        vec2((actions_x - x - 8.0).max(60.0), 18.0),
    );

    let cover_key = format!("r:{}", candidate.url);
    let tex = app
        .covers
        .thumb_remote(cover_key, candidate.thumbnail_url.clone());
    ui::rounded_image(ui, cover_rect, tex, 6.0);

    let painter = ui.painter_at(rect);
    ui::text_left(
        &painter,
        title_rect,
        &candidate.title,
        theme::bold(14.0),
        palette.text,
    );
    let mut subtitle = candidate.artist.clone();
    if subtitle.is_empty() {
        subtitle = "YouTube".to_string();
    }
    if candidate.duration > 0 {
        subtitle.push_str(&format!(" · {}", format_duration(candidate.duration)));
    }
    ui::text_left(
        &painter,
        artist_rect,
        &subtitle,
        FontId::proportional(12.0),
        palette.muted,
    );

    let download_rect = Rect::from_center_size(
        pos2(actions_x + download_w / 2.0, rect.center().y),
        vec2(84.0, 30.0),
    );
    let download = ui
        .put(
            download_rect,
            Button::new(RichText::new("Скачать").color(palette.text).size(12.0))
                .fill(palette.bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(7.0),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let clicked_download = download.clicked();

    let mut menu_play = false;
    let mut menu_download = false;
    response.context_menu(|ui| {
        if ui.button("Играть").clicked() {
            menu_play = true;
            ui.close_menu();
        }
        if ui.button("Скачать").clicked() {
            menu_download = true;
            ui.close_menu();
        }
    });

    if clicked_download || menu_download {
        let resolved = resolved_from_rec_candidate(candidate);
        app.enqueue_resolved(&resolved, &[true], None);
        app.notice(
            "Скачивание добавлено в очередь импорта (экран «Импорт»)",
            false,
        );
    } else if (response.clicked() && !clicked_download) || menu_play {
        app.play_online(
            candidate.title.clone(),
            candidate.artist.clone(),
            candidate.duration,
            candidate.url.clone(),
        );
    }
}

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    if !app.ai.recs_initialized {
        app.refresh_recommendations(false);
    }
    let palette = app.palette;
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Рекомендации")
                    .font(theme::bold(26.0))
                    .color(palette.text),
            );
            ui.with_layout(
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    if app.ai.recs_loading {
                        if ui
                            .add(
                                Button::new(RichText::new("Отмена").color(palette.text).size(13.0))
                                    .fill(palette.card)
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .rounding(8.0)
                                    .min_size(vec2(0.0, 32.0)),
                            )
                            .clicked()
                        {
                            app.cancel_recommendations();
                        }
                    } else if ui
                        .add(
                            Button::new(RichText::new("Обновить").color(palette.text).size(13.0))
                                .fill(palette.card)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .rounding(8.0)
                                .min_size(vec2(0.0, 32.0)),
                        )
                        .clicked()
                    {
                        app.refresh_recommendations(true);
                    }
                },
            );
        });
        let now = minispot_core::unix_now();
        let age = relative_age(now, app.ai.recs_generated_at);
        ui.label(
            RichText::new(format!(
                "Полки строятся локально из вашей истории, лайков, плейлистов и ИИ-категорий; наружу уходят только анонимные поисковые запросы к YouTube через yt-dlp · обновлено: {age}"
            ))
            .size(12.5)
            .color(palette.muted),
        );
        ui.add_space(8.0);

        if !app.config.recommendations.enabled {
            message_box(
                ui,
                "Рекомендации выключены. Включите их в Настройках → Рекомендации.",
                palette.border,
                &palette,
            );
            return;
        }

        if app.ai.recs_loading {
            ui.horizontal(|ui| {
                ui.add(Spinner::new().size(16.0));
                let (done, total) = app.ai.recs_progress;
                let query = if app.ai.recs_progress_title.is_empty() {
                    "Готовлю запросы…".to_string()
                } else {
                    format!("Ищу на YouTube: {}", app.ai.recs_progress_title)
                };
                ui.label(
                    RichText::new(format!("{query} ({done}/{total})"))
                        .size(13.0)
                        .color(palette.text),
                );
            });
            if app.ai.recs_progress.1 > 0 {
                let fraction =
                    app.ai.recs_progress.0 as f32 / app.ai.recs_progress.1 as f32;
                ui.add(
                    eframe::egui::ProgressBar::new(fraction)
                        .desired_width(ui.available_width().min(420.0))
                        .show_percentage(),
                );
            }
            ui.add_space(6.0);
        }

        if app.ai.recs_offline {
            message_box(
                ui,
                app.ai
                    .recs_offline_note
                    .as_deref()
                    .unwrap_or("Офлайн: показаны сохранённые рекомендации"),
                palette.border,
                &palette,
            );
            ui.add_space(6.0);
        }
        if let Some(error) = app.ai.recs_error.clone() {
            message_box(
                ui,
                &format!("Онлайн-рекомендации недоступны (офлайн или yt-dlp не найден): {error}"),
                palette.danger,
                &palette,
            );
            ui.add_space(6.0);
        }

        let shelves: Vec<Shelf> = app.ai.recs_shelves.clone();
        let has_external = shelves.iter().any(|s| s.external);
        ScrollArea::vertical()
            .id_salt("recommendations-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if shelves.is_empty() {
                    if !app.ai.recs_loading {
                        message_box(
                            ui,
                            "Пока не из чего строить полки: послушайте несколько треков, поставьте лайки или добавьте плейлисты — и нажмите «Обновить».",
                            palette.border,
                            &palette,
                        );
                    }
                    return;
                }
                for shelf in &shelves {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&shelf.title)
                                .font(theme::bold(16.0))
                                .color(palette.text),
                        );
                        if shelf.external {
                            ui.label(
                                RichText::new("· YouTube")
                                    .size(12.0)
                                    .color(palette.muted),
                            );
                        }
                    });
                    if shelf.external {
                        if shelf.candidates.is_empty() {
                            ui.label(
                                RichText::new("Нет подходящих новых кандидатов по этому запросу")
                                    .size(12.5)
                                    .color(palette.muted),
                            );
                        }
                        for candidate in &shelf.candidates {
                            external_card(ui, app, candidate, &palette);
                        }
                    } else {
                        let mut rows: Vec<(usize, Row)> = Vec::new();
                        for (index, id) in shelf.track_ids.iter().enumerate() {
                            if let Some(track) = app.library.track(id) {
                                rows.push((
                                    index,
                                    Row::from_track(track, &app.library, &app.user),
                                ));
                            }
                        }
                        for (index, row) in &rows {
                            local_card(
                                ui,
                                app,
                                actions,
                                &shelf.track_ids,
                                *index,
                                row,
                                &palette,
                            );
                        }
                    }
                }
                if !has_external && !app.ai.recs_loading {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Онлайн-рекомендации выключены (Настройки → Рекомендации) — показаны только полки из библиотеки",
                        )
                        .size(12.0)
                        .color(palette.muted),
                    );
                }
                ui.add_space(4.0);
                if ui
                    .add(
                        Button::new(
                            RichText::new("Открыть Настройки → Рекомендации")
                                .color(palette.text)
                                .size(12.5),
                        )
                        .fill(palette.card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(8.0)
                        .min_size(vec2(0.0, 30.0)),
                    )
                    .clicked()
                {
                    actions.push(Action::SetView(View::Settings));
                }
            });
    });
}
