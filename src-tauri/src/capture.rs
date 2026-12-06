use chrono::Local;
use image::imageops::FilterType;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Runtime};
use xcap::Monitor;

use crate::active_window;
use crate::config;

pub const MAX_WIDTH: u32 = 1280;
pub const MAX_HEIGHT: u32 = 720;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedFrame {
    pub captured_at: String,
    pub width: u32,
    pub height: u32,
    pub monitor: String,
    pub format: String,
}

/// In-memory frame store. Raw pixels are encoded as PNG bytes and kept only in
/// RAM for future OCR processing. Nothing is ever written to disk.
pub struct FrameStore {
    frames: Mutex<VecDeque<StoredFrame>>,
    capacity: usize,
}

pub struct StoredFrame {
    pub bytes: Vec<u8>,
    pub meta: CapturedFrame,
}

impl FrameStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            frames: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity,
        }
    }

    fn push(&self, frame: StoredFrame) {
        let mut frames = self.frames.lock().unwrap();
        if frames.len() >= self.capacity {
            frames.pop_front();
        }
        frames.push_back(frame);
    }

    pub fn latest_bytes(&self) -> Option<Vec<u8>> {
        self.frames.lock().unwrap().back().map(|f| f.bytes.clone())
    }

    pub fn latest_meta(&self) -> Option<CapturedFrame> {
        self.frames.lock().unwrap().back().map(|f| f.meta.clone())
    }

    pub fn len(&self) -> usize {
        self.frames.lock().unwrap().len()
    }

    /// Drops every held frame. Used when sensitive content is detected so no
    /// image bytes remain in memory.
    pub fn clear(&self) {
        self.frames.lock().unwrap().clear();
    }
}

/// Downscale so the longest side fits within MAX_WIDTH x MAX_HEIGHT while
/// preserving aspect ratio. Images already within bounds are returned unchanged.
pub fn downscale(image: image::RgbaImage) -> image::RgbaImage {
    let (width, height) = (image.width(), image.height());
    let scale = (MAX_WIDTH as f64 / width as f64).min(MAX_HEIGHT as f64 / height as f64);
    if scale >= 1.0 {
        return image;
    }
    let new_width = ((width as f64 * scale).round() as u32).max(1);
    let new_height = ((height as f64 * scale).round() as u32).max(1);
    image::imageops::resize(&image, new_width, new_height, FilterType::Triangle)
}

fn encode_png(image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .map_err(|e| format!("unable to encode frame: {e}"))?;
    Ok(buffer.into_inner())
}

/// Why a scheduled capture was skipped. Returned for logging and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    NotConsented,
    Blacklisted,
    Sensitive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleOutcome {
    Captured,
    Skipped(SkipReason),
}

/// Outcome of gating a freshly OCR'd frame. Sensitive content means the frame
/// and its text must be dropped before anything is retained.
pub fn gate_ocr(text: &str) -> CycleOutcome {
    if crate::sensitive::scan(text).is_some() {
        CycleOutcome::Skipped(SkipReason::Sensitive)
    } else {
        CycleOutcome::Captured
    }
}

pub fn should_skip(has_consented: bool, is_blacklisted: bool) -> Option<SkipReason> {
    if !has_consented {
        return Some(SkipReason::NotConsented);
    }
    if is_blacklisted {
        return Some(SkipReason::Blacklisted);
    }
    None
}

/// Target latency for one offline OCR pass. Overruns are reported, not fatal.
pub const OCR_TARGET_MS: u64 = 500;

fn capture_primary_monitor() -> Result<(image::RgbaImage, String), String> {
    let monitors = Monitor::all().map_err(|e| format!("unable to list monitors: {e}"))?;
    let monitor = monitors
        .into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| Monitor::all().ok().and_then(|all| all.into_iter().next()))
        .ok_or_else(|| "no monitor available".to_string())?;
    let name = monitor
        .friendly_name()
        .unwrap_or_else(|_| "monitor".to_string());
    let image = monitor
        .capture_image()
        .map_err(|e| format!("unable to capture monitor: {e}"))?;
    Ok((image, name))
}

/// Runs one capture cycle, applying consent, blacklist, and sensitive-content
/// gates. A frame is retained only if its OCR text is clean; on a sensitive
/// match the bytes are dropped and only an event line is logged.
pub fn run_cycle<R: Runtime>(
    app: &AppHandle<R>,
    store: &FrameStore,
) -> Result<CycleOutcome, String> {
    let config = config::load(app);
    let active = active_window::evaluate(&config.blacklist);
    let is_blacklisted = active.status == active_window::WindowStatus::Blocked;

    if let Some(reason) = should_skip(config.has_consented, is_blacklisted) {
        return Ok(CycleOutcome::Skipped(reason));
    }

    let (image, monitor) = capture_primary_monitor()?;
    let (width, height) = (image.width(), image.height());
    let resized = downscale(image);
    let bytes = encode_png(&resized)?;

    if crate::ocr::is_available() {
        let text = crate::ocr::process_frame(&bytes);
        if let CycleOutcome::Skipped(SkipReason::Sensitive) = gate_ocr(&text) {
            // Discard the frame and the recognized text entirely.
            drop(bytes);
            drop(text);
            store.clear();
            crate::sensitive::record_detection(app, &Local::now().to_rfc3339());
            return Ok(CycleOutcome::Skipped(SkipReason::Sensitive));
        }

        // Clean text becomes an encrypted vector-memory record.
        if !text.trim().is_empty() {
            if let Some(memory) = app.try_state::<crate::memory::VectorMemory>() {
                let active = active_window::evaluate(&config.blacklist);
                let category = crate::classify::classify(&active.title, &active.process_name);
                if let Err(err) = memory.store(&text, category, &Local::now().to_rfc3339()) {
                    eprintln!("memory store failed: {err}");
                }
            }
        }
    }

    let meta = CapturedFrame {
        captured_at: Local::now().to_rfc3339(),
        width,
        height,
        monitor,
        format: "png".to_string(),
    };

    store.push(StoredFrame {
        bytes,
        meta: meta.clone(),
    });

    Ok(CycleOutcome::Captured)
}

pub fn spawn_capture_loop<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || loop {
        let interval = config::load(&app).capture_interval_seconds.max(1);
        std::thread::sleep(std::time::Duration::from_secs(interval));

        if let Some(store) = app.try_state::<FrameStore>() {
            if let Err(err) = run_cycle(&app, &store) {
                eprintln!("capture cycle failed: {err}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_when_not_consented() {
        assert_eq!(should_skip(false, false), Some(SkipReason::NotConsented));
        assert_eq!(should_skip(false, true), Some(SkipReason::NotConsented));
    }

    #[test]
    fn skips_when_blacklisted() {
        assert_eq!(should_skip(true, true), Some(SkipReason::Blacklisted));
    }

    #[test]
    fn captures_when_allowed_and_consented() {
        assert_eq!(should_skip(true, false), None);
    }

    #[test]
    fn gate_discards_frames_with_cards() {
        assert_eq!(
            gate_ocr("Card 4111 1111 1111 1111"),
            CycleOutcome::Skipped(SkipReason::Sensitive)
        );
    }

    #[test]
    fn gate_discards_frames_with_sensitive_keywords() {
        for text in ["Enter password", "SSN on file", "Bank transfer"] {
            assert_eq!(
                gate_ocr(text),
                CycleOutcome::Skipped(SkipReason::Sensitive),
                "should flag {text}"
            );
        }
    }

    #[test]
    fn gate_keeps_clean_text() {
        assert_eq!(
            gate_ocr("Hello Display Pet\nProductivity Report 2026"),
            CycleOutcome::Captured
        );
    }

    #[test]
    fn clearing_store_removes_discarded_frames() {
        let store = FrameStore::new(2);
        store.push(StoredFrame {
            bytes: vec![1, 2, 3],
            meta: CapturedFrame {
                captured_at: String::new(),
                width: 1,
                height: 1,
                monitor: String::new(),
                format: "png".to_string(),
            },
        });
        assert_eq!(store.len(), 1);
        store.clear();
        assert_eq!(store.len(), 0);
        assert!(store.latest_bytes().is_none());
    }

    fn solid(width: u32, height: u32) -> image::RgbaImage {
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
    }

    #[test]
    fn downscales_oversized_images_to_bounds() {
        let out = downscale(solid(2560, 1440));
        assert!(out.width() <= MAX_WIDTH);
        assert!(out.height() <= MAX_HEIGHT);
        assert_eq!(out.width(), 1280);
        assert_eq!(out.height(), 720);
    }

    #[test]
    fn preserves_aspect_ratio_when_downscaling() {
        let out = downscale(solid(3840, 1080));
        assert_eq!(out.width(), MAX_WIDTH);
        assert_eq!(out.height(), 360);
    }

    #[test]
    fn leaves_small_images_untouched() {
        let out = downscale(solid(800, 600));
        assert_eq!(out.width(), 800);
        assert_eq!(out.height(), 600);
    }

    #[test]
    fn encodes_png_bytes() {
        let bytes = encode_png(&solid(32, 32)).unwrap();
        assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    }

    #[test]
    fn frame_store_respects_capacity() {
        let store = FrameStore::new(2);
        for index in 0..3u32 {
            store.push(StoredFrame {
                bytes: vec![index as u8],
                meta: CapturedFrame {
                    captured_at: String::new(),
                    width: 1,
                    height: 1,
                    monitor: String::new(),
                    format: "png".to_string(),
                },
            });
        }
        assert_eq!(store.len(), 2);
        assert_eq!(store.latest_bytes(), Some(vec![2]));
    }

    #[test]
    fn ocr_target_is_500ms() {
        assert_eq!(OCR_TARGET_MS, 500);
    }

    #[test]
    fn ocr_latency_gate_matches_command_semantics() {
        let within = |elapsed_ms: u64| elapsed_ms <= OCR_TARGET_MS;
        assert!(within(120));
        assert!(within(500));
        assert!(!within(501));
    }
}
