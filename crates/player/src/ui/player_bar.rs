//! Bottom mini-player bar: track info, transport controls, progress and volume.

use eframe::egui::{
    pos2, vec2, Context, CursorIcon, Frame, Margin, Rect, Sense, Stroke, TopBottomPanel, Ui,
};
use minispot_core::RepeatMode;

use crate::app::{Action, App};
use crate::icons::Icon;
use crate::ui::{self, PLAYER_BAR_HEIGHT};

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    TopBottomPanel::bottom("player-bar")
        .exact_height(PLAYER_BAR_HEIGHT)
        .resizable(false)
        .frame(
            Frame::none()
                .fill(palette.panel)
                .inner_margin(Margin::symmetric(16.0, 0.0)),
        )
        .show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            ui.painter().hline(
                rect.x_range(),
                rect.top(),
                Stroke::new(1.0_f32, palette.border),
            );
            let total_w = rect.width();
            let right_w = 232.0_f32.min(total_w * 0.28).max(170.0);
            let left_w = 300.0_f32.min(total_w * 0.32).max(200.0);
            let center_left = rect.left() + left_w + 8.0;
            let center_right = rect.right() - right_w - 8.0;
            let center_rect = Rect::from_min_max(
                pos2(center_left, rect.top()),
                pos2(center_right.max(center_left + 120.0), rect.bottom()),
            );
            let left_rect = Rect::from_min_max(rect.min, pos2(rect.left() + left_w, rect.bottom()));
            let right_rect =
                Rect::from_min_max(pos2(center_rect.right() + 8.0, rect.top()), rect.max);

            left_section(ui, left_rect, app, actions);
            center_section(ui, center_rect, app, actions);
            right_section(ui, right_rect, app, actions);
        });
}

fn left_section(ui: &mut Ui, rect: Rect, app: &mut App, actions: &mut Vec<Action>) {
    let palette = app.palette;
    let cover_size = 56.0;
    let cover_rect = Rect::from_center_size(
        pos2(rect.left() + cover_size * 0.5, rect.center().y),
        vec2(cover_size, cover_size),
    );
    let track = app.current_track().cloned();
    let cover_key = format!("s:{}", app.current_id.as_deref().unwrap_or("none"));
    let cover_path = track.as_ref().and_then(|t| app.library.cover_path(t));
    let tex = app.covers.thumb(cover_key, cover_path);
    ui::rounded_image(ui, cover_rect, tex, 8.0);

    let cover_hit = ui
        .interact(
            cover_rect,
            ui.make_persistent_id("bar-cover"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Открыть полноэкранный режим");
    if cover_hit.clicked() {
        actions.push(Action::ToggleFullscreen);
    }

    let online = app.is_online_playing();
    let like_w = if track.is_some() {
        if online {
            112.0
        } else {
            36.0
        }
    } else {
        0.0
    };
    let text_x = cover_rect.right() + 12.0;
    let text_right = rect.right() - like_w - 4.0;
    let text_rect = Rect::from_min_max(
        pos2(text_x, rect.top()),
        pos2(text_right.max(text_x + 40.0), rect.bottom()),
    );
    let (title, artist) = match &track {
        Some(t) => {
            let artist = if app.online.buffering {
                let total = app
                    .online
                    .total
                    .map(|total| format!(" / {:.1} МБ", total as f64 / 1_048_576.0))
                    .unwrap_or_default();
                format!(
                    "Буферизация… {:.0} КБ{}",
                    app.online.bytes as f64 / 1024.0,
                    total
                )
            } else if online {
                format!("Онлайн · {}", t.display_artist())
            } else {
                t.display_artist().to_string()
            };
            (t.display_title().to_string(), artist)
        }
        None => (
            "Ничего не играет".to_string(),
            "Выберите трек в библиотеке".to_string(),
        ),
    };
    let title_color = if track.is_some() {
        palette.text
    } else {
        palette.muted
    };
    ui::text_left(
        &ui.painter_at(rect),
        Rect::from_min_max(
            pos2(text_rect.left(), text_rect.top() + 18.0),
            pos2(text_rect.right(), text_rect.top() + 38.0),
        ),
        &title,
        crate::theme::bold(14.0),
        title_color,
    );
    ui::text_left(
        &ui.painter_at(rect),
        Rect::from_min_max(
            pos2(text_rect.left(), text_rect.top() + 38.0),
            pos2(text_rect.right(), text_rect.top() + 56.0),
        ),
        &artist,
        eframe::egui::FontId::proportional(12.0),
        palette.muted,
    );

    if let Some(track) = &track {
        let like_rect =
            Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(34.0, 34.0));
        let liked = app.user.is_liked(&track.id);
        if ui::icon_button(
            ui,
            like_rect,
            "bar-like",
            if liked {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            palette.muted,
            &palette,
            if liked {
                "Убрать из избранного"
            } else {
                "В избранное"
            },
            false,
        )
        .clicked()
        {
            actions.push(Action::ToggleLike(track.id.clone()));
        }
        // Make the heart accent-coloured when liked (paint over the hover box).
        if liked {
            crate::icons::paint(
                &ui.painter_at(like_rect),
                like_rect.center(),
                18.0,
                Icon::HeartFilled,
                palette.accent,
                2.0,
            );
        }
        if online {
            let save_rect = Rect::from_center_size(
                pos2(rect.right() - 86.0, rect.center().y),
                vec2(78.0, 28.0),
            );
            if ui
                .put(
                    save_rect,
                    eframe::egui::Button::new(
                        eframe::egui::RichText::new("Сохранить")
                            .size(11.5)
                            .color(palette.text),
                    )
                    .fill(palette.bg)
                    .stroke(eframe::egui::Stroke::new(1.0_f32, palette.border))
                    .rounding(7.0),
                )
                .on_hover_text("Сохранить онлайн-трек в библиотеку")
                .clicked()
            {
                app.save_online_to_library();
            }
        }
    }
}

fn center_section(ui: &mut Ui, rect: Rect, app: &mut App, actions: &mut Vec<Action>) {
    let palette = app.palette;
    let cx = rect.center().x;

    // Transport controls.
    let cy = rect.top() + 31.0;
    let small = 34.0;
    let play_r = 20.0;
    let gap = 10.0;
    let total = small * 4.0 + play_r * 2.0 + gap * 4.0;
    let start = cx - total * 0.5;
    let mut x = start + small * 0.5;

    // Shuffle.
    let shuffle_rect = Rect::from_center_size(pos2(x, cy), vec2(small, small));
    if ui::icon_button(
        ui,
        shuffle_rect,
        "shuffle",
        Icon::Shuffle,
        palette.muted,
        &palette,
        "Перемешивание",
        app.queue.shuffle,
    )
    .clicked()
    {
        actions.push(Action::ToggleShuffle);
    }
    x += small * 0.5 + gap + small * 0.5;

    // Previous.
    let prev_rect = Rect::from_center_size(pos2(x, cy), vec2(small, small));
    if ui::icon_button(
        ui,
        prev_rect,
        "prev",
        Icon::Prev,
        palette.text,
        &palette,
        "Предыдущий трек (P)",
        false,
    )
    .clicked()
    {
        actions.push(Action::Prev);
    }
    x += small * 0.5 + gap + play_r;

    // Play / pause.
    let playing = app.engine.is_playing();
    if ui::play_pause_button(
        ui,
        pos2(x, cy),
        play_r,
        playing,
        &palette,
        "bar-play",
        if playing {
            "Пауза (Space)"
        } else {
            "Играть (Space)"
        },
    )
    .clicked()
    {
        actions.push(Action::TogglePlay);
    }
    x += play_r + gap + small * 0.5;

    // Next.
    let next_rect = Rect::from_center_size(pos2(x, cy), vec2(small, small));
    if ui::icon_button(
        ui,
        next_rect,
        "next",
        Icon::Next,
        palette.text,
        &palette,
        "Следующий трек (N)",
        false,
    )
    .clicked()
    {
        actions.push(Action::Next);
    }
    x += small * 0.5 + gap + small * 0.5;

    // Repeat.
    let repeat_rect = Rect::from_center_size(pos2(x, cy), vec2(small, small));
    let (repeat_icon, repeat_tip) = match app.queue.repeat {
        RepeatMode::Off => (Icon::Repeat, "Повтор выключен"),
        RepeatMode::All => (Icon::Repeat, "Повтор: все треки"),
        RepeatMode::One => (Icon::RepeatOne, "Повтор: один трек"),
    };
    if ui::icon_button(
        ui,
        repeat_rect,
        "repeat",
        repeat_icon,
        palette.muted,
        &palette,
        repeat_tip,
        app.queue.repeat != RepeatMode::Off,
    )
    .clicked()
    {
        actions.push(Action::CycleRepeat);
    }

    // Progress bar.
    let progress_rect = Rect::from_min_max(
        pos2(rect.left(), rect.top() + 50.0),
        pos2(rect.right(), rect.bottom() - 8.0),
    );
    ui::progress_bar(
        ui,
        progress_rect,
        app,
        actions,
        "bar-progress",
        palette.accent,
        false,
    );
}

fn right_section(ui: &mut Ui, rect: Rect, app: &mut App, actions: &mut Vec<Action>) {
    let palette = app.palette;
    let cy = rect.center().y;
    let btn = 34.0;

    // Queue button (rightmost).
    let queue_rect = Rect::from_center_size(pos2(rect.right() - btn * 0.5, cy), vec2(btn, btn));
    if ui::icon_button(
        ui,
        queue_rect,
        "toggle-queue",
        Icon::Queue,
        palette.muted,
        &palette,
        "Очередь",
        app.show_queue,
    )
    .clicked()
    {
        actions.push(Action::ToggleQueue);
    }

    // Fullscreen button.
    let full_rect = Rect::from_center_size(
        pos2(queue_rect.left() - 6.0 - btn * 0.5, cy),
        vec2(btn, btn),
    );
    if ui::icon_button(
        ui,
        full_rect,
        "toggle-full",
        Icon::Expand,
        palette.muted,
        &palette,
        "Полноэкранный вид",
        app.now_playing_full,
    )
    .clicked()
    {
        actions.push(Action::ToggleFullscreen);
    }

    // Volume icon + slider.
    let vol_right = full_rect.left() - 8.0;
    let vol_left = rect.left().max(full_rect.left() - 12.0 - 132.0);
    let vol_rect = Rect::from_min_max(pos2(vol_left, cy - 16.0), pos2(vol_right, cy + 16.0));
    if vol_rect.width() >= 70.0 {
        ui::volume_control(ui, vol_rect, app, actions, "bar");
    }
}
