//! "Рекомендации" screen: local shelves built from the user's own signals and
//! optional external YouTube candidates via yt-dlp.

use eframe::egui::{
    vec2, Button, CentralPanel, Context, Frame, Margin, RichText, ScrollArea, Stroke, Ui,
};

use crate::ai_state::resolved_from_candidate;
use crate::app::{Action, App, View};
use crate::theme::{self, Palette};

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

fn local_card(
    ui: &mut Ui,
    app: &App,
    actions: &mut Vec<Action>,
    track_id: &str,
    palette: &Palette,
) {
    let Some(track) = app.library.track(track_id) else {
        return;
    };
    Frame::none()
        .fill(palette.card)
        .rounding(9.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(track.display_title())
                            .font(theme::bold(13.5))
                            .color(palette.text),
                    );
                    let duration = if track.duration > 0 {
                        format!(" · {}", minispot_core::format_duration(track.duration))
                    } else {
                        String::new()
                    };
                    ui.label(
                        RichText::new(format!("{}{}", track.display_artist(), duration))
                            .size(12.0)
                            .color(palette.muted),
                    );
                });
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add(
                                Button::new(
                                    RichText::new("Играть")
                                        .color(palette.on_accent)
                                        .font(theme::bold(12.0)),
                                )
                                .fill(palette.accent)
                                .stroke(Stroke::NONE)
                                .rounding(7.0)
                                .min_size(vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            actions.push(Action::PlayList {
                                ids: vec![track_id.to_string()],
                                start: 0,
                            });
                        }
                        if ui
                            .add(
                                Button::new(
                                    RichText::new("В очередь").color(palette.text).size(12.0),
                                )
                                .fill(palette.bg)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .rounding(7.0)
                                .min_size(vec2(0.0, 28.0)),
                            )
                            .clicked()
                        {
                            actions.push(Action::Enqueue(track_id.to_string()));
                        }
                    },
                );
            });
        });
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
                    if ui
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
        ui.label(
            RichText::new(
                "Полки строятся локально из вашей истории, лайков, плейлистов и ИИ-категорий; наружу уходят только анонимные поисковые запросы к YouTube через yt-dlp",
            )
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

        if let Some(error) = app.ai.recs_error.clone() {
            message_box(
                ui,
                &format!("Внешние кандидаты недоступны (офлайн или yt-dlp не найден): {error}"),
                palette.danger,
                &palette,
            );
            ui.add_space(6.0);
        }

        ScrollArea::vertical()
            .id_salt("recommendations-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                let shelves = app.ai.recs_shelves.clone();
                let has_external = shelves.iter().any(|s| s.external);
                if shelves.is_empty() {
                    message_box(
                        ui,
                        "Пока не из чего строить полки: послушайте несколько треков, поставьте лайки или добавьте плейлисты — и нажмите «Обновить».",
                        palette.border,
                        &palette,
                    );
                    return;
                }
                for shelf in &shelves {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&shelf.title)
                            .font(theme::bold(16.0))
                            .color(palette.text),
                    );
                    if shelf.external {
                        if app.ai.recs_external_loading {
                            ui.label(
                                RichText::new("Ищу новое на YouTube через yt-dlp…")
                                    .size(13.0)
                                    .color(palette.muted),
                            );
                        }
                        let external = app.ai.recs_external.clone();
                        if external.is_empty() && !app.ai.recs_external_loading {
                            ui.label(
                                RichText::new(
                                    "Внешних кандидатов нет — проверьте соединение и путь к yt-dlp в настройках",
                                )
                                .size(12.5)
                                .color(palette.muted),
                            );
                        }
                        for candidate in &external {
                            Frame::none()
                                .fill(palette.card)
                                .rounding(9.0)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .inner_margin(Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&candidate.title)
                                                    .font(theme::bold(13.5))
                                                    .color(palette.text),
                                            );
                                            let duration = if candidate.duration > 0 {
                                                format!(
                                                    " · {}",
                                                    minispot_core::format_duration(candidate.duration)
                                                )
                                            } else {
                                                String::new()
                                            };
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} · YouTube{duration}",
                                                    candidate.artist
                                                ))
                                                .size(12.0)
                                                .color(palette.muted),
                                            );
                                        });
                                        ui.with_layout(
                                            eframe::egui::Layout::right_to_left(
                                                eframe::egui::Align::Center,
                                            ),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                if ui
                                                    .add(
                                                        Button::new(
                                                            RichText::new("Скачать")
                                                                .color(palette.text)
                                                                .size(12.0),
                                                        )
                                                        .fill(palette.bg)
                                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                                        .rounding(7.0)
                                                        .min_size(vec2(0.0, 28.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    let resolved = resolved_from_candidate(candidate);
                                                    app.enqueue_resolved(&resolved, &[true], None);
                                                    app.notice(
                                                        "Скачивание добавлено в очередь импорта (экран «Импорт»)",
                                                        false,
                                                    );
                                                }
                                                let url = candidate.url.clone().unwrap_or_default();
                                                if ui
                                                    .add(
                                                        Button::new(
                                                            RichText::new("Играть онлайн")
                                                                .color(palette.on_accent)
                                                                .font(theme::bold(12.0)),
                                                        )
                                                        .fill(palette.accent)
                                                        .stroke(Stroke::NONE)
                                                        .rounding(7.0)
                                                        .min_size(vec2(0.0, 28.0)),
                                                    )
                                                    .clicked()
                                                {
                                                    app.play_online(
                                                        candidate.title.clone(),
                                                        candidate.artist.clone(),
                                                        candidate.duration,
                                                        url,
                                                    );
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    } else {
                        for id in &shelf.track_ids {
                            local_card(ui, app, actions, id, &palette);
                        }
                    }
                }
                if !has_external {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Внешние кандидаты выключены (Настройки → Рекомендации) — показаны только полки из библиотеки",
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
