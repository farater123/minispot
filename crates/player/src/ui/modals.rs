//! Modal dialogs: create/rename/delete playlist, add to playlist, add tracks
//! and clear history.

use std::collections::HashSet;

use eframe::egui::{
    pos2, vec2, Align, Align2, Area, Color32, Context, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Order, Rect, Response, RichText, ScrollArea, Sense, Shadow, Stroke, TextEdit, Ui,
};
use minispot_core::{track_match_score, Track};

use crate::app::sorted_tracks;
use crate::app::{Action, App, Modal};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::{self, Row};

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    if app.modal == Modal::None {
        return;
    }
    let palette = app.palette;

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        actions.push(Action::CloseModal);
    }

    // Dim + block interaction with the UI behind the dialog.
    let screen = ctx.screen_rect();
    Area::new(Id::new("minispot-modal-dim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let _ = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(150));
        });

    match app.modal.clone() {
        Modal::None => {}
        Modal::NewPlaylist { name } => {
            name_modal(app, ctx, actions, None, &name, false, &palette);
        }
        Modal::RenamePlaylist { id, name } => {
            name_modal(app, ctx, actions, Some(&id), &name, true, &palette);
        }
        Modal::DeletePlaylist { id } => {
            let name = app.playlist_name(&id).unwrap_or("").to_string();
            delete_modal(ctx, actions, &id, &name, &palette);
        }
        Modal::AddToPlaylist { track_id } => {
            add_to_playlist_modal(app, ctx, actions, &track_id, &palette);
        }
        Modal::AddTracks {
            playlist_id,
            search,
        } => {
            add_tracks_modal(app, ctx, actions, &playlist_id, &search, &palette);
        }
        Modal::ClearHistory => {
            clear_history_modal(ctx, actions, &palette);
        }
    }
}

fn modal_frame(palette: &Palette) -> Frame {
    Frame::none()
        .fill(palette.panel)
        .rounding(12.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::same(20.0))
        .shadow(Shadow {
            offset: vec2(0.0, 10.0),
            blur: 30.0,
            spread: 0.0,
            color: Color32::from_black_alpha(120),
        })
}

fn modal_window(ctx: &Context, palette: &Palette, width: f32, add_contents: impl FnOnce(&mut Ui)) {
    Area::new(Id::new("minispot-modal"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .movable(false)
        .show(ctx, |ui| {
            modal_frame(palette).show(ui, |ui| {
                ui.set_width(width);
                add_contents(ui);
            });
        });
}

fn modal_title(ui: &mut Ui, palette: &Palette, title: &str) {
    ui.label(
        RichText::new(title)
            .font(theme::bold(18.0))
            .color(palette.text),
    );
}

fn modal_text(ui: &mut Ui, palette: &Palette, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(palette.muted));
}

fn modal_input(
    ui: &mut Ui,
    id: &str,
    text: &mut String,
    hint: &str,
    palette: &Palette,
    inner_width: f32,
) -> Response {
    Frame::none()
        .fill(palette.input_bg)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(inner_width.max(80.0));
            ui.add(
                TextEdit::singleline(text)
                    .id(Id::new(id))
                    .frame(false)
                    .hint_text(RichText::new(hint).size(13.0).color(palette.muted))
                    .text_color(palette.text)
                    .font(FontId::proportional(14.0))
                    .desired_width(f32::INFINITY)
                    .vertical_align(Align::Center),
            )
        })
        .inner
}

fn button_row(ui: &mut Ui, add_buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), add_buttons);
    });
}

#[allow(clippy::too_many_arguments)]
fn name_modal(
    app: &mut App,
    ctx: &Context,
    actions: &mut Vec<Action>,
    rename_id: Option<&str>,
    initial: &str,
    is_rename: bool,
    palette: &Palette,
) {
    let width = 360.0;
    let mut name = initial.to_string();
    let mut submit = false;
    let mut cancel = false;
    let mut needs_focus = app.modal_needs_focus;
    let title = if is_rename {
        "Переименовать плейлист"
    } else {
        "Новый плейлист"
    };
    let primary_label = if is_rename {
        "Сохранить"
    } else {
        "Создать"
    };

    modal_window(ctx, palette, width, |ui| {
        modal_title(ui, palette, title);
        ui.add_space(8.0);
        modal_text(ui, palette, "Название");
        ui.add_space(4.0);
        let response = modal_input(
            ui,
            "modal-playlist-name",
            &mut name,
            "Например, «В дорогу»",
            palette,
            width - 20.0,
        );
        if needs_focus {
            response.request_focus();
            needs_focus = false;
        }
        if name.trim().is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Название не может быть пустым")
                    .size(12.0)
                    .color(palette.danger),
            );
        }
        // A single-line `TextEdit` surrenders focus when Enter is pressed, so
        // the key is only visible on the frame the field loses focus.
        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            submit = true;
        }
        ui.add_space(14.0);
        button_row(ui, |ui| {
            if ui::primary_button(ui, primary_label, palette).clicked() {
                submit = true;
            }
            if ui::secondary_button(ui, "Отмена", palette).clicked() {
                cancel = true;
            }
        });
    });

    app.modal_needs_focus = needs_focus;
    // Keep whatever the user typed if the dialog stays open.
    match &mut app.modal {
        Modal::NewPlaylist { name: stored } => *stored = name.clone(),
        Modal::RenamePlaylist { name: stored, .. } => *stored = name.clone(),
        _ => {}
    }

    if submit {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            actions.push(Action::ShowError(
                "Название плейлиста не может быть пустым".to_string(),
            ));
        } else if let Some(id) = rename_id {
            actions.push(Action::RenamePlaylist {
                id: id.to_string(),
                name: trimmed.to_string(),
            });
        } else {
            actions.push(Action::NewPlaylist(trimmed.to_string()));
        }
    } else if cancel {
        actions.push(Action::CloseModal);
    }
}

fn delete_modal(ctx: &Context, actions: &mut Vec<Action>, id: &str, name: &str, palette: &Palette) {
    let mut confirm = false;
    let mut cancel = false;
    modal_window(ctx, palette, 360.0, |ui| {
        modal_title(ui, palette, "Удалить плейлист?");
        ui.add_space(8.0);
        modal_text(
            ui,
            palette,
            &format!("Плейлист «{name}» будет удалён. Аудиофайлы останутся в библиотеке."),
        );
        ui.add_space(16.0);
        button_row(ui, |ui| {
            if ui::danger_button(ui, "Удалить", palette).clicked() {
                confirm = true;
            }
            if ui::secondary_button(ui, "Отмена", palette).clicked() {
                cancel = true;
            }
        });
    });
    if confirm {
        actions.push(Action::DeletePlaylist(id.to_string()));
    } else if cancel {
        actions.push(Action::CloseModal);
    }
}

fn clear_history_modal(ctx: &Context, actions: &mut Vec<Action>, palette: &Palette) {
    let mut confirm = false;
    let mut cancel = false;
    modal_window(ctx, palette, 360.0, |ui| {
        modal_title(ui, palette, "Очистить историю?");
        ui.add_space(8.0);
        modal_text(
            ui,
            palette,
            "Все записи о прослушивании будут удалены. Плейлисты и избранное останутся на месте.",
        );
        ui.add_space(16.0);
        button_row(ui, |ui| {
            if ui::danger_button(ui, "Очистить", palette).clicked() {
                confirm = true;
            }
            if ui::secondary_button(ui, "Отмена", palette).clicked() {
                cancel = true;
            }
        });
    });
    if confirm {
        actions.push(Action::ClearHistory);
    } else if cancel {
        actions.push(Action::CloseModal);
    }
}

fn add_to_playlist_modal(
    app: &mut App,
    ctx: &Context,
    actions: &mut Vec<Action>,
    track_id: &str,
    palette: &Palette,
) {
    let track_line = app
        .library
        .track(track_id)
        .map(|t| format!("{} — {}", t.display_title(), t.display_artist()))
        .unwrap_or_else(|| "Трек".to_string());
    let playlists: Vec<(String, String, bool)> = app
        .user
        .playlists
        .iter()
        .map(|p| {
            (
                p.id.clone(),
                p.name.clone(),
                p.tracks.iter().any(|id| id == track_id),
            )
        })
        .collect();

    let mut chosen: Option<String> = None;
    let mut new_playlist = false;
    let mut close = false;
    let width = 380.0;
    modal_window(ctx, palette, width, |ui| {
        modal_title(ui, palette, "Добавить в плейлист");
        ui.add_space(4.0);
        modal_text(ui, palette, &track_line);
        ui.add_space(10.0);
        if playlists.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "У вас пока нет плейлистов. Создайте первый — и добавьте в него этот трек.",
                )
                .size(13.0)
                .color(palette.muted),
            );
            ui.add_space(8.0);
        } else {
            ScrollArea::vertical()
                .id_salt("addto-playlists")
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (id, name, contains) in &playlists {
                        let (rect, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                        let response = ui
                            .interact(
                                rect,
                                ui.make_persistent_id(("addto-row", id)),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if response.hovered() {
                            ui.painter().rect_filled(rect, 8.0, palette.hover);
                        }
                        let painter = ui.painter_at(rect);
                        icons::paint(
                            &painter,
                            pos2(rect.left() + 18.0, rect.center().y),
                            16.0,
                            Icon::Playlist,
                            if *contains {
                                palette.accent
                            } else {
                                palette.muted
                            },
                            2.0,
                        );
                        ui::text_left(
                            &painter,
                            Rect::from_min_max(
                                pos2(rect.left() + 38.0, rect.top()),
                                pos2(rect.right() - 30.0, rect.bottom()),
                            ),
                            name,
                            FontId::proportional(14.0),
                            if *contains {
                                palette.text
                            } else {
                                palette.muted
                            },
                        );
                        if *contains {
                            icons::paint(
                                &painter,
                                pos2(rect.right() - 16.0, rect.center().y),
                                15.0,
                                Icon::Check,
                                palette.accent,
                                2.0,
                            );
                        }
                        if response.clicked() {
                            chosen = Some(id.clone());
                        }
                    }
                });
        }
        ui.add_space(12.0);
        button_row(ui, |ui| {
            if ui::secondary_button(ui, "Новый плейлист", palette).clicked() {
                new_playlist = true;
            }
            if ui::secondary_button(ui, "Закрыть", palette).clicked() {
                close = true;
            }
        });
    });

    if let Some(playlist_id) = chosen {
        actions.push(Action::AddToPlaylist {
            playlist_id,
            track_id: track_id.to_string(),
        });
    } else if new_playlist {
        actions.push(Action::OpenNewPlaylist);
    } else if close {
        actions.push(Action::CloseModal);
    }
}

fn add_tracks_modal(
    app: &mut App,
    ctx: &Context,
    actions: &mut Vec<Action>,
    playlist_id: &str,
    initial_search: &str,
    palette: &Palette,
) {
    let width = 460.0;
    let playlist_name = app
        .playlist_name(playlist_id)
        .unwrap_or("Плейлист")
        .to_string();
    let mut search = initial_search.to_string();
    let mut done = false;
    let mut needs_focus = app.modal_needs_focus;
    let playlist_total = app
        .user
        .playlist(playlist_id)
        .map(|p| p.tracks.len())
        .unwrap_or(0);
    let existing: HashSet<String> = app
        .user
        .playlist(playlist_id)
        .map(|p| p.tracks.iter().cloned().collect())
        .unwrap_or_default();

    // Snapshot filtered/sorted rows before entering the closure so `app` can
    // be borrowed mutably for cover loading while drawing.
    let query = search.trim().to_string();
    let mut tracks: Vec<&Track> = app
        .library
        .tracks()
        .iter()
        .filter(|t| !existing.contains(&t.id))
        .filter(|t| query.is_empty() || track_match_score(t, &query).is_some())
        .collect();
    tracks = sorted_tracks(tracks, app.user.sort, app.user.sort_desc);
    let rows: Vec<Row> = tracks
        .iter()
        .map(|t| Row::from_track(t, &app.library, &app.user))
        .collect();
    drop(tracks);
    let library_empty = app.library.tracks().is_empty();
    let all_added = rows.is_empty() && query.is_empty() && !library_empty;

    modal_window(ctx, palette, width, |ui| {
        modal_title(ui, palette, "Добавить треки");
        ui.add_space(4.0);
        modal_text(ui, palette, &format!("Плейлист «{playlist_name}»"));
        ui.add_space(10.0);
        let response = modal_input(
            ui,
            "modal-addtracks-search",
            &mut search,
            "Поиск по библиотеке…",
            palette,
            width - 20.0,
        );
        if needs_focus {
            response.request_focus();
            needs_focus = false;
        }
        ui.add_space(10.0);
        let list_h = 250.0;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), list_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("addtracks-list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if rows.is_empty() {
                            ui.add_space(24.0);
                            let text = if !query.is_empty() {
                                "Ничего не найдено"
                            } else if all_added {
                                "Все треки библиотеки уже в этом плейлисте"
                            } else {
                                "Библиотека пуста — сначала запустите sync"
                            };
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(text).size(13.0).color(palette.muted));
                            });
                            return;
                        }
                        for row in &rows {
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 46.0),
                                Sense::hover(),
                            );
                            let cover_rect = Rect::from_center_size(
                                pos2(rect.left() + 17.0, rect.center().y),
                                vec2(34.0, 34.0),
                            );
                            let tex = app
                                .covers
                                .thumb(format!("s:{}", row.id), row.cover_path.clone());
                            ui::rounded_image(ui, cover_rect, tex, 6.0);
                            let add_rect = Rect::from_center_size(
                                pos2(rect.right() - 17.0, rect.center().y),
                                vec2(30.0, 30.0),
                            );
                            let text_rect = Rect::from_min_max(
                                pos2(cover_rect.right() + 10.0, rect.top()),
                                pos2(add_rect.left() - 4.0, rect.bottom()),
                            );
                            let painter = ui.painter_at(rect);
                            ui::text_left(
                                &painter,
                                Rect::from_min_max(
                                    pos2(text_rect.left(), rect.top() + 6.0),
                                    pos2(text_rect.right(), rect.top() + 24.0),
                                ),
                                &row.title,
                                theme::bold(13.0),
                                palette.text,
                            );
                            ui::text_left(
                                &painter,
                                Rect::from_min_max(
                                    pos2(text_rect.left(), rect.top() + 24.0),
                                    text_rect.max,
                                ),
                                &row.artist,
                                FontId::proportional(11.5),
                                palette.muted,
                            );
                            let plus_clicked = ui::icon_button(
                                ui,
                                add_rect,
                                ("addtrack", &row.id),
                                Icon::Plus,
                                palette.accent,
                                palette,
                                "Добавить в плейлист",
                                false,
                            )
                            .clicked();
                            let row_response = ui
                                .interact(
                                    rect,
                                    ui.make_persistent_id(("addtrack-row", &row.id)),
                                    Sense::click(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if row_response.hovered() {
                                ui.painter().rect_filled(rect, 8.0, palette.hover);
                                // Repaint text above the hover background.
                                let painter = ui.painter_at(rect);
                                ui::rounded_image(ui, cover_rect, tex, 6.0);
                                ui::text_left(
                                    &painter,
                                    Rect::from_min_max(
                                        pos2(text_rect.left(), rect.top() + 6.0),
                                        pos2(text_rect.right(), rect.top() + 24.0),
                                    ),
                                    &row.title,
                                    theme::bold(13.0),
                                    palette.text,
                                );
                                ui::text_left(
                                    &painter,
                                    Rect::from_min_max(
                                        pos2(text_rect.left(), rect.top() + 24.0),
                                        text_rect.max,
                                    ),
                                    &row.artist,
                                    FontId::proportional(11.5),
                                    palette.muted,
                                );
                            }
                            if plus_clicked || (row_response.clicked() && !plus_clicked) {
                                actions.push(Action::AddToPlaylist {
                                    playlist_id: playlist_id.to_string(),
                                    track_id: row.id.clone(),
                                });
                            }
                        }
                    });
            },
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("В плейлисте: {playlist_total} треков"))
                    .size(12.0)
                    .color(palette.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::primary_button(ui, "Готово", palette).clicked() {
                    done = true;
                }
            });
        });
    });

    app.modal_needs_focus = needs_focus;
    if let Modal::AddTracks { search: stored, .. } = &mut app.modal {
        *stored = search;
    }
    if done {
        actions.push(Action::CloseModal);
    }
}
