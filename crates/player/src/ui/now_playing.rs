//! Full-window "now playing" view with large cover art.

use eframe::egui::epaint::Mesh;
use eframe::egui::{
    pos2, vec2, CentralPanel, Color32, Context, FontId, Frame, Margin, Rect, Shape, Stroke,
};
use minispot_core::{RepeatMode, ThemeMode};

use crate::app::{Action, App};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui;

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    CentralPanel::default()
        .frame(
            Frame::none()
                .fill(palette.bg)
                .inner_margin(Margin::same(24.0)),
        )
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_backdrop(ui.painter(), full, &palette);

            // Header row.
            let header_h = 40.0;
            let header_rect = Rect::from_min_size(full.min, vec2(full.width(), header_h));
            let collapse_rect = Rect::from_center_size(
                pos2(header_rect.left() + 18.0, header_rect.center().y),
                vec2(36.0, 36.0),
            );
            if ui::icon_button(
                ui,
                collapse_rect,
                "np-collapse",
                Icon::Collapse,
                palette.muted,
                &palette,
                "Свернуть (Esc)",
                false,
            )
            .clicked()
            {
                actions.push(Action::ToggleFullscreen);
            }
            ui::text_center(
                &ui.painter_at(header_rect),
                header_rect,
                "СЕЙЧАС ИГРАЕТ",
                FontId::proportional(11.0),
                palette.muted,
            );
            let theme_rect = Rect::from_center_size(
                pos2(header_rect.right() - 18.0, header_rect.center().y),
                vec2(36.0, 36.0),
            );
            let (theme_icon, theme_tip) = match app.user.theme {
                ThemeMode::Dark => (Icon::Moon, "Светлая тема"),
                ThemeMode::Light => (Icon::Sun, "Тёмная тема"),
                ThemeMode::System => (Icon::Moon, "Переключить тему"),
            };
            if ui::icon_button(
                ui,
                theme_rect,
                "np-theme",
                theme_icon,
                palette.muted,
                &palette,
                theme_tip,
                false,
            )
            .clicked()
            {
                actions.push(Action::ToggleTheme);
            }

            // Content layout.
            let content_top = full.top() + header_h + 8.0;
            let avail_h = (full.bottom() - content_top).max(120.0);
            let track = app.current_track().cloned();
            let has_album = track.as_ref().and_then(|t| t.display_album()).is_some();
            let non_cover = 258.0 + if has_album { 20.0 } else { 0.0 };
            let cover_size = (full.width() - 80.0)
                .min(460.0)
                .min((avail_h - non_cover).max(120.0))
                .max(120.0);
            let block_h = cover_size + non_cover;
            let mut y = content_top + ((avail_h - block_h) * 0.5).max(0.0);
            let cx = full.center().x;

            // Cover.
            let cover_rect = Rect::from_center_size(
                pos2(cx, y + cover_size * 0.5),
                vec2(cover_size, cover_size),
            );
            if let Some(track) = &track {
                let key = format!("big:{}", track.id);
                let cover_path = app.library.cover_path(track);
                let tex = app.covers.big(key, cover_path);
                paint_cover(ui, cover_rect, tex, &palette, 14.0);
            } else {
                let tex = app.covers.fallback();
                paint_cover(ui, cover_rect, tex, &palette, 14.0);
            }
            y += cover_size + 22.0;

            // Title / artist / album.
            let (title, artist, album) = match &track {
                Some(t) => (
                    t.display_title().to_string(),
                    t.display_artist().to_string(),
                    t.display_album().map(str::to_string),
                ),
                None => (
                    "Ничего не играет".to_string(),
                    "Выберите трек в библиотеке".to_string(),
                    None,
                ),
            };
            let title_rect = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), 36.0));
            ui::text_center(
                &ui.painter_at(title_rect),
                title_rect,
                &title,
                theme::bold(24.0),
                if track.is_some() {
                    palette.text
                } else {
                    palette.muted
                },
            );
            y += 36.0;
            let artist_rect = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), 22.0));
            ui::text_center(
                &ui.painter_at(artist_rect),
                artist_rect,
                &artist,
                FontId::proportional(15.0),
                palette.muted,
            );
            y += 22.0;
            if let Some(album) = album.as_deref() {
                let album_rect =
                    Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), 20.0));
                ui::text_center(
                    &ui.painter_at(album_rect),
                    album_rect,
                    album,
                    FontId::proportional(13.0),
                    palette.muted,
                );
                y += 20.0;
            }
            y += 20.0;

            // Progress bar.
            let bar_w = full.width().min(520.0);
            let progress_rect = Rect::from_min_size(pos2(cx - bar_w * 0.5, y), vec2(bar_w, 38.0));
            ui::progress_bar(
                ui,
                progress_rect,
                app,
                actions,
                "np-progress",
                palette.accent,
                true,
            );
            y += 38.0 + 8.0;

            // Transport controls.
            let cy = y + 32.0;
            let small = 44.0;
            let play_r = 28.0;
            let gap = 16.0;
            let total = small * 4.0 + play_r * 2.0 + gap * 4.0;
            let mut x = cx - total * 0.5;

            let shuffle_rect =
                Rect::from_center_size(pos2(x + small * 0.5, cy), vec2(small, small));
            if ui::icon_button(
                ui,
                shuffle_rect,
                "np-shuffle",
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
            x += small + gap;

            let prev_rect = Rect::from_center_size(pos2(x + small * 0.5, cy), vec2(small, small));
            if ui::icon_button(
                ui,
                prev_rect,
                "np-prev",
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
            x += small + gap;

            let playing = app.engine.is_playing();
            if ui::play_pause_button(
                ui,
                pos2(x + play_r, cy),
                play_r,
                playing,
                &palette,
                "np-play",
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
            x += play_r * 2.0 + gap;

            let next_rect = Rect::from_center_size(pos2(x + small * 0.5, cy), vec2(small, small));
            if ui::icon_button(
                ui,
                next_rect,
                "np-next",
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
            x += small + gap;

            let repeat_rect = Rect::from_center_size(pos2(x + small * 0.5, cy), vec2(small, small));
            let (repeat_icon, repeat_tip) = match app.queue.repeat {
                RepeatMode::Off => (Icon::Repeat, "Повтор выключен"),
                RepeatMode::All => (Icon::Repeat, "Повтор: все треки"),
                RepeatMode::One => (Icon::RepeatOne, "Повтор: один трек"),
            };
            if ui::icon_button(
                ui,
                repeat_rect,
                "np-repeat",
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
            y += play_r * 2.0 + 10.0;

            // Bottom row: like on the left, volume on the right.
            let row_rect = Rect::from_min_size(pos2(cx - bar_w * 0.5, y), vec2(bar_w, 36.0));
            if let Some(track) = &track {
                let liked = app.user.is_liked(&track.id);
                let like_rect = Rect::from_center_size(
                    pos2(row_rect.left() + 18.0, row_rect.center().y),
                    vec2(36.0, 36.0),
                );
                if ui::icon_button(
                    ui,
                    like_rect,
                    "np-like",
                    if liked {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    if liked { palette.accent } else { palette.muted },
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
                if liked {
                    icons::paint(
                        &ui.painter_at(like_rect),
                        like_rect.center(),
                        18.0,
                        Icon::HeartFilled,
                        palette.accent,
                        2.0,
                    );
                }
                let add_rect = Rect::from_center_size(
                    pos2(like_rect.right() + 8.0, row_rect.center().y),
                    vec2(36.0, 36.0),
                );
                if ui::icon_button(
                    ui,
                    add_rect,
                    "np-addto",
                    Icon::Playlist,
                    palette.muted,
                    &palette,
                    "Добавить в плейлист",
                    false,
                )
                .clicked()
                {
                    actions.push(Action::OpenAddToPlaylist(track.id.clone()));
                }
            }
            let vol_w = 170.0_f32.min((bar_w * 0.45).max(110.0));
            let vol_rect =
                Rect::from_min_max(pos2(row_rect.right() - vol_w, row_rect.top()), row_rect.max);
            ui::volume_control(ui, vol_rect, app, actions, "np");
        });
}

fn paint_cover(
    ui: &mut eframe::egui::Ui,
    rect: Rect,
    texture: &eframe::egui::TextureHandle,
    palette: &Palette,
    rounding: f32,
) {
    let shadow = rect.translate(vec2(0.0, 8.0)).expand(6.0);
    ui.painter_at(rect.expand(24.0)).rect_filled(
        shadow,
        rounding + 6.0,
        Color32::from_black_alpha(if palette.dark { 110 } else { 50 }),
    );
    ui::rounded_image(ui, rect, texture, rounding);
}

fn paint_backdrop(painter: &eframe::egui::Painter, rect: Rect, palette: &Palette) {
    let strength = if palette.dark { 0.20 } else { 0.12 };
    let top = Palette::mix(palette.bg, palette.accent, strength);
    let mid = Palette::mix(palette.bg, palette.accent, strength * 0.35);
    let bottom = palette.bg;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(pos2(rect.left(), rect.center().y), mid);
    mesh.colored_vertex(pos2(rect.right(), rect.center().y), mid);
    mesh.add_triangle(0, 1, 4);
    mesh.add_triangle(1, 5, 4);
    mesh.add_triangle(4, 5, 2);
    mesh.add_triangle(5, 3, 2);
    painter.add(Shape::mesh(mesh));
    // Subtle vignette lines at the very top/bottom.
    let line = Stroke::new(1.0_f32, palette.border);
    painter.hline(rect.x_range(), rect.top(), line);
    painter.hline(rect.x_range(), rect.bottom(), line);
}
