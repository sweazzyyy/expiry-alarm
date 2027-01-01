//! Синхронизация на компьютере: он может быть главным или подключиться к другому.

use crate::{
    core::{now_ms, Data},
    engine::Shared,
    store,
    sync::{self, Host, Link, Snapshot, SyncError},
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, Weak,
    },
    thread,
    time::Duration,
};

/// Хранится отдельно от данных, чтобы ключ не попал в файл экспорта.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    /// true: этот компьютер главный.
    main: bool,
    link: Link,
}

#[derive(Clone)]
pub struct Device {
    pub name: String,
    pub seen: i64,
}

#[derive(Default)]
pub enum State {
    #[default]
    Off,
    Main {
        link: Link,
        devices: Vec<Device>,
        _host: Host,
    },
    /// Порт занят или сеть недоступна.
    Broken(String),
    Client {
        /// Время последнего удачного обмена и последняя ошибка.
        seen: i64,
        error: Option<String>,
        stop: Arc<AtomicBool>,
    },
}

#[derive(Default)]
pub struct Net(Mutex<State>);

fn file() -> std::path::PathBuf {
    store::dir().join("sync.json")
}

/// Вливает чужой список в наш и сохраняет, если что-то изменилось.
fn absorb(shared: &Shared, other: Snapshot, main: bool) -> Snapshot {
    let now = now_ms();
    let mut d = shared.lock();
    let ringing = expired(&d, now);
    if d.absorb(other, main, now) {
        shared.save(&d);
        // Просроченное списали на другом устройстве: замолкаем сразу.
        if ringing && !expired(&d, now) {
            shared.audio.stop();
        }
        if let Some(c) = shared.ctx.get() {
            c.request_repaint();
        }
    }
    d.snapshot()
}
fn expired(d: &Data, now: i64) -> bool {
    d.alarms.iter().any(|a| a.is_expired(now))
}

impl Net {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn start(&self, shared: &Arc<Shared>) {
        let saved = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Saved>(&t).ok());
        match saved {
            Some(s) if s.main => self.host(shared, s.link),
            Some(s) => self.follow(shared, s.link, 0),
            None => {}
        }
    }

    /// Делает этот компьютер главным.
    pub fn become_main(&self, shared: &Arc<Shared>) {
        let mut link = Link::generate();
        // Порт может занимать другая программа, берём ближайший свободный.
        link.port =
            (sync::PORT..sync::PORT + 10).find(|p| std::net::TcpListener::bind(("0.0.0.0", *p)).is_ok()).unwrap_or(sync::PORT);
        save(true, &link);
        self.host(shared, link);
    }

    fn host(&self, shared: &Arc<Shared>, link: Link) {
        let weak: Weak<Shared> = Arc::downgrade(shared);
        let handler = move |name: &str, data: Snapshot| {
            let Some(shared) = weak.upgrade() else { return data };
            if let State::Main { devices, .. } = &mut *shared.net.state() {
                let seen = now_ms();
                if let Some(d) = devices.iter_mut().find(|d| d.name == name) {
                    d.seen = seen;
                } else if devices.len() < 30 {
                    devices.push(Device { name: name.into(), seen });
                }
            }
            absorb(&shared, data, false)
        };
        *self.state() = match sync::serve(link.clone(), Arc::new(handler)) {
            Ok(host) => State::Main { link, devices: vec![], _host: host },
            Err(e) => State::Broken(format!("Не удалось открыть доступ по сети: {e}")),
        };
    }

    /// Подключается к главному компьютеру. Блокирует на время первого обмена, вызывать из отдельного потока.
    pub fn connect(&self, shared: &Arc<Shared>, code: &str) -> Result<(), String> {
        let mut link = Link::parse(code).ok_or("Это не код подключения")?;
        let mine = shared.lock().joining();
        let got = sync::exchange(&mut link, &device_name(), &mine).map_err(|e| e.text().to_string())?;
        absorb(shared, got, true);
        save(false, &link);
        self.follow(shared, link, now_ms());
        Ok(())
    }

    fn follow(&self, shared: &Arc<Shared>, mut link: Link, seen: i64) {
        let stop = Arc::new(AtomicBool::new(false));
        *self.state() = State::Client { seen, error: None, stop: stop.clone() };
        let weak = Arc::downgrade(shared);
        thread::spawn(move || {
            let name = device_name();
            loop {
                thread::sleep(Duration::from_secs(3));
                let Some(shared) = weak.upgrade() else { return };
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let mine = shared.lock().snapshot();
                let hosts = link.hosts.clone();
                let result = sync::exchange(&mut link, &name, &mine);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if link.hosts != hosts {
                    save(false, &link);
                }
                let failed: Option<SyncError> = match result {
                    Ok(d) => {
                        absorb(&shared, d, true);
                        None
                    }
                    Err(e) => Some(e),
                };
                if let State::Client { seen, error, .. } = &mut *shared.net.state() {
                    if failed.is_none() {
                        *seen = now_ms();
                    }
                    *error = failed.map(|e| e.text().to_string());
                };
            }
        });
    }

    /// Отключает синхронизацию. Код главного компьютера перестаёт действовать навсегда.
    pub fn off(&self) {
        let old = std::mem::take(&mut *self.state());
        if let State::Client { stop, .. } = &old {
            stop.store(true, Ordering::Relaxed);
        }
        let _ = std::fs::remove_file(file());
    }
}

fn save(main: bool, link: &Link) {
    let _ = std::fs::create_dir_all(store::dir());
    if let Ok(text) = serde_json::to_string(&Saved { main, link: link.clone() }) {
        let _ = std::fs::write(file(), text);
    }
}

fn device_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "Компьютер".into())
}
