//! Синтез звуковых сигналов. Общий для компьютера и телефона.

use std::f32::consts::TAU;

pub const SR: u32 = 44_100;

pub const SOUNDS: [(&str, &str); 7] = [
    ("bell", "Звонок подачи"),
    ("timer", "Кухонный таймер"),
    ("dingdong", "«Динь-дон»"),
    ("waiter", "Колокольчик официанта"),
    ("gong", "Кухонный гонг"),
    ("soft", "Мягкий"),
    ("none", "Без звука"),
];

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
