//! Звук: синтез сигналов, свои записи и речь. Всё играет по очереди в отдельном потоке.

pub use crate::chime::SOUNDS;
use crate::{
    chime::{chime, SR},
    core::Kind,
    platform, store,
};
use rodio::{buffer::SamplesBuffer, Decoder, OutputStream, Sink, Source};
use std::{
    io::Cursor,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{channel, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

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
