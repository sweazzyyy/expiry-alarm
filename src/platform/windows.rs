use super::{pick_voice, Filter, OcrError, Voice};
use crate::photo::{Line, Photo};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicIsize, AtomicU32, Ordering},
        Mutex,
    },
    thread,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
};
use windows::{
    core::{h, w, HSTRING, PCWSTR},
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    Globalization::Language,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    },
    Media::Ocr::OcrEngine,
    Media::SpeechSynthesis::SpeechSynthesizer,
    Storage::Streams::{Buffer, DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND},
        System::{
            Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED},
            Threading::{CreateEventW, CreateMutexW, GetCurrentThreadId, SetEvent, WaitForSingleObject, INFINITE},
            WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        },
        UI::{
            Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW},
            WindowsAndMessaging::*,
        },
    },
    UI::Notifications::{ToastNotification, ToastNotificationManager},
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const APP_ID: &str = "ru.pizzeria.expiry-alarm-rust";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "ExpiryAlarmRust";

// ---------- один экземпляр ----------

/// false, если программа уже запущена. Тогда просим её показать окно.
pub fn acquire_single_instance() -> bool {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID));
        let Ok(event) = CreateEventW(None, false, false, w!("Local\\ExpiryAlarmRustShow")) else { return true };
        // Дескрипторы намеренно не закрываем: они живут до конца процесса.
        let mutex = CreateMutexW(None, false, w!("Local\\ExpiryAlarmRust"));
        if mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(event);
            return false;
        }
        let event = event.0 as isize;
        thread::spawn(move || loop {
            WaitForSingleObject(windows::Win32::Foundation::HANDLE(event as *mut _), INFINITE);
            show_window();
        });
        true
    }
}

/// Не даём компьютеру уснуть, пока жив вызвавший поток.
pub fn keep_awake() {
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    }
}

// ---------- окно ----------
// Прячем и показываем напрямую через Win32: скрытое окно eframe не обрабатывает свои команды.

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn attach_window(cc: &eframe::CreationContext<'_>) {
    if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
        WINDOW.store(h.hwnd.get(), Ordering::Relaxed);
    }
}
fn hwnd() -> Option<HWND> {
    let h = WINDOW.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}
pub fn hide_window() {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}
pub fn show_window() {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        }
    }
}
/// Показать окно, не отбирая фокус, и мигать в панели задач.
pub fn attention() {
    if let Some(h) = hwnd() {
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            let _ = FlashWindowEx(&FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd: h,
                dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
                uCount: 0,
                dwTimeout: 0,
            });
        }
    }
}

// ---------- трей ----------

static TRAY_THREAD: AtomicU32 = AtomicU32::new(0);
static TOOLTIP: Mutex<String> = Mutex::new(String::new());

pub fn set_tray_tooltip(text: String) {
    *TOOLTIP.lock().unwrap() = text;
}

/// Полный выход. false, если трея нет и выходить нужно самостоятельно.
pub fn request_quit() -> bool {
    let id = TRAY_THREAD.load(Ordering::Relaxed);
    id != 0 && unsafe { PostThreadMessageW(id, WM_QUIT, Default::default(), Default::default()) }.is_ok()
}

/// Трей живёт в своём потоке с собственным циклом сообщений и не зависит от окна.
pub fn start_tray() {
    thread::spawn(|| {
        let menu = Menu::new();
        let open = MenuItem::new("Открыть", true, None);
        let quit = MenuItem::new("Выход", true, None);
        let _ = menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit]);
        let (open, quit) = (open.id().clone(), quit.id().clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == open {
                show_window();
            } else if e.id == quit {
                unsafe { PostQuitMessage(0) };
            }
        }));
        TrayIconEvent::set_event_handler(Some(|e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_window();
            }
        }));
        let (rgba, w, h) = crate::icon_rgba();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Будильник сроков")
            .with_icon(tray_icon::Icon::from_rgba(rgba, w, h).expect("иконка"))
            .build();
        let Ok(tray) = tray else { return };
        TRAY_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let mut shown = String::new();
        unsafe {
            SetTimer(None, 0, 1000, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                    let text = TOOLTIP.lock().unwrap().clone();
                    if text != shown {
                        let _ = tray.set_tooltip(Some(&text));
                        shown = text;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drop(tray); // убираем значок до выхода, иначе он останется висеть
        crate::engine::exit();
    });
}

// ---------- WinRT ----------

/// Выполняет работу с WinRT в отдельном потоке с нужным режимом COM.
fn winrt<T: Send + 'static>(f: impl FnOnce() -> windows::core::Result<T> + Send + 'static) -> Option<T> {
    thread::spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        f().ok()
    })
    .join()
    .ok()
    .flatten()
}

static TOASTS: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

pub fn notify(title: String, body: String) {
    // Без регистрации AppUserModelId Windows молча отбрасывает уведомления обычных exe.
    if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}")) {
        let _ = k.set_value("DisplayName", &"Будильник сроков");
    }
    winrt(move || {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(format!(
            "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><audio silent=\"true\"/></toast>",
            escape(&title),
            escape(&body)
        )))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.Activated(&TypedEventHandler::new(|_, _| {
            show_window();
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
        // Держим ссылку, иначе щелчок по уведомлению не дойдёт до программы.
        let mut kept = TOASTS.lock().unwrap();
        kept.push(toast);
        if kept.len() > 20 {
            kept.remove(0);
        }
        Ok(())
    });
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            c => c.to_string(),
        })
        .collect()
}

pub fn voices() -> Vec<Voice> {
    winrt(|| {
        SpeechSynthesizer::AllVoices()?
            .into_iter()
            .map(|v| Ok(Voice { id: v.Id()?.to_string(), name: v.DisplayName()?.to_string(), lang: v.Language()?.to_string() }))
            .collect()
    })
    .unwrap_or_default()
}

/// Синтезирует речь голосом Windows и возвращает WAV.
pub fn synthesize(text: &str, voice: &str, rate: f32) -> Option<Vec<u8>> {
    let chosen = pick_voice(&voices(), voice).map(|v| v.id.clone());
    let text = HSTRING::from(text);
    winrt(move || {
        let synth = SpeechSynthesizer::new()?;
        if let Some(id) = chosen {
            for v in SpeechSynthesizer::AllVoices()? {
                if v.Id()?.to_string() == id {
                    synth.SetVoice(&v)?;
                }
            }
        }
        synth.Options()?.SetSpeakingRate(rate.clamp(0.5, 3.0) as f64)?;
        let stream = synth.SynthesizeTextToStreamAsync(&text)?.get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.get()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(buf)
    })
}

// ---------- распознавание текста ----------

/// Распознаёт русский текст средствами Windows. Фото не покидает компьютер.
pub fn recognize(path: &std::path::Path) -> Result<Photo, OcrError> {
    let bytes = std::fs::read(path).map_err(|_| OcrError::BadImage)?;
    let ready = winrt(|| OcrEngine::IsLanguageSupported(&Language::CreateLanguage(h!("ru"))?)).unwrap_or(false);
    if !ready {
        return Err(OcrError::NoRussian);
    }
    winrt(move || {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&bytes)?;
        writer.StoreAsync()?.get()?;
        writer.FlushAsync()?.get()?;
        stream.Seek(0)?;

        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (decoder.PixelWidth()?.max(1), decoder.PixelHeight()?.max(1));
        // Большие снимки уменьшаем, мелкие увеличиваем: слишком мелкий текст OCR не читает.
        let limit = OcrEngine::MaxImageDimension()?.min(3600) as f32;
        let side = w.max(h) as f32;
        let scale = (limit / side).min(if side < 1600.0 { 2.0 } else { 1.0 });
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(((w as f32 * scale) as u32).max(1))?;
        transform.SetScaledHeight(((h as f32 * scale) as u32).max(1))?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let bitmap = decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;

        let engine = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(h!("ru"))?)?;
        let mut lines = vec![];
        for line in engine.RecognizeAsync(&bitmap)?.get()?.Lines()? {
            // Рамки есть только у слов, рамку строки собираем сами.
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0f32, 0f32);
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                (x0, y0) = (x0.min(r.X), y0.min(r.Y));
                (x1, y1) = (x1.max(r.X + r.Width), y1.max(r.Y + r.Height));
            }
            if x1 > x0 {
                lines.push(Line { text: line.Text()?.to_string(), x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
            }
        }

        let (w, h) = (bitmap.PixelWidth()? as usize, bitmap.PixelHeight()? as usize);
        let buffer = Buffer::Create((w * h * 4) as u32)?;
        bitmap.CopyToBuffer(&buffer)?;
        let mut bgra = vec![0u8; buffer.Length()? as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bgra)?;
        // Для показа хватает уменьшенной копии.
        let step = (w.max(h) / 1000).max(1);
        let (width, height) = (w / step, h / step);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let i = (y * step * w + x * step) * 4;
                rgba.extend([bgra[i + 2], bgra[i + 1], bgra[i], 255]);
            }
        }
        Ok(Photo { width, height, rgba, lines })
    })
    .ok_or(OcrError::BadImage)
}

// ---------- прочее ----------

fn run_command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" --hidden", exe.display())
}
pub fn autostart() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_NAME))
        .is_ok_and(|v| v == run_command())
}
pub fn set_autostart(on: bool) {
    if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) {
        let _ = if on { k.set_value(RUN_NAME, &run_command()) } else { k.delete_value(RUN_NAME) };
    }
}
fn open_settings(page: &HSTRING) {
    unsafe {
        ShellExecuteW(None, h!("open"), page, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}
pub fn open_speech_settings() {
    open_settings(h!("ms-settings:speech"));
}
pub fn open_language_settings() {
    open_settings(h!("ms-settings:regionlanguage"));
}
pub fn pick_file(f: Filter) -> Option<PathBuf> {
    let (name, ext) = f.parts();
    rfd::FileDialog::new().add_filter(name, ext).pick_file()
}
pub fn pick_files(f: Filter) -> Vec<PathBuf> {
    let (name, ext) = f.parts();
    rfd::FileDialog::new().add_filter(name, ext).pick_files().unwrap_or_default()
}
pub fn save_file(f: Filter, name: &str) -> Option<PathBuf> {
    let (filter, ext) = f.parts();
    rfd::FileDialog::new().add_filter(filter, ext).set_file_name(name).save_file()
}
