//! Colour palette, typography and egui visuals for the two themes.
//!
//! Dark theme contract: background `#121212`, panels `#181818`, accent
//! `#1DB954`, primary text `#FFFFFF`, secondary text `#B3B3B3`.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke,
    TextStyle, Visuals,
};
use minispot_core::ThemeMode;

/// Accent used when the user has not chosen a custom colour.
pub const DEFAULT_ACCENT: &str = "#1DB954";

/// Named accent presets shown in the accent picker.
pub const ACCENT_PRESETS: &[(&str, &str)] = &[
    ("Spotify", "#1DB954"),
    ("Ocean", "#2D9CDB"),
    ("Violet", "#9B51E0"),
    ("Sunset", "#F2994A"),
    ("Rose", "#EB5757"),
    ("Teal", "#00B8A9"),
];

/// Parsed `#RRGGBB` colour. Returns `None` for malformed input.
pub fn parse_hex(hex: &str) -> Option<Color32> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// Resolved colours for one frame.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    /// Slightly elevated surface (hovered rows, cards).
    pub card: Color32,
    /// Hover state for controls.
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub border: Color32,
    pub track: Color32,
    pub danger: Color32,
    pub input_bg: Color32,
    pub on_accent: Color32,
}

impl Palette {
    #[allow(dead_code)]
    pub fn new(mode: ThemeMode, accent: &str) -> Self {
        Self::new_with_system(mode, accent, None)
    }

    /// Build a palette; `System` resolves through `system_dark` (dark when
    /// unknown).
    pub fn new_with_system(mode: ThemeMode, accent: &str, system_dark: Option<bool>) -> Self {
        let accent = parse_hex(accent)
            .or_else(|| parse_hex(DEFAULT_ACCENT))
            .unwrap_or(Color32::from_rgb(0x1D, 0xB9, 0x54));
        let mode = match mode {
            ThemeMode::System => {
                if system_dark.unwrap_or(true) {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                }
            }
            other => other,
        };
        match mode {
            ThemeMode::Dark => Self {
                dark: true,
                bg: Color32::from_rgb(0x12, 0x12, 0x12),
                panel: Color32::from_rgb(0x18, 0x18, 0x18),
                card: Color32::from_rgb(0x22, 0x22, 0x22),
                hover: Color32::from_rgb(0x2A, 0x2A, 0x2A),
                text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                muted: Color32::from_rgb(0xB3, 0xB3, 0xB3),
                accent,
                border: Color32::from_rgb(0x2C, 0x2C, 0x2C),
                track: Color32::from_rgb(0x4D, 0x4D, 0x4D),
                danger: Color32::from_rgb(0xEB, 0x57, 0x57),
                input_bg: Color32::from_rgb(0x24, 0x24, 0x24),
                on_accent: Color32::from_rgb(0x0B, 0x0B, 0x0B),
            },
            ThemeMode::Light | ThemeMode::System => Self {
                dark: false,
                bg: Color32::from_rgb(0xF4, 0xF4, 0xF4),
                panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                hover: Color32::from_rgb(0xE8, 0xE8, 0xE8),
                text: Color32::from_rgb(0x14, 0x14, 0x14),
                muted: Color32::from_rgb(0x5E, 0x5E, 0x5E),
                accent,
                border: Color32::from_rgb(0xDC, 0xDC, 0xDC),
                track: Color32::from_rgb(0xC4, 0xC4, 0xC4),
                danger: Color32::from_rgb(0xC6, 0x28, 0x28),
                input_bg: Color32::from_rgb(0xEF, 0xEF, 0xEF),
                on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            },
        }
    }

    /// Accent colour blended towards a surface (used for selected rows).
    pub fn accent_soft(&self, alpha: u8) -> Color32 {
        let [r, g, b, _] = self.accent.to_array();
        Color32::from_rgba_unmultiplied(r, g, b, alpha)
    }

    /// Blend two colours in sRGB space.
    pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
        let t = t.clamp(0.0, 1.0);
        let mix_u8 = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(
            mix_u8(a.r(), b.r()),
            mix_u8(a.g(), b.g()),
            mix_u8(a.b(), b.b()),
        )
    }
}

const BOLD_FAMILY: &str = "minispot-bold";

/// A font id for emphasised text (falls back to the regular sans font if no
/// bold system font was found).
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from(BOLD_FAMILY)))
}

/// Regular sans-serif font id.
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

fn font_candidates(bold: bool) -> &'static [&'static str] {
    if bold {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "C:\\Windows\\Fonts\\segoeuib.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
    }
}

fn load_first_existing(candidates: &[&str]) -> Option<(String, Vec<u8>)> {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                return Some(((*path).to_string(), bytes));
            }
        }
    }
    None
}

/// Register a system sans-serif font (Cyrillic-capable) with egui's bundled
/// fonts as fallback. Falls back gracefully to the embedded fonts if no
/// system font can be read.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let mut proportional = Vec::new();
    let mut bold_chain = Vec::new();

    if let Some((_, bytes)) = load_first_existing(font_candidates(false)) {
        let name = "minispot-sans".to_string();
        fonts
            .font_data
            .insert(name.clone(), FontData::from_owned(bytes));
        proportional.push(name.clone());
        bold_chain.push(name);
    }
    if let Some((_, bytes)) = load_first_existing(font_candidates(true)) {
        let name = "minispot-sans-bold".to_string();
        fonts
            .font_data
            .insert(name.clone(), FontData::from_owned(bytes));
        bold_chain.insert(0, name);
    }

    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    bold_chain.extend(defaults.iter().cloned());
    proportional.extend(defaults);

    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from(BOLD_FAMILY)), bold_chain);

    ctx.set_fonts(fonts);
}

/// Apply palette + spacing to the egui context.
pub fn apply(ctx: &Context, palette: &Palette) {
    let mut visuals = if palette.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = palette.dark;
    visuals.override_text_color = Some(palette.text);
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.panel;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.extreme_bg_color = palette.input_bg;
    visuals.faint_bg_color = palette.card;
    visuals.code_bg_color = palette.card;
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = Color32::from_rgb(0xF2, 0xC9, 0x4C);
    visuals.error_fg_color = palette.danger;
    visuals.selection.bg_fill = palette.accent_soft(70);
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.window_rounding = Rounding::same(12.0);
    visuals.menu_rounding = Rounding::same(8.0);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 6.0),
        blur: 18.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if palette.dark { 140 } else { 45 }),
    };
    visuals.window_shadow = visuals.popup_shadow;

    let radius = Rounding::same(8.0);
    visuals.widgets.noninteractive.bg_fill = palette.panel;
    visuals.widgets.noninteractive.weak_bg_fill = palette.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.noninteractive.rounding = radius;

    visuals.widgets.inactive.bg_fill = palette.hover;
    visuals.widgets.inactive.weak_bg_fill = palette.card;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.inactive.rounding = radius;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = palette.hover;
    visuals.widgets.hovered.weak_bg_fill = palette.hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.accent_soft(140));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, palette.text);
    visuals.widgets.hovered.rounding = radius;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = palette.accent;
    visuals.widgets.active.weak_bg_fill = palette.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, palette.on_accent);
    visuals.widgets.active.rounding = radius;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = palette.hover;
    visuals.widgets.open.weak_bg_fill = palette.hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text);
    visuals.widgets.open.rounding = radius;

    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(32.0, 32.0);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;
        style.text_styles.insert(TextStyle::Body, regular(15.0));
        style.text_styles.insert(TextStyle::Button, regular(14.0));
        style.text_styles.insert(TextStyle::Heading, bold(24.0));
        style.text_styles.insert(TextStyle::Small, regular(12.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, regular(13.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_palette_matches_contract_colours() {
        let p = Palette::new(ThemeMode::Dark, DEFAULT_ACCENT);
        assert_eq!(p.bg, Color32::from_rgb(0x12, 0x12, 0x12));
        assert_eq!(p.panel, Color32::from_rgb(0x18, 0x18, 0x18));
        assert_eq!(p.accent, Color32::from_rgb(0x1D, 0xB9, 0x54));
        assert_eq!(p.text, Color32::WHITE);
        assert_eq!(p.muted, Color32::from_rgb(0xB3, 0xB3, 0xB3));
    }

    #[test]
    fn parses_hex_and_falls_back_on_garbage() {
        assert_eq!(parse_hex("#ff8800"), Some(Color32::from_rgb(255, 136, 0)));
        assert_eq!(parse_hex("ff8800"), Some(Color32::from_rgb(255, 136, 0)));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("nonsense"), None);
        let p = Palette::new(ThemeMode::Dark, "bad");
        assert_eq!(p.accent, Color32::from_rgb(0x1D, 0xB9, 0x54));
    }
}
