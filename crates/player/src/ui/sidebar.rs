//! Left sidebar: navigation, playlists, theme toggle and accent picker.

use eframe::egui::{
    pos2, vec2, Align, CursorIcon, FontId, Frame, Layout, Margin, Rect, Response, ScrollArea,
    Sense, SidePanel, Stroke, Ui,
};
use minispot_core::ThemeMode;

use crate::app::{Action, App, View};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette, ACCENT_PRESETS};

const SIDEBAR_WIDTH: f32 = 220.0;

pub fn show(app: &mut App, ctx: &eframe::egui::Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    SidePanel::left("sidebar")
        .exact_width(SIDEBAR_WIDTH)
        .resizable(false)
        .frame(Frame::none().fill(palette.panel).inner_margin(Margin {
            left: 12.0,
            right: 12.0,
            top: 14.0,
            bottom: 12.0,
        }))
        .show(ctx, |ui| {
            logo(ui, &palette);
            ui.add_space(10.0);

            if nav_item(
                ui,
                Icon::Library,
                "Библиотека",
                matches!(app.view, View::Library),
                &palette,
            )
            .clicked()
            {
                actions.push(Action::SetView(View::Library));
            }
            if nav_item(
                ui,
                Icon::Heart,
                "Избранное",
                matches!(app.view, View::Favorites),
                &palette,
            )
            .clicked()
            {
                actions.push(Action::SetView(View::Favorites));
            }
            if nav_item(
                ui,
                Icon::History,
                "История",
                matches!(app.view, View::History),
                &palette,
            )
            .clicked()
            {
                actions.push(Action::SetView(View::History));
            }
            ui.add_space(8.0);
            for (icon, label, view) in [
                (Icon::Download, "Импорт", View::Import),
                (Icon::Playlist, "Импорт библиотеки", View::ImportLibrary),
                (Icon::Search, "Искать в YouTube", View::Youtube),
                (Icon::Sparkle, "ИИ-поиск", View::AiSearch),
                (Icon::Heart, "Рекомендации", View::Recommendations),
                (Icon::Tag, "Категории", View::Categories),
                (Icon::Settings, "Настройки", View::Settings),
            ] {
                if nav_item(ui, icon, label, app.view == view, &palette).clicked() {
                    actions.push(Action::SetView(view));
                }
            }
            ui.add_space(14.0);

            // Playlists header with "+" button.
            let (head_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            crate::ui::text_left(
                ui.painter(),
                Rect::from_min_max(
                    pos2(head_rect.left() + 6.0, head_rect.top()),
                    pos2(head_rect.right(), head_rect.bottom()),
                ),
                "ПЛЕЙЛИСТЫ",
                FontId::proportional(11.0),
                palette.muted,
            );
            let plus_rect = Rect::from_center_size(
                pos2(head_rect.right() - 14.0, head_rect.center().y),
                vec2(28.0, 28.0),
            );
            if crate::ui::icon_button(
                ui,
                plus_rect,
                "new-playlist",
                Icon::Plus,
                palette.muted,
                &palette,
                "Новый плейлист",
                false,
            )
            .clicked()
            {
                actions.push(Action::OpenNewPlaylist);
            }

            // Reserve room for the footer (theme + accents).
            let footer_h = 96.0;
            let scroll_h = (ui.available_height() - footer_h).max(60.0);
            let playlists: Vec<(String, String, usize)> = app
                .user
                .playlists
                .iter()
                .map(|p| (p.id.clone(), p.name.clone(), p.tracks.len()))
                .collect();
            let current_playlist = match &app.view {
                View::Playlist(id) => Some(id.clone()),
                _ => None,
            };
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), scroll_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt("sidebar-playlists")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if playlists.is_empty() {
                                ui.add_space(8.0);
                                ui.label(
                                    eframe::egui::RichText::new("Плейлистов пока нет")
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                            }
                            for (id, name, count) in &playlists {
                                let selected = current_playlist.as_deref() == Some(id.as_str());
                                playlist_row(ui, id, name, *count, selected, &palette, actions);
                            }
                        });
                },
            );

            footer(ui, app, actions, &palette);
        });
}

fn logo(ui: &mut Ui, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 2.0, rect.center().y - 14.0),
        vec2(28.0, 28.0),
    );
    ui.painter().rect_filled(icon_rect, 8.0, palette.accent);
    icons::paint(
        &ui.painter_at(icon_rect),
        icon_rect.center(),
        17.0,
        Icon::Music,
        palette.on_accent,
        2.2,
    );
    crate::ui::text_left(
        ui.painter(),
        Rect::from_min_max(pos2(icon_rect.right() + 9.0, rect.top()), rect.max),
        "minispot",
        theme::bold(20.0),
        palette.text,
    );
}

fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool, palette: &Palette) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let response = ui
        .interact(rect, ui.make_persistent_id(("nav", label)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    if selected {
        ui.painter().rect_filled(rect, 8.0, palette.hover);
    } else if hovered {
        ui.painter().rect_filled(rect, 8.0, palette.card);
    }
    let icon_color = if selected || hovered {
        palette.accent
    } else {
        palette.muted
    };
    icons::paint(
        &ui.painter_at(rect),
        pos2(rect.left() + 20.0, rect.center().y),
        18.0,
        icon,
        icon_color,
        2.0,
    );
    let text_color = if selected || hovered {
        palette.text
    } else {
        palette.muted
    };
    let font = if selected {
        theme::bold(14.0)
    } else {
        FontId::proportional(14.0)
    };
    crate::ui::text_left(
        ui.painter(),
        Rect::from_min_max(pos2(rect.left() + 42.0, rect.top()), rect.max),
        label,
        font,
        text_color,
    );
    response
}

fn playlist_row(
    ui: &mut Ui,
    id: &str,
    name: &str,
    count: usize,
    selected: bool,
    palette: &Palette,
    actions: &mut Vec<Action>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let main_rect = Rect::from_min_max(rect.min, pos2(rect.right() - 64.0, rect.bottom()));
    let response = ui
        .interact(
            main_rect,
            ui.make_persistent_id(("playlist-row", id)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    if selected {
        ui.painter().rect_filled(rect, 8.0, palette.hover);
    } else if hovered {
        ui.painter().rect_filled(rect, 8.0, palette.card);
    }
    let icon_color = if selected || hovered {
        palette.accent
    } else {
        palette.muted
    };
    icons::paint(
        &ui.painter_at(rect),
        pos2(rect.left() + 18.0, rect.center().y),
        16.0,
        Icon::Playlist,
        icon_color,
        2.0,
    );
    let text_color = if selected || hovered {
        palette.text
    } else {
        palette.muted
    };
    let font = if selected {
        theme::bold(13.0)
    } else {
        FontId::proportional(13.0)
    };
    crate::ui::text_left(
        ui.painter(),
        Rect::from_min_max(
            pos2(rect.left() + 36.0, rect.top()),
            pos2(main_rect.right() - 4.0, rect.bottom()),
        ),
        name,
        font,
        text_color,
    );
    if response.clicked() {
        actions.push(Action::SetView(View::Playlist(id.to_string())));
    }

    if selected || hovered {
        let edit_rect =
            Rect::from_center_size(pos2(rect.right() - 44.0, rect.center().y), vec2(26.0, 26.0));
        let del_rect =
            Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), vec2(26.0, 26.0));
        if crate::ui::icon_button(
            ui,
            edit_rect,
            ("playlist-edit", id),
            Icon::Pencil,
            palette.muted,
            palette,
            "Переименовать",
            false,
        )
        .clicked()
        {
            actions.push(Action::OpenRenamePlaylist(id.to_string()));
        }
        if crate::ui::icon_button(
            ui,
            del_rect,
            ("playlist-del", id),
            Icon::Trash,
            palette.muted,
            palette,
            "Удалить плейлист",
            false,
        )
        .clicked()
        {
            actions.push(Action::OpenDeletePlaylist(id.to_string()));
        }
    }
    let _ = count;
}

fn footer(ui: &mut Ui, app: &mut App, actions: &mut Vec<Action>, palette: &Palette) {
    let remaining = ui.available_height();
    let footer_h = 96.0;
    if remaining > footer_h {
        ui.add_space(remaining - footer_h);
    }
    let (line_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        line_rect.x_range(),
        line_rect.center().y,
        Stroke::new(1.0_f32, palette.border),
    );

    // Theme toggle.
    let (theme_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let theme_resp = ui
        .interact(
            theme_rect,
            ui.make_persistent_id("theme-toggle"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if theme_resp.hovered() {
        ui.painter().rect_filled(theme_rect, 8.0, palette.card);
    }
    let (icon, label) = match app.user.theme {
        ThemeMode::Dark => (Icon::Moon, "Тёмная тема"),
        ThemeMode::Light => (Icon::Sun, "Светлая тема"),
        ThemeMode::System => (Icon::Moon, "Системная тема"),
    };
    icons::paint(
        &ui.painter_at(theme_rect),
        pos2(theme_rect.left() + 20.0, theme_rect.center().y),
        17.0,
        icon,
        if theme_resp.hovered() {
            palette.accent
        } else {
            palette.muted
        },
        2.0,
    );
    crate::ui::text_left(
        ui.painter(),
        Rect::from_min_max(
            pos2(theme_rect.left() + 42.0, theme_rect.top()),
            theme_rect.max,
        ),
        label,
        FontId::proportional(13.0),
        if theme_resp.hovered() {
            palette.text
        } else {
            palette.muted
        },
    );
    if theme_resp.on_hover_text("Переключить тему").clicked() {
        actions.push(Action::ToggleTheme);
    }

    // Accent presets.
    let (acc_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let count = ACCENT_PRESETS.len() as f32;
    let step = acc_rect.width() / count;
    for (index, (name, hex)) in ACCENT_PRESETS.iter().enumerate() {
        let center = pos2(
            acc_rect.left() + step * (index as f32 + 0.5),
            acc_rect.center().y,
        );
        let hit = Rect::from_center_size(center, vec2(step - 2.0, 30.0));
        let resp = ui
            .interact(
                hit,
                ui.make_persistent_id(("accent", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let color = theme::parse_hex(hex).unwrap_or(palette.accent);
        let radius = if resp.hovered() { 10.5 } else { 9.5 };
        ui.painter().circle_filled(center, radius, color);
        if Some(color) == theme::parse_hex(&app.user.accent) {
            ui.painter()
                .circle_stroke(center, radius + 2.5, Stroke::new(1.5_f32, palette.text));
        }
        if resp
            .on_hover_text(format!("Акцент: {name} ({hex})"))
            .clicked()
        {
            actions.push(Action::SetAccent((*hex).to_string()));
        }
    }
}
