//! "Искать в YouTube" screen: direct yt-dlp search on the internet with
//! online playback (cached in `cache/streams/`) or saving to the library.

use eframe::egui::{
    pos2, vec2, Button, CentralPanel, Context, CursorIcon, FontId, Frame, Margin, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use minispot_core::Candidate;

use crate::ai_state::resolved_from_candidate;
use crate::app::{Action, App};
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
            let response = ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(RichText::new(hint).size(13.0).color(palette.muted))
                    .text_color(palette.text)
                    .font(FontId::proportional(13.0))
                    .desired_width(ui.available_width()),
            );
            response.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter))
        })
        .inner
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

fn small_button(ui: &mut Ui, label: &str, primary: bool, palette: &Palette) -> bool {
    let button = if primary {
        Button::new(
            RichText::new(label)
                .color(palette.on_accent)
                .font(theme::bold(12.0)),
        )
        .fill(palette.accent)
        .stroke(Stroke::NONE)
    } else {
        Button::new(RichText::new(label).color(palette.text).size(12.0))
            .fill(palette.bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
    };
    ui.add(button.rounding(7.0).min_size(vec2(0.0, 28.0)))
        .clicked()
}

fn candidate_card(ui: &mut Ui, app: &mut App, candidate: &Candidate, palette: &Palette) {
    let height = 58.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let row_id = ui.make_persistent_id(("yt-search-row", &candidate.title, &candidate.url));
    let response = ui
        .interact(rect, row_id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let row_rect = rect.shrink2(vec2(0.0, 1.0));
    if response.contains_pointer() {
        ui.painter().rect_filled(row_rect, 8.0, palette.hover);
    } else {
        ui.painter().rect_filled(row_rect, 8.0, palette.card);
    }

    let download_w = 84.0;
    let download_rect = Rect::from_min_size(
        pos2(rect.right() - 10.0 - download_w, rect.center().y - 15.0),
        vec2(download_w, 30.0),
    );
    let text_w = (download_rect.left() - rect.left() - 16.0).max(80.0);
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
        &format!("{} · YouTube{duration}", candidate.artist),
        FontId::proportional(12.0),
        palette.muted,
    );

    let download_clicked = ui
        .put(
            download_rect,
            Button::new(RichText::new("Скачать").color(palette.text).size(12.0))
                .fill(palette.bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(7.0),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked();

    let mut menu_play = false;
    let mut menu_download = false;
    response.context_menu(|ui| {
        if ui.button("Играть онлайн").clicked() {
            menu_play = true;
            ui.close_menu();
        }
        if ui.button("Скачать").clicked() {
            menu_download = true;
            ui.close_menu();
        }
    });

    if download_clicked || menu_download {
        let resolved = resolved_from_candidate(candidate);
        app.enqueue_resolved(&resolved, &[true], None);
        app.notice(
            "Скачивание добавлено в очередь импорта (экран «Импорт»)",
            false,
        );
    } else if (response.clicked() && !response.double_clicked()) || menu_play {
        let url = candidate.url.clone().unwrap_or_default();
        app.play_online(
            candidate.title.clone(),
            candidate.artist.clone(),
            candidate.duration,
            url,
        );
    }
}

pub fn show(app: &mut App, ctx: &Context, _actions: &mut Vec<Action>) {
    let palette = app.palette;
    if app.ai.yt_version.is_none() && !app.ai.yt_checking {
        app.check_ytdlp_version();
    }
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        ui.label(
            RichText::new("Искать в YouTube")
                .font(theme::bold(26.0))
                .color(palette.text),
        );
        ui.label(
            RichText::new(
                "Прямой поиск в интернете через yt-dlp (библиотека не используется). Трек можно слушать онлайн — он кэшируется в cache/ — или скачать в библиотеку",
            )
            .size(13.0)
            .color(palette.muted),
        );
        ui.add_space(6.0);

        // yt-dlp status row.
        ui.horizontal(|ui| {
            let version_text = if app.ai.yt_checking {
                "yt-dlp: проверяю…".to_string()
            } else if app.ai.yt_updating {
                "yt-dlp: обновляю…".to_string()
            } else {
                match &app.ai.yt_version {
                    Some(Ok(version)) => format!("yt-dlp: {version}"),
                    Some(Err(err)) => format!("yt-dlp недоступен: {err}"),
                    None => "yt-dlp: неизвестно".to_string(),
                }
            };
            ui.label(RichText::new(version_text).size(12.5).color(palette.muted));
            if small_button(ui, "Проверить", false, &palette) {
                app.check_ytdlp_version();
            }
            if small_button(ui, "Обновить yt-dlp", false, &palette) {
                app.update_ytdlp();
            }
            if small_button(ui, "Скачать yt-dlp", false, &palette) {
                app.download_ytdlp();
            }
        });
        if let Some(result) = &app.ai.yt_update_result {
            let (text, color) = match result {
                Ok(message) => (format!("Обновление: {message}"), palette.accent),
                Err(err) => (format!("Обновление не удалось: {err}"), palette.danger),
            };
            ui.label(RichText::new(text).size(12.0).color(color));
        }
        if app.ai.yt_downloading {
            ui.label(
                RichText::new("Скачиваю yt-dlp с GitHub…")
                    .size(12.0)
                    .color(palette.muted),
            );
        }
        if let Some(result) = &app.ai.yt_download_result {
            let (text, color) = match result {
                Ok(path) => (format!("yt-dlp сохранён: {path}"), palette.accent),
                Err(err) => (format!("Не удалось скачать yt-dlp: {err}"), palette.danger),
            };
            ui.label(RichText::new(text).size(12.0).color(color));
        }
        ui.add_space(8.0);

        let mut submit = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 140.0).max(200.0);
            submit = text_field(
                ui,
                &mut app.ai.yt_query,
                "Исполнитель, трек или запрос: «Aphex Twin Windowlicker»",
                &palette,
                width,
            );
            let busy = app.ai.yt_loading;
            let clicked = ui
                .add_enabled(
                    !busy && !app.ai.yt_query.trim().is_empty(),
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
            app.start_yt_search();
        }
        ui.add_space(8.0);

        if app.ai.yt_loading {
            ui.label(
                RichText::new("Ищу на YouTube через yt-dlp…")
                    .size(13.0)
                    .color(palette.muted),
            );
        }
        if let Some(error) = app.ai.yt_error.clone() {
            message_box(ui, &error, palette.danger, &palette);
            ui.add_space(6.0);
        }
        if let Some(note) = app.ai.yt_note.clone() {
            ui.label(RichText::new(note).size(13.0).color(palette.muted));
            ui.add_space(6.0);
        }

        ScrollArea::vertical()
            .id_salt("youtube-search-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let results = app.ai.yt_results.clone();
                if results.is_empty() && !app.ai.yt_loading && app.ai.yt_error.is_none() {
                    message_box(
                        ui,
                        "Введите запрос и нажмите «Найти» — результаты придут напрямую из YouTube. Онлайн-прослушивание начнётся после первых ~256 КБ, файл кэшируется в cache/streams/.",
                        palette.border,
                        &palette,
                    );
                }
                for candidate in &results {
                    candidate_card(ui, app, candidate, &palette);
                }
            });
    });
}
