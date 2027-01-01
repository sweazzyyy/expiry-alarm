//! Логика будильников: данные, часы работы, срабатывание, отчёты. Без интерфейса и звука.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MIN: i64 = 60_000;
pub const HOUR: i64 = 60 * MIN;
pub const DAY: i64 = 24 * HOUR;
/// Сколько дней хранятся отчёты.
pub const KEEP_DAYS: i64 = 14;
/// Списание в пределах этого времени после срабатывания считается своевременным.
pub const ON_TIME: i64 = 15 * MIN;

// Имена полей совпадают с экспортом Electron-версии, поэтому её файл импортируется как есть.

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub pizzeria: String,
    pub hours_on: bool,
    pub open: String,
    pub close: String,
    pub advance_min: i64,
    pub repeat_sec: i64,
    pub notify: bool,
    pub show_window: bool,
    pub speak: bool,
    pub sound_on: bool,
    pub volume: f32,
    pub sound: String,
    #[serde(rename = "voiceURI")]
    pub voice: String,
    pub rate: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pizzeria: "Моя пиццерия".into(),
            hours_on: false,
            open: "10:00".into(),
            close: "23:00".into(),
            advance_min: 30,
            repeat_sec: 60,
            notify: true,
            show_window: true,
            speak: true,
            sound_on: true,
            volume: 0.8,
            sound: "bell".into(),
            voice: String::new(),
            rate: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Active,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    Expired,
    Early,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alarm {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub comment: String,
    /// Срок годности, мс Unix.
    pub expiry: i64,
    /// Когда сработает (с учётом часов работы).
    pub alarm_at: i64,
    #[serde(default)]
    pub created_at: i64,
    /// Последнее изменение: по нему устройства решают, чья запись новее.
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub warned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fired_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<i64>,
    #[serde(default)]
    pub amount: String,
}

impl Alarm {
    pub fn is_active(&self) -> bool {
        self.status == Status::Active
    }
    pub fn is_expired(&self, now: i64) -> bool {
        self.is_active() && now >= self.alarm_at
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    pub n: u32,
    #[serde(default)]
    pub loc: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    /// Обязательное поле: по нему отличаем наш файл от чужого JSON.
    pub alarms: Vec<Alarm>,
    #[serde(default = "default_items")]
    pub items: Vec<String>,
    #[serde(default = "default_locations")]
    pub locations: Vec<String>,
    #[serde(default)]
    pub usage: BTreeMap<String, Usage>,
    // Поля ниже нужны для синхронизации.
    /// Удалённые будильники: id и время удаления.
    #[serde(default)]
    pub deleted: BTreeMap<String, i64>,
    /// Изменения списков продуктов и мест.
    #[serde(default)]
    pub marks: BTreeMap<String, crate::sync::Mark>,
    #[serde(default)]
    pub rules_at: i64,
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}
fn default_items() -> Vec<String> {
    strings(&[
        "Тесто",
        "Сыр моцарелла",
        "Соус томатный",
        "Соус сырный",
        "Пепперони",
        "Ветчина",
        "Курица",
        "Бекон",
        "Шампиньоны",
        "Томаты",
        "Лук красный",
        "Перец болгарский",
        "Ананасы",
        "Халапеньо",
        "Маслины",
        "Сливки",
        "Чесночный соус",
        "Пицца Маргарита",
        "Пицца Пепперони",
        "Салат",
    ])
}
fn default_locations() -> Vec<String> {
    strings(&["Холодильник 1", "Холодильник 2", "Саладетта", "Морозильник", "Склад", "Витрина", "Пекарский стол"])
}

impl Default for Data {
    fn default() -> Self {
        Self {
            version: 1,
            settings: Settings::default(),
            alarms: vec![],
            items: default_items(),
            locations: default_locations(),
            usage: BTreeMap::new(),
            deleted: BTreeMap::new(),
            marks: BTreeMap::new(),
            rules_at: 0,
        }
    }
}

/// Что произошло за один тик движка.
#[derive(Default, Debug)]
pub struct Tick {
    pub newly_expired: Vec<Alarm>,
    pub repeat: Vec<Alarm>,
    pub soon: Vec<Alarm>,
    pub expired_count: usize,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Early,
    OnTime,
    Late,
    NotDone,
}

impl Class {
    pub const ALL: [Class; 4] = [Class::Early, Class::OnTime, Class::Late, Class::NotDone];
    pub fn label(self) -> &'static str {
        match self {
            Class::Early => "Закончилось раньше",
            Class::OnTime => "Списано вовремя",
            Class::Late => "Списано с опозданием",
            Class::NotDone => "Не списано",
        }
    }
}

pub fn classify(a: &Alarm, now: i64) -> Option<Class> {
    if a.is_active() {
        return a.is_expired(now).then_some(Class::NotDone);
    }
    if a.resolution == Some(Resolution::Early) {
        return Some(Class::Early);
    }
    let late = a.resolved_at.unwrap_or(a.alarm_at) - a.alarm_at;
    Some(if late <= ON_TIME { Class::OnTime } else { Class::Late })
}

impl Data {
    pub fn tick(&mut self, now: i64, last_repeat: &mut i64) -> Tick {
        let mut t = Tick::default();
        let advance = self.settings.advance_min * MIN;
        for a in self.alarms.iter_mut().filter(|a| a.is_active()) {
            if now >= a.alarm_at {
                t.expired_count += 1;
                if a.fired_at.is_none() {
                    a.fired_at = Some(now);
                    t.changed = true;
                    t.newly_expired.push(a.clone());
                }
            } else if advance > 0 && a.alarm_at - now <= advance && !a.warned {
                a.warned = true;
                t.changed = true;
                t.soon.push(a.clone());
            }
        }
        if !t.newly_expired.is_empty() {
            *last_repeat = now;
        } else if t.expired_count > 0 && now - *last_repeat >= self.settings.repeat_sec * 1000 {
            t.repeat = self.alarms.iter().filter(|a| a.is_expired(now)).cloned().collect();
            *last_repeat = now;
        }
        t
    }

    pub fn add(&mut self, name: &str, location: &str, comment: &str, expiry: i64, now: i64) -> i64 {
        let alarm_at = adjust_for_hours(&self.settings, expiry);
        self.alarms.push(Alarm {
            id: self.new_id(now),
            name: name.into(),
            location: location.into(),
            comment: comment.into(),
            expiry,
            alarm_at,
            created_at: now,
            updated_at: now,
            warned: alarm_at - now <= self.settings.advance_min * MIN,
            ..Default::default()
        });
        let u = self.usage.entry(name.into()).or_default();
        u.n += 1;
        if !location.is_empty() {
            u.loc = location.into();
        }
        self.set_item(name, true, now);
        self.set_location(location, true, now);
        alarm_at
    }

    /// Активные будильники по порядку срабатывания.
    pub fn active(&self) -> Vec<Alarm> {
        let mut v: Vec<_> = self.alarms.iter().filter(|a| a.is_active()).cloned().collect();
        v.sort_by_key(|a| a.alarm_at);
        v
    }

    /// Добавляет чужие активные будильники, пропуская уже имеющиеся. Возвращает, сколько добавлено.
    pub fn merge(&mut self, list: Vec<Alarm>, now: i64) -> usize {
        let before = self.alarms.len();
        for mut a in list {
            if !a.is_active() || self.alarms.iter().any(|x| x.id == a.id) {
                continue;
            }
            a.alarm_at = adjust_for_hours(&self.settings, a.expiry);
            a.warned = a.alarm_at - now <= self.settings.advance_min * MIN;
            a.fired_at = None;
            a.updated_at = now;
            self.set_item(&a.name, true, now);
            self.set_location(&a.location, true, now);
            self.alarms.push(a);
        }
        self.alarms.len() - before
    }

    /// Номер случайный: списки с разных устройств сливаются, и совпадений быть не должно.
    fn new_id(&self, now: i64) -> String {
        let mut b = [0u8; 8];
        let _ = getrandom::fill(&mut b);
        format!("r{now:x}-{:016x}", u64::from_ne_bytes(b))
    }

    pub fn write_off(&mut self, id: &str, resolution: Resolution, amount: String, now: i64) {
        if let Some(a) = self.alarms.iter_mut().find(|a| a.id == id) {
            a.status = Status::Done;
            a.resolution = Some(resolution);
            a.resolved_at = Some(now);
            a.amount = amount;
            a.updated_at = now.max(a.updated_at + 1);
        }
    }

    /// После смены правил пересчитываем ещё не сработавшие будильники.
    pub fn reschedule(&mut self) {
        let s = &self.settings;
        for a in self.alarms.iter_mut().filter(|a| a.is_active() && a.fired_at.is_none()) {
            a.alarm_at = adjust_for_hours(s, a.expiry);
        }
    }

    /// Удаляет закрытые записи старше 14 дней. Возвращает true, если что-то удалено.
    pub fn cleanup(&mut self, now: i64) -> bool {
        let border = now - KEEP_DAYS * DAY;
        let before = self.alarms.len();
        self.alarms.retain(|a| a.is_active() || a.resolved_at.unwrap_or(0).max(a.expiry) >= border);
        before != self.alarms.len()
    }

    pub fn report(&self, day: NaiveDate, now: i64) -> Vec<(Alarm, Class)> {
        let in_day = |t: i64| local(t).date_naive() == day;
        let mut v: Vec<_> = self
            .alarms
            .iter()
            .filter(|a| in_day(a.alarm_at) || a.resolved_at.is_some_and(in_day))
            .filter_map(|a| classify(a, now).map(|c| (a.clone(), c)))
            .collect();
        v.sort_by_key(|(a, _)| a.alarm_at);
        v
    }
}

pub fn push_unique(list: &mut Vec<String>, value: &str) {
    if !value.is_empty() && !list.iter().any(|x| x == value) {
        list.push(value.into());
    }
}

// ---------- время ----------

pub fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}
pub fn local(ms: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms).single().unwrap_or_else(Local::now)
}
pub fn to_ms(d: NaiveDateTime) -> Option<i64> {
    Local.from_local_datetime(&d).earliest().map(|d| d.timestamp_millis())
}

/// Разбирает «9:05», «09:05», «0905» и «9».
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '.') {
        return None;
    }
    let (h, m) = if let Some((h, m)) = s.split_once([':', '.']) {
        (h.parse().ok()?, m.parse().ok()?)
    } else if s.len() >= 3 {
        let (h, m) = s.split_at(s.len() - 2);
        (h.parse().ok()?, m.parse().ok()?)
    } else {
        (s.parse().ok()?, 0)
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

fn minutes(s: &str) -> u32 {
    parse_time(s).map_or(0, |t| t.hour() * 60 + t.minute())
}

fn is_open_at(s: &Settings, ms: i64) -> bool {
    let d = local(ms);
    let m = d.hour() * 60 + d.minute();
    let (o, c) = (minutes(&s.open), minutes(&s.close));
    match o.cmp(&c) {
        std::cmp::Ordering::Equal => true,
        std::cmp::Ordering::Less => m >= o && m < c,
        std::cmp::Ordering::Greater => m >= o || m < c, // работаем через полночь
    }
}

/// Если срок выпадает на закрытое время, возвращает момент предыдущего закрытия.
pub fn adjust_for_hours(s: &Settings, ms: i64) -> i64 {
    if !s.hours_on || is_open_at(s, ms) {
        return ms;
    }
    let start = ms.div_euclid(MIN) * MIN;
    (1..=1500).map(|i| start - i * MIN).find(|t| is_open_at(s, *t)).map_or(ms, |t| t + MIN)
}

// ---------- тексты ----------

pub fn fmt_dt(ms: i64, now: i64) -> String {
    let d = local(ms);
    let day = match (d.date_naive() - local(now).date_naive()).num_days() {
        0 => "сегодня".into(),
        1 => "завтра".into(),
        -1 => "вчера".into(),
        _ => format!("{:02}.{:02}", d.day(), d.month()),
    };
    format!("{day} {:02}:{:02}", d.hour(), d.minute())
}

/// Длительность без секунд: бегущие цифры только отвлекают.
pub fn fmt_span(ms: i64) -> String {
    let a = ms.abs();
    let (d, h, m) = (a / DAY, a % DAY / HOUR, a % HOUR / MIN);
    let parts = |x: i64, xu: &str, y: i64, yu: &str| if y > 0 { format!("{x} {xu} {y} {yu}") } else { format!("{x} {xu}") };
    if d > 0 {
        parts(d, "д", h, "ч")
    } else if h > 0 {
        parts(h, "ч", m, "мин")
    } else if m > 0 {
        format!("{m} мин")
    } else {
        "меньше минуты".into()
    }
}

pub fn fmt_left(ms: i64) -> String {
    let t = fmt_span(ms);
    match (ms < 0, ms.abs() < MIN) {
        (true, true) => "срок только что истёк".into(),
        (true, false) => format!("просрочено на {t}"),
        (false, true) => format!("осталось {t}"),
        (false, false) => format!("через {t}"),
    }
}

pub fn plural<'a>(n: i64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let n = n.abs() % 100;
    match (n, n % 10) {
        (11..=19, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}

/// Непустые части через точку.
pub fn join(parts: &[&str]) -> String {
    parts.iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

pub fn hm(ms: i64) -> String {
    local(ms).format("%H:%M").to_string()
}
pub fn weekday(d: NaiveDate) -> &'static str {
    ["пн", "вт", "ср", "чт", "пт", "сб", "вс"][d.weekday().num_days_from_monday() as usize]
}
pub fn day_title(d: NaiveDate) -> String {
    match (d - days_from_today(0)).num_days() {
        0 => "Сегодня".into(),
        1 => "Завтра".into(),
        _ => format!("{:02}.{:02}, {}", d.day(), d.month(), weekday(d)),
    }
}

/// Место, комментарий и исходный срок, если будильник сдвинут.
pub fn details(a: &Alarm, now: i64) -> String {
    let expiry = if a.alarm_at != a.expiry { format!("срок до {}", fmt_dt(a.expiry, now)) } else { String::new() };
    join(&[&a.location, &a.comment, &expiry])
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Подписи в отчёте: сколько списано и что произошло.
pub fn report_texts(a: &Alarm, class: Class, now: i64) -> (String, String) {
    let amount = match (class, a.amount.as_str()) {
        (Class::NotDone, _) => "Списать".to_string(),
        (_, "") => String::new(),
        (Class::Early, s) => s.to_string(),
        (_, s) => format!("Списано: {}", s.to_lowercase()),
    };
    let note = match (class, a.resolved_at) {
        (Class::Late, Some(t)) => format!("Списано в {}, позже на {}", hm(t), fmt_span(t - a.alarm_at)),
        (Class::OnTime, Some(t)) => format!("Списано вовремя, в {}", hm(t)),
        (Class::Early, Some(t)) => format!("Закончилось раньше, {}", fmt_dt(t, now)),
        _ => "Не списано".into(),
    };
    (amount, note)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Expired,
    Soon,
}

/// Заголовок уведомления и фраза для озвучки.
pub fn phrase(kind: Kind, list: &[Alarm], now: i64) -> (String, String) {
    let names = list
        .iter()
        .map(|a| if a.location.is_empty() { a.name.clone() } else { format!("{}, {}", a.name, a.location) })
        .collect::<Vec<_>>()
        .join("; ");
    match kind {
        Kind::Expired => (
            if list.len() > 1 {
                format!("Истёк срок: {} шт.", list.len())
            } else {
                format!("Истёк срок: {}", list[0].name)
            },
            format!("Внимание! Истёк срок: {names}. Спишите."),
        ),
        Kind::Soon => {
            let m = ((list[0].alarm_at - now + MIN / 2) / MIN).max(1);
            (
                format!("Скоро истекает: {}", list[0].name),
                format!("Через {m} {} истекает срок: {names}.", plural(m, "минуту", "минуты", "минут")),
            )
        }
    }
}

pub fn days_from_today(n: i64) -> NaiveDate {
    Local::now().date_naive() + Duration::days(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: u32, h: u32, m: u32) -> i64 {
        to_ms(NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(h, m, 0).unwrap()).unwrap()
    }
    fn hours(open: &str, close: &str) -> Settings {
        Settings { hours_on: true, open: open.into(), close: close.into(), ..Default::default() }
    }

    #[test]
    fn closed_time_moves_to_previous_closing() {
        let s = hours("10:00", "23:00");
        assert_eq!(adjust_for_hours(&s, at(10, 8, 0)), at(9, 23, 0));
        assert_eq!(adjust_for_hours(&s, at(10, 23, 30)), at(10, 23, 0));
        assert_eq!(adjust_for_hours(&s, at(10, 12, 0)), at(10, 12, 0));
        let night = hours("18:00", "02:00");
        assert_eq!(adjust_for_hours(&night, at(10, 1, 0)), at(10, 1, 0));
        assert_eq!(adjust_for_hours(&night, at(10, 5, 0)), at(10, 2, 0));
    }

    #[test]
    fn alarm_warns_fires_once_then_repeats() {
        let mut d = Data::default();
        let (t0, mut rep) = (at(10, 12, 0), 0);
        d.add("Сыр", "Склад", "", t0 + HOUR, t0);
        assert!(!d.tick(t0, &mut rep).changed);
        assert_eq!(d.tick(t0 + 30 * MIN, &mut rep).soon.len(), 1);
        assert_eq!(d.tick(t0 + 31 * MIN, &mut rep).soon.len(), 0);
        let fire = t0 + HOUR;
        assert_eq!(d.tick(fire, &mut rep).newly_expired.len(), 1);
        let t = d.tick(fire + 59_000, &mut rep);
        assert!(t.newly_expired.is_empty() && t.repeat.is_empty() && t.expired_count == 1);
        assert_eq!(d.tick(fire + 60_000, &mut rep).repeat.len(), 1);
        let id = d.alarms[0].id.clone();
        d.write_off(&id, Resolution::Expired, "Всё".into(), fire + 90_000);
        assert_eq!(d.tick(fire + 200_000, &mut rep).expired_count, 0);
    }

    #[test]
    fn report_classes() {
        let mut d = Data::default();
        let t = at(10, 12, 0);
        for n in ["a", "b", "c", "d"] {
            d.add(n, "", "", t, t - HOUR);
        }
        let ids: Vec<_> = d.alarms.iter().map(|a| a.id.clone()).collect();
        d.write_off(&ids[0], Resolution::Early, "".into(), t - MIN);
        d.write_off(&ids[1], Resolution::Expired, "".into(), t + 15 * MIN);
        d.write_off(&ids[2], Resolution::Expired, "".into(), t + 16 * MIN);
        let c: Vec<_> = d.report(local(t).date_naive(), t + HOUR).into_iter().map(|x| x.1).collect();
        assert_eq!(c, Class::ALL);
        assert!(!d.cleanup(t + 13 * DAY));
        assert!(d.cleanup(t + 15 * DAY));
        assert_eq!(d.alarms.len(), 1, "активный будильник не удаляется");
    }

    #[test]
    fn imports_electron_export() {
        let js = r#"{"version":1,"exportedAt":"2026-11-09T12:00:00.000Z",
          "settings":{"pizzeria":"П","hoursOn":true,"advanceMin":15,"voiceURI":"Microsoft Irina","volume":0.5},
          "alarms":[{"id":"x1","name":"Сыр","location":"","comment":"","expiry":1794228245483,"alarmAt":1794228245483,
            "createdAt":1794228000000,"status":"done","warned":true,"firedAt":1794228245500,"resolution":"early",
            "resolvedAt":1794228245900,"amount":"1 кг"}],
          "items":["Сыр"],"locations":[],"usage":{"Сыр":{"n":2,"loc":""}}}"#;
        let d: Data = serde_json::from_str(js).unwrap();
        assert_eq!((d.settings.advance_min, d.settings.repeat_sec), (15, 60));
        assert_eq!(d.alarms[0].resolution, Some(Resolution::Early));
        assert_eq!(d.usage["Сыр"].n, 2);
        assert!(serde_json::from_str::<Data>("{}").is_err());
    }

    #[test]
    fn texts() {
        assert_eq!(plural(1, "а", "б", "в"), "а");
        assert_eq!(plural(22, "а", "б", "в"), "б");
        assert_eq!(plural(11, "а", "б", "в"), "в");
        assert_eq!(fmt_left(-61_000), "просрочено на 1 мин");
        assert_eq!(fmt_left(HOUR), "через 1 ч");
        for (s, ok) in [("9:05", true), ("0905", true), ("9", true), ("24:00", false), ("ab", false), ("", false), ("é1", false)]
        {
            assert_eq!(parse_time(s).is_some(), ok, "{s}");
        }
    }
}
