//! Заглушки, чтобы интерфейс и логику можно было запускать и проверять не только в Windows.

use super::{Filter, OcrError, Voice};
use crate::photo::{Line, Photo};
use std::path::PathBuf;

pub fn acquire_single_instance() -> bool {
    true
}
pub fn keep_awake() {}
pub fn attach_window(_: &eframe::CreationContext<'_>) {}
pub fn hide_window() {}
pub fn attention() {}
pub fn start_tray() {}
pub fn request_quit() -> bool {
    false
}
pub fn set_tray_tooltip(_: String) {}
pub fn notify(_: String, _: String) {}
pub fn voices() -> Vec<Voice> {
    vec![]
}
pub fn synthesize(_: &str, _: &str, _: f32) -> Option<Vec<u8>> {
    None
}
pub fn autostart() -> bool {
    false
}
pub fn set_autostart(_: bool) {}
pub fn open_speech_settings() {}
pub fn pick_file(_: Filter) -> Option<PathBuf> {
    std::env::var_os("EA_OPEN").map(Into::into)
}
pub fn pick_files(f: Filter) -> Vec<PathBuf> {
    pick_file(f).into_iter().collect()
}
pub fn open_language_settings() {}
/// Для проверки вне Windows: программа tesseract и файл PNG.
pub fn recognize(path: &std::path::Path) -> Result<Photo, OcrError> {
    let bad = |_| OcrError::BadImage;
    let mut r = png::Decoder::new(std::fs::File::open(path).map_err(bad)?).read_info().map_err(|_| OcrError::BadImage)?;
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).map_err(|_| OcrError::BadImage)?;
    let step = i.color_type.samples();
    let rgba = buf[..i.buffer_size()].chunks(step).flat_map(|p| [p[0], p[step.min(3) / 2], p[step.min(3) - 1], 255]).collect();
    let out = std::process::Command::new("tesseract")
        .arg(path)
        .args(["-", "-l", "rus", "--psm", "11", "tsv"])
        .output()
        .map_err(|_| OcrError::NoRussian)?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines: Vec<(String, Line)> = vec![];
    for row in text.lines().skip(1) {
        let c: Vec<&str> = row.split('\t').collect();
        if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
            continue;
        }
        let id = c[1..5].join("-");
        let n: Vec<f32> = c[6..10].iter().map(|v| v.parse().unwrap_or(0.0)).collect();
        match lines.last_mut().filter(|l| l.0 == id) {
            Some((_, l)) => {
                let (right, bottom) = ((l.x + l.w).max(n[0] + n[2]), (l.y + l.h).max(n[1] + n[3]));
                l.y = l.y.min(n[1]);
                (l.w, l.h) = (right - l.x, bottom - l.y);
                l.text += " ";
                l.text += c[11];
            }
            None => lines.push((id, Line { text: c[11].into(), x: n[0], y: n[1], w: n[2], h: n[3] })),
        }
    }
    Ok(Photo { width: i.width as usize, height: i.height as usize, rgba, lines: lines.into_iter().map(|l| l.1).collect() })
}
pub fn save_file(_: Filter, _: &str) -> Option<PathBuf> {
    std::env::var_os("EA_SAVE").map(Into::into)
}
