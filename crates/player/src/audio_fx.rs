//! Optional playback effects: volume normalisation (ReplayGain tags) and
//! short fade-in/fade-out used as a lightweight crossfade.

use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;

const FADE_IN_SECS: f64 = 1.5;
const FADE_OUT_SECS: f64 = 3.0;

/// Linear gain factor from a ReplayGain/R128 tag; `1.0` when no tag exists.
pub fn replay_gain_factor(path: &Path) -> f32 {
    let Ok(tagged) = lofty::read_from_path(path) else {
        return 1.0;
    };
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return 1.0;
    };
    if let Some(value) = tag.get_string(ItemKey::ReplayGainTrackGain) {
        if let Some(db) = parse_db(value) {
            return db_to_factor(db);
        }
    }
    if let Some(value) = tag.get_string(ItemKey::R128TrackGain) {
        // R128 gain is stored as Q7.8 fixed point dB (1/256 dB units).
        if let Ok(raw) = value.trim().parse::<f32>() {
            return db_to_factor(raw / 256.0);
        }
    }
    1.0
}

fn parse_db(value: &str) -> Option<f32> {
    let cleaned = value
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    let db: f32 = cleaned.parse().ok()?;
    db.is_finite().then_some(db)
}

fn db_to_factor(db: f32) -> f32 {
    10.0_f32.powf(db.clamp(-24.0, 12.0) / 20.0).clamp(0.1, 4.0)
}

/// Apply fade-in at the start and fade-out near the end of a track.
pub fn crossfade_gain(position: f64, duration: f64, enabled: bool) -> f32 {
    if !enabled || duration <= 0.0 {
        return 1.0;
    }
    let mut gain = 1.0_f32;
    if position < FADE_IN_SECS {
        gain *= (position / FADE_IN_SECS).clamp(0.0, 1.0) as f32;
    }
    let remaining = duration - position;
    if (0.0..FADE_OUT_SECS).contains(&remaining) {
        gain *= (remaining / FADE_OUT_SECS).clamp(0.0, 1.0) as f32;
    }
    gain.clamp(0.0, 1.0)
}

/// Effective output volume for the current position.
pub fn effective_volume(
    base: f32,
    normalization: f32,
    position: f64,
    duration: f64,
    crossfade: bool,
) -> f32 {
    (base * normalization * crossfade_gain(position, duration, crossfade)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gain_values() {
        assert!((parse_db("-6.5 dB").expect("db") + 6.5).abs() < 1e-6);
        assert!((parse_db("3.0db").expect("db") - 3.0).abs() < 1e-6);
        assert!(parse_db("").is_none());
        assert!((db_to_factor(0.0) - 1.0).abs() < 1e-6);
        assert!(db_to_factor(-24.0) < 1.0);
        assert!(db_to_factor(12.0) > 1.0);
        assert_eq!(replay_gain_factor(Path::new("/missing/file.mp3")), 1.0);
    }

    #[test]
    fn crossfade_fades_in_and_out() {
        assert_eq!(crossfade_gain(10.0, 100.0, false), 1.0);
        assert!(crossfade_gain(0.0, 100.0, true) < 0.01);
        assert!((crossfade_gain(0.75, 100.0, true) - 0.5).abs() < 0.01);
        assert_eq!(crossfade_gain(50.0, 100.0, true), 1.0);
        assert!(crossfade_gain(98.5, 100.0, true) < 0.51);
        assert!(crossfade_gain(100.0, 100.0, true) < 0.01);
    }

    #[test]
    fn effective_volume_combines_factors() {
        let v = effective_volume(0.8, 0.5, 50.0, 100.0, false);
        assert!((v - 0.4).abs() < 1e-6);
        let faded = effective_volume(0.8, 1.0, 0.0, 100.0, true);
        assert!(faded < 0.01);
    }
}
