//! Мост между Android и общей логикой на Rust: на входе и на выходе JSON.

// Файлы общие с программой для Windows, поэтому часть функций здесь не нужна.
#[allow(dead_code)]
#[path = "../../../src/chime.rs"]
mod chime;
#[allow(dead_code)]
#[path = "../../../src/core.rs"]
mod core;
#[allow(dead_code)]
#[path = "../../../src/photo.rs"]
mod photo;
#[path = "../../../src/picture.rs"]
mod picture;
mod speech;
#[allow(dead_code)]
#[path = "../../../src/sync.rs"]
mod sync;

mod ui {
    /// Шрифты для картинки со списком.
    pub const FONTS: [(&str, &[u8]); 3] = [
        ("fira", include_bytes!("../../../assets/fonts/FiraSans-Regular.ttf")),
        ("bold", include_bytes!("../../../assets/fonts/FiraSans-Medium.ttf")),
        ("label", include_bytes!("../../../assets/fonts/FiraSansCondensed-SemiBold.ttf")),
    ];
}

use crate::core::*;
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

struct State {
    dir: PathBuf,
    data: Data,
}

/// Связь с главным компьютером. Хранится отдельно от данных: ключ не должен попасть в экспорт и резервную копию.
#[derive(Default)]
struct Wire {
    file: PathBuf,
    link: Option<sync::Link>,
    /// Последний удачный обмен и текущая ошибка.
    seen: i64,
    error: Option<String>,
}

static WIRE: Mutex<Option<Wire>> = Mutex::new(None);
/// Обмены идут по одному. Список на время обмена не блокируется.
static BUSY: Mutex<()> = Mutex::new(());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Wire {
    fn open(dir: &Path) -> Self {
        let file = dir.join("sync.json");
        let link = fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok());
        Self { file, link, seen: 0, error: None }
    }
    fn set(&mut self, link: Option<sync::Link>) {
        match &link {
            Some(l) => drop(serde_json::to_vec(l).map(|t| fs::write(&self.file, t))),
            None => drop(fs::remove_file(&self.file)),
        }
        self.link = link;
    }
}

fn sync_status(now: i64) -> Value {
    let guard = lock(&WIRE);
    let Some(w) = guard.as_ref().filter(|w| w.link.is_some()) else { return json!({ "on": false, "lost": false }) };
    json!({
        "on": true,
        "error": w.error,
        "seen": if w.seen > 0 { json!(fmt_dt(w.seen, now)) } else { Value::Null },
        // Короткие обрывы не показываем.
        "lost": w.error.is_some() && now - w.seen > MIN,
    })
}

/// Один обмен с главным компьютером. `code` передают при первом подключении.
fn sync_run(v: &Value) -> Res {
    let _one = lock(&BUSY);
    let code = text(v, "code");
    let joining = !code.is_empty();
    let mut link = if joining {
        sync::Link::parse(code).ok_or("Это не код подключения. Он показан на компьютере: Настройки > Общий список")?
    } else {
        match lock(&WIRE).as_ref().and_then(|w| w.link.clone()) {
            Some(l) => l,
            None => return Ok(json!({ "changed": false })),
        }
    };
    let before = link.clone();
    let mine = {
        let mut guard = lock(&STATE);
        let d = &mut guard.as_mut().ok_or("данные не загружены")?.data;
        if joining {
            d.joining()
        } else {
            d.snapshot()
        }
    };
    let result = sync::exchange(&mut link, text(v, "device"), &mine);

    let mut guard = lock(&WIRE);
    let w = guard.as_mut().ok_or("данные не загружены")?;
    // Пока шёл обмен, связь могли отключить: тогда полученное не принимаем.
    if !joining && w.link.as_ref().is_none_or(|l| l.key != before.key) {
        return Ok(json!({ "changed": false }));
    }
    let now = now_ms();
    let other = match result {
        Ok(d) => d,
        Err(e) => {
            if !joining {
                w.error = Some(e.text().into());
            }
            return Err(e.text().into());
        }
    };
    (w.seen, w.error) = (now, None);
    if joining || link != before {
        w.set(Some(link));
    }
    drop(guard);
    let mut guard = lock(&STATE);
    let s = guard.as_mut().ok_or("данные не загружены")?;
    let changed = s.data.absorb(other, true, now);
    if changed {
        s.save()?;
    }
    Ok(json!({ "changed": changed }))
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

type Res = Result<Value, String>;

impl State {
    fn open(dir: PathBuf) -> Self {
        let file = dir.join("data.json");
        let data = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                // Повреждённый файл сохраняем: его ещё можно восстановить.
                let _ = fs::rename(&file, dir.join("data.broken.json"));
                Data::default()
            }),
            Err(_) => Data::default(),
        };
        let mut s = Self { dir, data };
        if s.data.cleanup(now_ms()) {
            let _ = s.save();
        }
        s
    }

    fn save(&self) -> Result<(), String> {
        let tmp = self.dir.join("data.json.tmp");
        write(&tmp, &self.data)
            .and_then(|_| fs::rename(&tmp, self.dir.join("data.json")))
            .map_err(|e| format!("Не удалось сохранить данные: {e}"))
    }
}

fn write(path: &Path, data: &Data) -> io::Result<()> {
    use io::Write;
    let mut f = fs::File::create(path)?;
    f.write_all(&serde_json::to_vec_pretty(data)?)?;
    f.sync_all()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}
fn number(v: &Value, key: &str) -> Result<i64, String> {
    v[key].as_i64().ok_or_else(|| format!("нет поля {key}"))
}

fn row(a: &Alarm, now: i64, advance: i64) -> Value {
    let left = a.alarm_at - now;
    let day = local(a.alarm_at).date_naive();
    json!({
        "id": a.id,
        "name": a.name,
        "meta": details(a, now),
        "time": hm(a.alarm_at),
        "day": format!("{} {}", weekday(day), day.format("%d.%m")),
        "left": if left <= 0 { capital(&fmt_left(left)) } else { fmt_left(left) },
        "state": if left <= 0 { "expired" } else if left <= advance { "soon" } else { "plain" },
        "expiry": fmt_dt(a.expiry, now),
    })
}

/// Всё, что нужно показать на экране.
fn view(d: &Data, query: &str, now: i64) -> Value {
    let advance = d.settings.advance_min * MIN;
    let q = query.to_lowercase();
    let found: Vec<Alarm> = d
        .active()
        .into_iter()
        .filter(|a| q.is_empty() || format!("{} {} {}", a.name, a.location, a.comment).to_lowercase().contains(&q))
        .collect();
    let (expired, waiting): (Vec<_>, Vec<_>) = found.into_iter().partition(|a| a.is_expired(now));
    let day = |a: &Alarm| local(a.alarm_at).date_naive();
    let days: Vec<Value> = waiting
        .chunk_by(|a, b| day(a) == day(b))
        .map(|g| json!({ "title": day_title(day(&g[0])), "rows": g.iter().map(|a| row(a, now, advance)).collect::<Vec<_>>() }))
        .collect();
    let mut popular: Vec<_> = d.usage.iter().collect();
    popular.sort_by_key(|(_, u)| std::cmp::Reverse(u.n));
    json!({
        "expired": expired.iter().map(|a| row(a, now, advance)).collect::<Vec<_>>(),
        "expiredTotal": d.alarms.iter().filter(|a| a.is_expired(now)).count(),
        "active": d.alarms.iter().filter(|a| a.is_active()).count(),
        "days": days,
        "sync": sync_status(now),
        "settings": d.settings,
        "items": d.items,
        "locations": d.locations,
        "popular": popular.iter().take(10).map(|(n, u)| json!({ "name": n, "loc": u.loc })).collect::<Vec<_>>(),
        "sounds": chime::SOUNDS.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
    })
}

/// Когда разбудить программу в следующий раз.
fn next_wake(d: &Data, now: i64) -> Option<i64> {
    let advance = d.settings.advance_min * MIN;
    d.alarms
        .iter()
        .filter(|a| a.is_active() && a.fired_at.is_none())
        .map(|a| if advance > 0 && !a.warned && a.alarm_at > now { a.alarm_at - advance } else { a.alarm_at })
        .min()
        .map(|t| t.max(now + 500))
}

fn spoken(kind: Kind, list: &[Alarm], now: i64) -> Value {
    if list.is_empty() {
        return Value::Null;
    }
    let (title, text) = phrase(kind, list, now);
    let body = list.iter().map(|a| join(&[&a.name, &a.location])).collect::<Vec<_>>().join("\n");
    json!({ "title": title, "text": text, "body": body })
}

fn report(d: &Data, offset: i64, now: i64) -> Value {
    let day = days_from_today(-offset.clamp(0, KEEP_DAYS));
    let list = d.report(day, now);
    let mark = |c: Class| match c {
        Class::Early => "early",
        Class::OnTime => "ontime",
        Class::Late => "late",
        Class::NotDone => "notdone",
    };
    json!({
        "day": match offset { 0 => "Сегодня".into(), 1 => "Вчера".into(), _ => format!("{}, {}", day.format("%d.%m"), weekday(day)) },
        "last": offset >= KEEP_DAYS,
        "counts": Class::ALL.map(|c| json!({ "class": mark(c), "label": c.label(), "n": list.iter().filter(|x| x.1 == c).count() })),
        "rows": list.iter().map(|(a, c)| {
            let (amount, note) = report_texts(a, *c, now);
            let mut r = row(a, now, 0);
            r["amount"] = json!(amount);
            r["note"] = json!(note);
            r["class"] = json!(mark(*c));
            r
        }).collect::<Vec<_>>(),
    })
}

/// Сигнал в файле WAV. Длительность в ответе: когда можно начинать речь.
fn chime_file(dir: &Path, name: &str) -> Res {
    let Some((samples, secs)) = chime::chime(name) else { return Ok(Value::Null) };
    let path = dir.join(format!("chime-{name}.wav"));
    let bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(chime::SR.to_le_bytes());
    out.extend((chime::SR * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(json!({ "path": path, "ms": (secs * 1000.0) as i64 }))
}

fn run(s: &mut State, op: &str, v: &Value) -> Res {
    let now = now_ms();
    let d = &mut s.data;
    let answer = match op {
        "view" => return Ok(view(d, text(v, "q"), now)),
        "report" => return Ok(report(d, v["offset"].as_i64().unwrap_or(0), now)),
        "next" => return Ok(json!({ "at": next_wake(d, now) })),
        "chime" => return chime_file(Path::new(text(v, "dir")), text(v, "name")),
        "preview" => {
            let at = number(v, "at")?;
            let adj = adjust_for_hours(&d.settings, at);
            let (line, warn) = if adj != at {
                (format!("Пиццерия будет закрыта: будильник сработает {}", fmt_dt(adj, now)), true)
            } else if at <= now {
                ("Это время уже прошло: будильник сработает сразу".into(), true)
            } else {
                (format!("Сработает {}, {}", fmt_dt(at, now), fmt_left(at - now)), false)
            };
            return Ok(json!({ "text": line, "warn": warn }));
        }
        "photo" | "speech" => {
            let known = photo::Known {
                items: &d.items,
                locations: &d.locations,
                default_time: parse_time(&d.settings.close).unwrap_or_default(),
                now: chrono::Local::now().naive_local(),
            };
            if op == "speech" {
                let phrases: Vec<String> = serde_json::from_value(v["phrases"].clone()).map_err(|e| e.to_string())?;
                let (phrase, drafts) = speech::best(&phrases, &known);
                return Ok(json!({ "phrase": phrase, "drafts": drafts }));
            }
            let lines: Vec<photo::Line> = serde_json::from_value(v["lines"].clone()).map_err(|e| e.to_string())?;
            return Ok(json!({ "drafts": photo::parse(&lines, &known) }));
        }
        "picture" => {
            let path = Path::new(text(v, "path"));
            picture::save(path, &d.settings.pizzeria, &d.active(), now).map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        "export" => {
            write(Path::new(text(v, "path")), d).map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        "tick" => {
            let t = d.tick(now, &mut 0);
            let all: Vec<Alarm> = d.active().into_iter().filter(|a| a.is_expired(now)).collect();
            let answer = json!({
                "expired": spoken(Kind::Expired, &all, now),
                "fresh": spoken(Kind::Expired, &t.newly_expired, now),
                "soon": spoken(Kind::Soon, &t.soon, now),
                "next": next_wake(d, now),
                "settings": d.settings,
            });
            if t.changed {
                s.save()?;
            }
            return Ok(answer);
        }
        "add" => {
            let name = text(v, "name");
            if name.is_empty() {
                return Err("Введите название".into());
            }
            let at = d.add(name, text(v, "location"), text(v, "comment"), number(v, "at")?, now);
            json!({ "text": format!("Будильник «{name}» создан: {}", fmt_dt(at, now)) })
        }
        "add_drafts" => {
            let drafts: Vec<photo::Draft> = serde_json::from_value(v["drafts"].clone()).map_err(|e| e.to_string())?;
            let chosen: Vec<_> = drafts.iter().filter(|x| x.on).collect();
            if chosen.iter().any(|x| !x.ready()) {
                return Err("Заполните название, дату и время у отмеченных".into());
            }
            for x in &chosen {
                d.add(x.name.trim(), x.location.trim(), "", x.ms().unwrap_or(now), now);
            }
            json!({ "text": format!("Создано будильников: {}", chosen.len()) })
        }
        "write_off" => {
            let early = v["early"].as_bool().unwrap_or(false);
            let how = if early { Resolution::Early } else { Resolution::Expired };
            d.write_off(text(v, "id"), how, text(v, "amount").into(), now);
            Value::Null
        }
        "delete" => {
            let id = text(v, "id").to_string();
            d.delete(&id, now);
            Value::Null
        }
        "settings" => {
            let mut all = serde_json::to_value(&d.settings).map_err(|e| e.to_string())?;
            for (k, x) in v["set"].as_object().into_iter().flatten() {
                all[k] = x.clone();
            }
            let new: Settings = serde_json::from_value(all).map_err(|e| e.to_string())?;
            if parse_time(&new.open).is_none() || parse_time(&new.close).is_none() {
                return Err("Часы работы введите в виде ЧЧ:ММ".into());
            }
            let rules = sync::Rules::of(&d.settings);
            d.settings = new;
            d.settings.advance_min = d.settings.advance_min.clamp(0, 1440);
            d.settings.repeat_sec = d.settings.repeat_sec.clamp(10, 3600);
            if sync::Rules::of(&d.settings) != rules {
                d.rules_changed(now);
            }
            d.reschedule();
            Value::Null
        }
        "list_add" | "list_remove" => {
            let (value, on) = (text(v, "value"), op == "list_add");
            if text(v, "list") == "items" {
                d.set_item(value, on, now)
            } else {
                d.set_location(value, on, now)
            }
            Value::Null
        }
        "import" => {
            // Картинка со списком дополняет данные, файл JSON заменяет их после подтверждения.
            let path = Path::new(text(v, "path"));
            if let Some(list) = picture::load(path) {
                let n = d.merge(list, now);
                json!({ "text": if n > 0 { format!("Добавлено будильников: {n}") } else { "Эти будильники уже есть в списке".into() } })
            } else {
                let raw = fs::read_to_string(path).unwrap_or_default();
                let new: Data = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
                    .map_err(|_| "Нужен файл данных JSON или исходная картинка со списком")?;
                if !v["replace"].as_bool().unwrap_or(false) {
                    return Ok(json!({ "ask": new.alarms.len() }));
                }
                *d = new;
                d.cleanup(now);
                json!({ "text": "Данные импортированы" })
            }
        }
        "reset" => {
            // Иначе данные сразу вернулись бы с компьютера.
            if let Some(w) = lock(&WIRE).as_mut() {
                w.set(None);
            }
            *d = Data::default();
            Value::Null
        }
        _ => return Err(format!("неизвестная операция {op}")),
    };
    s.save()?;
    Ok(answer)
}

pub fn call(input: &str) -> String {
    let work = || -> Res {
        let v: Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
        let op = text(&v, "op");
        if op == "sync" {
            return sync_run(&v);
        }
        if op == "sync_off" {
            if let Some(w) = lock(&WIRE).as_mut() {
                w.set(None);
            }
            return Ok(Value::Null);
        }
        let mut guard = lock(&STATE);
        if op == "init" {
            if guard.is_none() {
                *guard = Some(State::open(PathBuf::from(text(&v, "dir"))));
                let private = if text(&v, "private").is_empty() { text(&v, "dir") } else { text(&v, "private") };
                *lock(&WIRE) = Some(Wire::open(Path::new(private)));
            }
            return Ok(Value::Null);
        }
        run(guard.as_mut().ok_or("данные не загружены")?, op, &v)
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err("внутренняя ошибка".into()));
    match result {
        Ok(v) => json!({ "ok": v }).to_string(),
        Err(e) => json!({ "error": e }).to_string(),
    }
}

/// `Core.call(ByteArray): ByteArray`. Байты, а не строки: в JNI у строк своя разновидность UTF-8.
#[no_mangle]
pub extern "system" fn Java_ru_pizzeria_expiry_Core_call<'a>(
    env: jni::JNIEnv<'a>,
    _: jni::objects::JClass<'a>,
    input: jni::objects::JByteArray<'a>,
) -> jni::objects::JByteArray<'a> {
    let bytes = env.convert_byte_array(&input).unwrap_or_default();
    let answer = call(&String::from_utf8_lossy(&bytes));
    env.byte_array_from_slice(answer.as_bytes()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, time::Duration};

    /// Главный компьютер для проверки на эмуляторе, запускает его `android/test.sh`.
    /// Всё, что названо со слова «Звонок», через 8 секунд списывает, как это сделал бы человек у компьютера.
    #[test]
    #[ignore]
    fn host_for_emulator() {
        let link = sync::Link::parse(&format!("EXPIRY1|ci|{}|47315|", "07".repeat(32))).unwrap();
        let data = Arc::new(Mutex::new(Data::default()));
        data.lock().unwrap().add("Бекон", "Склад", "с компьютера", now_ms() + 5 * HOUR, now_ms());
        let d = data.clone();
        let _host = sync::serve(
            link,
            Arc::new(move |name, s| {
                let mut d = d.lock().unwrap();
                if d.absorb(s, false, now_ms()) {
                    println!("{name}: {:?}", d.alarms.iter().map(|a| (&a.name, a.is_active())).collect::<Vec<_>>());
                }
                d.snapshot()
            }),
        )
        .unwrap();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let (mut d, now) = (data.lock().unwrap(), now_ms());
            let old = |a: &&Alarm| a.is_active() && a.name.starts_with("Звонок") && now - a.created_at > 8000;
            if let Some(id) = d.alarms.iter().find(old).map(|a| a.id.clone()) {
                d.write_off(&id, Resolution::Expired, "1 кг".into(), now);
                println!("списано на компьютере");
            }
        }
    }

    fn ok(v: Value) -> Value {
        let r: Value = serde_json::from_str(&call(&v.to_string())).unwrap();
        assert!(r.get("error").is_none(), "{v}: {r}");
        r["ok"].clone()
    }

    #[test]
    fn whole_flow() {
        let dir = std::env::temp_dir().join(format!("expiry-core-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        ok(json!({ "op": "init", "dir": dir }));
        let now = now_ms();
        ok(json!({ "op": "add", "name": "Сыр", "location": "Склад", "at": now - MIN }));
        ok(json!({ "op": "add", "name": "Тесто", "at": now + 2 * HOUR }));
        let v = ok(json!({ "op": "view" }));
        assert_eq!((v["expired"].as_array().unwrap().len(), v["days"][0]["rows"][0]["name"].as_str()), (1, Some("Тесто")));
        // Просроченный будит сразу, после срабатывания ждём предупреждения о следующем.
        assert!(ok(json!({ "op": "next" }))["at"].as_i64().unwrap() < now + 5000);
        let t = ok(json!({ "op": "tick" }));
        assert_eq!(t["fresh"]["text"], "Внимание! Истёк срок: Сыр, Склад. Спишите.");
        assert!((t["next"].as_i64().unwrap() - (now + 90 * MIN)).abs() < 5000);
        let t = ok(json!({ "op": "tick" }));
        assert!(t["fresh"].is_null() && !t["expired"].is_null());

        let png = dir.join("list.png");
        ok(json!({ "op": "picture", "path": png }));
        assert_eq!(ok(json!({ "op": "import", "path": png }))["text"], "Эти будильники уже есть в списке");
        let id = v["expired"][0]["id"].clone();
        ok(json!({ "op": "write_off", "id": id, "amount": "1 кг" }));
        let r = ok(json!({ "op": "report", "offset": 0 }));
        assert!(r["rows"].as_array().unwrap().iter().any(|x| x["amount"] == "Списано: 1 кг"));

        ok(json!({ "op": "settings", "set": { "advanceMin": 5, "volume": 0.5, "sound": "gong" } }));
        assert!(call(r#"{"op":"settings","set":{"open":"99"}}"#).contains("ЧЧ:ММ"));
        assert_eq!(ok(json!({ "op": "view" }))["settings"]["advanceMin"], 5);
        assert!(ok(json!({ "op": "chime", "name": "bell", "dir": dir }))["ms"].as_i64().unwrap() > 1000);

        let file = dir.join("export.json");
        ok(json!({ "op": "export", "path": file }));
        ok(json!({ "op": "reset" }));
        assert_eq!(ok(json!({ "op": "import", "path": file }))["ask"], 2);
        ok(json!({ "op": "import", "path": file, "replace": true }));
        assert_eq!(ok(json!({ "op": "view" }))["active"], 1);

        // Общий список с компьютером.
        let pc = Arc::new(Mutex::new(Data::default()));
        pc.lock().unwrap().add("Бекон", "", "", now + HOUR, now);
        let link = sync::Link { port: 47398, hosts: vec!["127.0.0.1".into()], ..sync::Link::generate() };
        let d = pc.clone();
        let host = sync::serve(
            link.clone(),
            Arc::new(move |_, s| {
                let mut d = d.lock().unwrap();
                d.absorb(s, false, now_ms());
                d.snapshot()
            }),
        )
        .unwrap();
        assert!(call(r#"{"op":"sync","code":"привет"}"#).contains("не код"));
        assert_eq!(ok(json!({ "op": "sync" }))["changed"], false, "без подключения ничего не делает");
        assert_eq!(ok(json!({ "op": "sync", "code": link.code(), "device": "Телефон" }))["changed"], true);
        let v = ok(json!({ "op": "view" }));
        assert_eq!(
            (v["active"].as_i64(), v["sync"]["on"].as_bool(), v["sync"]["lost"].as_bool()),
            (Some(2), Some(true), Some(false))
        );
        assert_eq!(pc.lock().unwrap().active().len(), 2);
        assert!(!fs::read_to_string(dir.join("data.json")).unwrap().contains(&link.key), "ключ не попадает в данные");
        drop(host);
        std::thread::sleep(Duration::from_millis(300));
        assert!(call(r#"{"op":"sync"}"#).contains("не отвечает"));
        ok(json!({ "op": "sync_off" }));
        assert_eq!(ok(json!({ "op": "view" }))["sync"], json!({ "on": false, "lost": false }));
        assert!(!dir.join("sync.json").exists());

        assert!(call(r#"{"op":"zzz"}"#).contains("error") && call("мусор").contains("error"));
        fs::remove_dir_all(dir).unwrap();
    }
}
