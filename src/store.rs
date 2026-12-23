//! Хранение данных: %APPDATA%\ExpiryAlarmRust\data.json

use crate::core::{Data, Kind};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("ExpiryAlarmRust")
}

pub fn load() -> Data {
    let file = dir().join("data.json");
    let Ok(text) = fs::read_to_string(&file) else { return Data::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        // Повреждённый файл не затираем: его ещё можно восстановить вручную.
        let _ = fs::rename(&file, dir().join("data.broken.json"));
        Data::default()
    })
}

/// Пишем во временный файл и переименовываем, чтобы сбой питания не испортил данные.
pub fn save(data: &Data) -> io::Result<()> {
    fs::create_dir_all(dir())?;
    let tmp = dir().join("data.json.tmp");
    write(&tmp, data)?;
    fs::rename(tmp, dir().join("data.json"))
}

pub fn write(path: &Path, data: &Data) -> io::Result<()> {
    use io::Write;
    let mut f = fs::File::create(path)?;
    f.write_all(&serde_json::to_vec_pretty(data)?)?;
    f.sync_all()
}

pub fn read(path: &Path) -> Option<Data> {
    serde_json::from_str(fs::read_to_string(path).ok()?.trim_start_matches('\u{feff}')).ok()
}

// ---------- свои записи ----------

fn rec_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Expired => "voice-expired",
        Kind::Soon => "voice-soon",
    }
}
pub fn recording(kind: Kind) -> Option<PathBuf> {
    ["mp3", "m4a", "wav"].iter().map(|e| dir().join(format!("{}.{e}", rec_name(kind)))).find(|p| p.exists())
}
pub fn set_recording(kind: Kind, src: &Path) -> io::Result<()> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !["mp3", "m4a", "wav"].contains(&ext.as_str()) {
        return Err(io::Error::other("нужен файл mp3, m4a или wav"));
    }
    let bytes = fs::read(src)?;
    fs::create_dir_all(dir())?;
    remove_recording(kind);
    fs::write(dir().join(format!("{}.{ext}", rec_name(kind))), bytes)
}
pub fn remove_recording(kind: Kind) {
    while let Some(p) = recording(kind) {
        if fs::remove_file(p).is_err() {
            break;
        }
    }
}
