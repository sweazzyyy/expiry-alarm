//! Всё, что зависит от системы: окно, трей, уведомления, голос, автозапуск, выбор файлов.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

#[derive(Clone, Debug)]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub lang: String,
}

impl Voice {
    pub fn is_russian(&self) -> bool {
        self.lang.to_lowercase().starts_with("ru")
    }
}

/// Выбранный голос, иначе первый русский.
pub fn pick_voice<'a>(voices: &'a [Voice], wanted: &str) -> Option<&'a Voice> {
    voices.iter().find(|v| v.id == wanted).or_else(|| voices.iter().find(|v| v.is_russian()))
}

/// Чем закончилось распознавание, если текста нет.
pub enum OcrError {
    /// В Windows не установлено распознавание русского.
    NoRussian,
    /// Файл не открылся как изображение.
    BadImage,
}

pub enum Filter {
    Json,
    Picture,
    /// Всё, что можно импортировать: JSON и картинка с данными.
    Import,
    Photo,
    Audio,
}
impl Filter {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn parts(&self) -> (&'static str, &'static [&'static str]) {
        match self {
            Filter::Json => ("Данные JSON", &["json"]),
            Filter::Picture => ("Картинка PNG", &["png"]),
            Filter::Import => ("Данные или картинка", &["json", "png"]),
            Filter::Photo => ("Фото", &["jpg", "jpeg", "png", "heic", "webp", "bmp", "tif", "tiff"]),
            Filter::Audio => ("Звук", &["mp3", "m4a", "wav"]),
        }
    }
}
