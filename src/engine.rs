//! Движок: раз в секунду проверяет будильники в своём потоке, даже когда окно спрятано.

use crate::{
    audio::{Audio, Job},
    core::{now_ms, phrase, Alarm, Data, Kind, HOUR, MIN},
    platform, store,
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicI64, Ordering},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    thread,
    time::Duration,
};

pub struct Shared {
    data: Mutex<Data>,
    pub audio: Audio,
    pub net: crate::net::Net,
    pub muted_until: AtomicI64,
    pub save_failed: AtomicBool,
    pub ctx: OnceLock<eframe::egui::Context>,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn save(&self, d: &Data) {
        self.save_failed.store(store::save(d).is_err(), Ordering::Relaxed);
    }

    pub fn announce(&self, d: &Data, kind: Kind, list: &[Alarm], notify: bool) {
        if list.is_empty() {
            return;
        }
        let s = &d.settings;
        let now = now_ms();
        let (title, text) = phrase(kind, list, now);
        if notify && s.notify {
            let body = list
                .iter()
                .map(|a| if a.location.is_empty() { a.name.clone() } else { format!("{} — {}", a.name, a.location) })
                .collect::<Vec<_>>()
                .join("\n");
            thread::spawn(move || platform::notify(title, body));
        }
        if kind == Kind::Expired && s.show_window {
            // В отдельном потоке: Win32 ждёт поток окна, а тот может ждать наши данные.
            thread::spawn(platform::attention);
        }
        if now < self.muted_until.load(Ordering::Relaxed) {
            return;
        }
        self.audio.play(Job {
            chime: s.sound_on.then(|| s.sound.clone()),
            recording: s.speak.then_some(kind),
            speech: s.speak.then_some(text),
            ..job(d)
        });
    }
}

/// Заготовка задания с текущими громкостью и голосом.
pub fn job(d: &Data) -> Job {
    let s = &d.settings;
    Job { voice: s.voice.clone(), rate: s.rate, volume: s.volume.clamp(0.0, 1.0), ..Default::default() }
}

pub fn start() -> Arc<Shared> {
    let mut data = store::load();
    if data.cleanup(now_ms()) {
        let _ = store::save(&data);
    }
    let shared = Arc::new(Shared {
        data: Mutex::new(data),
        audio: Audio::start(),
        net: Default::default(),
        muted_until: AtomicI64::new(0),
        save_failed: AtomicBool::new(false),
        ctx: OnceLock::new(),
    });
    let _ = SHARED.set(shared.clone());
    shared.net.start(&shared);
    let s = shared.clone();
    thread::spawn(move || {
        platform::keep_awake();
        let (mut last_repeat, mut last_cleanup) = (0, now_ms());
        loop {
            step(&s, &mut last_repeat, &mut last_cleanup);
            thread::sleep(Duration::from_secs(1));
        }
    });
    shared
}

fn step(s: &Shared, last_repeat: &mut i64, last_cleanup: &mut i64) {
    let now = now_ms();
    let mut d = s.lock();
    let mut t = d.tick(now, last_repeat);
    if now - *last_cleanup > HOUR {
        *last_cleanup = now;
        t.changed |= d.cleanup(now);
    }
    if t.changed {
        s.save(&d);
    }
    s.announce(&d, Kind::Expired, &t.newly_expired, true);
    s.announce(&d, Kind::Expired, &t.repeat, false);
    s.announce(&d, Kind::Soon, &t.soon, true);
    drop(d);
    platform::set_tray_tooltip(if t.expired_count > 0 {
        format!("Будильник сроков: просрочено {}", t.expired_count)
    } else {
        "Будильник сроков".into()
    });
    if let Some(ctx) = s.ctx.get() {
        ctx.request_repaint();
    }
}

pub fn mute(s: &Shared) {
    s.muted_until.store(now_ms() + 5 * MIN, Ordering::Relaxed);
    s.audio.stop();
}

/// Полный выход (крестик только прячет окно в трей).
pub fn quit() {
    if !platform::request_quit() {
        exit();
    }
}
pub fn exit() {
    // Берём блокировку, чтобы не оборвать запись файла.
    let _data = SHARED.get().map(|s| s.lock());
    std::process::exit(0);
}
