//! Central content area: library, favourites, history and playlists.

use std::sync::Arc;

use eframe::egui::{
    pos2, vec2, Align, ComboBox, Context, CursorIcon, FontId, Frame, Key, Layout, Margin, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder,
};
use minispot_core::SortKey;

use crate::app::{Action, App, View};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use crate::ui::{self, Row};

/// Payload carried while reordering a playlist with drag-and-drop.
#[derive(Debug, Clone)]
struct DragTrack {
    playlist_id: String,
    from: usize,
}

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    let view = app.view.clone();
    if !matches!(
        view,
        View::Library | View::Favorites | View::History | View::Playlist(_)
    ) {
        return;
    }
    eframe::egui::CentralPanel::default()
        .frame(Frame::none().fill(palette.bg).inner_margin(Margin {
            left: 24.0,
            right: 24.0,
            top: 18.0,
            bottom: 10.0,
        }))
        .show(ctx, |ui| {
            let ids = app.view_ids();
            let total_in_view = app.view_total();
            let (title, subtitle) = header_texts(app, &view, ids.len(), total_in_view);
            let playlist_id = match &view {
                View::Playlist(id) => Some(id.clone()),
                _ => None,
            };

            // Row 1: title + subtitle on the left, search box on the right.
            let width = ui.available_width();
            let (head_rect, _) = ui.allocate_exact_size(vec2(width, 58.0), Sense::hover());
            let search_w = (head_rect.width() * 0.42).clamp(170.0, 270.0);
            let title_right = head_rect.right() - search_w - 14.0;
            let extra_buttons = if playlist_id.is_some() { 68.0 } else { 0.0 };
            let text_rect = Rect::from_min_max(
                head_rect.min,
                pos2(
                    (title_right - extra_buttons).max(head_rect.left() + 100.0),
                    head_rect.bottom(),
                ),
            );
            let painter = ui.painter_at(head_rect);
            ui::text_left(
                &painter,
                Rect::from_min_max(
                    pos2(text_rect.left(), head_rect.top() + 2.0),
                    pos2(text_rect.right(), head_rect.top() + 38.0),
                ),
                &title,
                theme::bold(26.0),
                palette.text,
            );
            ui::text_left(
                &painter,
                Rect::from_min_max(
                    pos2(text_rect.left(), head_rect.top() + 38.0),
                    pos2(text_rect.right(), head_rect.top() + 56.0),
                ),
                &subtitle,
                FontId::proportional(13.0),
                palette.muted,
            );

            if let Some(pid) = playlist_id.as_deref() {
                let edit_rect = Rect::from_center_size(
                    pos2(title_right - 18.0, head_rect.center().y),
                    vec2(32.0, 32.0),
                );
                let del_rect = Rect::from_center_size(
                    pos2(title_right - 54.0, head_rect.center().y),
                    vec2(32.0, 32.0),
                );
                if ui::icon_button(
                    ui,
                    edit_rect,
                    ("pl-edit-head", pid),
                    Icon::Pencil,
                    palette.muted,
                    &palette,
                    "Переименовать плейлист",
                    false,
                )
                .clicked()
                {
                    actions.push(Action::OpenRenamePlaylist(pid.to_string()));
                }
                if ui::icon_button(
                    ui,
                    del_rect,
                    ("pl-del-head", pid),
                    Icon::Trash,
                    palette.muted,
                    &palette,
                    "Удалить плейлист",
                    false,
                )
                .clicked()
                {
                    actions.push(Action::OpenDeletePlaylist(pid.to_string()));
                }
            }

            let search_rect = Rect::from_min_max(
                pos2(head_rect.right() - search_w, head_rect.top() + 11.0),
                pos2(head_rect.right(), head_rect.top() + 47.0),
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(search_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| search_box(ui, search_rect.width(), app),
            );
            app.search_focused =
                ui.memory(|m| m.has_focus(eframe::egui::Id::new(crate::ui::SEARCH_FIELD_ID)));

            ui.add_space(8.0);

            // Track ids currently listed (honours debounced search + sort + view).
            let filter_active = !app.search_applied.trim().is_empty();

            // Row 2: action buttons on the left, sort controls on the right.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.spacing_mut().button_padding = vec2(12.0, 7.0);
                if ui::primary_button(ui, "Играть", &palette).clicked() {
                    if ids.is_empty() {
                        actions.push(Action::ShowError(
                            "Нет треков для воспроизведения".to_string(),
                        ));
                    } else {
                        actions.push(Action::PlayList {
                            ids: (*ids).clone(),
                            start: 0,
                        });
                    }
                }
                let shuffle_label = if app.queue.shuffle {
                    "Перемешано"
                } else {
                    "Перемешать"
                };
                if ui::secondary_button(ui, shuffle_label, &palette).clicked() {
                    if app.queue.shuffle {
                        actions.push(Action::ToggleShuffle);
                    } else if ids.is_empty() {
                        actions.push(Action::ShowError(
                            "Нет треков для воспроизведения".to_string(),
                        ));
                    } else {
                        actions.push(Action::PlayListShuffled {
                            ids: (*ids).clone(),
                        });
                    }
                }
                if let Some(pid) = playlist_id.as_deref() {
                    if ui::secondary_button(ui, "Добавить треки", &palette).clicked() {
                        actions.push(Action::OpenAddTracks(pid.to_string()));
                    }
                }
                if matches!(view, View::History)
                    && !app.user.history.is_empty()
                    && ui::secondary_button(ui, "Очистить историю", &palette).clicked()
                {
                    actions.push(Action::OpenClearHistory);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (dir_rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                    let (dir_icon, dir_tip) = if app.user.sort_desc {
                        (Icon::SortDesc, "Сортировка по убыванию")
                    } else {
                        (Icon::SortAsc, "Сортировка по возрастанию")
                    };
                    if ui::icon_button(
                        ui,
                        dir_rect,
                        "sort-dir",
                        dir_icon,
                        palette.muted,
                        &palette,
                        dir_tip,
                        false,
                    )
                    .clicked()
                    {
                        actions.push(Action::ToggleSortDir);
                    }

                    let current = app.user.sort;
                    ComboBox::from_id_salt("sort-key")
                        .selected_text(
                            RichText::new(sort_label(current))
                                .size(13.0)
                                .color(palette.text),
                        )
                        .width(132.0)
                        .show_ui(ui, |ui| {
                            for key in [
                                SortKey::Title,
                                SortKey::Artist,
                                SortKey::AddedAt,
                                SortKey::Duration,
                            ] {
                                if ui
                                    .selectable_label(current == key, sort_label(key))
                                    .clicked()
                                    && current != key
                                {
                                    actions.push(Action::SetSort(key));
                                }
                            }
                        });
                    ui.label(RichText::new("Сортировка:").size(12.0).color(palette.muted));
                });
            });

            ui.add_space(8.0);

            if ids.is_empty() {
                empty_state(ui, &view, filter_active, total_in_view, &palette, actions);
                return;
            }

            let current_id = app.current_id.clone();
            let playing = app.engine.is_playing();
            let mut list = ListCtx {
                palette,
                playlist_id: playlist_id.clone(),
                ids: Arc::clone(&ids),
                current_id,
                playing,
                actions,
            };

            let list_key = match &view {
                View::Library => "list-library".to_string(),
                View::Favorites => "list-favorites".to_string(),
                View::History => "list-history".to_string(),
                View::Playlist(id) => format!("list-playlist-{id}"),
                _ => "list".to_string(),
            };
            // Fixed column header above the virtualised list.
            let list_width = ui.available_width();
            column_header(ui, list_width, playlist_id.is_some(), &palette);
            const ROW_HEIGHT: f32 = 60.0;
            let total_rows = ids.len();
            ScrollArea::vertical()
                .id_salt(list_key)
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for index in row_range {
                        let Some(id) = ids.get(index) else {
                            continue;
                        };
                        let Some(track) = app.library.track(id) else {
                            continue;
                        };
                        // Build the row only for visible items (lazy loading).
                        let row = Row::from_track(track, &app.library, &app.user);
                        let playlist_pos = playlist_id
                            .as_deref()
                            .and_then(|pid| app.user.playlist(pid))
                            .and_then(|playlist| playlist.position(&row.id));
                        list.track_row(ui, list_width, index, &row, playlist_pos, app);
                    }
                });
        });
}

fn header_texts(app: &App, view: &View, shown: usize, total: usize) -> (String, String) {
    match view {
        View::Library => {
            let subtitle = if shown == total {
                format!("{total} треков в библиотеке")
            } else {
                format!("Найдено {shown} из {total}")
            };
            ("Библиотека".to_string(), subtitle)
        }
        View::Favorites => {
            let subtitle = if shown == total {
                format!("{total} треков в избранном")
            } else {
                format!("Найдено {shown} из {total}")
            };
            ("Избранное".to_string(), subtitle)
        }
        View::History => {
            let subtitle = if shown == total {
                format!("{total} треков в истории")
            } else {
                format!("Найдено {shown} из {total}")
            };
            ("История".to_string(), subtitle)
        }
        View::Playlist(id) => {
            let name = app
                .user
                .playlist(id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Плейлист".to_string());
            let subtitle = if shown == total {
                format!("Плейлист · {total} треков")
            } else {
                format!("Плейлист · найдено {shown} из {total}")
            };
            (name, subtitle)
        }
        _ => (String::new(), String::new()),
    }
}

fn search_box(ui: &mut Ui, width: f32, app: &mut App) -> Response {
    let palette = app.palette;
    let id = eframe::egui::Id::new(crate::ui::SEARCH_FIELD_ID);
    let focused = ui.memory(|m| m.has_focus(id));
    let frame = Frame::none()
        .fill(palette.input_bg)
        .rounding(8.0)
        .stroke(Stroke::new(
            1.0_f32,
            if focused {
                palette.accent
            } else {
                palette.input_bg
            },
        ))
        .inner_margin(Margin::symmetric(10.0, 8.0));
    let response = frame
        .show(ui, |ui| {
            ui.set_width((width - 22.0).max(60.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon_rect, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                icons::paint(
                    &ui.painter_at(icon_rect),
                    icon_rect.center(),
                    16.0,
                    Icon::Search,
                    palette.muted,
                    2.0,
                );
                let resp = ui.add(
                    TextEdit::singleline(&mut app.search)
                        .id(id)
                        .frame(false)
                        .hint_text(
                            RichText::new("Поиск: трек, исполнитель…")
                                .size(13.0)
                                .color(palette.muted),
                        )
                        .text_color(palette.text)
                        .font(FontId::proportional(13.0))
                        .desired_width(ui.available_width())
                        .vertical_align(Align::Center),
                );
                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    resp.surrender_focus();
                }
                resp
            })
            .inner
        })
        .inner;
    if response.changed() {
        app.search_edit_at = Some(std::time::Instant::now());
    }
    response
}

fn sort_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Title => "по названию",
        SortKey::Artist => "по исполнителю",
        SortKey::AddedAt => "по дате",
        SortKey::Duration => "по длительности",
    }
}

fn column_header(ui: &mut Ui, width: f32, has_grip: bool, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let text_color = palette.muted;
    let font = FontId::proportional(11.0);
    let actions_w = 3.0 * 30.0 + 6.0;
    let actions_x = rect.right() - 6.0 - actions_w;
    let duration_rect = Rect::from_min_size(
        pos2(actions_x - 54.0, rect.top()),
        vec2(46.0, rect.height()),
    );
    ui::text_right(&painter, duration_rect, "ВРЕМЯ", font.clone(), text_color);
    if width >= 600.0 {
        let album_rect = Rect::from_min_size(
            pos2(actions_x - 54.0 - 130.0 - 8.0, rect.top()),
            vec2(130.0, rect.height()),
        );
        ui::text_left(&painter, album_rect, "АЛЬБОМ", font.clone(), text_color);
    }
    let title_x = rect.left() + 4.0 + if has_grip { 22.0 } else { 0.0 } + 28.0 + 42.0 + 12.0;
    let title_rect = Rect::from_min_size(
        pos2(title_x, rect.top()),
        vec2((rect.right() - title_x - 310.0).max(80.0), rect.height()),
    );
    ui::text_left(&painter, title_rect, "НАЗВАНИЕ", font, text_color);
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, palette.border),
    );
}

struct ListCtx<'a> {
    palette: Palette,
    playlist_id: Option<String>,
    ids: Arc<Vec<String>>,
    current_id: Option<String>,
    playing: bool,
    actions: &'a mut Vec<Action>,
}

impl ListCtx<'_> {
    fn play_from(&mut self, index: usize) {
        self.actions.push(Action::PlayList {
            ids: (*self.ids).clone(),
            start: index,
        });
    }

    fn track_row(
        &mut self,
        ui: &mut Ui,
        width: f32,
        index: usize,
        row: &Row,
        playlist_pos: Option<usize>,
        app: &mut App,
    ) {
        let palette = self.palette;
        let is_current = self.current_id.as_deref() == Some(row.id.as_str());
        let height = 58.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let row_id = ui.make_persistent_id(("track-row", &row.id));
        let response = ui.interact(rect, row_id, Sense::click());
        let hovered = response.contains_pointer();
        let row_rect = rect.shrink2(vec2(0.0, 1.0));
        if is_current {
            ui.painter()
                .rect_filled(row_rect, 8.0, palette.accent_soft(30));
        } else if hovered {
            ui.painter().rect_filled(row_rect, 8.0, palette.hover);
        }

        // Column geometry.
        let show_grip = self.playlist_id.is_some();
        let mut x = rect.left() + 4.0;
        let grip_rect = if show_grip {
            let r = Rect::from_center_size(pos2(x + 9.0, rect.center().y), vec2(18.0, 36.0));
            x += 22.0;
            Some(r)
        } else {
            None
        };
        let index_rect = Rect::from_min_size(pos2(x, rect.top()), vec2(26.0, height));
        x += 28.0;
        let show_covers = app.user.show_covers;
        let cover_rect = if show_covers {
            let r = Rect::from_center_size(pos2(x + 21.0, rect.center().y), vec2(42.0, 42.0));
            x += 42.0 + 12.0;
            r
        } else {
            Rect::from_min_size(pos2(x, rect.center().y), vec2(0.0, 0.0))
        };
        let actions_w = 3.0 * 30.0 + 6.0;
        let actions_x = rect.right() - 6.0 - actions_w;
        let duration_rect =
            Rect::from_min_size(pos2(actions_x - 54.0, rect.top()), vec2(46.0, height));
        let album_w = if rect.width() >= 600.0 { 130.0 } else { 0.0 };
        let album_rect = Rect::from_min_size(
            pos2(duration_rect.left() - album_w - 8.0, rect.top()),
            vec2(album_w, height),
        );
        let title_x = x;
        let title_w = (album_rect.left() - title_x - 10.0).max(60.0);
        let title_rect = Rect::from_min_size(pos2(title_x, rect.top() + 11.0), vec2(title_w, 20.0));
        let artist_rect =
            Rect::from_min_size(pos2(title_x, rect.top() + 31.0), vec2(title_w, 18.0));

        // Index or play marker.
        if is_current {
            icons::paint(
                &ui.painter_at(index_rect),
                index_rect.center(),
                13.0,
                if self.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                palette.accent,
                2.0,
            );
        } else {
            ui::text_center(
                &ui.painter_at(index_rect),
                index_rect,
                &(index + 1).to_string(),
                FontId::proportional(12.0),
                palette.muted,
            );
        }

        // Cover art (small thumbnail from worker thread).
        if show_covers {
            let cover_key = format!("s:{}", row.id);
            let tex = app.covers.thumb(cover_key, row.cover_path.clone());
            ui::rounded_image(ui, cover_rect, tex, 6.0);
        }

        let painter = ui.painter_at(rect);
        ui::text_left(
            &painter,
            title_rect,
            &row.title,
            theme::bold(14.0),
            if is_current {
                palette.accent
            } else {
                palette.text
            },
        );
        ui::text_left(
            &painter,
            artist_rect,
            &row.artist,
            FontId::proportional(12.0),
            palette.muted,
        );
        if album_w > 0.0 && !row.album.is_empty() {
            ui::text_left(
                &painter,
                album_rect,
                &row.album,
                FontId::proportional(12.0),
                palette.muted,
            );
        }
        ui::text_right(
            &painter,
            duration_rect,
            &row.duration_text(),
            FontId::proportional(12.0),
            palette.muted,
        );

        // Hover overlay on the cover: play/pause.
        let mut cover_clicked = false;
        if show_covers {
            let cover_response = ui
                .interact(cover_rect, row_id.with("cover"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hovered || cover_response.hovered() {
                let c = cover_rect.center();
                ui.painter_at(cover_rect).circle_filled(
                    c,
                    15.0,
                    eframe::egui::Color32::from_black_alpha(150),
                );
                icons::paint(
                    &ui.painter_at(cover_rect),
                    c,
                    14.0,
                    if is_current && self.playing {
                        Icon::Pause
                    } else {
                        Icon::Play
                    },
                    eframe::egui::Color32::WHITE,
                    2.0,
                );
            }
            if cover_response.clicked() {
                cover_clicked = true;
                if is_current {
                    self.actions.push(Action::TogglePlay);
                } else {
                    self.play_from(index);
                }
            }
        }

        // Action buttons: like, queue, playlist add/remove.
        let btn_y = rect.center().y;
        let like_rect = Rect::from_center_size(pos2(actions_x + 15.0, btn_y), vec2(30.0, 30.0));
        let queue_rect = Rect::from_center_size(pos2(actions_x + 45.0, btn_y), vec2(30.0, 30.0));
        let list_rect = Rect::from_center_size(pos2(actions_x + 75.0, btn_y), vec2(30.0, 30.0));

        let like_icon = if row.liked {
            Icon::HeartFilled
        } else {
            Icon::Heart
        };
        let like_clicked = ui::icon_button(
            ui,
            like_rect,
            ("like", &row.id),
            like_icon,
            if row.liked {
                palette.accent
            } else {
                palette.muted
            },
            &palette,
            if row.liked {
                "Убрать из избранного"
            } else {
                "В избранное"
            },
            false,
        )
        .clicked();
        if like_clicked {
            self.actions.push(Action::ToggleLike(row.id.clone()));
        }
        let queue_clicked = ui::icon_button(
            ui,
            queue_rect,
            ("enqueue", &row.id),
            Icon::Plus,
            palette.muted,
            &palette,
            "Добавить в очередь",
            false,
        )
        .clicked();
        if queue_clicked {
            self.actions.push(Action::Enqueue(row.id.clone()));
        }
        let mut list_clicked = false;
        if let Some(pid) = self.playlist_id.as_deref() {
            if ui::icon_button(
                ui,
                list_rect,
                ("unlist", &row.id),
                Icon::Close,
                palette.muted,
                &palette,
                "Убрать из плейлиста",
                false,
            )
            .clicked()
            {
                list_clicked = true;
                self.actions.push(Action::RemoveFromPlaylist {
                    playlist_id: pid.to_string(),
                    track_id: row.id.clone(),
                });
            }
        } else if ui::icon_button(
            ui,
            list_rect,
            ("addto", &row.id),
            Icon::Playlist,
            palette.muted,
            &palette,
            "Добавить в плейлист",
            false,
        )
        .clicked()
        {
            self.actions.push(Action::OpenAddToPlaylist(row.id.clone()));
        }

        // Drag handle (playlists only).
        if let (Some(grip_rect), Some(pid), Some(from)) =
            (grip_rect, self.playlist_id.as_deref(), playlist_pos)
        {
            let payload = DragTrack {
                playlist_id: pid.to_string(),
                from,
            };
            let drag_id = ui.make_persistent_id(("pl-drag", pid, &row.id));
            ui.scope_builder(UiBuilder::new().max_rect(grip_rect), |ui| {
                ui.dnd_drag_source(drag_id, payload, |ui| {
                    let (r, _) = ui.allocate_exact_size(grip_rect.size(), Sense::hover());
                    icons::paint(
                        &ui.painter_at(r),
                        r.center(),
                        16.0,
                        Icon::Grip,
                        palette.muted,
                        2.0,
                    );
                });
            });
        }

        // Drop indicator + drop handling (playlists only).
        if let (Some(pid), Some(to)) = (self.playlist_id.as_deref(), playlist_pos) {
            if let Some(payload) = response.dnd_hover_payload::<DragTrack>() {
                if payload.playlist_id == pid && payload.from != to {
                    let pointer_y = ui
                        .ctx()
                        .pointer_interact_pos()
                        .map(|p| p.y)
                        .unwrap_or(rect.center().y);
                    let after = pointer_y > rect.center().y;
                    let y = if after {
                        rect.bottom() - 1.5
                    } else {
                        rect.top() + 1.5
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            pos2(rect.left() + 4.0, y - 1.5),
                            pos2(rect.right() - 4.0, y + 1.5),
                        ),
                        2.0,
                        palette.accent,
                    );
                }
            }
            if let Some(payload) = response.dnd_release_payload::<DragTrack>() {
                if payload.playlist_id == pid && payload.from != to {
                    let pointer_y = ui
                        .ctx()
                        .pointer_interact_pos()
                        .map(|p| p.y)
                        .unwrap_or(rect.center().y);
                    let after = pointer_y > rect.center().y;
                    self.actions.push(Action::MovePlaylistTrack {
                        playlist_id: pid.to_string(),
                        from: payload.from,
                        to,
                        after,
                    });
                }
            }
        }

        // Row interactions: a click anywhere on the row plays that track;
        // action buttons and drag-and-drop do not trigger the row. Right-click
        // opens the context menu.
        let child_clicked = like_clicked || queue_clicked || list_clicked || cover_clicked;
        if response.clicked() && !response.double_clicked() && !child_clicked {
            if is_current {
                self.actions.push(Action::TogglePlay);
            } else {
                self.play_from(index);
            }
        }
        let ids = Arc::clone(&self.ids);
        let playlist_id = self.playlist_id.clone();
        let row_id_string = row.id.clone();
        let actions = &mut *self.actions;
        response.context_menu(|ui| {
            if ui.button("Играть").clicked() {
                actions.push(Action::PlayList {
                    ids: (*ids).clone(),
                    start: index,
                });
                ui.close_menu();
            }
            if ui.button("Сыграть следующим").clicked() {
                actions.push(Action::PlayNext(row_id_string.clone()));
                ui.close_menu();
            }
            if ui.button("Добавить в очередь").clicked() {
                actions.push(Action::Enqueue(row_id_string.clone()));
                ui.close_menu();
            }
            if ui.button("Добавить в плейлист…").clicked() {
                actions.push(Action::OpenAddToPlaylist(row_id_string.clone()));
                ui.close_menu();
            }
            if let Some(pid) = playlist_id.as_deref() {
                if ui.button("Убрать из плейлиста").clicked() {
                    actions.push(Action::RemoveFromPlaylist {
                        playlist_id: pid.to_string(),
                        track_id: row_id_string.clone(),
                    });
                    ui.close_menu();
                }
            }
        });
    }
}

fn empty_state(
    ui: &mut Ui,
    view: &View,
    filter_active: bool,
    total_in_view: usize,
    palette: &Palette,
    actions: &mut Vec<Action>,
) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let center = pos2(
        rect.center().x,
        rect.top() + (rect.height() * 0.36).max(110.0),
    );
    let painter = ui.painter_at(rect);

    let (icon, title, lines, show_add): (Icon, &str, Vec<&str>, bool) =
        if filter_active && total_in_view > 0 {
            (
                Icon::Search,
                "Ничего не найдено",
                vec!["Попробуйте изменить запрос поиска"],
                false,
            )
        } else {
            match view {
                View::Library => (
                    Icon::Library,
                    "Библиотека пуста",
                    vec![
                        "Запустите sync, чтобы скачать аудио из Telegram-канала:",
                        "sync --config config.toml --once",
                    ],
                    false,
                ),
                View::Favorites => (
                    Icon::Heart,
                    "В избранном пока пусто",
                    vec![
                        "Нажмите на сердечко рядом с треком,",
                        "чтобы добавить его сюда",
                    ],
                    false,
                ),
                View::History => (
                    Icon::History,
                    "История пуста",
                    vec!["Треки, которые вы слушаете, появятся здесь"],
                    false,
                ),
                View::Playlist(_) => (
                    Icon::Playlist,
                    "В плейлисте пока нет треков",
                    vec!["Добавьте треки из библиотеки, чтобы начать слушать"],
                    true,
                ),
                _ => (Icon::Library, "", vec![], false),
            }
        };

    let icon_center = pos2(center.x, center.y - 36.0);
    painter.circle_filled(icon_center, 34.0, palette.card);
    icons::paint(&painter, icon_center, 30.0, icon, palette.muted, 2.0);
    ui::text_center(
        &painter,
        Rect::from_min_size(pos2(rect.left(), center.y + 10.0), vec2(rect.width(), 26.0)),
        title,
        theme::bold(18.0),
        palette.text,
    );
    let mut y = center.y + 42.0;
    for line in &lines {
        ui::text_center(
            &painter,
            Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 20.0)),
            line,
            FontId::proportional(13.0),
            palette.muted,
        );
        y += 20.0;
    }
    if show_add {
        if let View::Playlist(id) = view {
            let button_rect = Rect::from_center_size(pos2(center.x, y + 22.0), vec2(160.0, 36.0));
            let resp = ui
                .interact(
                    button_rect,
                    eframe::egui::Id::new("empty-add"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let fill = if resp.hovered() {
                Palette::mix(palette.accent, eframe::egui::Color32::WHITE, 0.14)
            } else {
                palette.accent
            };
            painter.rect_filled(button_rect, 8.0, fill);
            ui::text_center(
                &painter,
                button_rect,
                "Добавить треки",
                theme::bold(14.0),
                palette.on_accent,
            );
            if resp.clicked() {
                actions.push(Action::OpenAddTracks(id.clone()));
            }
        }
    }
}
