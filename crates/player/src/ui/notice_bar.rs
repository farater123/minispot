//! Transient toast notification shown above the player bar.

use eframe::egui::{
    vec2, Align2, Area, Color32, Context, Frame, Id, Margin, Order, RichText, Shadow, Stroke,
};

use crate::app::App;

pub fn show(app: &App, ctx: &Context) {
    let Some(notice) = &app.notice else {
        return;
    };
    let palette = app.palette;
    let (fill, stroke, text_color) = if notice.is_error {
        (palette.danger, Stroke::NONE, Color32::WHITE)
    } else {
        (
            palette.card,
            Stroke::new(1.0_f32, palette.border),
            palette.text,
        )
    };
    let offset_y = if app.now_playing_full { -28.0 } else { -104.0 };
    Area::new(Id::new("minispot-notice"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, [0.0, offset_y])
        .interactable(false)
        .show(ctx, |ui| {
            Frame::none()
                .fill(fill)
                .rounding(10.0)
                .stroke(stroke)
                .inner_margin(Margin::symmetric(16.0, 10.0))
                .shadow(Shadow {
                    offset: vec2(0.0, 6.0),
                    blur: 18.0,
                    spread: 0.0,
                    color: Color32::from_black_alpha(90),
                })
                .show(ui, |ui| {
                    ui.label(RichText::new(&notice.text).size(13.0).color(text_color));
                });
        });
}
