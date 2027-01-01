//! Превращает распознанный на фото текст в черновики будильников.
//!
//! Понимает два вида снимков: наклейки (у каждой свой блок текста) и списки (в строке продукт и срок).

use crate::core::{now_ms, parse_time, DAY};
use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, NaiveTime};
use regex_lite::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// Строка текста с фото и её место на снимке.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Line {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Уменьшенный снимок для показа и найденный на нём текст.
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub on: bool,
    pub name: String,
    pub location: String,
    /// ДД.ММ.ГГГГ
    pub date: String,
    /// ЧЧ:ММ
    pub time: String,
    /// На что посмотреть перед созданием.
    pub note: String,
}

impl Draft {
    pub fn ms(&self) -> Option<i64> {
        crate::core::to_ms(parse_date(&self.date, Local::now().date_naive())?.and_time(parse_time(&self.time)?))
    }
    pub fn ready(&self) -> bool {
        !self.name.trim().is_empty() && self.ms().is_some()
    }
}

/// То, что программа уже знает: помогает исправлять ошибки распознавания.
pub struct Known<'a> {
    pub items: &'a [String],
    pub locations: &'a [String],
    /// Время, если на фото указана только дата.
    pub default_time: NaiveTime,
    pub now: NaiveDateTime,
}

pub fn parse_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let p: Vec<&str> = s.trim().split(['.', '/', '-', ',']).map(str::trim).filter(|p| !p.is_empty()).collect();
    match p[..] {
        [d, m] => make_date(d.parse().ok()?, m.parse().ok()?, None, today),
        [d, m, y] => make_date(d.parse().ok()?, m.parse().ok()?, Some(y.parse().ok()?), today),
        _ => None,
    }
}

pub fn make_date(d: u32, m: u32, y: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    if let Some(y) = y {
        return NaiveDate::from_ymd_opt(if y < 100 { 2000 + y } else { y }, m, d);
    }
    // Год не указан: берём ближайший к сегодняшнему дню.
    (-1..=1).filter_map(|k| NaiveDate::from_ymd_opt(today.year() + k, m, d)).min_by_key(|x| (*x - today).num_days().abs())
}

// ---------- сроки в тексте ----------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    None,
    Made,
    Until,
}

#[derive(Clone, Debug)]
struct Stamp {
    date: Option<NaiveDate>,
    time: Option<NaiveTime>,
    role: Role,
    /// Границы в символах.
    from: usize,
    to: usize,
}

const MADE: [&str; 11] = ["изгот", "пригот", "произв", "вскры", "откры", "упаков", "замор", "размор", "начал", "выработ", "mfg"];
const UNTIL: [&str; 13] =
    ["годен", "годн", "списа", "употреб", "использ", "срок", "конец", "истек", "реализ", "хран", "exp", "best", "use"];
/// Служебные слова, которые не могут быть названием продукта.
const NOISE: [&str; 17] = [
    "дата",
    "время",
    "сутк",
    "суто",
    "часов",
    "часа",
    "просроч",
    "понедел",
    "вторник",
    "среда",
    "четверг",
    "пятниц",
    "суббот",
    "воскрес",
    "сегодня",
    "завтра",
    "маркиров",
];
const NOISE_WORDS: [&str; 19] =
    ["пн", "вт", "ср", "чт", "пт", "сб", "вс", "до", "от", "с", "по", "на", "в", "и", "г", "ч", "час", "by", "before"];
/// Строки с такими словами целиком пропускаем.
const SKIP: [&str; 13] =
    ["ответств", "подпис", "фио", "повар", "сотруд", "ооо", "партия", "масса", "вес", "состав", "темпер", "смена", "адрес"];
const MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "ма", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];

struct Patterns {
    glued: Regex,
    bare_time: Regex,
    iso: Regex,
    date: Regex,
    word_date: Regex,
    time: Regex,
    span: Regex,
}
fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        // OCR часто теряет одну из точек: «2512.26», «25.1226».
        glued: Regex::new(r"\b(\d{2})(?:(\d{2})[./,-] ?|[./,-] ?(\d{2}))(20\d{2}|\d{2})\b").unwrap(),
        bare_time: Regex::new(r"^[ ,]{1,3}(\d{2})(\d{2})\b").unwrap(),
        iso: Regex::new(r"\b(20\d{2})-(\d{2})-(\d{2})\b").unwrap(),
        date: Regex::new(r"\b(\d{1,2}) ?([./,-]) ?(\d{1,2})(?: ?[./,-] ?(20\d{2}|\d{2})\b)?").unwrap(),
        word_date: Regex::new(r"\b(\d{1,2}) ?(янв|фев|мар|апр|мая|май|июн|июл|авг|сен|окт|ноя|дек)[а-я]*\.?(?: ?(20\d{2}))?")
            .unwrap(),
        time: Regex::new(r"\b(\d{1,2}) ?[:;] ?(\d{2})\b").unwrap(),
        span: Regex::new(r"\b(\d{1,3}) ?(час[а-я]*|ч\b|ч|сут[а-я]*|дн[а-я]*|ден[а-я]*|мес[а-я]*)").unwrap(),
    })
}

/// Нижний регистр, «ё» как «е», буквы внутри чисел как цифры. Число символов не меняется.
fn normalize(s: &str) -> Vec<char> {
    let mut out: Vec<char> =
        s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).map(|c| if c == 'ё' { 'е' } else { c }).collect();
    let mut i = 0;
    while i < out.len() {
        let end = (i..out.len()).find(|k| out[*k].is_whitespace()).unwrap_or(out.len());
        let token = &mut out[i..end];
        let digits = token.iter().filter(|c| c.is_ascii_digit()).count();
        let letters = token.iter().filter(|c| c.is_alphabetic()).count();
        if digits >= letters && digits > 0 && token.iter().any(|c| ".:/-".contains(*c)) {
            for c in token.iter_mut() {
                *c = match *c {
                    'о' | 'o' => '0',
                    'з' => '3',
                    'l' | 'i' | '|' | '!' => '1',
                    'б' => '6',
                    c => c,
                };
            }
        }
        i = end + 1;
    }
    out
}

fn clock(h: u32, m: u32) -> Option<NaiveTime> {
    if (h, m) == (24, 0) {
        return NaiveTime::from_hms_opt(23, 59, 0);
    }
    NaiveTime::from_hms_opt(h, m, 0)
}

fn has(text: &str, stems: &[&str]) -> Option<usize> {
    stems.iter().filter_map(|s| text.rfind(s)).max()
}

/// Находит все даты и время, склеивает пары и определяет, что они значат.
fn stamps(text: &str, today: NaiveDate) -> Vec<Stamp> {
    let chars = normalize(text);
    let s: String = chars.iter().collect();
    let p = patterns();
    let at = |byte: usize| s[..byte].chars().count();
    let mut found: Vec<Stamp> = vec![];
    let mut push = |date, time, from: usize, to: usize| {
        if !found.iter().any(|x: &Stamp| from < x.to && x.from < to) {
            found.push(Stamp { date, time, role: Role::None, from, to });
        }
    };
    let num = |c: &regex_lite::Captures, i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok());

    for c in p.iso.captures_iter(&s) {
        let m = c.get(0).unwrap();
        if let Some(d) = NaiveDate::from_ymd_opt(num(&c, 1).unwrap_or(0) as i32, num(&c, 2).unwrap_or(0), num(&c, 3).unwrap_or(0))
        {
            push(Some(d), None, at(m.start()), at(m.end()));
        }
    }
    for c in p.time.captures_iter(&s) {
        let m = c.get(0).unwrap();
        if let Some(t) = num(&c, 1).zip(num(&c, 2)).and_then(|(h, m)| clock(h, m)) {
            push(None, Some(t), at(m.start()), at(m.end()));
        }
    }
    for c in p.glued.captures_iter(&s) {
        let m = c.get(0).unwrap();
        let month = num(&c, 2).or(num(&c, 3));
        let date = num(&c, 1).zip(month).and_then(|(d, mo)| make_date(d, mo, num(&c, 4).map(|y| y as i32), today));
        // Недостающую точку додумали мы, поэтому принимаем только правдоподобный год.
        let Some(d) = date.filter(|d| (today.year() - 1..=today.year() + 3).contains(&d.year())) else { continue };
        push(Some(d), None, at(m.start()), at(m.end()));
    }
    for c in p.word_date.captures_iter(&s) {
        let m = c.get(0).unwrap();
        let month =
            MONTHS.iter().position(|x| c[2].starts_with(x) && (*x != "ма" || !c[2].starts_with("мар"))).map(|i| i as u32 + 1);
        if let Some(d) = num(&c, 1).zip(month).and_then(|(d, mo)| make_date(d, mo, num(&c, 3).map(|y| y as i32), today)) {
            push(Some(d), None, at(m.start()), at(m.end()));
        }
    }
    for c in p.date.captures_iter(&s) {
        let (Some(a), Some(b)) = (num(&c, 1), num(&c, 3)) else { continue };
        let whole = c.get(0).unwrap();
        let mut end = whole.end();
        let mut year = num(&c, 4);
        // «25.12-14:00»: после даты идёт время, а не год.
        if year.is_some() && s[end..].starts_with([':', ';']) {
            year = None;
            end = c.get(3).unwrap().end();
        }
        let (from, to) = (at(whole.start()), at(end));
        let two = c[3].len() == 2;
        if year.is_none() {
            let rest = s[end..].trim_start();
            // «1,5 кг» и «0.25 л» не даты.
            let unit = ["кг", "гр", "г ", "л", "мл", "%", "шт", "см"].iter().any(|u| rest.starts_with(u)) || rest == "г";
            if !two || &c[2] == "," || unit {
                continue;
            }
            if b == 0 || b > 12 {
                // «10.30» и «14-00» это время.
                if let Some(t) = clock(a, b) {
                    push(None, Some(t), from, to);
                }
                continue;
            }
        }
        if let Some(d) = make_date(a, b, year.map(|y| y as i32), today) {
            push(Some(d), None, from, to);
        }
    }
    // «25.12.26 0919»: сразу после даты время без двоеточия.
    for i in 0..found.len() {
        let end = found[i].to;
        let tail: String = chars[end..].iter().collect();
        if found[i].date.is_none() || found.iter().any(|x| x.from >= end && x.from <= end + 4) {
            continue;
        }
        if let Some(c) = p.bare_time.captures(&tail) {
            if let Some(t) = clock(c[1].parse().unwrap_or(99), c[2].parse().unwrap_or(99)) {
                found[i].time = found[i].time.or(Some(t));
                found[i].to = end + tail[..c.get(0).unwrap().end()].chars().count();
            }
        }
    }
    found.sort_by_key(|x| x.from);

    let between = |a: usize, b: usize| chars[a.min(b)..b].iter().collect::<String>();
    let keyword = |t: &str| has(t, &MADE).is_some() || has(t, &UNTIL).is_some() || words(t).any(|w| w == "до");
    let mut out: Vec<Stamp> = vec![];
    for x in found {
        if let Some(prev) = out.last_mut() {
            let gap = between(prev.to, x.from);
            let pair = (prev.date.is_some() && prev.time.is_none() && x.date.is_none())
                || (prev.time.is_some() && prev.date.is_none() && x.time.is_none());
            if pair && gap.chars().count() <= 14 && !keyword(&gap) {
                prev.date = prev.date.or(x.date);
                prev.time = prev.time.or(x.time);
                prev.to = x.to;
                continue;
            }
        }
        out.push(x);
    }
    let mut start = 0;
    for x in &mut out {
        let before = between(start, x.from);
        let until = has(&before, &UNTIL).max(before.rfind(" до").or(before.starts_with("до").then_some(0)));
        x.role = match (has(&before, &MADE), until) {
            (Some(m), Some(u)) => {
                if m > u {
                    Role::Made
                } else {
                    Role::Until
                }
            }
            (Some(_), None) => Role::Made,
            (None, Some(_)) => Role::Until,
            _ => Role::None,
        };
        start = x.to;
    }
    out
}

/// Есть ли в тексте числа, похожие на срок, который не удалось разобрать.
fn unread(text: &str, list: &[Stamp]) -> bool {
    let rest: String = normalize(text)
        .iter()
        .enumerate()
        .map(|(i, c)| if list.iter().any(|s| i >= s.from && i < s.to) { ' ' } else { *c })
        .collect();
    rest.split_whitespace().any(looks_like_date)
}
fn looks_like_date(w: &str) -> bool {
    w.chars().filter(char::is_ascii_digit).count() >= 3
        && w.chars().any(|c| ".:;/-".contains(c))
        && !w.chars().any(char::is_alphabetic)
}

/// «48 часов», «3 суток» и подобное.
fn add_span(text: &str, from: NaiveDateTime) -> Option<NaiveDateTime> {
    let s: String = normalize(text).into_iter().collect();
    let c = patterns().span.captures(&s)?;
    let n: i64 = c[1].parse().ok()?;
    match &c[2] {
        u if u.starts_with('ч') => Some(from + Duration::hours(n)),
        u if u.starts_with("мес") => from.checked_add_months(Months::new(n as u32)),
        _ => Some(from + Duration::days(n)),
    }
}

/// Срок списания из всех найденных отметок и замечание к нему.
fn deadline(text: &str, list: &[Stamp], header: Option<NaiveDate>, k: &Known) -> Option<(NaiveDateTime, String)> {
    let today = k.now.date();
    let made = list.iter().find(|s| s.role == Role::Made);
    let latest = |r: Role| list.iter().filter(|s| s.role == r).max_by_key(|s| (s.date, s.time));
    let good = latest(Role::Until).or_else(|| latest(Role::None));
    if let Some(g) = good {
        let mut notes = vec![];
        if unread(text, list) {
            notes.push("часть чисел не прочиталась, сверьте срок с фото");
        }
        let time = g.time.unwrap_or_else(|| {
            notes.push("на фото нет времени");
            k.default_time
        });
        let date = g.date.or(header).unwrap_or_else(|| {
            if let Some((d, t)) = made.and_then(|m| m.date.map(|d| (d, m.time))) {
                notes.push("в сроке нет даты, взята дата изготовления");
                // «Изготовлено 23.12 22:00, годен до 06:00»: срок уже на следующий день.
                return if t.is_some_and(|t| t > time) { d + Duration::days(1) } else { d };
            }
            notes.push("на фото нет даты");
            if today.and_time(time) > k.now {
                today
            } else {
                today + Duration::days(1)
            }
        });
        return Some((date.and_time(time), notes.join(", ")));
    }
    let m = made?;
    let from = m.date.or(header)?.and_time(m.time.unwrap_or(k.default_time));
    Some(match add_span(text, from) {
        Some(t) => (t, "срок посчитан от даты изготовления".into()),
        None => (from, "похоже, это дата изготовления, укажите срок".into()),
    })
}

// ---------- названия ----------

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}
fn plain(s: &str) -> String {
    words(&s.to_lowercase().replace('ё', "е")).collect::<Vec<_>>().join(" ")
}
fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// Похожесть строк от 0 до 1 (расстояние Левенштейна).
fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (diagonal + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = std::mem::replace(&mut row[j + 1], next);
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()) as f32
}

/// Ближайшее известное название. Номера должны совпасть: «Холодильник 3» не превращаем в «Холодильник 1».
pub fn closest<'a>(text: &str, list: &'a [String]) -> Option<&'a String> {
    let t = plain(text);
    list.iter()
        .filter(|x| digits(x) == digits(&t))
        .map(|x| (similarity(&t, &plain(x)), x))
        // Короткие слова отличаются одной буквой («Тесто» и «Песто»), их не исправляем.
        .filter(|(s, _)| *s >= if t.chars().count() < 6 { 1.0 } else { 0.75 })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

/// Ищет место хранения. Возвращает его и текст без него.
fn take_location(text: &str, list: &[String]) -> (Option<String>, String) {
    let parts: Vec<&str> = text.split(['·', '•', '|', ';', ',', '\n']).map(str::trim).collect();
    for (i, p) in parts.iter().enumerate() {
        if let Some(l) = closest(p, list) {
            let rest: Vec<_> = parts.iter().enumerate().filter(|(k, _)| *k != i).map(|x| *x.1).collect();
            return (Some(l.clone()), rest.join(" "));
        }
    }
    let lower: String = normalize(text).into_iter().collect();
    let hit = list
        .iter()
        .filter_map(|l| {
            let n: String = normalize(l).into_iter().collect();
            let at = lower.find(&n)?;
            // Целое слово: «Склад» не ищем внутри «складской».
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            (edge(lower[..at].chars().last()) && edge(lower[at + n.len()..].chars().next())).then_some((n.len(), at, l))
        })
        .max_by_key(|x| x.0);
    let Some((len, at, l)) = hit else { return (None, text.into()) };
    let (a, b) = (lower[..at].chars().count(), lower[..at + len].chars().count());
    let rest = text.chars().enumerate().filter(|(i, _)| *i < a || *i >= b).map(|x| x.1).collect();
    (Some(l.clone()), rest)
}

/// Убирает даты и служебные слова, оставляя возможное название продукта.
fn name_part(text: &str, list: &[Stamp]) -> String {
    let lower: String = text.to_lowercase();
    if words(&lower).any(|w| SKIP.iter().any(|s| w.starts_with(s))) {
        return String::new();
    }
    let cut: String =
        text.chars().enumerate().map(|(i, c)| if list.iter().any(|s| i >= s.from && i < s.to) { ' ' } else { c }).collect();
    let is_noise = |w: &str| {
        let n = plain(w);
        n.is_empty()
            || looks_like_date(w)
            || NOISE_WORDS.contains(&n.as_str())
            || NOISE.iter().chain(&MADE).chain(&UNTIL).any(|s| n.starts_with(s))
            || (n.chars().count() == 1 && !n.chars().all(|c| c.is_ascii_digit()))
    };
    let mut parts: Vec<&str> = cut.split_whitespace().collect();
    // «Открытый сыр» и «сыр на гриле» должны уцелеть, поэтому шум снимаем только с краёв.
    while parts.first().is_some_and(|w| is_noise(w)) {
        parts.remove(0);
    }
    while parts.last().is_some_and(|w| is_noise(w)) {
        parts.pop();
    }
    let s = parts.join(" ");
    let s = s.trim_matches(|c: char| !c.is_alphanumeric() && !"«»\"()%".contains(c)).to_string();
    if s.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        String::new()
    } else {
        s
    }
}

pub fn tidy(name: &str, items: &[String]) -> String {
    if let Some(x) = closest(name, items) {
        return x.clone();
    }
    let caps = name.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
    let mut c = name.chars();
    let first = c.next().map(|f| f.to_uppercase().to_string()).unwrap_or_default();
    first + &if caps { c.as_str().to_lowercase() } else { c.as_str().to_string() }
}

// ---------- расположение ----------

/// Собирает куски текста, стоящие на одной высоте, в строки.
fn rows(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by(|a, b| (a.y + a.h / 2.0).total_cmp(&(b.y + b.h / 2.0)));
    let mut out: Vec<Vec<Line>> = vec![];
    for l in lines {
        let fits = |r: &Vec<Line>| {
            r.iter().any(|x| {
                let overlap = (x.y + x.h).min(l.y + l.h) - x.y.max(l.y);
                overlap >= 0.5 * x.h.min(l.h)
            })
        };
        match out.iter_mut().rev().take(3).find(|r| fits(r)) {
            Some(r) => r.push(l),
            None => out.push(vec![l]),
        }
    }
    out.into_iter()
        .map(|mut r| {
            r.sort_by(|a, b| a.x.total_cmp(&b.x));
            let (x, y) = (r[0].x, r.iter().fold(f32::MAX, |m, l| m.min(l.y)));
            Line {
                x,
                y,
                w: r.iter().fold(0f32, |m, l| m.max(l.x + l.w)) - x,
                h: r.iter().fold(0f32, |m, l| m.max(l.h)),
                text: r.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join("  "),
            }
        })
        .collect()
}

/// Делит снимок на наклейки: соседние строки одной наклейки стоят близко друг к другу.
fn blocks(lines: &[Line]) -> Vec<Vec<Line>> {
    let mut group: Vec<usize> = (0..lines.len()).collect();
    for i in 0..lines.len() {
        for j in 0..i {
            let (a, b) = (&lines[i], &lines[j]);
            let h = a.h.max(b.h);
            let gap_x = a.x.max(b.x) - (a.x + a.w).min(b.x + b.w);
            let gap_y = a.y.max(b.y) - (a.y + a.h).min(b.y + b.h);
            let near = (gap_x < 0.0 && gap_y < 1.3 * h) || (gap_y < 0.0 && gap_x < 2.0 * h);
            if near && group[i] != group[j] {
                let (from, to) = (group[i], group[j]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }
    let mut ids = group.clone();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|id| lines.iter().zip(&group).filter(|(_, g)| **g == id).map(|(l, _)| l.clone()).collect()).collect()
}

// ---------- разбор ----------

pub fn parse(lines: &[Line], k: &Known) -> Vec<Draft> {
    let lines: Vec<Line> = lines.iter().filter(|l| !l.text.trim().is_empty()).cloned().collect();
    let today = k.now.date();
    let all = rows(lines.clone());
    let named = |r: &&Line| {
        let s = stamps(&r.text, today);
        (s.iter().any(|x| x.role != Role::Made) || unread(&r.text, &s)) && !name_part(&r.text, &s).is_empty()
    };
    let mut out = if all.iter().filter(named).count() >= 2 {
        list(&all, k)
    } else {
        blocks(&lines).into_iter().filter_map(|b| label(&rows(b), k)).collect()
    };
    if out.is_empty() {
        // Блоки могли разорвать одну наклейку: пробуем весь снимок целиком.
        out.extend(label(&all, k));
    }
    let mut unique: Vec<Draft> = vec![];
    for d in out {
        if !unique.iter().any(|u| (&u.name, &u.location, &u.date, &u.time) == (&d.name, &d.location, &d.date, &d.time)) {
            unique.push(d);
        }
    }
    unique
}

pub fn draft(name: &str, location: Option<String>, at: NaiveDateTime, mut note: String, k: &Known) -> Draft {
    let mut say = |s: &str| {
        if !note.is_empty() {
            note += ", ";
        }
        note += s;
    };
    if name.is_empty() {
        say("не удалось прочитать название");
    }
    if at > k.now + Duration::days(730) {
        say("срок больше двух лет, проверьте год");
    } else if at < k.now {
        say("срок уже прошёл");
    }
    let mut c = note.chars();
    let note = c.next().map(|f| f.to_uppercase().to_string() + c.as_str()).unwrap_or_default();
    Draft {
        on: true,
        name: if name.is_empty() { String::new() } else { tidy(name, k.items) },
        location: location.unwrap_or_default(),
        date: at.format("%d.%m.%Y").to_string(),
        time: at.format("%H:%M").to_string(),
        note,
    }
}

/// Продукт виден, а срок нет: не теряем его молча, а просим дописать.
pub fn blank_draft(name: &str, location: Option<String>, k: &Known) -> Draft {
    Draft {
        on: true,
        name: if name.is_empty() { String::new() } else { tidy(name, k.items) },
        location: location.unwrap_or_default(),
        date: String::new(),
        time: String::new(),
        note: String::new(),
    }
}

/// Список: в строке продукт и срок, дата может стоять заголовком над строками.
fn list(all: &[Line], k: &Known) -> Vec<Draft> {
    let mut out: Vec<Draft> = vec![];
    let mut header = None;
    let mut fresh = false;
    for r in all {
        let s = stamps(&r.text, k.now.date());
        if s.is_empty() && !unread(&r.text, &s) {
            // Пояснение под продуктом: ищем в нём место хранения.
            if let (Some(d), true) = (out.last_mut(), fresh) {
                if d.location.is_empty() {
                    d.location = take_location(&r.text, k.locations).0.unwrap_or_default();
                }
            }
            fresh = false;
            continue;
        }
        let blank: String =
            r.text.chars().enumerate().map(|(i, c)| if s.iter().any(|x| i >= x.from && i < x.to) { ';' } else { c }).collect();
        let (location, rest) = take_location(&blank, k.locations);
        let name = name_part(&rest.replace(';', " "), &[]);
        if name.is_empty() {
            header = s.iter().find_map(|x| x.date).or(header);
            continue;
        }
        if let Some((at, note)) = deadline(&r.text, &s, header, k) {
            out.push(draft(&name, location, at, note, k));
        } else {
            out.push(blank_draft(&name, location, k));
        }
        fresh = true;
    }
    out
}

/// Наклейка: один продукт и один срок на блок.
fn label(rows: &[Line], k: &Known) -> Option<Draft> {
    let text = rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n");
    let found = stamps(&text, k.now.date());
    let when = deadline(&text, &found, None, k);
    if when.is_none() && !unread(&text, &found) {
        return None;
    }
    let mut location = None;
    let mut best: Option<(bool, f32, String)> = None;
    for r in rows {
        let (l, rest) = take_location(&r.text, k.locations);
        location = location.or(l);
        let name = name_part(&rest, &stamps(&rest, k.now.date()));
        let name = patterns().span.replace_all(&name, "").trim().to_string();
        if name.chars().filter(|c| c.is_alphabetic()).count() < 3 {
            continue;
        }
        // Известный продукт важнее, дальше самый крупный текст, при равенстве верхний.
        let known = closest(&name, k.items).is_some();
        if best.as_ref().is_none_or(|b| (known, r.h) > (b.0, b.1 * 1.15)) {
            best = Some((known, r.h, name));
        }
    }
    let name = best.map(|b| b.2).unwrap_or_default();
    Some(match when {
        Some((at, note)) => draft(&name, location, at, note, k),
        None => blank_draft(&name, location, k),
    })
}

/// Для списка черновиков: срок настолько старый, что в отчёты он уже не попадёт.
pub fn too_old(ms: i64) -> bool {
    ms < now_ms() - crate::core::KEEP_DAYS * DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rows: &[(&str, f32, f32, f32)]) -> Vec<Draft> {
        let items: Vec<String> = ["Сыр моцарелла", "Тесто", "Соус томатный", "Ветчина"].map(String::from).into();
        let locations: Vec<String> = ["Холодильник 1", "Холодильник 2", "Склад"].map(String::from).into();
        let lines: Vec<Line> = rows
            .iter()
            .map(|(t, x, y, h)| Line { text: t.to_string(), x: *x, y: *y, w: t.chars().count() as f32 * h * 0.5, h: *h })
            .collect();
        let now = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(15, 0, 0).unwrap();
        parse(&lines, &Known { items: &items, locations: &locations, default_time: clock(23, 0).unwrap(), now })
    }
    fn short(d: &[Draft]) -> Vec<String> {
        d.iter().map(|d| format!("{}|{}|{} {}", d.name, d.location, &d.date[..5], d.time)).collect()
    }

    #[test]
    fn label_uses_expiry_not_production() {
        let d = run(&[
            ("СЫР МОЦАРЕЛА", 10.0, 10.0, 40.0),
            ("Изготовлено: 23.12.26 10:00", 10.0, 60.0, 20.0),
            ("Годен до: 25.12.26 1O:0O", 10.0, 90.0, 20.0),
            ("Холодильник 1", 10.0, 120.0, 20.0),
            ("Ответственный Иванова", 10.0, 150.0, 20.0),
        ]);
        assert_eq!(short(&d), ["Сыр моцарелла|Холодильник 1|25.12 10:00"]);
        assert_eq!(d[0].note, "");
    }

    #[test]
    fn deadline_from_production_and_span() {
        let d = run(&[
            ("Тесто", 10.0, 10.0, 40.0),
            ("Приготовлено 23.12 14:00", 10.0, 60.0, 20.0),
            ("Срок годности 48 часов", 10.0, 90.0, 20.0),
        ]);
        assert_eq!(short(&d), ["Тесто||25.12 14:00"]);
        assert!(d[0].note.contains("посчитан"));
        let d =
            run(&[("Тесто", 0.0, 0.0, 30.0), ("Изготовлено 23.12 22:00", 0.0, 40.0, 20.0), ("годен до 06:00", 0.0, 70.0, 20.0)]);
        assert_eq!(short(&d), ["Тесто||24.12 06:00"]);
    }

    #[test]
    fn lost_separators() {
        let d = run(&[
            ("Сыр моцарелла", 10.0, 10.0, 40.0),
            ("Изготовлено: 23.12.26 02:19", 10.0, 60.0, 20.0),
            ("Годен до: 2512.26 0219", 10.0, 90.0, 20.0),
        ]);
        assert_eq!(short(&d), ["Сыр моцарелла||25.12 02:19"]);
        // Дата не разобралась совсем: об этом нужно сказать, а не подставить чужую молча.
        let d = run(&[
            ("Сыр моцарелла", 10.0, 10.0, 40.0),
            ("Изготовлено: 23.12.26 02:19", 10.0, 60.0, 20.0),
            ("Годен до: 2?.7912 04:19", 10.0, 90.0, 20.0),
        ]);
        assert!(d[0].note.contains("не прочиталась") && d[0].note.contains("дата изготовления"), "{}", d[0].note);
        let d = run(&[("Тесто  24.12 10:00", 0.0, 0.0, 20.0), ("Ветчина  99.99.99", 0.0, 40.0, 20.0)]);
        assert_eq!((d.len(), d[1].name.as_str(), d[1].ready()), (2, "Ветчина", false));
    }

    #[test]
    fn two_labels_side_by_side() {
        let d = run(&[
            ("Тесто", 10.0, 10.0, 30.0),
            ("Списать 24.12", 10.0, 50.0, 20.0),
            ("Песто", 500.0, 12.0, 30.0),
            ("до 26 декабря 18-30", 500.0, 52.0, 20.0),
        ]);
        assert_eq!(short(&d), ["Тесто||24.12 23:00", "Песто||26.12 18:30"]);
        assert_eq!(d[0].note, "На фото нет времени");
    }

    #[test]
    fn list_with_day_headers() {
        let d = run(&[
            ("Сроки годности", 48.0, 40.0, 40.0),
            ("на 23.12.2026 22:05", 800.0, 50.0, 26.0),
            ("24.12.2026, четверг", 48.0, 160.0, 28.0),
            ("08:00", 48.0, 230.0, 34.0),
            ("Соус томатный", 180.0, 222.0, 26.0),
            ("Холодильник 2 · открытая упаковка", 180.0, 262.0, 20.0),
            ("22:17", 48.0, 322.0, 34.0),
            ("Ветчина", 180.0, 314.0, 26.0),
            ("25.12.2026, пятница", 48.0, 420.0, 28.0),
            ("04:06", 48.0, 490.0, 34.0),
            ("Грибной крем-суп", 180.0, 482.0, 26.0),
        ]);
        assert_eq!(
            short(&d),
            ["Соус томатный|Холодильник 2|24.12 08:00", "Ветчина||24.12 22:17", "Грибной крем-суп||25.12 04:06"]
        );
    }

    #[test]
    fn numbers_that_are_not_dates() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        for s in ["1,5 кг", "артикул 482913.55", "0.25 л", "вес 1.10 кг", "ГОСТ 12345", "Холодильник 1"]
        {
            assert!(stamps(s, day).is_empty(), "{s}");
        }
        assert!(run(&[("Сыр моцарелла", 0.0, 0.0, 20.0), ("1,5 кг", 0.0, 30.0, 20.0)]).is_empty());
        assert_eq!(make_date(2, 1, None, day), NaiveDate::from_ymd_opt(2027, 1, 2), "январь после декабря");
        assert_eq!(parse_date("2.1.27", day), NaiveDate::from_ymd_opt(2027, 1, 2));
        let items = ["Холодильник 1".to_string()];
        assert_eq!(closest("Холодильник 3", &items), None);
    }
}
