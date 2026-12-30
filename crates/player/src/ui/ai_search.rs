//! "ИИ-поиск" screen: the LLM expands the request into YouTube queries and
//! yt-dlp searches the internet directly (the local library is not used).

use eframe::egui::{
    pos2, vec2, Button, CentralPanel, Context, CursorIcon, FontId, Frame, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use minispot_core::{Candidate, CandidateSource};

use crate::ai_state::resolved_from_candidate;
use crate::app::{Action, App, View};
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

fn text_field(ui: &mut Ui, value: &mut String, hint: &str, palette: &Palette, width: f32) -> bool {
    let frame = Frame::none()
        .fill(palette.input_bg)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10.0, 8.0));
    frame
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(80.0));
            ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(RichText::new(hint).size(13.0).color(palette.muted))
                    .text_color(palette.text)
                    .font(FontId::proportional(13.0))
                    .desired_width(ui.available_width()),
            )
            .lost_focus_and_submit()
        })
        .inner
}

trait SubmitExt {
    fn lost_focus_and_submit(self) -> bool;
}

impl SubmitExt for eframe::egui::Response {
    fn lost_focus_and_submit(self) -> bool {
        self.lost_focus() && self.ctx.input(|i| i.key_pressed(eframe::egui::Key::Enter))
    }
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

fn source_label(candidate: &Candidate) -> &'static str {
    match candidate.source {
        CandidateSource::Local => "в библиотеке",
        CandidateSource::Ai => "выбрано ИИ",
        CandidateSource::Youtube => "YouTube",
    }
}

fn candidate_card(
    ui: &mut Ui,
    app: &mut App,
    actions: &mut Vec<Action>,
    candidate: &Candidate,
    palette: &Palette,
) {
    let height = 58.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let row_id = ui.make_persistent_id(("ai-search-row", &candidate.title, &candidate.url));
    let response = ui
        .interact(rect, row_id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let row_rect = rect.shrink2(vec2(0.0, 1.0));
    if response.contains_pointer() {
        ui.painter().rect_filled(row_rect, 8.0, palette.hover);
    } else {
        ui.painter().rect_filled(row_rect, 8.0, palette.card);
    }

    let is_youtube = matches!(candidate.source, CandidateSource::Youtube);
    let more_w = 160.0;
    let download_w = if is_youtube { 84.0 } else { 0.0 };
    let mut x = rect.right() - 10.0;
    let more_rect =
        Rect::from_min_size(pos2(x - more_w, rect.center().y - 15.0), vec2(more_w, 30.0));
    x -= more_w + 8.0;
    let download_rect = Rect::from_min_size(
        pos2(x - download_w, rect.center().y - 15.0),
        vec2(download_w, 30.0),
    );
    if is_youtube {
        x -= download_w + 8.0;
    }
    let text_w = (x - rect.left() - 16.0).max(80.0);
    let title_rect = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.top() + 10.0),
        vec2(text_w, 20.0),
    );
    let artist_rect = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.top() + 30.0),
        vec2(text_w, 18.0),
    );

    let painter = ui.painter_at(rect);
    ui::text_left(
        &painter,
        title_rect,
        &candidate.title,
        theme::bold(14.0),
        palette.text,
    );
    let duration = if candidate.duration > 0 {
        format!(" · {}", minispot_core::format_duration(candidate.duration))
    } else {
        String::new()
    };
    ui::text_left(
        &painter,
        artist_rect,
        &format!(
            "{} · {}{}",
            candidate.artist,
            source_label(candidate),
            duration
        ),
        FontId::proportional(12.0),
        palette.muted,
    );

    let more_clicked = ui
        .put(
            more_rect,
            Button::new(
                RichText::new("Это не то, искать дальше")
                    .color(palette.text)
                    .size(12.0),
            )
            .fill(palette.bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(7.0),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked();
    let download_clicked = if is_youtube {
        ui.put(
            download_rect,
            Button::new(RichText::new("Скачать").color(palette.text).size(12.0))
                .fill(palette.bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(7.0),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
    } else {
        false
    };

    let mut menu_play = false;
    let mut menu_download = false;
    let mut menu_more = false;
    response.context_menu(|ui| {
        if ui.button("Играть").clicked() {
            menu_play = true;
            ui.close_menu();
        }
        if is_youtube && ui.button("Скачать").clicked() {
            menu_download = true;
            ui.close_menu();
        }
        if ui.button("Это не то, искать дальше").clicked() {
            menu_more = true;
            ui.close_menu();
        }
    });

    if more_clicked || menu_more {
        app.search_more();
        return;
    }
    if download_clicked || menu_download {
        if let CandidateSource::Youtube = candidate.source {
            let resolved = resolved_from_candidate(candidate);
            app.enqueue_resolved(&resolved, &[true], None);
            app.notice(
                "Скачивание добавлено в очередь импорта (экран «Импорт»)",
                false,
            );
        }
        return;
    }
    if (response.clicked() && !response.double_clicked()) || menu_play {
        match candidate.source {
            CandidateSource::Local | CandidateSource::Ai => {
                if let Some(id) = candidate.track_id.clone() {
                    actions.push(Action::PlayList {
                        ids: vec![id],
                        start: 0,
                    });
                }
            }
            CandidateSource::Youtube => {
                let url = candidate.url.clone().unwrap_or_default();
                app.play_online(
                    candidate.title.clone(),
                    candidate.artist.clone(),
                    candidate.duration,
                    url,
                );
            }
        }
    }
}

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        ui.label(
            RichText::new("ИИ-поиск")
                .font(theme::bold(26.0))
                .color(palette.text),
        );
        ui.label(
            RichText::new(
                "Ищет сразу в интернете: ИИ подбирает поисковые запросы, yt-dlp ищет на YouTube. Библиотека не используется; без ИИ-ключа работает обычный поиск YouTube",
            )
            .size(13.0)
            .color(palette.muted),
        );
        ui.add_space(10.0);

        let mut submit = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 140.0).max(200.0);
            submit = text_field(
                ui,
                &mut app.ai.search_query,
                "Опишите, что хотите найти: «грустный русский рок 90-х», «Aphex Twin ambient»…",
                &palette,
                width,
            );
            let busy = app.ai.searching;
            let clicked = ui
                .add_enabled(
                    !busy && !app.ai.search_query.trim().is_empty(),
                    Button::new(
                        RichText::new(if busy { "Ищу…" } else { "Найти" })
                            .color(palette.on_accent)
                            .font(theme::bold(13.0)),
                    )
                    .fill(palette.accent)
                    .stroke(Stroke::NONE)
                    .rounding(8.0)
                    .min_size(vec2(110.0, 34.0)),
                )
                .clicked();
            submit = submit || clicked;
        });
        if submit {
            app.start_ai_search();
        }
        ui.add_space(8.0);

        if let Some(balance) = app.ai.balance_error.clone() {
            message_box(ui, &balance, palette.danger, &palette);
            ui.add_space(4.0);
            if ui
                .add(
                    Button::new(RichText::new("Открыть Настройки → ИИ").color(palette.text).size(13.0))
                        .fill(palette.card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(8.0),
                )
                .clicked()
            {
                actions.push(Action::SetView(View::Settings));
            }
            ui.add_space(6.0);
        }
        if let Some(error) = app.ai.search_error.clone() {
            message_box(ui, &error, palette.danger, &palette);
            ui.add_space(6.0);
        }
        if let Some(note) = app.ai.search_note.clone() {
            ui.label(RichText::new(note).size(13.0).color(palette.muted));
            ui.add_space(6.0);
        }

        ScrollArea::vertical()
            .id_salt("ai-search-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if app.ai.web_loading {
                    ui.label(
                        RichText::new("Ищу на YouTube через yt-dlp…")
                            .size(13.0)
                            .color(palette.muted),
                    );
                }
                if let Some(error) = app.ai.web_error.clone() {
                    message_box(ui, &error, palette.danger, &palette);
                }
                let pool = app.ai.web_pool.clone();
                let shown = app.ai.web_shown;
                if !pool.is_empty() && shown < pool.len() {
                    ui.label(
                        RichText::new("Найдено на YouTube (скачать через yt-dlp)")
                            .font(theme::bold(15.0))
                            .color(palette.text),
                    );
                    let end = (shown + 3).min(pool.len());
                    for candidate in &pool[shown..end] {
                        candidate_card(ui, app, actions, candidate, &palette);
                    }
                    if end < pool.len()
                        && ui
                            .add(
                                Button::new(
                                    RichText::new("Показать ещё").color(palette.text).size(13.0),
                                )
                                .fill(palette.card)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .rounding(8.0)
                                .min_size(vec2(0.0, 32.0)),
                            )
                            .clicked()
                    {
                        app.search_more();
                    }
                }

                if app.ai.search_done
                    && app.ai.search_error.is_none()
                    && pool.is_empty()
                    && !app.ai.web_loading
                    && !app.ai.searching
                {
                    ui.add_space(6.0);
                    if ui
                        .add(
                            Button::new(
                                RichText::new("Нет нужного трека — уточнить запрос")
                                    .color(palette.text)
                                    .size(13.0),
                            )
                            .fill(palette.card)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(8.0)
                            .min_size(vec2(0.0, 34.0)),
                        )
                        .clicked()
                    {
                        app.ai.show_refine = true;
                    }
                }

                if app.ai.show_refine {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Уточните запрос — ИИ и yt-dlp попробуют снова")
                            .size(13.0)
                            .color(palette.muted),
                    );
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 140.0).max(200.0);
                        let refined = text_field(
                            ui,
                            &mut app.ai.refine_query,
                            "например: «Aphex Twin — Windowlicker оригинал»",
                            &palette,
                            width,
                        );
                        let clicked = ui
                            .add(
                                Button::new(
                                    RichText::new("Искать снова")
                                        .color(palette.on_accent)
                                        .font(theme::bold(13.0)),
                                )
                                .fill(palette.accent)
                                .stroke(Stroke::NONE)
                                .rounding(8.0)
                                .min_size(vec2(120.0, 34.0)),
                            )
                            .clicked();
                        if refined || clicked {
                            let query = app.ai.refine_query.trim().to_string();
                            if !query.is_empty() {
                                app.ai.search_query = query;
                                app.ai.show_refine = false;
                                app.start_ai_search();
                            }
                        }
                    });
                }
            });
    });
}
