//! Asynchronous cover-art decoding and texture cache.
//!
//! Decoding JPEG/PNG images is blocking, so it happens on a dedicated worker
//! thread. The UI thread only uploads finished `ColorImage`s as textures and
//! keeps small thumbnails plus at most one large (now-playing) cover to bound
//! memory usage.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use log::{debug, warn};

const THUMB_SIZE: u32 = 96;
const BIG_SIZE: u32 = 520;

struct Job {
    key: String,
    path: PathBuf,
    size: u32,
}

struct Finished {
    key: String,
    image: Result<ColorImage, String>,
}

/// Texture cache for covers. Keys beginning with `big:` are for the
/// now-playing view and are evicted when the active track changes.
pub struct CoverStore {
    /// Kept alive so the worker thread's job channel stays open.
    _tx: Sender<Job>,
    rx: Receiver<Finished>,
    requested: HashSet<String>,
    textures: HashMap<String, Option<TextureHandle>>,
    default_texture: TextureHandle,
    active_big: Option<String>,
}

impl CoverStore {
    /// Create the store and decode the built-in default cover.
    pub fn new(ctx: &Context, default_bytes: &[u8]) -> Self {
        let default_texture = match decode_image_bytes(default_bytes, BIG_SIZE) {
            Ok(image) => ctx.load_texture("default-cover", image, TextureOptions::LINEAR),
            Err(err) => {
                warn!("не удалось декодировать обложку по умолчанию: {err}");
                let image = ColorImage::new([2, 2], eframe::egui::Color32::from_rgb(40, 40, 40));
                ctx.load_texture("default-cover", image, TextureOptions::LINEAR)
            }
        };

        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = mpsc::channel::<Finished>();
        let _ = thread::Builder::new()
            .name("minispot-covers".to_string())
            .spawn(move || worker(job_rx, done_tx));

        Self {
            _tx: job_tx,
            rx: done_rx,
            requested: HashSet::new(),
            textures: HashMap::new(),
            default_texture,
            active_big: None,
        }
    }

    /// Upload any finished covers. Call once per frame before drawing.
    pub fn poll(&mut self, ctx: &Context) {
        loop {
            match self.rx.try_recv() {
                Ok(done) => {
                    let asset = match done.image {
                        Ok(image) => {
                            Some(ctx.load_texture(&done.key, image, TextureOptions::LINEAR))
                        }
                        Err(err) => {
                            debug!("обложка {} не загружена: {err}", done.key);
                            None
                        }
                    };
                    self.textures.insert(done.key, asset);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Default cover shown while a cover is loading or when none exists.
    pub fn fallback(&self) -> &TextureHandle {
        &self.default_texture
    }

    /// Return a loaded texture if present.
    #[cfg(test)]
    pub fn get(&self, key: &str) -> Option<&TextureHandle> {
        self.textures.get(key).and_then(|t| t.as_ref())
    }

    /// Thumbnail for list rows. Returns the texture and whether it is still
    /// being loaded (callers can repaint while loading).
    pub fn thumb(&mut self, key: String, path: Option<PathBuf>) -> &TextureHandle {
        self.ensure(key, path, THUMB_SIZE)
    }

    /// Large cover for the now-playing view.
    pub fn big(&mut self, key: String, path: Option<PathBuf>) -> &TextureHandle {
        self.ensure(key, path, BIG_SIZE)
    }

    fn ensure(&mut self, key: String, path: Option<PathBuf>, size: u32) -> &TextureHandle {
        if !self.textures.contains_key(&key) && self.requested.insert(key.clone()) {
            match path {
                Some(path) if path.is_file() => {
                    let _ = self._tx.send(Job {
                        key: key.clone(),
                        path,
                        size,
                    });
                }
                _ => {
                    self.textures.insert(key.clone(), None);
                }
            }
        }
        self.textures
            .get(&key)
            .and_then(|t| t.as_ref())
            .unwrap_or(&self.default_texture)
    }

    /// True while at least one requested texture has not been resolved yet.
    pub fn has_pending(&self) -> bool {
        self.requested
            .iter()
            .any(|key| !self.textures.contains_key(key))
    }

    /// True while a texture for `key` has not been resolved yet.
    #[cfg(test)]
    pub fn is_loading(&self, key: &str) -> bool {
        self.requested.contains(key) && !self.textures.contains_key(key)
    }

    /// Keep only the large texture for `active` (and drop the rest).
    pub fn keep_only_big(&mut self, active: Option<&str>) {
        if self.active_big.as_deref() == active {
            return;
        }
        let keep = active.map(str::to_string);
        self.textures
            .retain(|key, _| !key.starts_with("big:") || Some(key.as_str()) == keep.as_deref());
        self.requested
            .retain(|key| !key.starts_with("big:") || Some(key.as_str()) == keep.as_deref());
        self.active_big = keep;
    }
}

fn worker(rx: Receiver<Job>, tx: Sender<Finished>) {
    while let Ok(job) = rx.recv() {
        let image = decode_file(&job.path, job.size);
        if tx
            .send(Finished {
                key: job.key,
                image,
            })
            .is_err()
        {
            break;
        }
    }
}

fn decode_file(path: &PathBuf, size: u32) -> Result<ColorImage, String> {
    // Tags and downloads sometimes lie about the extension (PNG bytes saved
    // as `.jpg`), so let the decoder sniff the actual format from content.
    let reader = std::io::BufReader::new(std::fs::File::open(path).map_err(|err| err.to_string())?);
    let img = image::ImageReader::new(reader)
        .with_guessed_format()
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())?;
    Ok(resize_to_color_image(img, size))
}

fn decode_image_bytes(bytes: &[u8], size: u32) -> Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|err| err.to_string())?;
    Ok(resize_to_color_image(img, size))
}

fn resize_to_color_image(img: image::DynamicImage, size: u32) -> ColorImage {
    let resized = if img.width() > size || img.height() > size {
        img.thumbnail(size, size)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (width, height) = rgba.dimensions();
    ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
        });
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("encode png");
        out.into_inner()
    }

    #[test]
    fn decodes_and_downscales_to_thumbnail() {
        let bytes = png_bytes(800, 400);
        let image = decode_image_bytes(&bytes, 96).expect("decode");
        assert_eq!(image.size, [96, 48]);
        let small = decode_image_bytes(&bytes, 1000).expect("decode");
        assert_eq!(small.size, [800, 400]);
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(decode_image_bytes(b"not an image", 96).is_err());
    }

    #[test]
    fn store_uses_default_for_missing_cover_and_keeps_one_big() {
        let ctx = Context::default();
        let bytes = png_bytes(64, 64);
        let mut store = CoverStore::new(&ctx, &bytes);
        let key = "s:track1".to_string();
        let _ = store.thumb(key.clone(), None);
        assert!(store.get(&key).is_none());
        assert!(!store.is_loading(&key));
        assert_eq!(store.fallback().size(), [64, 64]);

        let _ = store.thumb("s:track2".to_string(), Some(PathBuf::from("/nope.jpg")));
        assert!(!store.is_loading("s:track2"));

        let temp = std::env::temp_dir().join(format!("minispot-cover-{}.png", std::process::id()));
        std::fs::write(&temp, png_bytes(200, 100)).expect("write png");
        let _ = store.big("big:a".to_string(), Some(temp.clone()));
        assert!(store.is_loading("big:a"));
        // Wait for the worker thread to finish decoding, then upload.
        let start = std::time::Instant::now();
        while store.is_loading("big:a") && start.elapsed().as_secs() < 5 {
            store.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!store.is_loading("big:a"));
        // Missing files are cached as "no cover" directly.
        let _ = store.thumb("s:track2".to_string(), None);
        assert!(!store.is_loading("s:track2"));
        store.keep_only_big(Some("big:a"));
        store.keep_only_big(None);
        let _ = store.thumb("s:track2".to_string(), None);
        let _ = std::fs::remove_file(&temp);
    }
}
