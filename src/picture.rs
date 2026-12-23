//! Список будильников картинкой. Данные лежат и внутри PNG, поэтому её можно импортировать обратно.

use crate::core::{local, Alarm};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use chrono::Datelike;
use std::{
    fs::File,
    io::{self, BufReader, BufWriter},
    path::Path,
};

const KEYWORD: &str = "ExpiryAlarm";
const WIDTH: usize = 1080;
const PAD: f32 = 48.0;
const ROW: f32 = 92.0;
const DAY_ROW: f32 = 62.0;
const TOP: f32 = 150.0;

type Rgb = [u8; 3];
const PAPER: Rgb = [0xff, 0xff, 0xff];
const INK: Rgb = [0x1c, 0x1d, 0x21];
const GRAY: Rgb = [0x62, 0x68, 0x74];
const RULE: Rgb = [0xdd, 0xe0, 0xe5];

const RED: Rgb = [0xc6, 0x28, 0x28];

const WEEKDAYS: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];

/// Шрифты по порядку: если в первом нет символа, берём следующий.
struct Fonts {
    regular: Vec<FontVec>,
    bold: Vec<FontVec>,
    label: Vec<FontVec>,
}

impl Fonts {
    fn load() -> Self {
        let set = |name: &str| {
            let own = crate::ui::FONTS.iter().find(|f| f.0 == name).map(|f| f.1.to_vec());
            let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let system = std::fs::read(format!(r"{dir}\Fonts\segoeui.ttf")).ok();
            own.into_iter().chain(system).filter_map(|b| FontVec::try_from_vec(b).ok()).collect()
        };
        Self { regular: set("fira"), bold: set("bold"), label: set("label") }
    }
}

fn font_for(fonts: &[FontVec], c: char) -> Option<&FontVec> {
    fonts.iter().find(|f| f.glyph_id(c).0 != 0).or(fonts.first())
}
fn advance(fonts: &[FontVec], c: char, size: f32) -> f32 {
    font_for(fonts, c).map_or(0.0, |f| {
        let f = f.as_scaled(PxScale::from(size));
        f.h_advance(f.glyph_id(c))
    })
}
fn text_width(fonts: &[FontVec], s: &str, size: f32) -> f32 {
    s.chars().map(|c| advance(fonts, c, size)).sum()
}
/// Обрезает строку с многоточием, чтобы она уместилась в ширину.
fn fit(fonts: &[FontVec], s: &str, size: f32, max: f32) -> String {
    if text_width(fonts, s, size) <= max {
        return s.into();
    }
    let mut left = max - advance(fonts, '…', size);
    let cut: String = s
        .chars()
        .take_while(|c| {
            left -= advance(fonts, *c, size);
            left >= 0.0
        })
        .collect();
    format!("{}…", cut.trim_end())
}

struct Canvas {
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(h: usize) -> Self {
        Self { h, px: PAPER.repeat(WIDTH * h) }
    }
    fn blend(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        if x < 0 || y < 0 || x as usize >= WIDTH || y as usize >= self.h {
            return;
        }
        let i = (y as usize * WIDTH + x as usize) * 3;
        for k in 0..3 {
            let old = self.px[i + k] as f32;
            self.px[i + k] = (old + (c[k] as f32 - old) * a.clamp(0.0, 1.0)).round() as u8;
        }
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
        for yy in y as i32..(y + h) as i32 {
            for xx in x as i32..(x + w) as i32 {
                self.blend(xx, yy, c, 1.0);
            }
        }
    }
    /// `y` — базовая линия.
    fn text(&mut self, fonts: &[FontVec], s: &str, size: f32, mut x: f32, y: f32, c: Rgb) {
        for ch in s.chars() {
            let Some(f) = font_for(fonts, ch) else { continue };
            let glyph = f.glyph_id(ch).with_scale_and_position(size, ab_glyph::point(x, y));
            if let Some(o) = f.outline_glyph(glyph) {
                let b = o.px_bounds();
                o.draw(|gx, gy, a| self.blend(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c, a));
            }
            x += advance(fonts, ch, size);
        }
    }
    fn text_right(&mut self, fonts: &[FontVec], s: &str, size: f32, right: f32, y: f32, c: Rgb) {
        self.text(fonts, s, size, right - text_width(fonts, s, size), y, c);
    }
}

fn date(ms: i64) -> String {
    let d = local(ms);
    format!("{:02}.{:02}.{}", d.day(), d.month(), d.year())
}

fn render(pizzeria: &str, alarms: &[Alarm], now: i64) -> Canvas {
    let f = Fonts::load();
    let day_of = |a: &Alarm| local(a.alarm_at).date_naive();
    let days = alarms.chunk_by(|a, b| day_of(a) == day_of(b)).count();
    let height = TOP + days as f32 * DAY_ROW + alarms.len() as f32 * ROW + PAD;
    let mut c = Canvas::new(height as usize);
    let right = WIDTH as f32 - PAD;

    // Время указываем обязательно: картинка сама не обновляется.
    let made = format!("на {} {}", date(now), local(now).format("%H:%M"));
    c.text_right(&f.regular, &made, 26.0, right, 76.0, GRAY);
    let room = right - PAD - text_width(&f.regular, &made, 26.0) - 30.0;
    c.text(&f.bold, &fit(&f.bold, "Сроки годности", 44.0, room), 44.0, PAD, 78.0, INK);
    c.text(&f.regular, &fit(&f.regular, pizzeria, 28.0, right - PAD), 28.0, PAD, 118.0, GRAY);

    let mut y = TOP;
    for group in alarms.chunk_by(|a, b| day_of(a) == day_of(b)) {
        let day = day_of(&group[0]);
        let title = format!("{}, {}", date(group[0].alarm_at), WEEKDAYS[day.weekday().num_days_from_monday() as usize]);
        c.text(&f.bold, &title, 28.0, PAD, y + 40.0, INK);
        y += DAY_ROW;
        for a in group {
            c.rect(PAD, y, right - PAD, 2.0, RULE);
            let expired = a.is_expired(now);
            let time = local(a.alarm_at).format("%H:%M").to_string();
            c.text(&f.label, &time, 44.0, PAD, y + 60.0, if expired { RED } else { INK });
            let left = PAD + 130.0;
            let mut room = right - left;
            if expired {
                c.text_right(&f.bold, "просрочено", 26.0, right, y + 54.0, RED);
                room -= text_width(&f.bold, "просрочено", 26.0) + 24.0;
            }
            let mut meta: Vec<String> = [&a.location, &a.comment].into_iter().filter(|s| !s.is_empty()).cloned().collect();
            if a.alarm_at != a.expiry {
                meta.push(format!("срок {} {}", date(a.expiry), local(a.expiry).format("%H:%M")));
            }
            let name_y = if meta.is_empty() { 57.0 } else { 42.0 };
            c.text(&f.bold, &fit(&f.bold, &a.name, 32.0, room), 32.0, left, y + name_y, INK);
            c.text(&f.regular, &fit(&f.regular, &meta.join(" · "), 25.0, room), 25.0, left, y + 74.0, GRAY);
            y += ROW;
        }
    }
    c
}

/// Сохраняет активные будильники. `alarms` должны быть отсортированы по времени.
pub fn save(path: &Path, pizzeria: &str, alarms: &[Alarm], now: i64) -> io::Result<()> {
    let c = render(pizzeria, alarms, now);
    let mut e = png::Encoder::new(BufWriter::new(File::create(path)?), WIDTH as u32, c.h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.add_itxt_chunk(KEYWORD.into(), serde_json::to_string(alarms)?)?;
    let mut w = e.write_header()?;
    w.write_image_data(&c.px)?;
    w.finish()?;
    Ok(())
}

/// Будильники из картинки. None, если данных в ней нет.
pub fn load(path: &Path) -> Option<Vec<Alarm>> {
    let mut r = png::Decoder::new(BufReader::new(File::open(path).ok()?)).read_info().ok()?;
    r.finish().ok()?;
    let chunk = r.info().utf8_text.iter().find(|t| t.keyword == KEYWORD)?;
    serde_json::from_str(&chunk.get_text().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use crate::core::{Data, HOUR};

    #[test]
    fn picture_round_trip() {
        let t = 1_798_000_000_000;
        let mut d = Data::default();
        d.add("Сыр «Моцарелла»", "Склад", "открыт", t + HOUR, t);
        d.add("Тесто", "", "", t + 30 * HOUR, t);
        let p = std::env::temp_dir().join("expiry-alarm-test.png");
        super::save(&p, "Пиццерия", &d.alarms, t).unwrap();
        let back = super::load(&p).unwrap();
        let mut other = Data::default();
        assert_eq!(other.merge(back.clone(), t), 2);
        assert_eq!(other.merge(back, t), 0, "повторный импорт не создаёт копий");
        assert_eq!((other.alarms[0].name.as_str(), other.alarms[0].expiry), ("Сыр «Моцарелла»", t + HOUR));
        assert!(super::load(std::path::Path::new("assets/icon.png")).is_none());
    }
}
