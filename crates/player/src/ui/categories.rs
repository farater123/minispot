//! "Категории" screen: AI categories, groups and auto-playlists.

use eframe::egui::{
    vec2, Align, Button, CentralPanel, Context, FontId, Frame, Margin, RichText, ScrollArea,
    Stroke, Ui,
};
use minispot_core::CategoryGroup;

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

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    let palette = app.palette;
    CentralPanel::default().frame(panel(app)).show(ctx, |ui| {
        ui.label(
            RichText::new("Категории")
                .font(theme::bold(26.0))
                .color(palette.text),
        );
        let total = app.library.tracks().len();
        let categorized = app
            .library
            .tracks()
            .iter()
            .filter(|t| !app.categories.get(&t.id).is_empty())
            .count();
        ui.label(
            RichText::new(format!(
                "ИИ-категоризация библиотеки: размечено {categorized} из {total} треков"
            ))
            .size(13.0)
            .color(palette.muted),
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let busy = app.ai.busy;
            let label = if busy {
                "Категоризирую…"
            } else {
                "Перекатегоризировать"
            };
            let clicked = ui
                .add_enabled(
                    !busy && total > 0,
                    Button::new(RichText::new(label).color(palette.on_accent).font(theme::bold(13.0)))
                        .fill(palette.accent)
                        .stroke(Stroke::NONE)
                        .rounding(8.0)
                        .min_size(vec2(0.0, 34.0)),
                )
                .clicked();
            if clicked {
                app.start_categorize();
            }
            if ui
                .add(
                    Button::new(RichText::new("Создать автоплейлисты").color(palette.text).size(13.0))
                        .fill(palette.card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(8.0)
                        .min_size(vec2(0.0, 34.0)),
                )
                .clicked()
            {
                let updated = app.create_auto_playlists();
                app.notice(
                    format!("Автоплейлисты обновлены: {updated}"),
                    false,
                );
            }
            ui.checkbox(&mut app.ai.auto_playlists, "Автоплейлисты после категоризации");
        });
        ui.add_space(8.0);

        if let Some(status) = app.ai.status.clone() {
            ui.label(RichText::new(status).size(13.0).color(palette.muted));
            ui.add_space(4.0);
        }
        if let Some(error) = app.ai.error.clone() {
            message_box(ui, &error, palette.danger, &palette);
            ui.add_space(6.0);
        }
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

        let groups: Vec<CategoryGroup> = app.categories.groups();
        if groups.is_empty() {
            message_box(
                ui,
                "Категорий пока нет. Нажмите «Перекатегоризировать»: треки будут отправлены в ИИ (только название и исполнитель) и разложены по жанрам, настроениям, языкам и эпохам. Результат сохраняется в library/categories.json.",
                palette.border,
                &palette,
            );
            return;
        }

        ScrollArea::vertical()
            .id_salt("categories-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for group in &groups {
                    let selected = app.ai.selected_group.as_deref() == Some(group.name.as_str());
                    Frame::none()
                        .fill(if selected { palette.hover } else { palette.card })
                        .rounding(8.0)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .inner_margin(Margin::symmetric(12.0, 9.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let name_resp = ui.add(
                                    Button::new(
                                        RichText::new(&group.name)
                                            .font(theme::bold(14.0))
                                            .color(palette.text),
                                    )
                                    .frame(false),
                                );
                                if name_resp.clicked() {
                                    app.ai.selected_group = if selected {
                                        None
                                    } else {
                                        Some(group.name.clone())
                                    };
                                }
                                ui.label(
                                    RichText::new(format!("{} · {}", group.kind, group.track_ids.len()))
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                                ui.with_layout(
                                    eframe::egui::Layout::right_to_left(Align::Center),
                                    |ui| {
                                        let ids: Vec<String> = group
                                            .track_ids
                                            .iter()
                                            .filter(|id| app.library.track(id).is_some())
                                            .cloned()
                                            .collect();
                                        if ui
                                            .add_enabled(
                                                !ids.is_empty(),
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
                                                ids: ids.clone(),
                                                start: 0,
                                            });
                                        }
                                        if ui
                                            .add(
                                                Button::new(
                                                    RichText::new("В плейлист")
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
                                            for id in &ids {
                                                app.add_track_to_named_playlist(&group.name, id);
                                            }
                                            app.notice(
                                                format!(
                                                    "Треки категории «{}» добавлены в плейлист",
                                                    group.name
                                                ),
                                                false,
                                            );
                                        }
                                    },
                                );
                            });
                            if selected {
                                ui.add_space(4.0);
                                let font = FontId::proportional(12.0);
                                for id in &group.track_ids {
                                    if let Some(track) = app.library.track(id) {
                                        let label = format!(
                                            "{} — {}",
                                            track.display_artist(),
                                            track.display_title()
                                        );
                                        if ui
                                            .add(
                                                Button::new(
                                                    RichText::new(label).size(12.0).color(palette.muted),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Воспроизвести")
                                            .clicked()
                                        {
                                            actions.push(Action::PlayList {
                                                ids: vec![id.clone()],
                                                start: 0,
                                            });
                                        }
                                    }
                                }
                                let _ = font;
                            }
                        });
                }
            });
    });
}
