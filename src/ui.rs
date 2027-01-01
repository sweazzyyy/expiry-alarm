//! Интерфейс на egui.

use crate::{
    audio::{Job, SOUNDS},
    core::*,
    engine::{self, Shared},
    net,
    photo::{self, Draft, Known, Photo},
    picture,
    platform::{self, Filter, OcrError, Voice},
    store, sync,
};
use chrono::{Datelike, Duration, Local, NaiveDate};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id,
    Key, Layout, Margin, Modal, Rect, Response, RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, Ui,
};
use std::{sync::atomic::Ordering, sync::Arc, thread, time::Instant};

// Нейтральный графит, один акцент для главного действия и бумага для наклеек.
const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x15);
const TOP: Color32 = Color32::from_rgb(0x0f, 0x0f, 0x10);
const PANEL: Color32 = Color32::from_rgb(0x19, 0x19, 0x1b);
const RAISED: Color32 = Color32::from_rgb(0x23, 0x23, 0x25);
const RAISED2: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x2f);
const LINE: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2d);
const EDGE: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4e);
const TEXT: Color32 = Color32::from_rgb(0xed, 0xed, 0xed);
const SECOND: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xa6);
const MUTED: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x91);
const ACCENT: Color32 = Color32::from_rgb(0xc4, 0x4f, 0x00);
const SOON: Color32 = Color32::from_rgb(0xe3, 0xa9, 0x2b);
const BAD: Color32 = Color32::from_rgb(0xf0, 0x6a, 0x6d);
const PAPER: Color32 = Color32::from_rgb(0xf3, 0xee, 0xe3);
const PAPER_LINE: Color32 = Color32::from_rgb(0xc9, 0xc1, 0xb0);
const INK: Color32 = Color32::from_rgb(0x1f, 0x1b, 0x16);
const INK2: Color32 = Color32::from_rgb(0x5e, 0x55, 0x4a);
const INK_RED: Color32 = Color32::from_rgb(0xb0, 0x25, 0x1c);

const FORM_WIDTH: f32 = 640.0;
const MONTHS: [&str; 12] =
    ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const AMOUNTS: [&str; 5] = ["Всё", "Половина", "0,5 кг", "1 кг", "Ничего"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    List,
    Create,
    Photo,
    Reports,
    Settings,
}

/// Подтверждение опасного действия.
#[derive(Clone)]
enum Confirm {
    DeleteAlarm(String),
    Reset,
    Import(Box<Data>),
}

/// Действия с системными окнами: выполняем, когда данные не заблокированы.
enum Action {
    Export,
    Picture,
    Import,
    PickPhotos,
    PickRecording(Kind),
    Quit,
}

struct WriteOff {
    id: String,
    resolution: Resolution,
    amount: String,
}

/// Распознавание фото: пока открыт приёмник, работа ещё идёт.
#[derive(Default)]
struct PhotoState {
    rx: Option<std::sync::mpsc::Receiver<Result<Photo, OcrError>>>,
    left: usize,
    shots: Vec<Shot>,
}

struct Shot {
    /// Нет, если файл не удалось прочитать.
    image: Option<egui::TextureHandle>,
    drafts: Vec<Draft>,
    text: String,
    error: Option<OcrError>,
}

struct Form {
    name: String,
    location: String,
    comment: String,
    date: NaiveDate,
    time: String,
    calendar: bool,
}

struct Rules {
    pizzeria: String,
    hours_on: bool,
    open: String,
    close: String,
    advance: i64,
    repeat: i64,
}
impl Rules {
    fn new(s: &Settings) -> Self {
        Self {
            pizzeria: s.pizzeria.clone(),
            hours_on: s.hours_on,
            open: s.open.clone(),
            close: s.close.clone(),
            advance: s.advance_min,
            repeat: s.repeat_sec,
        }
    }
}

pub struct App {
    shared: Arc<Shared>,
    view: View,
    search: String,
    form: Form,
    focus_name: bool,
    report_day: NaiveDate,
    report_calendar: bool,
    write_off: Option<WriteOff>,
    confirm: Option<Confirm>,
    rules: Rules,
    /// Версия правил в форме: они могут прийти с другого устройства.
    rules_at: i64,
    new_item: String,
    new_location: String,
    voices: Vec<Voice>,
    voices_rx: Option<std::sync::mpsc::Receiver<Vec<Voice>>>,
    autostart: bool,
    toast: Option<(String, Instant)>,
    actions: Vec<Action>,
    photo: PhotoState,
    join_code: String,
    join_error: Option<String>,
    joining: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    addresses: Option<(Instant, Vec<String>)>,
    start_hidden: bool,
    frames: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shared: Arc<Shared>, start_hidden: bool) -> Self {
        setup_style(&cc.egui_ctx);
        let (rules, rules_at) = {
            let d = shared.lock();
            (Rules::new(&d.settings), d.rules_at)
        };
        let mut app = Self {
            shared,
            view: View::List,
            search: String::new(),
            form: Form {
                name: String::new(),
                location: String::new(),
                comment: String::new(),
                date: days_from_today(0),
                time: String::new(),
                calendar: false,
            },
            focus_name: false,
            report_day: days_from_today(0),
            report_calendar: false,
            write_off: None,
            confirm: None,
            rules,
            rules_at,
            new_item: String::new(),
            new_location: String::new(),
            voices: vec![],
            voices_rx: None,
            autostart: platform::autostart(),
            toast: None,
            actions: vec![],
            photo: PhotoState::default(),
            join_code: String::new(),
            join_error: None,
            joining: None,
            addresses: None,
            start_hidden,
            frames: 0,
        };
        app.form.set_ms(now_ms() + 2 * HOUR);
        app.load_voices();
        app
    }

    fn load_voices(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.voices_rx = Some(rx);
        thread::spawn(move || tx.send(platform::voices()));
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn go(&mut self, view: View, d: &Data) {
        self.view = view;
        match view {
            View::Create => {
                self.focus_name = true;
                // Форма могла простоять открытой с прошлого раза: устаревшее время обновляем.
                if self.form.name.is_empty() && self.form.ms().is_none_or(|t| t < now_ms()) {
                    self.form.set_ms(now_ms() + 2 * HOUR);
                }
            }
            View::Settings => {
                self.rules = Rules::new(&d.settings);
                self.autostart = platform::autostart();
            }
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // eframe сам показывает окно после первого кадра, поэтому при автозапуске прячем его на втором.
        self.frames = self.frames.saturating_add(1);
        if self.start_hidden && self.frames == 2 {
            platform::hide_window();
        } else if self.frames < 3 {
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if cfg!(windows) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                platform::hide_window();
            }
            return;
        }
        if let Some(v) = self.voices_rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.voices = v;
            self.voices_rx = None;
        }

        let shared = self.shared.clone();
        let mut data = shared.lock();
        let d = &mut *data;
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::N)) && self.write_off.is_none() {
            self.go(View::Create, d);
        }
        if self.rules_at != d.rules_at {
            (self.rules, self.rules_at) = (Rules::new(&d.settings), d.rules_at);
        }
        self.receive_photos(ctx, d);
        self.header(ctx, d);
        egui::CentralPanel::default().frame(Frame::new().fill(BG)).show(ctx, |ui| {
            ScrollArea::vertical().id_salt(self.view as u8).auto_shrink(false).show(ui, |ui| {
                let side = ((ui.available_width() - 1000.0) / 2.0).max(24.0);
                let mut width = ui.available_width() - side * 2.0;
                if self.view == View::Settings {
                    width = width.min(FORM_WIDTH + 80.0);
                }
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add_space(24.0);
                        match self.view {
                            View::List => self.list(ui, d),
                            View::Create => self.create(ui, d),
                            View::Photo => self.photo_view(ui, d),
                            View::Reports => self.reports(ui, d),
                            View::Settings => self.settings(ui, d),
                        }
                        ui.add_space(30.0);
                    });
                });
            });
        });
        self.write_off_dialog(ctx, d);
        self.confirm_dialog(ctx, d);
        drop(data);

        if self.shared.save_failed.swap(false, Ordering::Relaxed) {
            self.toast("Не удалось сохранить данные на диск");
        }
        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && self.write_off.is_none() && self.confirm.is_none() {
            self.open_photos(dropped);
        }
        self.run_actions();
        self.show_toast(ctx);
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}

// ---------- шапка ----------

impl App {
    fn header(&mut self, ctx: &egui::Context, d: &mut Data) {
        let now = now_ms();
        let expired = d.alarms.iter().filter(|a| a.is_expired(now)).count();
        egui::TopBottomPanel::top("top").frame(Frame::new().fill(TOP).inner_margin(Margin::symmetric(24, 12))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(bold("Будильник сроков", 16.0));
                    ui.label(muted(&d.settings.pizzeria));
                });
                ui.add_space(24.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = vec2(12.0, 8.0);
                for (v, label) in [(View::List, "Будильники"), (View::Reports, "Отчёты"), (View::Settings, "Настройки")]
                {
                    let on = self.view == v;
                    let mut text = egui::text::LayoutJob::default();
                    let font = FontId::proportional(15.0);
                    text.append(label, 0.0, egui::TextFormat::simple(font.clone(), if on { TEXT } else { SECOND }));
                    if v == View::List && expired > 0 {
                        text.append(&expired.to_string(), 8.0, egui::TextFormat::simple(font, BAD));
                    }
                    let b = Button::new(text).fill(if on { RAISED } else { Color32::TRANSPARENT }).stroke(Stroke::NONE);
                    if ui.add(b).clicked() {
                        self.go(v, d);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Создать")).on_hover_text("Ctrl+N").clicked() {
                        self.go(View::Create, d);
                    }
                });
            });
        });
        let no_voice = d.settings.speak && self.voices_rx.is_none() && !self.voices.iter().any(Voice::is_russian);
        let warning = if !d.settings.speak && !d.settings.sound_on {
            Some("Звук и голос выключены, будильники сработают молча")
        } else if no_voice {
            Some("На компьютере нет русского голоса, продукты не будут названы вслух")
        } else {
            None
        };
        if let Some(text) = warning.filter(|_| self.view != View::Settings) {
            egui::TopBottomPanel::top("voice").frame(Frame::new().fill(RAISED).inner_margin(Margin::symmetric(24, 8))).show(
                ctx,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(text).color(SOON).size(14.0));
                        if ui.add(quiet("Настроить", TEXT)).clicked() {
                            self.go(View::Settings, d);
                        }
                    });
                },
            );
        }
    }

    // ---------- список ----------

    fn list(&mut self, ui: &mut Ui, d: &mut Data) {
        let now = now_ms();
        ui.horizontal(|ui| {
            ui.label(bold("Будильники", 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let left = self.shared.muted_until.load(Ordering::Relaxed) - now;
                if left > 0 {
                    let text = format!("Включить звук, тишина ещё {} мин", left / MIN + 1);
                    if ui.button(RichText::new(text).color(SOON)).clicked() {
                        self.shared.muted_until.store(0, Ordering::Relaxed);
                    }
                } else if ui.button("Тишина 5 мин").on_hover_text("Выключить звук и голос на 5 минут").clicked()
                {
                    engine::mute(&self.shared);
                }
                let any = d.alarms.iter().any(Alarm::is_active);
                if ui.add_enabled(any, Button::new("В картинку")).on_hover_text("Сохранить список картинкой PNG").clicked()
                {
                    self.actions.push(Action::Picture);
                }
                let w = (ui.available_width() - 24.0).clamp(60.0, 200.0);
                ui.add(field(&mut self.search, "Поиск").desired_width(w));
            });
        });
        ui.add_space(4.0);
        let q = self.search.trim().to_lowercase();
        let list: Vec<Alarm> = d
            .active()
            .into_iter()
            .filter(|a| q.is_empty() || format!("{} {} {}", a.name, a.location, a.comment).to_lowercase().contains(&q))
            .collect();
        if list.is_empty() {
            empty(ui, if q.is_empty() { "Активных будильников нет" } else { "Ничего не найдено" });
        }
        let mut open = None;
        let (expired, waiting): (Vec<_>, Vec<_>) = list.into_iter().partition(|a| a.is_expired(now));
        if !expired.is_empty() {
            group(ui, "Пора списать");
        }
        // Одну-две просрочки показываем крупно, длинный список ужимаем, чтобы он помещался на экран.
        let big = expired.len() <= 2;
        for a in &expired {
            let clicked = if big {
                big_label(ui, a, now)
            } else {
                row(ui, a, Look::Expired, &fmt_left(a.alarm_at - now), INK_RED, None, true)
            };
            if clicked {
                open = Some((a.id.clone(), true));
            }
        }
        let mut day = None;
        for a in &waiting {
            let this = local(a.alarm_at).date_naive();
            if day != Some(this) {
                day = Some(this);
                group(ui, &day_title(this));
            }
            let left = a.alarm_at - now;
            let soon = left <= d.settings.advance_min * MIN;
            let (look, color) = if soon { (Look::Soon, SOON) } else { (Look::Plain, SECOND) };
            if row(ui, a, look, &fmt_left(left), color, None, true) {
                open = Some((a.id.clone(), false));
            }
        }
        if let Some((id, expired)) = open {
            self.open_write_off(id, expired);
        }
    }

    fn open_write_off(&mut self, id: String, expired: bool) {
        let resolution = if expired { Resolution::Expired } else { Resolution::Early };
        self.write_off = Some(WriteOff { id, resolution, amount: String::new() });
    }

    // ---------- создание ----------

    fn create(&mut self, ui: &mut Ui, d: &mut Data) {
        ui.horizontal(|ui| {
            ui.label(bold("Новый будильник", 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Из фото").on_hover_text("Прочитать сроки с фотографии наклеек или списка").clicked()
                {
                    self.actions.push(Action::PickPhotos);
                }
            });
        });
        ui.add_space(8.0);
        let mut submit = false;
        let preview = ui.available_width() >= FORM_WIDTH + 280.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width().min(FORM_WIDTH));
                panel(ui, |ui| {
                    caption(ui, "Название");
                    let name = ui.add(field(&mut self.form.name, "Сыр моцарелла"));
                    if std::mem::take(&mut self.focus_name) {
                        name.request_focus();
                    }
                    if self.form.name.trim().is_empty() {
                        let mut popular: Vec<_> = d.usage.iter().collect();
                        popular.sort_by_key(|(_, u)| std::cmp::Reverse(u.n));
                        let names: Vec<&str> = popular.iter().take(10).map(|(n, _)| n.as_str()).collect();
                        let names = if names.is_empty() { d.items.iter().take(10).map(|s| s.as_str()).collect() } else { names };
                        if let Some(n) = chips(ui, &names, None) {
                            self.form.pick_name(&names[n].to_string(), d);
                        }
                    } else if let Some(n) = suggest(ui, &self.form.name, &d.items) {
                        self.form.pick_name(&n, d);
                    }

                    caption(ui, "Место хранения");
                    ui.add(field(&mut self.form.location, "Холодильник 1"));
                    let picked = if self.form.location.trim().is_empty() {
                        let all: Vec<&str> = d.locations.iter().take(8).map(|s| s.as_str()).collect();
                        chips(ui, &all, None).map(|i| all[i].to_string())
                    } else {
                        suggest(ui, &self.form.location, &d.locations)
                    };
                    if let Some(l) = picked {
                        self.form.location = l;
                    }

                    ui.columns(2, |c| {
                        caption(&mut c[0], "Дата списания");
                        let min = days_from_today(-KEEP_DAYS);
                        date_field(&mut c[0], &mut self.form.date, &mut self.form.calendar, min, days_from_today(3650));
                        caption(&mut c[1], "Время");
                        c[1].add(field(&mut self.form.time, "14:30"));
                    });
                    let days = [("Сегодня", 0), ("Завтра", 1), ("+2 дня", 2), ("+3 дня", 3), ("+5 дней", 5), ("+7 дней", 7)];
                    let on = days.iter().position(|x| days_from_today(x.1) == self.form.date);
                    if let Some(i) = chips(ui, &days.map(|x| x.0), on) {
                        self.form.date = days_from_today(days[i].1);
                    }
                    let hours = [1, 2, 4, 6, 12, 24];
                    let labels = hours.map(|h| format!("+{h} ч"));
                    if let Some(i) = chips(ui, &labels.each_ref().map(|s| s.as_str()), None) {
                        self.form.set_ms(now_ms() + hours[i] * HOUR);
                    }

                    caption(ui, "Комментарий (необязательно)");
                    ui.add(field(&mut self.form.comment, "Например: открытая упаковка"));
                    ui.add_space(8.0);

                    let now = now_ms();
                    let when = self.form.ms();
                    match when {
                        None => ui.colored_label(SOON, "Введите время в виде ЧЧ:ММ, например 14:30"),
                        Some(t) => {
                            let adj = adjust_for_hours(&d.settings, t);
                            if adj != t {
                                ui.colored_label(
                                    SOON,
                                    format!("Пиццерия будет закрыта: будильник сработает {}", fmt_dt(adj, now)),
                                )
                            } else if t <= now {
                                ui.colored_label(SOON, "Это время уже прошло: будильник сработает сразу")
                            } else {
                                ui.label(muted(format!("Сработает {}, {}", fmt_dt(t, now), fmt_left(t - now))))
                            }
                        }
                    };
                    ui.add_space(8.0);
                    let ready = when.is_some() && !self.form.name.trim().is_empty();
                    let size = vec2(ui.available_width(), 44.0);
                    submit = ui.add_enabled_ui(ready, |ui| ui.add_sized(size, primary("Создать будильник"))).inner.clicked()
                        || (ready && ui.input(|i| i.key_pressed(Key::Enter)));
                });
            });
            if preview {
                ui.add_space(16.0);
                sticker_preview(ui, &self.form, self.form.ms().map(|t| adjust_for_hours(&d.settings, t)));
            }
        });
        if submit && self.confirm.is_none() {
            let f = &mut self.form;
            let (name, now) = (f.name.trim().to_string(), now_ms());
            let Some(expiry) = f.ms() else { return };
            let at = d.add(&name, f.location.trim(), f.comment.trim(), expiry, now);
            f.name.clear();
            f.comment.clear();
            self.shared.save(d);
            self.toast(format!("Будильник «{name}» создан: {}", fmt_dt(at, now)));
            self.go(View::List, d);
        }
    }

    // ---------- фото ----------

    fn open_photos(&mut self, mut files: Vec<std::path::PathBuf>) {
        // Наша картинка со списком точнее любого распознавания: данные лежат внутри неё.
        files.retain(|p| {
            let ours = picture::load(p).is_some();
            if ours {
                self.import_picture(p);
            }
            !ours
        });
        if files.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.photo = PhotoState { rx: Some(rx), left: files.len(), shots: vec![] };
        self.view = View::Photo;
        let ctx = self.shared.ctx.get().cloned();
        thread::spawn(move || {
            for f in files {
                if tx.send(platform::recognize(&f)).is_err() {
                    return;
                }
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            }
        });
    }

    fn receive_photos(&mut self, ctx: &egui::Context, d: &Data) {
        while let Some(result) = self.photo.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            self.photo.left -= 1;
            let shot = match result {
                Ok(p) => {
                    let known = Known {
                        items: &d.items,
                        locations: &d.locations,
                        default_time: parse_time(&d.settings.close).unwrap_or_default(),
                        now: Local::now().naive_local(),
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
                    Shot {
                        image: Some(ctx.load_texture("photo", image, egui::TextureOptions::LINEAR)),
                        drafts: photo::parse(&p.lines, &known),
                        text: p.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"),
                        error: None,
                    }
                }
                Err(e) => Shot { image: None, drafts: vec![], text: String::new(), error: Some(e) },
            };
            self.photo.shots.push(shot);
            if self.photo.left == 0 {
                self.photo.rx = None;
            }
        }
    }

    fn photo_view(&mut self, ui: &mut Ui, d: &mut Data) {
        ui.horizontal(|ui| {
            ui.label(bold("Будильники из фото", 28.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Другое фото").clicked() {
                    self.actions.push(Action::PickPhotos);
                }
            });
        });
        if self.photo.left > 0 {
            ui.label(muted(if self.photo.left == 1 {
                "Читаем фото".into()
            } else {
                format!("Читаем фото, осталось {}", self.photo.left)
            }));
        } else if self.photo.shots.iter().any(|s| !s.drafts.is_empty()) {
            ui.label(muted("Сверьте с фото: распознавание может ошибиться в цифрах"));
        }
        ui.add_space(8.0);
        let mut language = false;
        let mut manual = false;
        for (n, shot) in self.photo.shots.iter_mut().enumerate() {
            ui.push_id(n, |ui| {
                panel(ui, |ui| {
                    let wide = ui.available_width() >= 760.0;
                    let mut body = |ui: &mut Ui, shot: &mut Shot| {
                        shot_drafts(ui, shot, &mut language, &mut manual);
                    };
                    let Some(t) = shot.image.clone() else { return body(ui, shot) };
                    let size = t.size_vec2();
                    let max = if wide { vec2(320.0, 480.0) } else { vec2(ui.available_width(), 280.0) };
                    let size = size * (max.x / size.x).min(max.y / size.y);
                    let image = egui::Image::new((t.id(), size)).corner_radius(8);
                    if wide {
                        ui.horizontal_top(|ui| {
                            ui.add(image);
                            ui.add_space(12.0);
                            ui.vertical(|ui| body(ui, shot));
                        });
                    } else {
                        ui.add(image);
                        ui.add_space(8.0);
                        body(ui, shot);
                    }
                });
            });
            ui.add_space(12.0);
        }
        if language {
            platform::open_language_settings();
        }
        if manual {
            self.go(View::Create, d);
            return;
        }
        let chosen: Vec<Draft> = self.photo.shots.iter().flat_map(|s| &s.drafts).filter(|x| x.on).cloned().collect();
        if self.photo.left > 0 || self.photo.shots.iter().all(|s| s.drafts.is_empty()) {
            return;
        }
        let ready = !chosen.is_empty() && chosen.iter().all(Draft::ready);
        let n = chosen.len() as i64;
        let label = if n == 0 {
            "Выберите будильники".into()
        } else {
            format!("Создать {n} {}", plural(n, "будильник", "будильника", "будильников"))
        };
        ui.horizontal(|ui| {
            let size = vec2(240.0, 44.0);
            if ui.add_enabled_ui(ready, |ui| ui.add_sized(size, primary(&label))).inner.clicked() {
                let now = now_ms();
                for x in &chosen {
                    if let Some(t) = x.ms() {
                        d.add(x.name.trim(), x.location.trim(), "", t, now);
                    }
                }
                self.shared.save(d);
                self.photo = PhotoState::default();
                self.toast(format!("Создано будильников: {n}"));
                self.go(View::List, d);
            }
            if n > 0 && !ready {
                ui.label(RichText::new("Заполните название, дату и время у отмеченных").color(SOON).size(14.0));
            }
        });
    }

    // ---------- отчёты ----------

    fn reports(&mut self, ui: &mut Ui, d: &mut Data) {
        let now = now_ms();
        ui.label(bold("Отчёты", 28.0));
        ui.label(muted("Что истекло или было списано за день, хранится 14 дней"));
        ui.add_space(4.0);
        ui.scope(|ui| {
            ui.set_max_width(320.0);
            date_field(ui, &mut self.report_day, &mut self.report_calendar, days_from_today(-KEEP_DAYS), days_from_today(0));
        });
        ui.add_space(8.0);
        let list = d.report(self.report_day, now);
        panel(ui, |ui| {
            ui.columns(4, |c| {
                for (ui, class) in c.iter_mut().zip(Class::ALL) {
                    let n = list.iter().filter(|x| x.1 == class).count();
                    let color = if n > 0 { class_color(class).unwrap_or(TEXT) } else { TEXT };
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(bold(n.to_string(), 28.0).color(color));
                    ui.label(RichText::new(class.label()).color(SECOND).size(14.0));
                }
            });
        });
        ui.add_space(12.0);
        if list.is_empty() {
            empty(ui, "За этот день записей нет");
        }
        let mut open = None;
        for (a, class) in &list {
            let active = *class == Class::NotDone;
            let (amount, note) = report_texts(a, *class, now);
            let look = if active { Look::Expired } else { Look::Plain };
            let color = if active { INK } else { TEXT };
            if row(ui, a, look, &amount, color, Some((note, class_color(*class))), active) {
                open = Some(a.id.clone());
            }
        }
        if let Some(id) = open {
            self.open_write_off(id, true);
        }
    }

    // ---------- настройки ----------

    fn settings(&mut self, ui: &mut Ui, d: &mut Data) {
        ui.label(bold("Настройки", 28.0));
        ui.add_space(8.0);
        let mut changed = false;

        section(ui, "Общий список", |ui| self.sync_panel(ui));

        section(ui, "Уведомления", |ui| {
            changed |= check(ui, &mut d.settings.notify, "Системные уведомления").changed();
            changed |= check(ui, &mut d.settings.show_window, "Показывать окно, когда срок истёк").changed();
            if check(ui, &mut self.autostart, "Запускать вместе с компьютером").changed() {
                platform::set_autostart(self.autostart);
                self.autostart = platform::autostart();
            }
            if ui.button("Проверить уведомление").clicked() {
                thread::spawn(|| platform::notify("Будильник сроков".into(), "Уведомления работают".into()));
            }
        });

        section(ui, "Голос и звук", |ui| {
            let russian = self.voices.iter().filter(|v| v.is_russian()).count();
            let chosen = platform::pick_voice(&self.voices, &d.settings.voice).cloned();
            if self.voices_rx.is_some() {
                ui.label(muted("Ищем голоса…"));
            } else if russian > 0 {
                ui.label(muted(format!("Русских голосов: {russian}")));
            } else {
                ui.colored_label(SOON, "Русский голос не найден, его можно установить в Windows");
                ui.label("1. Откройте раздел «Речь» кнопкой ниже");
                ui.label("2. Нажмите «Добавить голоса» и выберите русский");
                ui.label("3. Вернитесь сюда и нажмите «Обновить». Если голос не появился, перезапустите программу");
            }
            ui.horizontal(|ui| {
                if ui.button("Открыть настройки речи Windows").clicked() {
                    platform::open_speech_settings();
                }
                if ui.button("Обновить").clicked() {
                    self.load_voices();
                }
            });
            ui.add_space(6.0);
            changed |= check(ui, &mut d.settings.speak, "Озвучивать").changed();
            changed |= check(ui, &mut d.settings.sound_on, "Звуковой сигнал").changed();
            ui.columns(2, |c| {
                caption(&mut c[0], "Голос");
                let w = c[0].available_width() - 10.0;
                egui::ComboBox::from_id_salt("voice")
                    .width(w)
                    .selected_text(chosen.as_ref().map_or("Нет голоса", |v| v.name.as_str()))
                    .show_ui(&mut c[0], |ui| {
                        let mut sorted: Vec<&Voice> = self.voices.iter().collect();
                        sorted.sort_by_key(|v| !v.is_russian());
                        for v in sorted {
                            let label = format!("{} ({})", v.name, v.lang);
                            changed |= ui.selectable_value(&mut d.settings.voice, v.id.clone(), label).changed();
                        }
                    });
                caption(&mut c[1], "Сигнал");
                let current = SOUNDS.iter().find(|s| s.0 == d.settings.sound).unwrap_or(&SOUNDS[0]).1;
                egui::ComboBox::from_id_salt("sound").width(w).selected_text(current).show_ui(&mut c[1], |ui| {
                    for (id, label) in SOUNDS {
                        changed |= ui.selectable_value(&mut d.settings.sound, id.to_string(), label).changed();
                    }
                });
                c[0].spacing_mut().slider_width = w - 70.0;
                c[1].spacing_mut().slider_width = w - 70.0;
                caption(&mut c[0], "Скорость речи");
                let r = c[0].add(Slider::new(&mut d.settings.rate, 0.6..=1.6).step_by(0.05).fixed_decimals(2));
                caption(&mut c[1], "Громкость");
                let v = c[1].add(
                    Slider::new(&mut d.settings.volume, 0.0..=1.0)
                        .step_by(0.05)
                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                        .custom_parser(|s| s.trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)),
                );
                // Пишем на диск, когда ползунок отпустили, а не на каждое движение.
                for x in [r, v] {
                    changed |= x.drag_stopped() || (x.changed() && !x.dragged());
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let base = engine::job(d);
                let sample = "Проверка голоса. Истёк срок: сыр моцарелла, холодильник один. Спишите.";
                let mut test = None;
                if ui.button("Проверить сигнал").clicked() {
                    test = Some(Job { chime: Some(d.settings.sound.clone()), ..base.clone() });
                }
                if ui.button("Проверить голос").clicked() {
                    test = Some(Job { speech: Some(sample.into()), ..base.clone() });
                }
                if let Some(j) = test {
                    self.shared.audio.stop();
                    self.shared.audio.play(j);
                }
                if ui.button("Полная проверка").clicked() {
                    self.shared.audio.stop();
                    let a = Alarm {
                        name: "Сыр моцарелла".into(), location: "Холодильник 1".into(), ..Default::default()
                    };
                    self.shared.announce(d, Kind::Expired, &[a], true);
                }
            });

            ui.add_space(10.0);
            ui.label(bold("Свои записи", 15.0));
            ui.label(muted("Звучат вместо голоса Windows, подойдёт mp3, m4a или wav"));
            for (kind, label) in [(Kind::Expired, "Срок истёк"), (Kind::Soon, "Скоро истекает")] {
                let has = store::recording(kind).is_some();
                ui.horizontal(|ui| {
                    ui.add_sized(vec2(130.0, 30.0), egui::Label::new(label).halign(Align::Min));
                    if ui.button(if has { "Заменить" } else { "Загрузить" }).clicked() {
                        self.actions.push(Action::PickRecording(kind));
                    }
                    if has {
                        if ui.button("Прослушать").clicked() {
                            self.shared.audio.stop();
                            self.shared.audio.play(Job { recording: Some(kind), ..engine::job(d) });
                        }
                        if ui.add(quiet("Удалить", BAD)).clicked() {
                            store::remove_recording(kind);
                        }
                    } else {
                        ui.label(muted("нет записи, читает голос"));
                    }
                });
            }
        });

        section(ui, "Правила будильника", |ui| {
            let r = &mut self.rules;
            caption(ui, "Название пиццерии");
            ui.add(field(&mut r.pizzeria, "Моя пиццерия"));
            ui.add_space(6.0);
            check(ui, &mut r.hours_on, "Учитывать часы работы");
            ui.columns(2, |c| {
                caption(&mut c[0], "Открытие");
                c[0].add_enabled(r.hours_on, field(&mut r.open, "10:00"));
                caption(&mut c[1], "Закрытие");
                c[1].add_enabled(r.hours_on, field(&mut r.close, "23:00"));
            });
            ui.label(muted("Если срок выпадает на закрытое время, будильник сработает к предыдущему закрытию"));
            ui.columns(2, |c| {
                caption(&mut c[0], "Предупреждать заранее, минут");
                c[0].horizontal(|ui| ui.add_sized(vec2(96.0, 36.0), egui::DragValue::new(&mut r.advance).range(0..=1440)));
                caption(&mut c[1], "Повторять голос каждые, секунд");
                c[1].horizontal(|ui| ui.add_sized(vec2(96.0, 36.0), egui::DragValue::new(&mut r.repeat).range(10..=3600)));
            });
            ui.add_space(8.0);
            let times = parse_time(&r.open).zip(parse_time(&r.close));
            if times.is_none() {
                ui.colored_label(SOON, "Часы работы введите в виде ЧЧ:ММ");
            }
            if ui.add_enabled(times.is_some(), primary("Сохранить")).clicked() {
                if let Some((o, c)) = times {
                    let s = &mut d.settings;
                    let p = r.pizzeria.trim();
                    s.pizzeria = if p.is_empty() { Settings::default().pizzeria } else { p.into() };
                    s.hours_on = r.hours_on;
                    s.open = o.format("%H:%M").to_string();
                    s.close = c.format("%H:%M").to_string();
                    s.advance_min = r.advance;
                    s.repeat_sec = r.repeat;
                    self.rules = Rules::new(s);
                    d.rules_changed(now_ms());
                    d.reschedule();
                    changed = true;
                    self.toast("Правила сохранены");
                }
            }
        });

        section(ui, "Сырьё и продукты", |ui| {
            if let Some((n, on)) = edit_list(ui, &d.items, &mut self.new_item, "Добавить продукт") {
                d.set_item(&n, on, now_ms());
                changed = true;
            }
        });
        section(ui, "Места хранения", |ui| {
            if let Some((n, on)) = edit_list(ui, &d.locations, &mut self.new_location, "Добавить место") {
                d.set_location(&n, on, now_ms());
                changed = true;
            }
        });

        section(ui, "Данные", |ui| {
            ui.label(muted(format!("Всё хранится на этом компьютере: {}", store::dir().display())));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Экспорт в файл").clicked() {
                    self.actions.push(Action::Export);
                }
                if ui
                    .button("Импорт из файла")
                    .on_hover_text("Файл JSON, в том числе из версии на Electron, или картинка со списком")
                    .clicked()
                {
                    self.actions.push(Action::Import);
                }
                if ui.add(quiet("Удалить все данные", BAD)).clicked() {
                    self.confirm = Some(Confirm::Reset);
                }
                if ui.button("Выйти из приложения").clicked() {
                    self.actions.push(Action::Quit);
                }
            });
        });
        if changed {
            self.shared.save(d);
        }
    }

    // ---------- окна ----------

    /// Синхронизация с телефонами и другими компьютерами.
    fn sync_panel(&mut self, ui: &mut Ui) {
        if let Some(result) = self.joining.as_ref().and_then(|r| r.try_recv().ok()) {
            self.joining = None;
            match result {
                Ok(()) => {
                    self.join_code.clear();
                    self.join_error = None;
                }
                Err(e) => self.join_error = Some(e),
            }
        }
        enum Do {
            Main,
            Join,
            Off,
        }
        let mut action = None;
        let now = now_ms();
        let shared = self.shared.clone();
        let state = shared.net.state();
        let ago = |t: i64| {
            if now - t < 15_000 {
                "на связи".to_string()
            } else {
                format!("был на связи {} назад", fmt_span(now - t))
            }
        };
        match &*state {
            net::State::Off | net::State::Broken(_) => {
                ui.label(muted("Будильники, отчёты и правила станут общими для компьютеров и телефонов в одной сети Wi-Fi. Интернет не нужен"));
                if let net::State::Broken(e) = &*state {
                    ui.label(RichText::new(e).color(SOON));
                }
                if ui.button("Сделать этот компьютер главным").clicked() {
                    action = Some(Do::Main);
                }
                caption(ui, "Или подключиться к другому компьютеру");
                ui.horizontal(|ui| {
                    ui.add(field(&mut self.join_code, "Код с главного компьютера").desired_width(360.0));
                    let busy = self.joining.is_some();
                    let ready = !busy && !self.join_code.trim().is_empty();
                    if ui.add_enabled(ready, Button::new(if busy { "Подключаемся" } else { "Подключиться" })).clicked()
                    {
                        action = Some(Do::Join);
                    }
                });
                if let Some(e) = &self.join_error {
                    ui.label(RichText::new(e).color(SOON).size(14.0));
                }
            }
            net::State::Main { link, devices, .. } => {
                // Адреса спрашиваем у системы не чаще раза в несколько секунд.
                if self.addresses.as_ref().is_none_or(|(t, _)| t.elapsed().as_secs() > 5) {
                    self.addresses = Some((Instant::now(), sync::local_addresses()));
                }
                let hosts = self.addresses.as_ref().map(|x| x.1.clone()).unwrap_or_default();
                let online = !hosts.is_empty();
                let code = sync::Link { hosts, ..link.clone() }.code();
                ui.horizontal_top(|ui| {
                    if online {
                        qr(ui, &code, 226.0);
                        ui.add_space(12.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(bold("Этот компьютер главный", 16.0));
                        if online {
                            ui.label("1. Подключите телефон к той же сети Wi-Fi");
                            ui.label("2. Откройте на нём Настройки > Общий список");
                            ui.label("3. Нажмите «Сканировать код»");
                            ui.label(muted("Если Windows спросит про доступ к сети, разрешите его. Код показывайте только своим: он открывает список"));
                            if ui.button("Скопировать код").on_hover_text("Чтобы вставить его на другом компьютере").clicked() {
                                ui.ctx().copy_text(code.clone());
                            }
                        } else {
                            ui.label(RichText::new("Компьютер не подключён к локальной сети").color(SOON));
                        }
                    });
                });
                ui.add_space(4.0);
                if devices.is_empty() {
                    ui.label(muted("Пока никто не подключался"));
                }
                for x in devices {
                    ui.label(format!("{}, {}", x.name, ago(x.seen)));
                }
                if ui.add(quiet("Отключить всех", BAD)).clicked() {
                    action = Some(Do::Off);
                }
            }
            net::State::Client { seen, error, .. } => {
                match error {
                    None => ui.label("Подключено к главному компьютеру"),
                    Some(e) => ui.label(RichText::new(e).color(SOON)),
                };
                if *seen > 0 {
                    ui.label(muted(format!("Последний обмен: {}", fmt_dt(*seen, now))));
                }
                if ui.add(quiet("Отключиться", BAD)).clicked() {
                    action = Some(Do::Off);
                }
            }
        }
        drop(state);
        match action {
            Some(Do::Main) => shared.net.become_main(&shared),
            Some(Do::Off) => shared.net.off(),
            Some(Do::Join) => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.joining = Some(rx);
                self.join_error = None;
                let code = self.join_code.clone();
                thread::spawn(move || tx.send(shared.net.connect(&shared, &code)));
            }
            None => {}
        }
    }

    fn write_off_dialog(&mut self, ctx: &egui::Context, d: &mut Data) {
        let Some(w) = &mut self.write_off else { return };
        let Some(a) = d.alarms.iter().find(|a| a.id == w.id).cloned() else {
            self.write_off = None;
            return;
        };
        let now = now_ms();
        let (mut close, mut done, mut delete) = (false, false, false);
        let modal = Modal::new(Id::new("write_off")).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(bold(&a.name, 20.0));
            ui.label(muted(join(&[&a.location, &format!("срок {}", fmt_dt(a.expiry, now)), &a.comment])));
            ui.add_space(12.0);
            let on = if w.resolution == Resolution::Expired { 0 } else { 1 };
            ui.columns(2, |c| {
                let reasons = [(Resolution::Expired, "Истёк срок, списываю"), (Resolution::Early, "Закончилось раньше")];
                for (i, (reason, label)) in reasons.into_iter().enumerate() {
                    let size = vec2(c[i].available_width(), 40.0);
                    if c[i].add_sized(size, choice(label, on == i, 15.0)).clicked() {
                        w.resolution = reason;
                    }
                }
            });
            caption(ui, "Сколько списано");
            let on = AMOUNTS.iter().position(|x| *x == w.amount);
            if let Some(i) = chips(ui, &AMOUNTS, on) {
                w.amount = AMOUNTS[i].into();
            }
            ui.add(field(&mut w.amount, "Или своё значение, например 300 г"));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                // Без боковых полей текст кнопки встаёт по левому краю окна.
                delete = ui
                    .scope(|ui| {
                        ui.spacing_mut().button_padding.x = 0.0;
                        ui.add(quiet("Удалить как ошибочный", BAD)).clicked()
                    })
                    .inner;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    done = ui
                        .add(primary(if w.resolution == Resolution::Early {
                            "Закрыть будильник"
                        } else {
                            "Списать"
                        }))
                        .clicked();
                    close = ui.button("Отмена").clicked();
                });
            });
        });
        let outside = modal.should_close() && self.confirm.is_none();
        if done {
            d.write_off(&w.id, w.resolution, w.amount.trim().into(), now);
            self.shared.save(d);
            self.after_removal(d);
            self.toast(if a.is_expired(now) { "Списано" } else { "Отмечено" });
        } else if delete {
            self.confirm = Some(Confirm::DeleteAlarm(a.id));
        } else if close || outside {
            self.write_off = None;
        }
    }

    /// Если просроченных больше нет, голос замолкает сразу.
    fn after_removal(&mut self, d: &Data) {
        self.write_off = None;
        if !d.alarms.iter().any(|a| a.is_expired(now_ms())) {
            self.shared.audio.stop();
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, d: &mut Data) {
        let Some(c) = self.confirm.clone() else { return };
        let (text, action) = match &c {
            Confirm::DeleteAlarm(_) => ("Удалить этот будильник как ошибочный? Он не попадёт в отчёты.".to_string(), "Удалить"),
            Confirm::Reset => {
                ("Удалить все будильники, отчёты, настройки и записи на этом компьютере? Вернуть их будет нельзя. Синхронизация отключится.".into(), "Удалить всё")
            }
            Confirm::Import(n) => {
                (format!("Заменить текущие данные данными из файла? Будильников в файле: {}.", n.alarms.len()), "Заменить")
            }
        };
        let (mut yes, mut no) = (false, false);
        let modal = Modal::new(Id::new("confirm")).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(text);
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                yes = ui.add(Button::new(action).fill(INK_RED)).clicked();
                no = ui.button("Отмена").clicked();
            });
        });
        if yes {
            match c {
                Confirm::DeleteAlarm(id) => {
                    d.delete(&id, now_ms());
                    self.after_removal(d);
                }
                Confirm::Reset => {
                    // Иначе данные сразу вернулись бы с других устройств.
                    self.shared.net.off();
                    *d = Data::default();
                    store::remove_recording(Kind::Expired);
                    store::remove_recording(Kind::Soon);
                    self.shared.audio.stop();
                }
                Confirm::Import(n) => {
                    *d = *n;
                    d.cleanup(now_ms());
                    self.toast("Данные импортированы");
                }
            }
            self.rules = Rules::new(&d.settings);
            self.shared.save(d);
        }
        if yes || no || modal.should_close() {
            self.confirm = None;
        }
    }

    fn run_actions(&mut self) {
        for a in std::mem::take(&mut self.actions) {
            match a {
                Action::Export => {
                    let name = format!("expiry-alarm-{}.json", Local::now().format("%Y-%m-%d"));
                    if let Some(p) = platform::save_file(Filter::Json, &name) {
                        let r = store::write(&p, &self.shared.lock());
                        self.toast(if r.is_ok() {
                            "Данные сохранены в файл"
                        } else {
                            "Не удалось записать файл"
                        });
                    }
                }
                Action::Picture => {
                    let name = format!("sroki-{}.png", Local::now().format("%Y-%m-%d-%H%M"));
                    if let Some(p) = platform::save_file(Filter::Picture, &name) {
                        let (title, list) = {
                            let d = self.shared.lock();
                            (d.settings.pizzeria.clone(), d.active())
                        };
                        let r = picture::save(&p, &title, &list, now_ms());
                        self.toast(if r.is_ok() {
                            "Картинка сохранена"
                        } else {
                            "Не удалось сохранить картинку"
                        });
                    }
                }
                Action::Import => {
                    if let Some(p) = platform::pick_file(Filter::Import) {
                        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                            self.import_picture(&p);
                            continue;
                        }
                        match store::read(&p) {
                            Some(d) => self.confirm = Some(Confirm::Import(Box::new(d))),
                            None => self.toast("Это не файл данных будильника"),
                        }
                    }
                }
                Action::PickPhotos => {
                    let files = platform::pick_files(Filter::Photo);
                    self.open_photos(files);
                }
                Action::PickRecording(kind) => {
                    if let Some(p) = platform::pick_file(Filter::Audio) {
                        match store::set_recording(kind, &p) {
                            Ok(()) => self.toast("Запись сохранена"),
                            Err(e) => self.toast(format!("Не удалось загрузить запись: {e}")),
                        }
                    }
                }
                Action::Quit => engine::quit(),
            }
        }
    }

    fn import_picture(&mut self, path: &std::path::Path) {
        let Some(list) = picture::load(path) else {
            self.toast("В картинке нет данных. Нужен исходный PNG: мессенджеры удаляют данные при сжатии");
            return;
        };
        let shared = self.shared.clone();
        let mut d = shared.lock();
        let n = d.merge(list, now_ms());
        if n > 0 {
            shared.save(&d);
        }
        self.toast(if n > 0 {
            format!("Добавлено будильников: {n}")
        } else {
            "Эти будильники уже есть в списке".into()
        });
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = &self.toast else { return };
        if at.elapsed().as_secs() >= 4 {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::new("toast")).order(egui::Order::Tooltip).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -20.0)).show(
            ctx,
            |ui| {
                dialog_frame().inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| ui.label(text));
            },
        );
    }
}

impl Form {
    fn ms(&self) -> Option<i64> {
        to_ms(self.date.and_time(parse_time(&self.time)?))
    }
    fn set_ms(&mut self, ms: i64) {
        let t = local(ms);
        self.date = t.date_naive();
        self.time = t.format("%H:%M").to_string();
    }
    fn pick_name(&mut self, name: &str, d: &Data) {
        self.name = name.into();
        if let Some(u) = d.usage.get(name).filter(|u| !u.loc.is_empty()) {
            self.location = u.loc.clone();
        }
    }
}

/// Черновики с одного снимка или объяснение, почему их нет.
fn shot_drafts(ui: &mut Ui, shot: &mut Shot, language: &mut bool, manual: &mut bool) {
    match shot.error {
        Some(OcrError::NoRussian) => {
            ui.label(bold("В Windows нет распознавания русского текста", 16.0));
            ui.label("Добавьте русский язык в параметрах Windows. Если он уже есть, откройте его параметры и установите «Оптическое распознавание символов»");
            *language |= ui.button("Открыть параметры языка").clicked();
            return;
        }
        Some(OcrError::BadImage) => {
            ui.label(bold("Не удалось открыть фото", 16.0));
            ui.label("Подойдёт JPG или PNG. Для HEIC с iPhone в Windows нужно расширение HEIF из Microsoft Store");
            return;
        }
        None => {}
    }
    if shot.drafts.is_empty() {
        ui.label(bold("Сроков на фото не нашли", 16.0));
        ui.label("Снимите ближе, ровно и без бликов. Лучше всего читается печатный текст, рукописный почти не читается");
        if !shot.text.trim().is_empty() {
            ui.add_space(4.0);
            ui.label(muted("Что удалось прочитать"));
            ui.label(RichText::new(shot.text.lines().take(12).collect::<Vec<_>>().join("\n")).size(14.0));
        }
        *manual |= ui.button("Заполнить вручную").clicked();
        return;
    }
    let last = shot.drafts.len() - 1;
    for (i, x) in shot.drafts.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                check(ui, &mut x.on, "").on_hover_text("Создать этот будильник");
                ui.add_enabled(x.on, field(&mut x.name, "Продукт"));
            });
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                ui.add_enabled(x.on, field(&mut x.date, "ДД.ММ.ГГГГ").desired_width(88.0));
                ui.add_enabled(x.on, field(&mut x.time, "ЧЧ:ММ").desired_width(48.0));
                ui.add_enabled(x.on, field(&mut x.location, "Место хранения"));
            });
            let note = match x.ms() {
                None => "Введите дату как 25.12.2026 и время как 14:30".into(),
                Some(t) if photo::too_old(t) => "Срок прошёл больше двух недель назад, проверьте дату".into(),
                _ => x.note.clone(),
            };
            if x.on && !note.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.label(RichText::new(note).color(SOON).size(14.0));
                });
            }
        });
        if i < last {
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
        }
    }
}

// ---------- элементы ----------

/// QR-код тёмным на светлом, с полем вокруг: иначе камера его не узнаёт.
fn qr(ui: &mut Ui, text: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L) else { return };
    let n = code.width();
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, Color32::WHITE);
    // Целый размер клетки в точках экрана, чтобы между клетками не было щелей.
    let scale = ui.ctx().pixels_per_point();
    let cell = (size * scale / (n + 8) as f32).floor().max(1.0) / scale;
    let origin = rect.center() - vec2(cell, cell) * n as f32 / 2.0;
    let origin = pos2((origin.x * scale).round() / scale, (origin.y * scale).round() / scale);
    for (i, c) in code.to_colors().iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let at = origin + vec2((i % n) as f32, (i / n) as f32) * cell;
            p.rect_filled(Rect::from_min_size(at, vec2(cell, cell)), 0.0, Color32::BLACK);
        }
    }
}

fn bold(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(FontId::new(size, FontFamily::Name("bold".into())))
}
fn muted(s: impl Into<String>) -> RichText {
    RichText::new(s).color(SECOND).size(14.0)
}
/// Галочка с заметной заливкой, когда включена.
fn check(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.corner_radius = CornerRadius::same(4);
            v.bg_stroke = Stroke::new(1.0_f32, EDGE);
        }
        if *on {
            let w = &mut ui.visuals_mut().widgets;
            for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                v.bg_fill = PAPER;
                v.fg_stroke = Stroke::new(2.0_f32, INK);
            }
        }
        ui.checkbox(on, label)
    })
    .inner
}
fn caption(ui: &mut Ui, s: &str) {
    ui.add_space(8.0);
    ui.label(muted(s));
}
fn field<'a>(text: &'a mut String, hint: &str) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .hint_text(RichText::new(hint).color(MUTED))
        .margin(Margin::symmetric(12, 8))
        .min_size(vec2(0.0, 36.0))
        .vertical_align(Align::Center)
        .desired_width(f32::INFINITY)
}
fn empty(ui: &mut Ui, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        ui.label(RichText::new(text).color(MUTED));
    });
}
/// Цвет только у того, на что нужно обратить внимание.
fn class_color(c: Class) -> Option<Color32> {
    match c {
        Class::Early | Class::OnTime => None,
        Class::Late => Some(SOON),
        Class::NotDone => Some(BAD),
    }
}
/// Главное действие экрана.
fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACCENT).stroke(Stroke::NONE)
}
/// Второстепенное действие без подложки.
fn quiet(label: &str, color: Color32) -> Button<'_> {
    Button::new(RichText::new(label).color(color)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
}
/// Вариант выбора: выбранный выглядит как наклейка.
fn choice(label: &str, on: bool, size: f32) -> Button<'_> {
    let b = Button::new(RichText::new(label).size(size).color(if on { INK } else { TEXT })).corner_radius(6);
    if on {
        b.fill(PAPER).stroke(Stroke::NONE)
    } else {
        b
    }
}
fn group(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).color(SECOND).size(14.0));
}
fn dialog_frame() -> Frame {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(16).inner_margin(24)
}
fn panel(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(12).inner_margin(20).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}
fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    panel(ui, |ui| {
        ui.label(bold(title, 18.0));
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(12.0);
}

/// Ряд чипов с переносом. Высоту строки задаём до раскладки, иначе между рядами остаются дыры.
fn chip_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal_wrapped(add);
    });
}

fn chips(ui: &mut Ui, labels: &[&str], on: Option<usize>) -> Option<usize> {
    let mut hit = None;
    chip_row(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().button_padding = vec2(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        for (i, l) in labels.iter().enumerate() {
            if ui.add(choice(l, on == Some(i), 14.0)).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// Подсказки из списка по уже введённому тексту.
fn suggest(ui: &mut Ui, typed: &str, list: &[String]) -> Option<String> {
    let q = typed.trim().to_lowercase();
    let found: Vec<&str> =
        list.iter().map(|s| s.as_str()).filter(|s| s.to_lowercase().contains(&q) && s.trim() != typed.trim()).take(8).collect();
    if found.is_empty() {
        return None;
    }
    chips(ui, &found, None).map(|i| found[i].to_string())
}

/// Список с удалением и добавлением. Возвращает название и то, добавить его или убрать.
fn edit_list(ui: &mut Ui, list: &[String], new: &mut String, hint: &str) -> Option<(String, bool)> {
    let mut remove = None;
    chip_row(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().button_padding = vec2(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        for (i, s) in list.iter().enumerate() {
            if ui
                .add(Button::new(RichText::new(format!("{s}  ×")).size(14.0)).corner_radius(6))
                .on_hover_text("Удалить из списка")
                .clicked()
            {
                remove = Some(i);
            }
        }
    });
    ui.add_space(6.0);
    let mut change = remove.map(|i: usize| (list[i].clone(), false));
    ui.horizontal(|ui| {
        let r = ui.add(field(new, hint).desired_width(260.0));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if (ui.button("Добавить").clicked() || enter) && !new.trim().is_empty() {
            change = Some((std::mem::take(new).trim().to_string(), true));
        }
    });
    change
}

/// Кнопка с датой и раскрывающийся календарь.
fn date_field(ui: &mut Ui, date: &mut NaiveDate, open: &mut bool, min: NaiveDate, max: NaiveDate) {
    let w = ui.available_width();
    let label = format!("{:02}.{:02}.{}", date.day(), date.month(), date.year());
    if ui.add(Button::new(label).min_size(vec2(w, 36.0))).clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    // Показанный месяц помним отдельно от выбранной даты.
    let id = ui.id().with("month");
    let first = date.with_day(1).unwrap();
    let mut month: NaiveDate = ui.data(|m| m.get_temp(id)).unwrap_or(first);
    Frame::new().fill(RAISED).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().button_padding = vec2(2.0, 2.0);
        ui.horizontal(|ui| {
            if ui.add(Button::new("<").min_size(vec2(32.0, 28.0))).clicked() {
                month = (month - Duration::days(1)).with_day(1).unwrap();
            }
            ui.add_sized(vec2(172.0, 28.0), egui::Label::new(format!("{} {}", MONTHS[month.month0() as usize], month.year())));
            if ui.add(Button::new(">").min_size(vec2(32.0, 28.0))).clicked() {
                month = (month + Duration::days(32)).with_day(1).unwrap();
            }
        });
        egui::Grid::new(id).spacing(vec2(4.0, 4.0)).show(ui, |ui| {
            for d in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"] {
                ui.add_sized(vec2(32.0, 20.0), egui::Label::new(muted(d)));
            }
            ui.end_row();
            let mut day = month - Duration::days(month.weekday().num_days_from_monday() as i64);
            while day < month || day.month() == month.month() {
                for _ in 0..7 {
                    if day.month() == month.month() {
                        let n = day.day().to_string();
                        let b = choice(&n, day == *date, 14.0).min_size(vec2(32.0, 28.0));
                        if ui.add_enabled((min..=max).contains(&day), b).clicked() {
                            *date = day;
                            *open = false;
                        }
                    } else {
                        ui.label("");
                    }
                    day += Duration::days(1);
                }
                ui.end_row();
            }
        });
    });
    ui.data_mut(|m| if *open { m.insert_temp(id, month) } else { m.remove::<NaiveDate>(id) });
}

// ---------- наклейки ----------

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    Soon,
    Expired,
}

fn bold_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
/// Узкий шрифт, как на маркировочных этикетках.
fn label_id(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("label".into()))
}

/// Строка, обрезанная многоточием по ширине. Возвращает занятую ширину.
fn line(ui: &Ui, text: &str, font: FontId, color: Color32, left: f32, y: f32, width: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(20.0));
    let g = ui.fonts(|f| f.layout_job(job));
    let size = g.size();
    ui.painter().galley(pos2(left, y - size.y / 2.0), g, color);
    size.x
}

/// Просроченный продукт крупной наклейкой.
fn big_label(ui: &mut Ui, a: &Alarm, now: i64) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 112.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(rect, 8.0, PAPER);
    let day = local(a.alarm_at).date_naive();
    let cut = rect.left() + 160.0;
    let center = (rect.left() + cut) / 2.0;
    p.text(pos2(center, rect.top() + 46.0), Align2::CENTER_CENTER, hm(a.alarm_at), label_id(52.0), INK);
    let date = format!("{:02}.{:02}, {}", day.day(), day.month(), weekday(day));
    p.text(pos2(center, rect.top() + 86.0), Align2::CENTER_CENTER, date, label_id(18.0), INK2);
    // Линия отрыва
    p.extend(egui::Shape::dashed_line(
        &[pos2(cut, rect.top() + 12.0), pos2(cut, rect.bottom() - 12.0)],
        Stroke::new(1.0_f32, PAPER_LINE),
        4.0,
        4.0,
    ));

    let size = vec2(112.0, 44.0);
    let button = Rect::from_center_size(pos2(rect.right() - 24.0 - size.x / 2.0, rect.center().y), size);
    // Отдельный Ui, чтобы кнопка не сдвигала следующие строки.
    let clicked = ui.new_child(egui::UiBuilder::new().max_rect(button)).add_sized(size, primary("Списать")).clicked();
    let left = cut + 24.0;
    let room = button.left() - left - 24.0;
    let meta = details(a, now_ms());
    let (y1, y2, y3) = if meta.is_empty() { (42.0, 0.0, 74.0) } else { (32.0, 58.0, 84.0) };
    line(ui, &a.name, bold_id(22.0), INK, left, rect.top() + y1, room);
    if !meta.is_empty() {
        line(ui, &meta, FontId::proportional(15.0), INK2, left, rect.top() + y2, room);
    }
    line(ui, &capital(&fmt_left(a.alarm_at - now)), bold_id(15.0), INK_RED, left, rect.top() + y3, room);
    clicked || resp.clicked()
}

/// Обычная строка: наклейка со временем, продукт и пояснение справа.
fn row(
    ui: &mut Ui,
    a: &Alarm,
    look: Look,
    right: &str,
    right_color: Color32,
    note: Option<(String, Option<Color32>)>,
    clickable: bool,
) -> bool {
    let sense = if clickable { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), sense);
    let paper = look == Look::Expired;
    let hot = clickable && resp.hovered();
    let p = ui.painter();
    p.rect_filled(
        rect,
        if paper { 8.0 } else { 12.0 },
        if paper {
            PAPER
        } else if hot {
            RAISED
        } else {
            PANEL
        },
    );

    let tag = Rect::from_min_size(rect.min + vec2(12.0, 10.0), vec2(72.0, 44.0));
    let (time, day) = match look {
        Look::Plain => (TEXT, SECOND),
        Look::Soon => (SOON, SOON),
        Look::Expired => (INK, INK2),
    };
    if paper {
        let x = tag.right() + 4.0;
        p.extend(egui::Shape::dashed_line(
            &[pos2(x, rect.top() + 10.0), pos2(x, rect.bottom() - 10.0)],
            Stroke::new(1.0_f32, PAPER_LINE),
            4.0,
            4.0,
        ));
    } else {
        let edge = if look == Look::Soon { Stroke::new(1.0_f32, SOON) } else { Stroke::NONE };
        p.rect(tag, 4.0, if hot { RAISED2 } else { RAISED }, edge, egui::StrokeKind::Inside);
    }
    let d = local(a.alarm_at).date_naive();
    p.text(tag.center_top() + vec2(0.0, 16.0), Align2::CENTER_CENTER, hm(a.alarm_at), label_id(22.0), time);
    p.text(
        tag.center_bottom() - vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        format!("{} {:02}.{:02}", weekday(d), d.day(), d.month()),
        label_id(13.0),
        day,
    );

    let r =
        p.text(pos2(rect.right() - 20.0, rect.center().y), Align2::RIGHT_CENTER, right, FontId::proportional(15.0), right_color);
    let left = tag.right() + 20.0;
    let room = (if right.is_empty() { rect.right() - 20.0 } else { r.left() - 20.0 }) - left;
    let (main, second) = if paper { (INK, INK2) } else { (TEXT, SECOND) };
    let meta = details(a, now_ms());
    let two = !meta.is_empty() || note.is_some();
    line(ui, &a.name, bold_id(16.0), main, left, rect.top() + if two { 22.0 } else { 32.0 }, room);
    let small = FontId::proportional(14.0);
    let y = rect.top() + 43.0;
    let mut x = left;
    if let Some((text, color)) = note {
        let color = if paper { INK_RED } else { color.unwrap_or(second) };
        let text = if meta.is_empty() { text } else { format!("{text} · ") };
        x += line(ui, &text, small.clone(), color, x, y, room);
    }
    if !meta.is_empty() && x < left + room - 30.0 {
        line(ui, &meta, small, second, x, y, left + room - x);
    }
    if clickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    } else {
        false
    }
}

/// Наклейка рядом с формой: показывает, что получится.
fn sticker_preview(ui: &mut Ui, f: &Form, at: Option<i64>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(320.0), 248.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, PAPER);
    let (left, room) = (rect.left() + 20.0, rect.width() - 40.0);
    let rule = |y: f32| p.hline(left..=left + room, rect.top() + y, Stroke::new(1.0_f32, PAPER_LINE));
    let or = |s: &str, empty: &str| if s.trim().is_empty() { (empty.to_string(), INK2) } else { (s.trim().to_string(), INK) };
    let (name, color) = or(&f.name, "Продукт");
    line(ui, &name, label_id(26.0), color, left, rect.top() + 32.0, room);
    rule(60.0);
    p.text(pos2(left, rect.top() + 78.0), Align2::LEFT_CENTER, "Списать", FontId::proportional(14.0), INK2);
    let (time, day) = at.map_or(("--:--".into(), String::new()), |t| {
        let d = local(t).date_naive();
        (hm(t), format!("{:02}.{:02}, {}", d.day(), d.month(), weekday(d)))
    });
    let t = p.text(pos2(left, rect.top() + 118.0), Align2::LEFT_CENTER, time, label_id(56.0), INK);
    p.text(pos2(t.right() + 16.0, rect.top() + 126.0), Align2::LEFT_CENTER, day, label_id(24.0), INK);
    rule(156.0);
    let (place, color) = or(&f.location, "Место хранения");
    line(ui, &place, FontId::proportional(16.0), color, left, rect.top() + 180.0, room);
    rule(202.0);
    let (note, color) = or(&f.comment, "Комментарий");
    line(ui, &note, FontId::proportional(16.0), color, left, rect.top() + 225.0, room);
}

/// Встроенные шрифты: обычный, средний и узкий для наклеек.
pub const FONTS: [(&str, &[u8]); 3] = [
    ("fira", include_bytes!("../assets/fonts/FiraSans-Regular.ttf")),
    ("bold", include_bytes!("../assets/fonts/FiraSans-Medium.ttf")),
    ("label", include_bytes!("../assets/fonts/FiraSansCondensed-SemiBold.ttf")),
];

fn setup_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut fallback = fonts.families[&FontFamily::Proportional].clone();
    // Segoe UI закрывает символы, которых нет во встроенных шрифтах.
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    if let Ok(bytes) = std::fs::read(format!(r"{dir}\Fonts\segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        fallback.insert(0, "segoe".into());
    }
    for (name, bytes) in FONTS {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = fallback.clone();
        list.insert(0, name.into());
        let family = if name == "fira" { FontFamily::Proportional } else { FontFamily::Name(name.into()) };
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|s| {
        for (style, size) in [(egui::TextStyle::Body, 15.0), (egui::TextStyle::Button, 15.0)] {
            s.text_styles.insert(style, FontId::proportional(size));
        }
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 8.0);
        s.spacing.interact_size.y = 36.0;
        s.spacing.icon_width = 18.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        v.extreme_bg_color = RAISED;
        v.hyperlink_color = TEXT;
        v.selection.bg_fill = EDGE;
        v.selection.stroke = Stroke::new(1.0_f32, PAPER);
        v.slider_trailing_fill = true;
        for (w, bg, line) in [
            (&mut v.widgets.inactive, RAISED, LINE),
            (&mut v.widgets.hovered, RAISED2, EDGE),
            (&mut v.widgets.active, RAISED, EDGE),
            (&mut v.widgets.open, RAISED2, EDGE),
            (&mut v.widgets.noninteractive, PANEL, LINE),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.bg_stroke = Stroke::new(1.0_f32, line);
            w.corner_radius = CornerRadius::same(8);
            w.expansion = 0.0;
        }
    });
}
