//! Egui UI panels and shared custom widgets.

pub mod ai_search;
pub mod categories;
pub mod import;
pub mod library;
pub mod modals;
pub mod notice_bar;
pub mod now_playing;
pub mod player_bar;
pub mod queue;
pub mod recommendations;
pub mod settings;
pub mod sidebar;
pub mod youtube;

use std::hash::Hash;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    pos2, vec2, Align, Color32, CursorIcon, FontId, Galley, Painter, Pos2, Rect, Response,
    RichText, Sense, Stroke, TextureHandle, Ui, Vec2,
};
use minispot_core::{format_duration, Library, Track, UserData};

use crate::app::{Action, App};
use crate::icons::{self, Icon};
use crate::theme::{self, Palette};

/// Height of the bottom mini-player bar.
pub const PLAYER_BAR_HEIGHT: f32 = 88.0;

/// Egui id of the library search field (used to focus it from hotkeys).
pub const SEARCH_FIELD_ID: &str = "minispot-search-field";

/// Owned row data for list rendering, so the UI never holds borrows into the
/// library while loading cover textures.
pub struct Row {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u32,
    pub liked: bool,
    pub cover_path: Option<PathBuf>,
}

impl Row {
    pub fn from_track(track: &Track, library: &Library, user: &UserData) -> Self {
        Self {
            id: track.id.clone(),
            title: track.display_title().to_string(),
            artist: track.display_artist().to_string(),
            album: track.display_album().unwrap_or_default().to_string(),
            duration: track.duration,
            liked: user.is_liked(&track.id),
            cover_path: library.cover_path(track),
        }
    }

    pub fn duration_text(&self) -> String {
        format_duration(self.duration)
    }
}

/// Format a floating point position as `m:ss`.
pub fn format_secs(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.floor() as u32
    } else {
        0
    };
    format_duration(total)
}

/// Round accent play/pause button.
pub fn play_pause_button(
    ui: &mut Ui,
    center: Pos2,
    radius: f32,
    playing: bool,
    palette: &Palette,
    id_salt: impl Hash,
    tooltip: &str,
) -> Response {
    let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    let id = ui.make_persistent_id(("play-pause", id_salt));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered() || response.dragged();
    let fill = if hovered {
        Palette::mix(palette.accent, Color32::WHITE, 0.14)
    } else {
        palette.accent
    };
    let painter = ui.painter_at(rect.expand(2.0));
    painter.circle_filled(center, radius, fill);
    let icon = if playing { Icon::Pause } else { Icon::Play };
    let nudge = if playing { 0.0 } else { radius * 0.06 };
    icons::paint(
        &painter,
        pos2(center.x + nudge, center.y),
        radius * 0.95,
        icon,
        palette.on_accent,
        3.0,
    );
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Progress bar with elapsed/total time labels. Handles click-to-seek and
/// drag-with-preview.
pub fn progress_bar(
    ui: &mut Ui,
    rect: Rect,
    app: &mut App,
    actions: &mut Vec<Action>,
    id_salt: impl Hash,
    accent: Color32,
    always_thumb: bool,
) {
    let palette = app.palette;
    let has_track = app.current_track().is_some();
    let duration = app
        .current_track()
        .map(|t| t.duration as f64)
        .filter(|d| *d > 0.0)
        .unwrap_or_else(|| app.engine.duration());
    let position = app.shown_position();
    let fraction = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let time_w = 42.0;
    let painter = ui.painter_at(rect);
    let left_rect = Rect::from_min_max(rect.min, pos2(rect.left() + time_w, rect.bottom()));
    let right_rect = Rect::from_min_max(pos2(rect.right() - time_w, rect.top()), rect.max);
    text_right(
        &painter,
        left_rect,
        &format_secs(position),
        FontId::proportional(11.0),
        palette.muted,
    );
    let total = if duration > 0.0 {
        format_secs(duration)
    } else {
        "--:--".to_string()
    };
    text_left(
        &painter,
        right_rect,
        &total,
        FontId::proportional(11.0),
        palette.muted,
    );
    let bar_rect = Rect::from_min_max(
        pos2(rect.left() + time_w + 8.0, rect.center().y - 7.0),
        pos2(rect.right() - time_w - 8.0, rect.center().y + 7.0),
    );
    if !has_track || duration <= 0.0 || bar_rect.width() < 30.0 {
        painter.rect_filled(bar_rect, 2.0, palette.track);
        return;
    }
    let bar = slider_bar(
        ui,
        bar_rect,
        fraction,
        &palette,
        id_salt,
        accent,
        always_thumb,
    );
    if bar.committed {
        let target = bar.value.map(|v| v as f64 * duration).or(app.seek_preview);
        if let Some(target) = target {
            app.seek_preview = None;
            actions.push(Action::Seek(target));
        }
    } else if let Some(v) = bar.value {
        let target = v as f64 * duration;
        app.position = target;
        app.seek_preview = Some(target);
    }
}

/// Volume mute button + slider filling `rect`.
pub fn volume_control(
    ui: &mut Ui,
    rect: Rect,
    app: &mut App,
    actions: &mut Vec<Action>,
    id_salt: impl Hash + Copy,
) {
    let palette = app.palette;
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(32.0, 32.0));
    let vol = app.user.volume;
    let (icon, tip) = if vol <= 0.001 {
        (Icon::VolumeMute, "Включить звук")
    } else if vol < 0.5 {
        (Icon::VolumeLow, "Выключить звук")
    } else {
        (Icon::VolumeHigh, "Выключить звук")
    };
    if icon_button(
        ui,
        icon_rect,
        ("vol-icon", id_salt),
        icon,
        palette.muted,
        &palette,
        tip,
        false,
    )
    .clicked()
    {
        if vol > 0.001 {
            app.volume_memory = vol;
            actions.push(Action::SetVolume(0.0));
        } else {
            let restore = if app.volume_memory > 0.001 {
                app.volume_memory
            } else {
                0.7
            };
            actions.push(Action::SetVolume(restore));
        }
    }
    let bar_rect = Rect::from_min_max(
        pos2(icon_rect.right() + 4.0, rect.center().y - 8.0),
        pos2(rect.right() - 4.0, rect.center().y + 8.0),
    );
    if bar_rect.width() < 20.0 {
        return;
    }
    let bar = slider_bar(
        ui,
        bar_rect,
        vol,
        &palette,
        ("vol-bar", id_salt),
        palette.text,
        false,
    );
    if let Some(v) = bar.value {
        actions.push(Action::SetVolume(v));
    }
}

/// Filled "danger" confirmation button.
pub fn danger_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    ui.add(
        eframe::egui::Button::new(
            RichText::new(label)
                .color(Color32::WHITE)
                .font(theme::bold(14.0)),
        )
        .fill(palette.danger)
        .stroke(Stroke::NONE)
        .rounding(8.0)
        .min_size(vec2(0.0, 34.0)),
    )
}

/// Square icon button with hover highlight painted directly, so it looks
/// identical in every theme and needs no icon font.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id_salt: impl Hash,
    icon: Icon,
    color: Color32,
    palette: &Palette,
    tooltip: &str,
    active: bool,
) -> Response {
    let id = ui.make_persistent_id(("icon-button", id_salt));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let lit = response.hovered() || response.dragged();
    let painter = ui.painter_at(rect.expand(2.0));
    if active {
        painter.rect_filled(rect, 8.0, palette.accent_soft(46));
    } else if lit {
        painter.rect_filled(rect, 8.0, palette.hover);
    }
    let color = if active {
        palette.accent
    } else if lit {
        palette.text
    } else {
        color
    };
    let size = (rect.width().min(rect.height()) * 0.6).clamp(12.0, 28.0);
    icons::paint(&painter, rect.center(), size, icon, color, 2.0);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Filled accent button (e.g. "Играть").
pub fn primary_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    ui.add(
        eframe::egui::Button::new(
            RichText::new(label)
                .color(palette.on_accent)
                .font(theme::bold(14.0)),
        )
        .fill(palette.accent)
        .stroke(Stroke::NONE)
        .rounding(8.0)
        .min_size(vec2(0.0, 34.0)),
    )
}

/// Subtle secondary button.
pub fn secondary_button(ui: &mut Ui, label: &str, palette: &Palette) -> Response {
    ui.add(
        eframe::egui::Button::new(RichText::new(label).color(palette.text).size(14.0))
            .fill(palette.card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(8.0)
            .min_size(vec2(0.0, 34.0)),
    )
}

/// Lay out a single line of text with an ellipsis if it does not fit.
fn layout_line(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob {
        halign: Align::LEFT,
        wrap: TextWrapping {
            max_width: max_width.max(1.0),
            max_rows: 1,
            break_anywhere: true,
            ..Default::default()
        },
        ..Default::default()
    };
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// Left-aligned single-line text vertically centred in `rect`.
pub fn text_left(painter: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    let galley = layout_line(painter, text, font, color, rect.width());
    let pos = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    painter.galley(pos, galley, color);
}

/// Centred single-line text.
pub fn text_center(painter: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    let galley = layout_line(painter, text, font, color, rect.width());
    let pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, color);
}

/// Right-aligned single-line text.
pub fn text_right(painter: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    let galley = layout_line(painter, text, font, color, rect.width());
    let pos = pos2(
        rect.right() - galley.size().x,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, color);
}

/// Draw a rounded cover texture.
pub fn rounded_image(ui: &mut Ui, rect: Rect, texture: &TextureHandle, rounding: f32) {
    let image = eframe::egui::Image::from_texture((texture.id(), rect.size()))
        .fit_to_exact_size(rect.size())
        .rounding(rounding);
    ui.put(rect, image);
}

/// Result of dragging/clicking on a custom bar widget.
pub struct BarResult {
    /// New fraction in `0..=1` when the pointer is interacting with the bar.
    pub value: Option<f32>,
    /// True on the frame a click or drag was released.
    pub committed: bool,
}

/// Custom slider bar used for seeking and volume. Returns a fraction when the
/// user clicks or drags.
pub fn slider_bar(
    ui: &mut Ui,
    rect: Rect,
    fraction: f32,
    palette: &Palette,
    id_salt: impl Hash,
    accent: Color32,
    always_thumb: bool,
) -> BarResult {
    let id = ui.make_persistent_id(("bar", id_salt));
    let hit = rect.expand2(vec2(0.0, 6.0));
    let response = ui
        .interact(hit, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);

    let mut value = None;
    if response.clicked() || response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            value = Some(((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0));
        }
    }
    let committed = response.clicked() || response.drag_stopped();
    let shown = value.unwrap_or(fraction).clamp(0.0, 1.0);
    let active = response.hovered() || response.dragged();

    let painter = ui.painter_at(hit.expand2(vec2(8.0, 4.0)));
    let cy = rect.center().y;
    let track_rect = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
    painter.rect_filled(track_rect, 2.0, palette.track);
    let x = rect.left() + rect.width() * shown;
    if shown > 0.0 {
        let filled = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(x, cy + 2.0));
        painter.rect_filled(filled, 2.0, accent);
    }
    if always_thumb || active {
        painter.circle_filled(pos2(x, cy), 5.5, Color32::WHITE);
    }

    BarResult { value, committed }
}
