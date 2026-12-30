//! Playback queue side panel.

use eframe::egui::{
    pos2, vec2, Context, CursorIcon, FontId, Frame, Margin, Rect, ScrollArea, Sense, SidePanel, Ui,
};

use crate::app::{Action, App};
use crate::icons::Icon;
use crate::ui::{self, Row};

pub fn show(app: &mut App, ctx: &Context, actions: &mut Vec<Action>) {
    if !app.show_queue {
        return;
    }
    let palette = app.palette;
    SidePanel::right("queue-panel")
        .exact_width(300.0)
        .resizable(false)
        .frame(Frame::none().fill(palette.panel).inner_margin(Margin {
            left: 12.0,
            right: 12.0,
            top: 14.0,
            bottom: 12.0,
        }))
        .show(ctx, |ui| {
            let (head_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            ui::text_left(
                &ui.painter_at(head_rect),
                Rect::from_min_max(
                    head_rect.min,
                    pos2(head_rect.right() - 80.0, head_rect.bottom()),
                ),
                "Очередь",
                crate::theme::bold(18.0),
                palette.text,
            );
            let close_rect = Rect::from_center_size(
                pos2(head_rect.right() - 16.0, head_rect.center().y),
                vec2(32.0, 32.0),
            );
            if ui::icon_button(
                ui,
                close_rect,
                "queue-close",
                Icon::Close,
                palette.muted,
                &palette,
                "Закрыть очередь",
                false,
            )
            .clicked()
            {
                actions.push(Action::ToggleQueue);
            }
            if !app.queue.is_empty() {
                let clear_rect = Rect::from_center_size(
                    pos2(head_rect.right() - 52.0, head_rect.center().y),
                    vec2(32.0, 32.0),
                );
                if ui::icon_button(
                    ui,
                    clear_rect,
                    "queue-clear",
                    Icon::Trash,
                    palette.muted,
                    &palette,
                    "Очистить очередь",
                    false,
                )
                .clicked()
                {
                    actions.push(Action::ClearQueue);
                }
            }

            let count = app.queue.len();
            let order: Vec<String> = app
                .queue
                .playback_order()
                .into_iter()
                .map(str::to_string)
                .collect();
            let current = app.queue.current().map(str::to_string);
            let (sub_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            let order_note = if app.queue.shuffle {
                "перемешано"
            } else {
                "играют по порядку"
            };
            ui::text_left(
                &ui.painter_at(sub_rect),
                sub_rect,
                &format!("{count} треков · {order_note}"),
                FontId::proportional(12.0),
                palette.muted,
            );

            if order.is_empty() {
                empty_queue(ui, &palette);
                return;
            }

            ScrollArea::vertical()
                .id_salt("queue-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for id in &order {
                        let Some(track) = app.library.track(id) else {
                            continue;
                        };
                        let row = Row::from_track(track, &app.library, &app.user);
                        let is_current = current.as_deref() == Some(id.as_str());
                        queue_row(ui, &row, is_current, app, actions, &palette);
                    }
                });
        });
}

fn empty_queue(ui: &mut Ui, palette: &crate::theme::Palette) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
        crate::icons::paint(
            &ui.painter_at(rect),
            rect.center(),
            36.0,
            Icon::Queue,
            palette.muted,
            2.0,
        );
        ui.add_space(8.0);
        ui.label(
            eframe::egui::RichText::new("Очередь пуста")
                .font(crate::theme::bold(15.0))
                .color(palette.text),
        );
        ui.add_space(4.0);
        ui.label(
            eframe::egui::RichText::new(
                "Нажмите «+» на треке или «Сыграть следующим» в меню по правому клику",
            )
            .size(12.0)
            .color(palette.muted),
        );
    });
}

fn queue_row(
    ui: &mut Ui,
    row: &Row,
    is_current: bool,
    app: &mut App,
    actions: &mut Vec<Action>,
    palette: &crate::theme::Palette,
) {
    let height = 52.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let response = ui
        .interact(
            rect,
            ui.make_persistent_id(("queue-row", &row.id)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if is_current {
        ui.painter().rect_filled(rect, 8.0, palette.accent_soft(34));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 8.0, palette.hover);
    }

    let cover_rect =
        Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(38.0, 38.0));
    let tex = app
        .covers
        .thumb(format!("s:{}", row.id), row.cover_path.clone());
    ui::rounded_image(ui, cover_rect, tex, 6.0);

    let remove_rect =
        Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(28.0, 28.0));
    let text_rect = Rect::from_min_max(
        pos2(cover_rect.right() + 10.0, rect.top()),
        pos2(remove_rect.left() - 4.0, rect.bottom()),
    );
    ui::text_left(
        &ui.painter_at(rect),
        Rect::from_min_max(
            pos2(text_rect.left(), rect.top() + 9.0),
            pos2(text_rect.right(), rect.top() + 27.0),
        ),
        &row.title,
        crate::theme::bold(13.0),
        if is_current {
            palette.accent
        } else {
            palette.text
        },
    );
    ui::text_left(
        &ui.painter_at(rect),
        Rect::from_min_max(pos2(text_rect.left(), rect.top() + 27.0), text_rect.max),
        &row.artist,
        FontId::proportional(11.5),
        palette.muted,
    );

    if is_current {
        crate::icons::paint(
            &ui.painter_at(cover_rect),
            cover_rect.center(),
            16.0,
            Icon::Play,
            eframe::egui::Color32::WHITE,
            2.0,
        );
    }

    if ui::icon_button(
        ui,
        remove_rect,
        ("queue-remove", &row.id),
        Icon::Close,
        palette.muted,
        palette,
        "Убрать из очереди",
        false,
    )
    .clicked()
    {
        actions.push(Action::RemoveFromQueue(row.id.clone()));
    } else if response.clicked() {
        actions.push(Action::JumpQueue(row.id.clone()));
    }

    response.context_menu(|ui| {
        if ui.button("Перейти к треку").clicked() {
            actions.push(Action::JumpQueue(row.id.clone()));
            ui.close_menu();
        }
        if ui.button("Убрать из очереди").clicked() {
            actions.push(Action::RemoveFromQueue(row.id.clone()));
            ui.close_menu();
        }
    });
}
