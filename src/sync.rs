//! Общий список для нескольких устройств в одной сети Wi-Fi.
//!
//! Главный компьютер слушает сеть, остальные раз в несколько секунд присылают ему свой список и забирают общий.
//! Списки сливаются по времени изменения: порядок обмена не важен, а повторный обмен ничего не портит.
//! Всё, что идёт по сети, зашифровано ключом из QR-кода.

use crate::core::*;
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

// ---------- слияние ----------

/// Отметка об изменении списка продуктов или мест: когда и есть ли запись сейчас.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at: i64,
    pub on: bool,
}

/// Общие правила. Звук, голос и громкость у каждого устройства свои.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub pizzeria: String,
    pub hours_on: bool,
    pub open: String,
    pub close: String,
    pub advance_min: i64,
    pub repeat_sec: i64,
}

impl Rules {
    pub fn of(s: &Settings) -> Self {
        Self {
            pizzeria: s.pizzeria.clone(),
            hours_on: s.hours_on,
            open: s.open.clone(),
            close: s.close.clone(),
            advance_min: s.advance_min,
            repeat_sec: s.repeat_sec,
        }
    }
    fn apply(self, s: &mut Settings) {
        s.pizzeria = self.pizzeria;
        s.hours_on = self.hours_on;
        s.open = self.open;
        s.close = self.close;
        s.advance_min = self.advance_min.clamp(0, 1440);
        s.repeat_sec = self.repeat_sec.clamp(10, 3600);
    }
}

/// То, чем обмениваются устройства.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub alarms: Vec<Alarm>,
    pub deleted: BTreeMap<String, i64>,
    pub items: Vec<String>,
    pub locations: Vec<String>,
    pub marks: BTreeMap<String, Mark>,
    pub usage: BTreeMap<String, Usage>,
    pub rules: Rules,
    pub rules_at: i64,
}

const ITEM: &str = "i:";
const PLACE: &str = "l:";

impl Data {
    pub fn snapshot(&self) -> Snapshot {
        // Кто уже прозвонил, у каждого устройства своё.
        let alarms = self.alarms.iter().cloned().map(|a| Alarm { fired_at: None, warned: false, ..a }).collect();
        Snapshot {
            alarms,
            deleted: self.deleted.clone(),
            items: self.items.clone(),
            locations: self.locations.clone(),
            marks: self.marks.clone(),
            usage: self.usage.clone(),
            rules: Rules::of(&self.settings),
            rules_at: self.rules_at,
        }
    }

    /// Список для первого подключения: правила берём с главного компьютера, даже если свои меняли позже.
    pub fn joining(&mut self) -> Snapshot {
        self.rules_at = 0;
        self.snapshot()
    }

    /// Отмечает, что общие правила изменили здесь.
    pub fn rules_changed(&mut self, now: i64) {
        self.rules_at = now.max(self.rules_at + 1);
    }

    pub fn delete(&mut self, id: &str, now: i64) {
        let Some(i) = self.alarms.iter().position(|a| a.id == id) else { return };
        let a = self.alarms.remove(i);
        self.deleted.insert(a.id, now.max(a.updated_at + 1));
    }

    pub fn set_item(&mut self, name: &str, on: bool, now: i64) {
        set_listed(&mut self.items, &mut self.marks, ITEM, name, on, now);
    }
    pub fn set_location(&mut self, name: &str, on: bool, now: i64) {
        set_listed(&mut self.locations, &mut self.marks, PLACE, name, on, now);
    }

    /// Вливает чужой список. `main` означает, что он пришёл с главного компьютера: при равенстве верим ему.
    /// Возвращает true, если у нас что-то изменилось.
    pub fn absorb(&mut self, other: Snapshot, main: bool, now: i64) -> bool {
        let before = serde_json::to_value(self.snapshot()).ok();
        let border = now - KEEP_DAYS * DAY;

        if other.rules_at > self.rules_at || (main && other.rules_at == self.rules_at) {
            other.rules.apply(&mut self.settings);
            self.rules_at = other.rules_at;
            self.reschedule();
        }

        for (id, at) in other.deleted {
            let mine = self.deleted.entry(id).or_insert(at);
            *mine = at.max(*mine);
        }
        for mut a in other.alarms {
            // Старые закрытые записи каждое устройство удаляет само, не возвращаем их.
            if !a.is_active() && a.resolved_at.unwrap_or(0).max(a.expiry) < border {
                continue;
            }
            a.alarm_at = adjust_for_hours(&self.settings, a.expiry);
            a.fired_at = None;
            a.warned = a.alarm_at - now <= self.settings.advance_min * MIN;
            match self.alarms.iter_mut().find(|x| x.id == a.id) {
                None => self.alarms.push(a),
                Some(x) => {
                    // При равном времени списанный важнее активного.
                    let newer = a.updated_at > x.updated_at || (a.updated_at == x.updated_at && x.is_active() && !a.is_active());
                    if newer {
                        if a.alarm_at == x.alarm_at {
                            (a.fired_at, a.warned) = (x.fired_at, x.warned);
                        }
                        *x = a;
                    }
                }
            }
        }
        let deleted = &self.deleted;
        self.alarms.retain(|a| deleted.get(&a.id).is_none_or(|at| *at < a.updated_at));
        // Дольше хранить отметки незачем: за это время обменяются все.
        self.deleted.retain(|_, at| *at >= now - 60 * DAY);

        for (key, m) in other.marks {
            let mine = self.marks.entry(key).or_insert(m);
            if m.at > mine.at {
                *mine = m;
            }
        }
        for (list, theirs, prefix) in [(&mut self.items, other.items, ITEM), (&mut self.locations, other.locations, PLACE)] {
            for name in theirs {
                push_unique(list, &name);
            }
            for (key, m) in &self.marks {
                let Some(name) = key.strip_prefix(prefix) else { continue };
                if m.on {
                    push_unique(list, name);
                } else {
                    list.retain(|x| x != name);
                }
            }
        }
        for (name, u) in other.usage {
            let mine = self.usage.entry(name).or_default();
            if u.n > mine.n {
                *mine = u;
            }
        }
        before != serde_json::to_value(self.snapshot()).ok()
    }
}

fn set_listed(list: &mut Vec<String>, marks: &mut BTreeMap<String, Mark>, prefix: &str, name: &str, on: bool, now: i64) {
    let name = name.trim();
    if name.is_empty() || list.iter().any(|x| x == name) == on {
        return;
    }
    let at = marks.get(&format!("{prefix}{name}")).map_or(now, |m| now.max(m.at + 1));
    marks.insert(format!("{prefix}{name}"), Mark { at, on });
    if on {
        list.push(name.into());
    } else {
        list.retain(|x| x != name);
    }
}

// ---------- код подключения ----------

pub const PORT: u16 = 47315;
const PREFIX: &str = "EXPIRY1";

/// Всё, что нужно для связи с главным компьютером.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    /// 32 байта в шестнадцатеричном виде.
    pub key: String,
    pub port: u16,
    pub hosts: Vec<String>,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("нет источника случайных чисел");
    b
}
fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn from_hex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

impl Link {
    pub fn generate() -> Self {
        Self { id: to_hex(&random::<4>()), key: to_hex(&random::<32>()), port: PORT, hosts: vec![] }
    }
    pub fn code(&self) -> String {
        format!("{PREFIX}|{}|{}|{}|{}", self.id, self.key, self.port, self.hosts.join(","))
    }
    pub fn parse(code: &str) -> Option<Self> {
        let p: Vec<&str> = code.trim().split('|').collect();
        let [PREFIX, id, key, port, hosts] = p[..] else { return None };
        from_hex(key)?;
        let hosts: Vec<String> = hosts.split(',').filter(|h| h.parse::<IpAddr>().is_ok()).map(String::from).collect();
        (!id.is_empty()).then_some(Self { id: id.into(), key: key.into(), port: port.parse().ok()?, hosts })
    }
    fn cipher(&self) -> Option<XChaCha20Poly1305> {
        Some(XChaCha20Poly1305::new(&from_hex(&self.key)?.into()))
    }
}

/// Адреса этого компьютера в локальной сети, основной первым.
pub fn local_addresses() -> Vec<String> {
    // Пакет не отправляется: так система подсказывает, через какой адрес она выходит в сеть.
    let main =
        UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).ok().map(|a| a.ip());
    let all = if_addrs::get_if_addrs().unwrap_or_default().into_iter().map(|i| i.ip());
    let mut out: Vec<String> = vec![];
    for ip in main.into_iter().chain(all) {
        if let IpAddr::V4(v4) = ip {
            if !v4.is_loopback() && !v4.is_link_local() && !out.contains(&v4.to_string()) {
                out.push(v4.to_string());
            }
        }
    }
    out.truncate(5);
    out
}

// ---------- обмен ----------

#[derive(Serialize, Deserialize)]
struct Message {
    device: String,
    data: Snapshot,
}

const LIMIT: usize = 8 << 20;
const NONCE: usize = 24;

fn seal(link: &Link, m: &Message, aad: &[u8]) -> Option<(Vec<u8>, [u8; NONCE])> {
    let nonce = random::<NONCE>();
    let msg = serde_json::to_vec(m).ok()?;
    let body = link.cipher()?.encrypt(&XNonce::from(nonce), Payload { msg: &msg, aad }).ok()?;
    Some(([&nonce[..], &body].concat(), nonce))
}
fn open(link: &Link, frame: &[u8], aad: &[u8]) -> Option<Message> {
    let (nonce, msg) = frame.split_at_checked(NONCE)?;
    let plain = link.cipher()?.decrypt(XNonce::from_slice(nonce), Payload { msg, aad }).ok()?;
    serde_json::from_slice(&plain).ok()
}
fn send(s: &mut TcpStream, frame: &[u8]) -> io::Result<()> {
    s.write_all(&(frame.len() as u32).to_be_bytes())?;
    s.write_all(frame)?;
    s.flush()
}
fn receive(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut n = [0u8; 4];
    s.read_exact(&mut n)?;
    let n = u32::from_be_bytes(n) as usize;
    if n > LIMIT {
        return Err(io::Error::other("слишком большое сообщение"));
    }
    // Память выделяем по мере прихода: размер назвал ещё не проверенный собеседник.
    let mut out = vec![];
    s.take(n as u64).read_to_end(&mut out)?;
    if out.len() == n {
        Ok(out)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Работающий приём. Останавливается, когда его отпускают.
pub struct Host {
    stop: Arc<AtomicBool>,
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Принимает чужой список и возвращает общий. Первый параметр: название устройства.
pub type Handler = Arc<dyn Fn(&str, Snapshot) -> Snapshot + Send + Sync>;

pub fn serve(link: Link, handler: Handler) -> io::Result<Host> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, link.port))?;
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));

    // Ответчик на поиск: адрес компьютера в сети может поменяться.
    if let Ok(udp) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, link.port)) {
        let (stop, ask, answer) = (stop.clone(), format!("{PREFIX}?{}", link.id), format!("{PREFIX}!{}", link.id));
        let _ = udp.set_read_timeout(Some(Duration::from_millis(500)));
        thread::spawn(move || {
            let mut buf = [0u8; 128];
            while !stop.load(Ordering::Relaxed) {
                match udp.recv_from(&mut buf) {
                    Ok((n, from)) if buf[..n] == *ask.as_bytes() => {
                        let _ = udp.send_to(answer.as_bytes(), from);
                    }
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                    // В Windows сюда попадает и недоступность прошлого собеседника.
                    Err(_) => thread::sleep(Duration::from_millis(200)),
                }
            }
        });
    }

    let flag = stop.clone();
    thread::spawn(move || {
        let busy = Arc::new(AtomicUsize::new(0));
        while !flag.load(Ordering::Relaxed) {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            if busy.load(Ordering::Relaxed) >= 16 {
                continue;
            }
            busy.fetch_add(1, Ordering::Relaxed);
            let (link, handler, busy) = (link.clone(), handler.clone(), busy.clone());
            thread::spawn(move || {
                let _ = answer(stream, &link, &handler);
                busy.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok(Host { stop })
}

fn timeouts(s: &TcpStream) -> io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))
}

fn answer(mut s: TcpStream, link: &Link, handler: &Handler) -> io::Result<()> {
    s.set_nonblocking(false)?;
    timeouts(&s)?;
    let frame = receive(&mut s)?;
    let Some(m) = open(link, &frame, b"ask") else {
        // Чужой или устаревший ключ: сообщаем пустым ответом, без подробностей.
        return send(&mut s, &[]);
    };
    let name: String = m.device.chars().filter(|c| !c.is_control()).take(40).collect();
    let reply = Message { device: String::new(), data: handler(&name, m.data) };
    // Ответ привязан к вопросу: старый ответ повторно подсунуть нельзя.
    let (frame, _) = seal(link, &reply, &frame[..NONCE]).ok_or(io::ErrorKind::InvalidData)?;
    send(&mut s, &frame)
}

#[derive(Debug, PartialEq)]
pub enum SyncError {
    /// Компьютер не отвечает ни по одному адресу.
    NoAnswer,
    /// Ответил, но ключ другой: его отключили или создали новый код.
    WrongKey,
}
impl SyncError {
    pub fn text(&self) -> &'static str {
        match self {
            SyncError::NoAnswer => {
                "Главный компьютер не отвечает. Проверьте, что программа на нём запущена, устройства в одной сети Wi-Fi, а VPN выключен"
            }
            SyncError::WrongKey => "Код подключения больше не действует. Отсканируйте новый на главном компьютере",
        }
    }
}

fn exchange_with(link: &Link, host: &str, device: &str, data: &Snapshot) -> Result<Snapshot, SyncError> {
    let no = |_| SyncError::NoAnswer;
    let addr = (host, link.port).to_socket_addrs().map_err(no)?.next().ok_or(SyncError::NoAnswer)?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).map_err(no)?;
    timeouts(&s).map_err(no)?;
    let (frame, nonce) = seal(link, &Message { device: device.into(), data: data.clone() }, b"ask").ok_or(SyncError::WrongKey)?;
    send(&mut s, &frame).map_err(no)?;
    let reply = receive(&mut s).map_err(no)?;
    open(link, &reply, &nonce).map(|m| m.data).ok_or(SyncError::WrongKey)
}

/// Отправляет свой список и получает общий. Если компьютер сменил адрес, находит его и запоминает новый.
pub fn exchange(link: &mut Link, device: &str, data: &Snapshot) -> Result<Snapshot, SyncError> {
    let mut error = SyncError::NoAnswer;
    for i in 0..link.hosts.len() {
        match exchange_with(link, &link.hosts[i], device, data) {
            Ok(d) => {
                // Рабочий адрес в следующий раз пробуем первым.
                link.hosts[..=i].rotate_right(1);
                return Ok(d);
            }
            Err(SyncError::WrongKey) => error = SyncError::WrongKey,
            Err(_) => {}
        }
    }
    if let Some(host) = discover(link).filter(|h| !link.hosts.contains(h)) {
        let d = exchange_with(link, &host, device, data)?;
        link.hosts.insert(0, host);
        link.hosts.truncate(6);
        return Ok(d);
    }
    Err(error)
}

fn discover(link: &Link) -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.set_broadcast(true).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
    let (ask, want) = (format!("{PREFIX}?{}", link.id), format!("{PREFIX}!{}", link.id));
    let start = Instant::now();
    let mut buf = [0u8; 128];
    while start.elapsed() < Duration::from_millis(1200) {
        let _ = s.send_to(ask.as_bytes(), SocketAddr::from((Ipv4Addr::BROADCAST, link.port)));
        if let Ok((n, from)) = s.recv_from(&mut buf) {
            if buf[..n] == *want.as_bytes() {
                return Some(from.ip().to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const T: i64 = 1_798_000_000_000;

    fn swap(a: &mut Data, b: &mut Data, now: i64) {
        a.absorb(b.snapshot(), false, now);
        b.absorb(a.snapshot(), true, now);
    }
    fn view(d: &Data) -> Vec<(String, bool, String)> {
        let mut v: Vec<_> = d.alarms.iter().map(|a| (a.name.clone(), a.is_active(), a.amount.clone())).collect();
        v.sort();
        v
    }

    #[test]
    fn devices_converge() {
        let (mut pc, mut phone) = (Data::default(), Data::default());
        pc.add("Сыр", "Склад", "", T + 5 * HOUR, T);
        phone.add("Тесто", "", "", T + 6 * HOUR, T + 1);
        swap(&mut pc, &mut phone, T + 2);
        assert_eq!(view(&pc), view(&phone));
        assert_eq!(pc.alarms.len(), 2);

        // Без связи: телефон списал сыр, компьютер удалил тесто.
        let id = |d: &Data, n: &str| d.alarms.iter().find(|a| a.name == n).unwrap().id.clone();
        let (cheese, dough) = (id(&phone, "Сыр"), id(&pc, "Тесто"));
        phone.write_off(&cheese, Resolution::Early, "1 кг".into(), T + 10);
        pc.delete(&dough, T + 11);
        swap(&mut pc, &mut phone, T + 20);
        for d in [&pc, &phone] {
            assert_eq!(view(d), [("Сыр".to_string(), false, "1 кг".to_string())]);
        }
        // Повторный обмен ничего не меняет.
        assert!(!pc.absorb(phone.snapshot(), false, T + 30));
        assert!(!phone.absorb(pc.snapshot(), true, T + 30));
    }

    #[test]
    fn latest_write_off_wins_everywhere() {
        let (mut a, mut b) = (Data::default(), Data::default());
        a.add("Сыр", "", "", T, T);
        swap(&mut a, &mut b, T);
        let id = a.alarms[0].id.clone();
        a.write_off(&id, Resolution::Expired, "Всё".into(), T + 5);
        b.write_off(&id, Resolution::Expired, "Половина".into(), T + 9);
        swap(&mut a, &mut b, T + 10);
        assert_eq!((a.alarms[0].amount.as_str(), b.alarms[0].amount.as_str()), ("Половина", "Половина"));
    }

    #[test]
    fn each_device_rings_by_itself() {
        let (mut a, mut b) = (Data::default(), Data::default());
        a.add("Сыр", "", "", T + HOUR, T);
        swap(&mut a, &mut b, T);
        let fire = T + HOUR;
        assert_eq!(a.tick(fire, &mut 0).newly_expired.len(), 1);
        swap(&mut a, &mut b, fire + 1);
        assert_eq!(b.tick(fire + 2, &mut 0).newly_expired.len(), 1, "звонок на одном не глушит другой");
        assert_eq!(a.tick(fire + 3, &mut fire.clone()).newly_expired.len(), 0, "обмен не заставляет звонить заново");
    }

    #[test]
    fn lists_and_rules() {
        let (mut pc, mut phone) = (Data::default(), Data::default());
        pc.set_item("Ананасы", false, T);
        phone.set_item("Грибной соус", true, T);
        phone.set_location("Склад", false, T);
        pc.settings.advance_min = 15;
        pc.rules_at = T;
        phone.settings.volume = 0.1;
        swap(&mut pc, &mut phone, T + 1);
        for d in [&pc, &phone] {
            assert!(!d.items.contains(&"Ананасы".into()) && d.items.contains(&"Грибной соус".into()));
            assert!(!d.locations.contains(&"Склад".into()));
            assert_eq!(d.settings.advance_min, 15);
        }
        assert!(pc.settings.volume > 0.5, "громкость у каждого своя");
        phone.set_item("Ананасы", true, T + 5);
        swap(&mut pc, &mut phone, T + 6);
        assert!(pc.items.contains(&"Ананасы".into()), "можно вернуть удалённое");
    }

    #[test]
    fn old_reports_do_not_come_back() {
        let (mut a, mut b) = (Data::default(), Data::default());
        a.add("Сыр", "", "", T, T);
        let id = a.alarms[0].id.clone();
        a.write_off(&id, Resolution::Expired, "".into(), T);
        swap(&mut a, &mut b, T);
        let later = T + 20 * DAY;
        assert!(b.cleanup(later));
        b.absorb(a.snapshot(), true, later);
        assert!(b.alarms.is_empty());
    }

    #[test]
    fn network_round_trip() {
        let mut link = Link { port: 47399, hosts: vec!["127.0.0.1".into()], ..Link::generate() };
        assert_eq!(Link::parse(&link.code()).unwrap(), link);
        assert!(Link::parse("EXPIRY1|a|b|1|").is_none() && Link::parse("https://ya.ru").is_none());

        let pc = Arc::new(Mutex::new(Data::default()));
        pc.lock().unwrap().add("Сыр", "Склад", "", now_ms() + HOUR, now_ms());
        let (p, names) = (pc.clone(), Arc::new(Mutex::new(vec![])));
        let seen = names.clone();
        let host = serve(
            link.clone(),
            Arc::new(move |name, s| {
                seen.lock().unwrap().push(name.to_string());
                let mut d = p.lock().unwrap();
                d.absorb(s, false, now_ms());
                d.snapshot()
            }),
        )
        .unwrap();

        let mut phone = Data::default();
        phone.add("Тесто", "", "", now_ms() + HOUR, now_ms());
        let got = exchange(&mut link, "Galaxy", &phone.snapshot()).unwrap();
        assert!(phone.absorb(got, true, now_ms()));
        assert_eq!((phone.alarms.len(), pc.lock().unwrap().alarms.len()), (2, 2));
        assert_eq!(*names.lock().unwrap(), ["Galaxy"]);

        // Неверный адрес стоит первым: рабочий находится и запоминается.
        let mut moved = Link { hosts: vec!["127.0.0.9".into(), "127.0.0.1".into()], ..link.clone() };
        moved.hosts[0] = "192.0.2.7".into();
        exchange(&mut moved, "x", &phone.snapshot()).unwrap();
        assert_eq!(moved.hosts[0], "127.0.0.1");

        let mut alien = Link { port: link.port, hosts: link.hosts.clone(), ..Link::generate() };
        assert_eq!(exchange(&mut alien, "x", &phone.snapshot()).unwrap_err(), SyncError::WrongKey);
        assert_eq!(names.lock().unwrap().len(), 2, "чужой не получает данных");

        // Мусор вместо сообщения не роняет приём.
        for junk in [&b"GET / HTTP/1.1\r\n\r\n"[..], &[0, 0, 0, 3, 1, 2, 3], &[255; 64]] {
            let mut s = TcpStream::connect(("127.0.0.1", link.port)).unwrap();
            let _ = s.write_all(junk);
        }
        exchange(&mut link, "x", &phone.snapshot()).unwrap();
        drop(host);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(exchange(&mut link, "x", &phone.snapshot()).unwrap_err(), SyncError::NoAnswer);
    }

    #[test]
    fn sealed_messages_hide_content_and_resist_changes() {
        let link = Link::generate();
        let mut d = Data::default();
        d.add("Секретный соус", "", "", T, T);
        let m = Message { device: "x".into(), data: d.snapshot() };
        let (frame, _) = seal(&link, &m, b"ask").unwrap();
        let needle = "Секретный".as_bytes();
        assert!(!frame.windows(needle.len()).any(|w| w == needle));
        assert!(open(&link, &frame, b"ask").is_some());
        assert!(open(&link, &frame, b"other").is_none());
        let mut bad = frame.clone();
        bad[40] ^= 1;
        assert!(open(&link, &bad, b"ask").is_none());
    }
}
