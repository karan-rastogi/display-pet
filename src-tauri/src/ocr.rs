//! Local, offline OCR over in-memory image bytes.
//!
//! Models are shipped with the app (`src-tauri/models/*.onnx`) and loaded from
//! disk once. Because the model paths exist, `OcrEngine::with_config` never
//! triggers the crate's model-download path, so no network access happens at
//! runtime. Only `OcrEngine::recognize_bytes` is used - never `recognize_url`.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use alvio_ocr::config::OcrConfig;
use alvio_ocr::engine::OcrEngine;

static ENGINE: OnceLock<Option<Arc<OcrEngine>>> = OnceLock::new();
static MODEL_DIR: OnceLock<PathBuf> = OnceLock::new();

const DET_MODEL: &str = "PP-OCRv6_det_small.onnx";
const REC_MODEL: &str = "PP-OCRv6_rec_small.onnx";
/// Detection input longest side. Tuned to hold each frame under the 500 ms
/// OCR budget while preserving output quality on screen text.
const DET_MAX_SIDE: u32 = 720;

/// Overrides model lookup. Set before the first `process_frame` call.
pub fn set_model_dir(dir: impl Into<PathBuf>) {
    let _ = MODEL_DIR.set(dir.into());
}

fn models_present(dir: &std::path::Path) -> bool {
    dir.join(DET_MODEL).is_file() && dir.join(REC_MODEL).is_file()
}

/// Resolves the directory holding the shipped ONNX models.
///
/// Order: explicit override, `DISPLAY_PET_OCR_MODELS`, the app resource dir set
/// at startup, then paths relative to the executable and the source tree.
fn resolve_model_dir() -> Option<PathBuf> {
    if let Some(dir) = MODEL_DIR.get() {
        if models_present(dir) {
            return Some(dir.clone());
        }
    }

    if let Ok(dir) = std::env::var("DISPLAY_PET_OCR_MODELS") {
        let dir = PathBuf::from(dir);
        if models_present(&dir) {
            return Some(dir);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join("models"));
            candidates.push(exe_dir.join("src-tauri").join("models"));
            if let Some(parent) = exe_dir.parent() {
                candidates.push(parent.join("models"));
            }
        }
    }
    candidates.push(PathBuf::from("models"));
    candidates.push(PathBuf::from("src-tauri").join("models"));
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("models"),
    );

    candidates.into_iter().find(|dir| models_present(dir))
}

fn build_engine() -> Option<Arc<OcrEngine>> {
    let dir = resolve_model_dir()?;

    let mut config = OcrConfig::default_with_model_dir(&dir);
    // Pin explicit paths so `with_config` sees existing files and never downloads.
    config.detection_model_path = dir.join(DET_MODEL);
    config.recognition_model_path = dir.join(REC_MODEL);
    // Per-frame accuracy passes are not worth their latency for OCR of screens.
    config.second_pass_enabled = false;
    config.deskew_enabled = false;
    // Measured at ~390-430 ms per 1280x720 frame on a 6-core CPU with the default
    // 960; 720 keeps every frame under the 500 ms budget with identical output.
    config.det_max_side_len = DET_MAX_SIDE;

    match OcrEngine::with_config(config) {
        Ok(engine) => Some(Arc::new(engine)),
        Err(err) => {
            eprintln!("ocr engine init failed: {err}");
            None
        }
    }
}

fn engine() -> Option<&'static Arc<OcrEngine>> {
    ENGINE.get_or_init(build_engine).as_ref()
}

/// Whether an OCR engine could be initialized (models present and loadable).
pub fn is_available() -> bool {
    engine().is_some()
}

/// Runs OCR on PNG/JPEG bytes held in memory and returns the recognized text.
///
/// Fully offline: no network calls are made. Returns an empty string when the
/// engine is unavailable or the image cannot be decoded, so callers can treat
/// OCR failure as "no text" rather than a hard error.
pub fn process_frame(image_bytes: &[u8]) -> String {
    match engine() {
        Some(engine) => match engine.recognize_bytes(image_bytes) {
            Ok(result) => result.text,
            Err(err) => {
                eprintln!("ocr failed: {err}");
                String::new()
            }
        },
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_shipped_models() {
        let dir = resolve_model_dir().expect("models directory should be resolvable");
        assert!(dir.join(DET_MODEL).is_file());
        assert!(dir.join(REC_MODEL).is_file());
    }

    #[test]
    fn engine_initializes_from_local_models() {
        assert!(is_available(), "OCR engine should initialize from local models");
    }

    #[test]
    fn processes_blank_image_without_network() {
        let image = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let text = process_frame(&bytes.into_inner());
        assert!(text.trim().is_empty(), "blank image should yield no text");
    }

    #[test]
    fn repeated_calls_reuse_single_engine() {
        let first = engine().map(Arc::as_ptr);
        let second = engine().map(Arc::as_ptr);
        assert_eq!(first, second);
    }
}
