//! Превращает сказанную фразу в черновики будильников.
//!
//! «Тесто, пекарский стол, завтра в два часа дня, потом сыр через двое суток» даёт два будильника.

use crate::photo::{blank_draft, closest, draft, make_date, parse_date, Draft, Known};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

#[derive(Clone, Debug)]
struct Word {
    /// Как сказано: нужно для названий вроде «Пицца четыре сыра».
    raw: String,
    /// Строчными, числительные цифрами.
    norm: String,
}

impl Word {
    fn num(&self) -> Option<u32> {
        if self.norm.len() <= 4 {
            self.norm.parse().ok()
        } else {
            None
        }
    }
    fn is(&self, list: &[&str]) -> bool {
        list.contains(&self.norm.as_str())
    }
    fn starts(&self, list: &[&str]) -> bool {
        list.iter().any(|s| self.norm.starts_with(s))
    }
}

// ---------- числительные ----------

fn numeral(w: &str) -> Option<u32> {
    const TABLE: [(u32, &[&str]); 29] = [
        (0, &["ноль", "ноля", "нуль"]),
        (1, &["один", "одна", "одно", "одну", "одного", "одном", "первый", "первого", "первое", "первом"]),
        (2, &["два", "две", "двух", "двое", "второй", "второго", "второе", "втором"]),
        (3, &["три", "трех", "трое", "третий", "третьего", "третье", "третьем"]),
        (4, &["четыре", "четырех", "четверо", "четвертый", "четвертого", "четвертое"]),
        (5, &["пять", "пяти", "пятый", "пятого", "пятое"]),
        (6, &["шесть", "шести", "шестой", "шестого", "шестое"]),
        (7, &["семь", "семи", "седьмой", "седьмого", "седьмое"]),
        (8, &["восемь", "восьми", "восьмой", "восьмого", "восьмое"]),
        (9, &["девять", "девяти", "девятый", "девятого", "девятое"]),
        (10, &["десять", "десяти", "десятый", "десятого", "десятое"]),
        (11, &["одиннадцать", "одиннадцати", "одиннадцатого", "одиннадцатое"]),
        (12, &["двенадцать", "двенадцати", "двенадцатого", "двенадцатое"]),
        (13, &["тринадцать", "тринадцати", "тринадцатого", "тринадцатое"]),
        (14, &["четырнадцать", "четырнадцати", "четырнадцатого", "четырнадцатое"]),
        (15, &["пятнадцать", "пятнадцати", "пятнадцатого", "пятнадцатое"]),
        (16, &["шестнадцать", "шестнадцати", "шестнадцатого", "шестнадцатое"]),
        (17, &["семнадцать", "семнадцати", "семнадцатого", "семнадцатое"]),
        (18, &["восемнадцать", "восемнадцати", "восемнадцатого", "восемнадцатое"]),
        (19, &["девятнадцать", "девятнадцати", "девятнадцатого", "девятнадцатое"]),
        (20, &["двадцать", "двадцати", "двадцатого", "двадцатое"]),
        (30, &["тридцать", "тридцати", "тридцатого", "тридцатое"]),
        (40, &["сорок", "сорока"]),
        (50, &["пятьдесят", "пятидесяти"]),
        (60, &["шестьдесят", "шестидесяти"]),
        (70, &["семьдесят", "семидесяти"]),
        (80, &["восемьдесят"]),
        (90, &["девяносто"]),
        (100, &["сто"]),
    ];
    TABLE.iter().find(|(_, forms)| forms.contains(&w)).map(|x| x.0)
}

fn split(text: &str) -> Vec<Word> {
    let mut out: Vec<Word> = vec![];
    let mut tens = false;
    for piece in text.split(|c: char| c.is_whitespace() || ",;!?«»\"()".contains(c)) {
        let raw = piece.trim_matches(|c: char| ".:-–—".contains(c));
        if raw.is_empty() {
            tens = false;
            continue;
        }
        let low = raw.to_lowercase().replace('ё', "е");
        // «14-00» говорят как время.
        let norm = match low.split_once('-') {
            Some((h, m)) if m.len() == 2 && h.parse::<u32>().is_ok_and(|h| h < 24) && m.parse::<u32>().is_ok_and(|m| m < 60) => {
                format!("{h}:{m}")
            }
            _ => low,
        };
        match numeral(&norm) {
            // «Двадцать пять» это одно число, «двадцать тридцать» два.
            Some(n @ 1..=9) if tens => {
                let last = out.last_mut().unwrap();
                last.norm = (last.num().unwrap_or(0) + n).to_string();
                last.raw = format!("{} {raw}", last.raw);
                tens = false;
            }
            Some(n) => {
                tens = (20..=100).contains(&n);
                out.push(Word { raw: raw.into(), norm: n.to_string() });
            }
            None => {
                tens = false;
                out.push(Word { raw: raw.into(), norm });
            }
        }
    }
    out
}

// ---------- время ----------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Morning,
    Day,
    Evening,
    Night,
}

#[derive(Clone, Copy, Debug)]
enum Piece {
    /// Прошло столько минут от сейчас. Второе поле: названо в днях, время можно уточнить отдельно.
    After(i64, bool),
    Date(NaiveDate),
    Weekday(u32),
    Clock {
        h: u32,
        m: u32,
        sure: bool,
    },
    Part(Part),
}

fn part_of(w: &Word) -> Option<Part> {
    Some(match w.norm.as_str() {
        "утра" | "утром" | "утро" => Part::Morning,
        "дня" | "днем" => Part::Day,
        "вечера" | "вечером" | "вечер" => Part::Evening,
        "ночи" | "ночью" => Part::Night,
        _ => return None,
    })
}

/// Сколько минут в единице и считается ли она днями.
fn unit(w: &Word) -> Option<(i64, bool)> {
    if w.is(&["ч"]) || w.starts(&["час"]) {
        Some((60, false))
    } else if w.is(&["мин"]) || w.starts(&["минут"]) {
        Some((1, false))
    } else if w.is(&["день", "дня", "дней", "дн"]) || w.starts(&["сутк", "суто"]) {
        Some((1440, true))
    } else if w.starts(&["недел"]) {
        Some((7 * 1440, true))
    } else {
        None
    }
}

const MONTHS: [&str; 12] =
    ["январ", "феврал", "март", "апрел", "ма", "июн", "июл", "август", "сентябр", "октябр", "ноябр", "декабр"];

fn month(w: &Word) -> Option<u32> {
    MONTHS.iter().position(|m| if *m == "ма" { w.is(&["мая", "май"]) } else { w.norm.starts_with(m) }).map(|i| i as u32 + 1)
}

fn clock_token(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once([':', '.'])?;
    let (h, m): (u32, u32) = (h.parse().ok()?, (m.len() == 2).then(|| m.parse().ok())??);
    (h < 24 && m < 60).then_some((h, m))
}

/// Читает длительность: «2 часа 30 минут», «полтора часа», «2 с половиной часа», «неделю».
fn span(w: &[Word], bare: bool) -> Option<(usize, i64, bool)> {
    let at = |i: usize| w.get(i);
    let first = at(0)?;
    if first.is(&["полчаса"]) {
        return Some((1, 30, false));
    }
    if first.is(&["полтора", "полторы"]) {
        let (u, days) = unit(at(1)?)?;
        return Some((2, u * 3 / 2, days));
    }
    let (mut i, n, half) = match first.num() {
        Some(n) if at(1).is_some_and(|x| x.is(&["с"])) && at(2).is_some_and(|x| x.is(&["половиной"])) => {
            (3, n as i64, true)
        }
        Some(n) => (1, n as i64, false),
        None if bare => (0, 1, false),
        None => return None,
    };
    let (u, days) = unit(at(i)?)?;
    i += 1;
    let mut total = n * u + if half { u / 2 } else { 0 };
    // «и» внутри: «2 часа и 15 минут»
    let and = usize::from(at(i).is_some_and(|x| x.is(&["и"])));
    if let (Some(n), Some((u2, _))) = (at(i + and).and_then(Word::num), at(i + and + 1).and_then(unit)) {
        if u2 < u {
            total += n as i64 * u2;
            i += and + 2;
        }
    }
    Some((i, total, days))
}

/// Пробует прочитать время с начала `w`. Возвращает, сколько слов занято.
fn piece(w: &[Word], today: NaiveDate, dated: bool) -> Option<(usize, Piece)> {
    let first = w.first()?;
    if first.is(&["через"]) {
        let (n, t, days) = span(&w[1..], true)?;
        return Some((n + 1, Piece::After(t, days)));
    }
    for (i, names) in
        [["сегодня", "сегодняшнего"], ["завтра", "завтрашнего"], ["послезавтра", "послезавтрашнего"]].iter().enumerate()
    {
        if first.is(names) {
            return Some((1, Piece::Date(today + Duration::days(i as i64))));
        }
    }
    for (i, d) in ["понедельник", "вторник", "сред", "четверг", "пятниц", "суббот", "воскресень"].iter().enumerate()
    {
        if first.norm.starts_with(d) && (*d != "сред" || first.is(&["среда", "среду", "среды", "среде"]))
        {
            return Some((1, Piece::Weekday(i as u32)));
        }
    }
    if first.is(&["полдень", "полудня"]) {
        return Some((1, Piece::Clock { h: 12, m: 0, sure: true }));
    }
    if first.is(&["полночь", "полуночи"]) {
        return Some((1, Piece::Clock { h: 0, m: 0, sure: true }));
    }
    if first.is(&["половине", "половина", "пол"]) {
        let h = w.get(1)?.num().filter(|h| (1..=12).contains(h))?;
        return Some((2, Piece::Clock { h: h - 1, m: 30, sure: false }));
    }
    if let Some(p) = part_of(first) {
        return Some((1, Piece::Part(p)));
    }
    // «25.12» и «14:00». Точка бывает и в дате, и во времени: сначала пробуем дату.
    if first.norm.contains('.') && first.norm.chars().all(|c| c.is_ascii_digit() || c == '.') {
        if let Some(d) = parse_date(&first.norm, today) {
            return Some((1, Piece::Date(d)));
        }
    }
    if let Some((h, m)) = clock_token(&first.norm) {
        return Some((1, Piece::Clock { h, m, sure: false }));
    }

    let n = first.num()?;
    let next = w.get(1);
    if let Some(mo) = next.and_then(month) {
        let year = w.get(2).and_then(Word::num).filter(|y| (2020..2100).contains(y));
        let tail = year.is_some() as usize + usize::from(year.is_some() && w.get(3).is_some_and(|x| x.starts(&["год"])));
        return Some((2 + tail, Piece::Date(make_date(n, mo, year.map(|y| y as i32), today)?)));
    }
    if next.is_some_and(|x| x.starts(&["числ"])) {
        // «Пятого числа»: в этом месяце или в следующем.
        let d = (0..62).map(|i| today + Duration::days(i)).find(|d| d.day() == n)?;
        return Some((2, Piece::Date(d)));
    }
    // «14 часов» это время, а «48 часов» срок. «Часов» до 24 с предлогом или датой тоже время.
    if next.is_some_and(|x| x.is(&["ч"]) || x.starts(&["час"])) && n < 24 && (dated || n > 0) {
        let min = w.get(2).and_then(Word::num).filter(|m| *m < 60 && w.get(3).is_some_and(|x| x.starts(&["мин"])));
        let len = 2 + if min.is_some() { 2 } else { 0 };
        return Some((len, Piece::Clock { h: n, m: min.unwrap_or(0), sure: false }));
    }
    if let Some((len, t, days)) = span(w, false) {
        // «2 дня» после предлога «в» это время суток, сюда оно не попадает: см. `clock`.
        return Some((len, Piece::After(t, days)));
    }
    None
}

/// Час после предлога: «в 14», «до 18 30», «к 9 утра», «в 20 ноль ноль».
fn clock(w: &[Word]) -> Option<(usize, Piece)> {
    let h = w.first()?.num().filter(|h| *h < 24)?;
    if w.get(1).is_some_and(|x| month(x).is_some() || x.starts(&["числ"])) {
        return None;
    }
    let (a, b) = (w.get(1).and_then(Word::num), w.get(2).and_then(Word::num));
    Some(match (a, b) {
        (Some(0), Some(m)) if m < 10 => (3, Piece::Clock { h, m, sure: false }),
        (Some(m), _) if (10..60).contains(&m) || (m == 0 && w[1].norm.len() == 2) => (2, Piece::Clock { h, m, sure: false }),
        _ if w.get(1).is_some_and(|x| x.starts(&["час"])) => return None,
        _ => (1, Piece::Clock { h, m: 0, sure: false }),
    })
}

const BEFORE_TIME: [&str; 5] = ["в", "во", "до", "к", "на"];
/// Слова вокруг названия, которые к нему не относятся.
const FILLERS: [&str; 53] = [
    "ровно",
    "примерно",
    "где-то",
    "в",
    "во",
    "до",
    "к",
    "ко",
    "на",
    "и",
    "с",
    "а",
    "по",
    "от",
    "это",
    "ну",
    "так",
    "еще",
    "также",
    "потом",
    "затем",
    "дальше",
    "следующий",
    "следующая",
    "следующее",
    "через",
    "поставь",
    "поставить",
    "создай",
    "создать",
    "добавь",
    "добавить",
    "сделай",
    "запиши",
    "будильник",
    "напомни",
    "напомнить",
    "мне",
    "про",
    "о",
    "списать",
    "спиши",
    "списание",
    "срок",
    "сроком",
    "годности",
    "годен",
    "годна",
    "истекает",
    "пожалуйста",
    "лежит",
    "хранить",
    "хранится",
];

fn trim<'a>(mut w: &'a [Word]) -> &'a [Word] {
    while w.first().is_some_and(|x| x.is(&FILLERS)) {
        w = &w[1..];
    }
    while w.last().is_some_and(|x| x.is(&FILLERS)) {
        w = &w[..w.len() - 1];
    }
    w
}
fn raw(w: &[Word]) -> String {
    w.iter().map(|x| x.raw.as_str()).collect::<Vec<_>>().join(" ")
}
fn norm(w: &[Word]) -> String {
    w.iter().map(|x| x.norm.as_str()).collect::<Vec<_>>().join(" ")
}

/// Время, собранное из кусков фразы.
#[derive(Default, Clone, Debug)]
struct When {
    after: Option<(i64, bool)>,
    date: Option<NaiveDate>,
    weekday: Option<u32>,
    clock: Option<(u32, u32, bool)>,
    part: Option<Part>,
}

impl When {
    fn is_empty(&self) -> bool {
        self.after.is_none() && self.date.is_none() && self.weekday.is_none() && self.clock.is_none() && self.part.is_none()
    }
    fn dated(&self) -> bool {
        self.date.is_some() || self.weekday.is_some()
    }
    /// Второй срок подряд относится уже к другому продукту.
    fn accepts(&self, p: &Piece) -> bool {
        match p {
            Piece::After(..) => self.is_empty(),
            Piece::Date(_) | Piece::Weekday(_) => !self.dated() && self.after.is_none(),
            Piece::Clock { .. } => self.clock.is_none() && self.after.is_none_or(|a| a.1),
            Piece::Part(_) => self.part.is_none(),
        }
    }
    fn add(&mut self, p: Piece) {
        match p {
            Piece::After(t, d) => self.after = Some((t, d)),
            Piece::Date(d) => self.date = Some(d),
            Piece::Weekday(d) => self.weekday = Some(d),
            Piece::Clock { h, m, sure } => self.clock = Some((h, m, sure)),
            Piece::Part(p) => self.part = Some(p),
        }
    }

    fn resolve(&self, k: &Known) -> Option<(NaiveDateTime, String)> {
        let now = k.now.with_second(0).unwrap_or(k.now);
        let today = now.date();
        let mut note = "";
        let hour = |h: u32, part: Part| match part {
            Part::Day | Part::Evening if h < 12 => h + 12,
            Part::Night if h == 12 => 0,
            Part::Night if (9..12).contains(&h) => h + 12,
            Part::Morning if h == 12 => 0,
            _ => h,
        };
        let time = |h, m| NaiveTime::from_hms_opt(h, m, 0);
        if let Some((t, days)) = self.after {
            let at = now + Duration::minutes(t);
            return Some(match self.clock.filter(|_| days) {
                Some((h, m, _)) => (at.date().and_time(time(self.part.map_or(h, |p| hour(h, p)), m)?), String::new()),
                None => (at, String::new()),
            });
        }
        let t = match (self.clock, self.part) {
            (Some((h, m, _)), Some(p)) => Some(time(hour(h, p), m)?),
            (Some((h, m, sure)), None) => {
                let t = time(h, m)?;
                // «В пять» без уточнения: сегодня берём ближайшее, в другой день верим сказанному и просим проверить.
                let unsure = !sure && (1..12).contains(&h);
                let early = !self.dated() || self.date == Some(today);
                if unsure && early && today.and_time(t) <= now && today.and_time(time(h + 12, m)?) > now {
                    note = "понято как вечер, проверьте время";
                    time(h + 12, m)
                } else {
                    if unsure && h < 8 {
                        note = "утро или вечер? Проверьте время";
                    }
                    Some(t)
                }
            }
            (None, Some(p)) => {
                note = "точное время не названо";
                time(
                    match p {
                        Part::Morning => 9,
                        Part::Day => 13,
                        Part::Evening => 18,
                        Part::Night => 0,
                    },
                    0,
                )
            }
            (None, None) => None,
        };
        let midnight = t.is_some_and(|t| t.hour() == 0 && self.clock.is_some_and(|c| c.2));
        let t = t.unwrap_or_else(|| {
            note = "время не названо";
            k.default_time
        });
        let date = if let Some(d) = self.date {
            d
        } else if let Some(wd) = self.weekday {
            let d = today + Duration::days((wd as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7));
            if d.and_time(t) > now {
                d
            } else {
                d + Duration::days(7)
            }
        } else if today.and_time(t) > now {
            today
        } else {
            today + Duration::days(1)
        };
        // «Завтра в полночь»: конец завтрашнего дня, а не его начало.
        let date = if midnight && self.dated() { date + Duration::days(1) } else { date };
        Some((date.and_time(t), note.into()))
    }
}

enum Part2 {
    Text(Vec<Word>),
    Time(When),
}

/// Делит фразу на куски «название» и «срок».
fn segments(w: &[Word], today: NaiveDate) -> Vec<Part2> {
    let mut out: Vec<Part2> = vec![];
    let mut text: Vec<Word> = vec![];
    let mut i = 0;
    while i < w.len() {
        let dated =
            text.iter().all(|x| x.is(&FILLERS)) && matches!(out.last(), Some(Part2::Time(t)) if t.dated() || t.after.is_some());
        let prep = w[i].is(&BEFORE_TIME);
        // «Срок 12 часов» и «на 12 часов» это длительность, а не полдень.
        let length = |w: &[Word]| span(w, false).map(|(n, t, d)| (n, Piece::After(t, d)));
        let term = i > 0 && w[i - 1].is(&["срок", "сроком", "годности", "хранить", "хранится"]);
        let hit = if prep {
            // «В 2 дня» это время, а не срок в два дня. «На 2 дня» наоборот.
            let c = if w[i].is(&["на"]) { length(&w[i + 1..]) } else { clock(&w[i + 1..]) };
            c.or_else(|| piece(&w[i + 1..], today, true)).map(|(n, p)| (n + 1, p))
        } else if let Some(x) = length(&w[i..]).filter(|_| term) {
            Some(x)
        } else {
            piece(&w[i..], today, dated).or_else(|| if dated { clock(&w[i..]) } else { None })
        };
        let Some((n, p)) = hit else {
            text.push(w[i].clone());
            i += 1;
            continue;
        };
        i += n;
        let gap = trim(&text).is_empty() && !text.iter().any(|x| x.is(&["потом", "затем", "дальше"]));
        match out.last_mut() {
            Some(Part2::Time(t)) if gap && t.accepts(&p) => {
                t.add(p);
                text.clear();
            }
            _ => {
                if !trim(&text).is_empty() {
                    out.push(Part2::Text(std::mem::take(&mut text)));
                }
                text.clear();
                let mut t = When::default();
                t.add(p);
                out.push(Part2::Time(t));
            }
        }
    }
    if !trim(&text).is_empty() {
        out.push(Part2::Text(text));
    }
    out
}

/// Ищет место хранения в любом падеже: «на пекарском столе», «в холодильнике один».
fn take_place(w: &[Word], k: &Known) -> Option<(usize, usize, String)> {
    let mut best: Option<(usize, usize, String)> = None;
    for from in 0..w.len() {
        for len in 1..=4.min(w.len() - from) {
            let part = &w[from..from + len];
            // Предлог в начале уже обрезан, внутри места он не встречается.
            if part[0].is(&FILLERS) || part[len - 1].is(&FILLERS) {
                continue;
            }
            if let Some(l) = closest(&norm(part), k.locations) {
                // Продукт с похожим названием важнее.
                if closest(&raw(part), k.items).is_none() && best.as_ref().is_none_or(|b| len > b.1) {
                    best = Some((from, len, l.clone()));
                }
            }
        }
    }
    best
}

/// Продукты из куска текста: «тесто и сыр» это два, если оба известны.
fn names(w: &[Word], k: &Known) -> Vec<String> {
    let w = trim(w);
    if w.is_empty() {
        return vec![];
    }
    let whole = raw(w);
    if closest(&whole, k.items).is_none() {
        let parts: Vec<&[Word]> =
            w.split(|x| x.is(&["и", "потом", "затем", "еще", "также"])).map(trim).filter(|p| !p.is_empty()).collect();
        if parts.len() > 1 && parts.iter().all(|p| closest(&raw(p), k.items).is_some()) {
            return parts.iter().map(|p| raw(p)).collect();
        }
    }
    vec![whole]
}

pub fn parse(phrase: &str, k: &Known) -> Vec<Draft> {
    let parts = segments(&split(phrase), k.now.date());
    // «Завтра в 14:00 тесто»: срок назван раньше продукта.
    let time_first = matches!(parts.first(), Some(Part2::Time(_)));
    struct Item {
        names: Vec<String>,
        place: Option<String>,
        when: Option<When>,
    }
    let mut items: Vec<Item> = vec![];
    let mut pending: Option<When> = None;
    for p in parts {
        match p {
            Part2::Text(w) => {
                let mut place = None;
                let mut rest = w.clone();
                if let Some((from, len, l)) = take_place(&w, k) {
                    // Место сразу после срока относится к уже названному продукту.
                    let leading = trim(&w[..from]).is_empty();
                    rest.drain(from..from + len);
                    match items.last_mut() {
                        Some(x) if leading && !time_first && x.place.is_none() && x.when.is_some() => x.place = Some(l),
                        _ => place = Some(l),
                    }
                }
                let names = names(&rest, k);
                if names.is_empty() {
                    if let (Some(l), Some(x)) = (place, items.last_mut()) {
                        x.place.get_or_insert(l);
                    }
                    continue;
                }
                items.push(Item { names, place, when: if time_first { pending.take() } else { None } });
            }
            Part2::Time(t) => match items.last_mut() {
                Some(x) if !time_first && x.when.is_none() => x.when = Some(t),
                _ => pending = Some(t),
            },
        }
    }
    if items.is_empty() {
        // Назван только срок: продукт допишут руками.
        return pending.and_then(|t| t.resolve(k)).map(|(at, note)| vec![draft("", None, at, note, k)]).unwrap_or_default();
    }
    items
        .iter()
        .flat_map(|x| {
            let when = x.when.as_ref().and_then(|t| t.resolve(k));
            x.names.iter().map(move |n| match &when {
                Some((at, note)) => draft(n, x.place.clone(), *at, note.clone(), k),
                None => blank_draft(n, x.place.clone(), k),
            })
        })
        .collect()
}

/// Распознаватель предлагает несколько вариантов фразы. Берём тот, который понятнее.
pub fn best(phrases: &[String], k: &Known) -> (String, Vec<Draft>) {
    let score = |d: &[Draft]| -> i32 {
        d.iter().map(|x| 2 * x.ready() as i32 + k.items.contains(&x.name) as i32 + !x.location.is_empty() as i32).sum()
    };
    let mut out: Option<(i32, String, Vec<Draft>)> = None;
    for p in phrases {
        let d = parse(p, k);
        let s = score(&d);
        // При равенстве остаётся первый вариант: распознаватель уверен в нём больше.
        if out.as_ref().is_none_or(|b| s > b.0) {
            out = Some((s, p.clone(), d));
        }
    }
    out.map(|x| (x.1, x.2)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Среда, 23 декабря 2026, 15:00.
    fn say(phrase: &str) -> Vec<String> {
        let list = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let items = list(&["Сыр моцарелла", "Тесто", "Соус томатный", "Ветчина", "Курица", "Бекон", "Пицца Пепперони"]);
        let locations = list(&["Холодильник 1", "Холодильник 2", "Саладетта", "Морозильник", "Склад", "Пекарский стол"]);
        let now = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(15, 0, 0).unwrap();
        let k = Known { items: &items, locations: &locations, default_time: NaiveTime::from_hms_opt(23, 0, 0).unwrap(), now };
        parse(phrase, &k)
            .iter()
            .map(|d| format!("{}|{}|{} {}", d.name, d.location, d.date.get(..5).unwrap_or("-"), d.time))
            .collect()
    }

    #[track_caller]
    fn check(phrase: &str, expected: &[&str]) {
        assert_eq!(say(phrase), expected, "«{phrase}»");
    }

    #[test]
    fn one_product() {
        check("тесто пекарский стол завтра в 14:00", &["Тесто|Пекарский стол|24.12 14:00"]);
        check("Тесто на пекарском столе, завтра в два часа дня", &["Тесто|Пекарский стол|24.12 14:00"]);
        check("сыр моцареллу в холодильнике один до послезавтра 10 утра", &["Сыр моцарелла|Холодильник 1|25.12 10:00"]);
        check("завтра в 14:00 тесто на складе", &["Тесто|Склад|24.12 14:00"]);
        check("поставь будильник на курицу через двое суток", &["Курица||25.12 15:00"]);
        check("ветчина 25 декабря в восемнадцать тридцать саладетта", &["Ветчина|Саладетта|25.12 18:30"]);
        check("пицца четыре сыра сегодня в двадцать ноль ноль", &["Пицца четыре сыра||23.12 20:00"]);
        check("грибной крем-суп завтра в 9 утра", &["Грибной крем-суп||24.12 09:00"]);
    }

    #[test]
    fn durations_and_clock() {
        for (s, t) in [
            ("через 48 часов", "25.12 15:00"),
            ("48 часов", "25.12 15:00"),
            ("на 2 дня", "25.12 15:00"),
            ("через 2 дня в 10:00", "25.12 10:00"),
            ("через сутки", "24.12 15:00"),
            ("через неделю", "30.12 15:00"),
            ("через час", "23.12 16:00"),
            ("через полчаса", "23.12 15:30"),
            ("через полтора часа", "23.12 16:30"),
            ("через 2 часа 15 минут", "23.12 17:15"),
            ("через два с половиной часа", "23.12 17:30"),
            ("в 2 дня", "24.12 14:00"),
            ("до 18-30", "23.12 18:30"),
            ("в 5", "23.12 17:00"),
            ("в половине шестого вечера", "23.12 17:30"),
            ("в пятницу в 12", "25.12 12:00"),
            ("в среду в 10:00", "30.12 10:00"),
            ("завтра вечером в 8", "24.12 20:00"),
            ("завтра вечером", "24.12 18:00"),
            ("завтра", "24.12 23:00"),
            ("25.12 в 7 часов утра", "25.12 07:00"),
            ("пятого января в полдень", "05.01 12:00"),
            ("сегодня в полночь", "24.12 00:00"),
            ("завтра в 14 часов 20 минут", "24.12 14:20"),
            ("завтра 14 00", "24.12 14:00"),
            ("в двадцать один пятнадцать", "23.12 21:15"),
        ] {
            check(&format!("ветчина {s}"), &[&format!("Ветчина||{t}")]);
        }
    }

    #[test]
    fn several_products() {
        check(
            "тесто завтра в 14:00 потом сыр моцарелла в холодильнике два через 48 часов и ветчина послезавтра в 9 утра",
            &["Тесто||24.12 14:00", "Сыр моцарелла|Холодильник 2|25.12 15:00", "Ветчина||25.12 09:00"],
        );
        check("тесто и ветчина завтра в 12:00", &["Тесто||24.12 12:00", "Ветчина||24.12 12:00"]);
        check("завтра в 14:00 тесто, послезавтра в 10:00 бекон", &["Тесто||24.12 14:00", "Бекон||25.12 10:00"]);
        check("тесто завтра бекон послезавтра", &["Тесто||24.12 23:00", "Бекон||25.12 23:00"]);
    }

    #[test]
    fn incomplete_phrases() {
        check("тесто пекарский стол", &["Тесто|Пекарский стол|- "]);
        check("завтра в 14:00", &["||24.12 14:00"]);
        check("", &[]);
        check("ну это потом", &[]);
        check("в через на до", &[]);
        check("добавь тесто срок", &["Тесто||- "]);
    }

    #[test]
    fn kitchen_wording() {
        check("добавь сыр моцареллу, холодильник один, срок 12 часов", &["Сыр моцарелла|Холодильник 1|24.12 03:00"]);
        check("ветчина срок годности до завтра 14:00", &["Ветчина||24.12 14:00"]);
        check("бекон на 3 часа", &["Бекон||23.12 18:00"]);
        check("холодильник 2 курица через 3 дня", &["Курица|Холодильник 2|26.12 15:00"]);
        check("через 3 дня курица в морозильнике", &["Курица|Морозильник|26.12 15:00"]);
        check("тесто завтра на складе бекон послезавтра на складе", &["Тесто|Склад|24.12 23:00", "Бекон|Склад|25.12 23:00"]);
        check("соус томатный ровно в 20:30", &["Соус томатный||23.12 20:30"]);
    }

    /// Любой набор слов не должен ронять программу.
    #[test]
    fn random_words_do_not_panic() {
        let words = [
            "в",
            "на",
            "до",
            "через",
            "двадцать",
            "пять",
            "ноль",
            "0",
            "00",
            "31",
            "99",
            "февраля",
            "2027",
            "года",
            "числа",
            "часов",
            "дня",
            "вечера",
            "ночи",
            "половине",
            "полтора",
            "сутки",
            "среду",
            "завтра",
            "тесто",
            "холодильник",
            "один",
            "и",
            "потом",
            "срок",
            "24:00",
            "7:5",
            "29.02",
            "31.13",
            "🍕",
            "ё",
            "-",
            "сто",
            "минут",
            "полночь",
            "12",
            "полчаса",
            "с",
            "половиной",
            "недели",
        ];
        let mut seed = 7u64;
        for _ in 0..5_000 {
            let mut phrase = String::new();
            for _ in 0..9 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                phrase += words[(seed >> 33) as usize % words.len()];
                phrase.push(' ');
            }
            say(&phrase);
        }
    }

    #[test]
    fn picks_the_clearest_variant() {
        let items = vec!["Тесто".to_string()];
        let k = Known {
            items: &items,
            locations: &[],
            default_time: NaiveTime::default(),
            now: NaiveDate::from_ymd_opt(2026, 12, 23).unwrap().and_hms_opt(15, 0, 0).unwrap(),
        };
        let (p, d) = best(&["тест завтра в 14:00".into(), "тесто завтра в 14:00".into()], &k);
        assert_eq!((p.as_str(), d[0].name.as_str()), ("тесто завтра в 14:00", "Тесто"));
    }
}
