//! Звук: синтез сигналов, свои записи и речь. Всё играет по очереди в отдельном потоке.

use crate::{core::Kind, platform, store};
use rodio::{buffer::SamplesBuffer, Decoder, OutputStream, Sink, Source};
use std::{
    f32::consts::TAU,
    io::Cursor,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{channel, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const SR: u32 = 44_100;

pub const SOUNDS: [(&str, &str); 7] = [
    ("bell", "Звонок подачи"),
    ("timer", "Кухонный таймер"),
    ("dingdong", "«Динь-дон»"),
    ("waiter", "Колокольчик официанта"),
    ("gong", "Кухонный гонг"),
    ("soft", "Мягкий"),
    ("none", "Без звука"),
];

/// Что сыграть: сигнал, затем запись, а если её нет, речь.
#[derive(Clone, Default)]
pub struct Job {
    pub chime: Option<String>,
    pub recording: Option<Kind>,
    pub speech: Option<String>,
    pub voice: String,
    pub rate: f32,
    pub volume: f32,
}

pub struct Audio {
    tx: Sender<(u64, Job)>,
    generation: Arc<AtomicU64>,
}

impl Audio {
    pub fn start() -> Self {
        let (tx, rx) = channel::<(u64, Job)>();
        let generation = Arc::new(AtomicU64::new(0));
        let g = generation.clone();
        thread::spawn(move || {
            for (n, job) in rx {
                let alive = || g.load(Ordering::Relaxed) == n;
                if alive() {
                    play(&job, &alive);
                }
            }
        });
        Self { tx, generation }
    }
    pub fn play(&self, job: Job) {
        let _ = self.tx.send((self.generation.load(Ordering::Relaxed), job));
    }
    /// Останавливает текущий звук и очищает очередь.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

fn play(job: &Job, alive: &dyn Fn() -> bool) {
    // Устройство открываем каждый раз: колонки могли переключить.
    let Ok((_stream, out)) = OutputStream::try_default() else { return };
    let new_sink = || {
        let s = Sink::try_new(&out).ok()?;
        s.set_volume(job.volume);
        Some(s)
    };
    let mut tail = None; // хвост сигнала дозвучивает под речь
    if let Some((samples, secs)) = job.chime.as_deref().and_then(chime) {
        if let Some(s) = new_sink() {
            s.append(SamplesBuffer::new(1, SR, samples));
            wait(Duration::from_secs_f32(secs), alive);
            tail = Some(s);
        }
    }
    if !alive() {
        return;
    }
    let bytes = job
        .recording
        .and_then(store::recording)
        .and_then(|p| std::fs::read(p).ok())
        .or_else(|| job.speech.as_deref().and_then(|t| platform::synthesize(t, &job.voice, job.rate)));
    if let (Some(bytes), Some(s)) = (bytes, new_sink()) {
        if let Ok(src) = Decoder::new(Cursor::new(bytes)) {
            s.append(src.convert_samples::<f32>());
            drain(&s, alive);
        }
    }
    if let Some(s) = tail {
        drain(&s, alive);
    }
}

fn wait(d: Duration, alive: &dyn Fn() -> bool) {
    let t = Instant::now();
    while t.elapsed() < d && alive() {
        thread::sleep(Duration::from_millis(20));
    }
}
fn drain(s: &Sink, alive: &dyn Fn() -> bool) {
    while !s.empty() && alive() {
        thread::sleep(Duration::from_millis(20));
    }
}

/// Удар: сумма затухающих гармоник (множитель частоты, амплитуда).
fn strike(buf: &mut Vec<f32>, f: f32, at: f32, decay: f32, partials: &[(f32, f32)], gain: f32, square: bool) {
    const FLOOR: f32 = 1e-4;
    const ATTACK: f32 = 0.008;
    let start = (at * SR as f32) as usize;
    let len = (decay * SR as f32) as usize;
    if buf.len() < start + len {
        buf.resize(start + len, 0.0);
    }
    for &(mult, amp) in partials {
        let peak = (gain * amp).max(2e-4);
        let end = (decay / mult.sqrt()).max(ATTACK * 2.0);
        for i in 0..len {
            let t = i as f32 / SR as f32;
            if t >= end {
                break;
            }
            let env = if t < ATTACK {
                FLOOR * (peak / FLOOR).powf(t / ATTACK)
            } else {
                peak * (FLOOR / peak).powf((t - ATTACK) / (end - ATTACK))
            };
            let w = (TAU * (f * mult * t).fract()).sin();
            buf[start + i] += env * if square { w.signum() } else { w };
        }
    }
}

/// Семплы сигнала и время, через которое можно начинать речь.
pub fn chime(name: &str) -> Option<(Vec<f32>, f32)> {
    const BELL: &[(f32, f32)] = &[(1.0, 1.0), (2.76, 0.45), (5.4, 0.22), (8.93, 0.1)];
    const DOOR: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.3), (3.0, 0.1)];
    const SOFT: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.15)];
    const GONG: &[(f32, f32)] = &[(1.0, 1.0), (1.48, 0.6), (2.12, 0.45), (2.93, 0.3), (4.1, 0.15)];
    let mut b = vec![];
    let secs = match name {
        "none" => return None,
        "timer" => {
            for g in 0..4 {
                for i in 0..4 {
                    strike(&mut b, 2400.0, g as f32 * 0.6 + i as f32 * 0.09, 0.06, &[(1.0, 1.0)], 0.18, true);
                }
            }
            2.5
        }
        "dingdong" => {
            strike(&mut b, 659.0, 0.0, 1.4, DOOR, 0.5, false);
            strike(&mut b, 523.0, 0.6, 1.8, DOOR, 0.5, false);
            2.4
        }
        "waiter" => {
            for i in 0..12 {
                strike(&mut b, if i % 2 == 1 { 1480.0 } else { 1320.0 }, i as f32 * 0.1, 0.5, BELL, 0.25, false);
            }
            1.8
        }
        "gong" => {
            strike(&mut b, 98.0, 0.0, 4.5, GONG, 0.7, false);
            3.2
        }
        "soft" => {
            strike(&mut b, 880.0, 0.0, 1.0, SOFT, 0.25, false);
            strike(&mut b, 1318.0, 0.35, 1.2, SOFT, 0.25, false);
            1.6
        }
        _ => {
            strike(&mut b, 1760.0, 0.0, 1.6, BELL, 0.45, false);
            strike(&mut b, 1760.0, 0.45, 1.8, BELL, 0.45, false);
            2.3
        }
    };
    let peak = b.iter().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.95 {
        b.iter_mut().for_each(|x| *x *= 0.95 / peak);
    }
    Some((b, secs))
}

#[cfg(test)]
mod tests {
    #[test]
    fn chimes_are_audible_and_not_clipped() {
        for (id, _) in super::SOUNDS {
            let Some((b, secs)) = super::chime(id) else {
                assert_eq!(id, "none");
                continue;
            };
            let peak = b.iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.1 && peak <= 0.951 && secs > 1.0, "{id}: {peak}");
        }
    }
}
