//! Vector icons painted directly with `egui::Painter`.
//!
//! No icon fonts or image assets are needed, so the icons scale crisply to any
//! DPI and automatically pick up the current theme colour.

use eframe::egui::epaint::PathShape;
use eframe::egui::{pos2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

/// All icons used by the player UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    RepeatOne,
    Heart,
    HeartFilled,
    Search,
    Library,
    Playlist,
    History,
    VolumeHigh,
    VolumeLow,
    VolumeMute,
    Queue,
    Plus,
    Trash,
    Pencil,
    Close,
    Check,
    SortAsc,
    SortDesc,
    Moon,
    Sun,
    Music,
    Grip,
    Expand,
    Collapse,
    Download,
    Tag,
    Sparkle,
    Settings,
}

/// Draw `icon` centred at `center` inside a square of `size` points.
pub fn paint(
    painter: &Painter,
    center: Pos2,
    size: f32,
    icon: Icon,
    color: Color32,
    stroke_width: f32,
) {
    let r = size * 0.5;
    let p = |x: f32, y: f32| pos2(center.x + x * r, center.y + y * r);
    let stroke = Stroke::new((stroke_width * (size / 24.0).max(0.75)).max(1.0), color);
    let w = stroke.width;

    let polyline = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::line(pts, stroke));
    };
    let filled = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        painter.line_segment([p(x1, y1), p(x2, y2)], stroke);
    };
    let circle = |x: f32, y: f32, radius: f32| {
        painter.circle_stroke(p(x, y), radius * r, stroke);
    };
    let dot = |x: f32, y: f32, radius: f32| {
        painter.circle_filled(p(x, y), radius * r, color);
    };
    let rounded = |x1: f32, y1: f32, x2: f32, y2: f32, radius: f32| {
        painter.rect_filled(Rect::from_two_pos(p(x1, y1), p(x2, y2)), radius, color);
    };

    match icon {
        Icon::Play => {
            filled(&[(-0.52, -0.78), (-0.52, 0.78), (0.78, 0.0)]);
        }
        Icon::Pause => {
            rounded(-0.6, -0.72, -0.16, 0.72, 2.0);
            rounded(0.16, -0.72, 0.6, 0.72, 2.0);
        }
        Icon::Next => {
            filled(&[(-0.8, -0.68), (-0.8, 0.68), (0.18, 0.0)]);
            rounded(0.4, -0.7, 0.68, 0.7, 2.0);
        }
        Icon::Prev => {
            filled(&[(0.8, -0.68), (0.8, 0.68), (-0.18, 0.0)]);
            rounded(-0.68, -0.7, -0.4, 0.7, 2.0);
        }
        Icon::Shuffle => {
            polyline(&[(-0.85, -0.55), (-0.45, -0.55), (0.25, 0.55), (0.65, 0.55)]);
            polyline(&[(0.5, 0.28), (0.85, 0.55), (0.5, 0.82)]);
            polyline(&[(-0.85, 0.55), (-0.45, 0.55), (0.25, -0.55), (0.65, -0.55)]);
            polyline(&[(0.5, -0.82), (0.85, -0.55), (0.5, -0.28)]);
        }
        Icon::Repeat | Icon::RepeatOne => {
            // Loop: top arrow to the right, bottom arrow to the left.
            polyline(&[(-0.55, -0.6), (0.5, -0.6), (0.82, -0.3), (0.82, 0.05)]);
            polyline(&[(0.55, -0.6), (0.85, -0.9), (0.85, -0.3)]);
            polyline(&[(0.55, 0.6), (-0.5, 0.6), (-0.82, 0.3), (-0.82, -0.05)]);
            polyline(&[(-0.55, 0.6), (-0.85, 0.9), (-0.85, 0.3)]);
            if icon == Icon::RepeatOne {
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    "1",
                    FontId::proportional(size * 0.5),
                    color,
                );
            }
        }
        Icon::Heart | Icon::HeartFilled => {
            let mut points = Vec::with_capacity(48);
            let steps = 44;
            for i in 0..steps {
                let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                let x = 16.0 * t.sin().powi(3) / 17.0 * 0.88;
                let y = -(13.0 * t.cos()
                    - 5.0 * (2.0 * t).cos()
                    - 2.0 * (3.0 * t).cos()
                    - (4.0 * t).cos())
                    / 17.0
                    * 0.88;
                points.push(p(x, y + 0.12));
            }
            let shape = if icon == Icon::HeartFilled {
                PathShape {
                    points,
                    closed: true,
                    fill: color,
                    stroke: Stroke::NONE.into(),
                }
            } else {
                PathShape {
                    points,
                    closed: true,
                    fill: Color32::TRANSPARENT,
                    stroke: stroke.into(),
                }
            };
            painter.add(Shape::Path(shape));
        }
        Icon::Search => {
            circle(-0.15, -0.15, 0.55);
            line(0.25, 0.25, 0.82, 0.82);
        }
        Icon::Library | Icon::Music => {
            dot(-0.35, 0.52, 0.24);
            dot(0.42, 0.32, 0.24);
            line(-0.12, 0.52, -0.12, -0.58);
            line(0.65, 0.32, 0.65, -0.78);
            line(-0.12, -0.58, 0.65, -0.78);
        }
        Icon::Playlist => {
            dot(-0.75, -0.5, 0.14);
            dot(-0.75, 0.0, 0.14);
            dot(-0.75, 0.5, 0.14);
            line(-0.42, -0.5, 0.82, -0.5);
            line(-0.42, 0.0, 0.82, 0.0);
            line(-0.42, 0.5, 0.82, 0.5);
        }
        Icon::History => {
            circle(0.0, 0.0, 0.82);
            polyline(&[(0.0, -0.5), (0.0, 0.05), (0.38, 0.28)]);
        }
        Icon::VolumeHigh | Icon::VolumeLow | Icon::VolumeMute => {
            filled(&[
                (-0.85, -0.24),
                (-0.48, -0.24),
                (-0.08, -0.62),
                (-0.08, 0.62),
                (-0.48, 0.24),
                (-0.85, 0.24),
            ]);
            if icon == Icon::VolumeMute {
                line(0.28, -0.32, 0.8, 0.32);
                line(0.28, 0.32, 0.8, -0.32);
            } else {
                let arc = |radius: f32, from: f32, to: f32| {
                    let mut pts = Vec::new();
                    let steps = 12;
                    for i in 0..=steps {
                        let t = from + (to - from) * i as f32 / steps as f32;
                        pts.push(p(0.05 + radius * t.cos(), radius * t.sin()));
                    }
                    painter.add(Shape::line(pts, stroke));
                };
                arc(0.45, -0.9, 0.9);
                if icon == Icon::VolumeHigh {
                    arc(0.82, -0.9, 0.9);
                }
            }
        }
        Icon::Queue => {
            line(-0.82, -0.55, 0.18, -0.55);
            line(-0.82, -0.05, 0.18, -0.05);
            line(-0.82, 0.45, -0.1, 0.45);
            filled(&[(0.36, -0.2), (0.36, 0.62), (0.9, 0.21)]);
        }
        Icon::Plus => {
            line(-0.62, 0.0, 0.62, 0.0);
            line(0.0, -0.62, 0.0, 0.62);
        }
        Icon::Trash => {
            line(-0.75, -0.5, 0.75, -0.5);
            polyline(&[(-0.25, -0.5), (-0.2, -0.75), (0.2, -0.75), (0.25, -0.5)]);
            polyline(&[(-0.55, -0.5), (-0.45, 0.75), (0.45, 0.75), (0.55, -0.5)]);
            line(-0.2, -0.2, -0.17, 0.48);
            line(0.2, -0.2, 0.17, 0.48);
        }
        Icon::Pencil => {
            polyline(&[
                (-0.7, 0.7),
                (-0.55, 0.2),
                (0.4, -0.75),
                (0.75, -0.4),
                (-0.2, 0.55),
                (-0.7, 0.7),
            ]);
            line(0.15, -0.5, 0.5, -0.15);
        }
        Icon::Close => {
            line(-0.55, -0.55, 0.55, 0.55);
            line(-0.55, 0.55, 0.55, -0.55);
        }
        Icon::Check => {
            polyline(&[(-0.65, 0.05), (-0.2, 0.5), (0.65, -0.45)]);
        }
        Icon::SortAsc | Icon::SortDesc => {
            let flip = |y: f32| if icon == Icon::SortAsc { y } else { -y };
            line(-0.85, flip(-0.5), -0.1, flip(-0.5));
            line(-0.85, flip(0.0), -0.3, flip(0.0));
            line(-0.85, flip(0.5), -0.5, flip(0.5));
            line(0.42, flip(-0.6), 0.42, flip(0.65));
            polyline(&[(0.15, flip(0.35)), (0.42, flip(0.65)), (0.7, flip(0.35))]);
        }
        Icon::Moon => {
            // Crescent outline: outer arc from top-right around the left to
            // bottom-right, then back along the inner arc.
            let steps = 22;
            let mut points = Vec::with_capacity(2 * steps + 2);
            let a0 = 0.9_f32;
            let a1 = std::f32::consts::TAU - 0.9;
            for i in 0..=steps {
                let t = a0 + (a1 - a0) * i as f32 / steps as f32;
                points.push((-0.1 + 0.85 * t.cos(), 0.85 * t.sin()));
            }
            let b0 = -1.39_f32;
            let b1 = -(std::f32::consts::TAU - 1.39);
            for i in 0..=steps {
                let t = b0 + (b1 - b0) * i as f32 / steps as f32;
                points.push((0.3 + 0.68 * t.cos(), 0.68 * t.sin()));
            }
            polyline(&points);
        }
        Icon::Sun => {
            circle(0.0, 0.0, 0.4);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                line(0.62 * a.cos(), 0.62 * a.sin(), 0.9 * a.cos(), 0.9 * a.sin());
            }
        }
        Icon::Grip => {
            for row in [-0.5, 0.0, 0.5] {
                dot(-0.28, row, 0.11);
                dot(0.28, row, 0.11);
            }
        }
        Icon::Expand => {
            polyline(&[(-0.7, -0.1), (-0.7, -0.7), (-0.1, -0.7)]);
            polyline(&[(0.7, 0.1), (0.7, 0.7), (0.1, 0.7)]);
            line(-0.65, -0.65, -0.15, -0.15);
            line(0.65, 0.65, 0.15, 0.15);
        }
        Icon::Collapse => {
            polyline(&[(-0.15, -0.7), (-0.7, -0.7), (-0.7, -0.15)]);
            polyline(&[(0.15, 0.7), (0.7, 0.7), (0.7, 0.15)]);
            line(0.65, 0.65, 0.15, 0.15);
            line(-0.65, -0.65, -0.15, -0.15);
        }
        Icon::Download => {
            line(0.0, -0.8, 0.0, 0.25);
            polyline(&[(-0.45, -0.15), (0.0, 0.3), (0.45, -0.15)]);
            polyline(&[(-0.75, 0.35), (-0.75, 0.75), (0.75, 0.75), (0.75, 0.35)]);
        }
        Icon::Tag => {
            polyline(&[
                (-0.8, -0.15),
                (-0.15, -0.8),
                (0.8, -0.8),
                (0.8, 0.15),
                (0.15, 0.8),
                (-0.8, -0.15),
            ]);
            dot(0.38, -0.38, 0.16);
        }
        Icon::Sparkle => {
            polyline(&[
                (0.0, -0.85),
                (0.22, -0.22),
                (0.85, 0.0),
                (0.22, 0.22),
                (0.0, 0.85),
                (-0.22, 0.22),
                (-0.85, 0.0),
                (-0.22, -0.22),
                (0.0, -0.85),
            ]);
            line(0.6, -0.7, 0.6, -0.4);
            line(0.45, -0.55, 0.75, -0.55);
        }
        Icon::Settings => {
            circle(0.0, 0.0, 0.38);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                line(
                    0.62 * a.cos(),
                    0.62 * a.sin(),
                    0.88 * a.cos(),
                    0.88 * a.sin(),
                );
            }
        }
    }
    let _ = w;
}
