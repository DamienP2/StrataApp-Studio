//! Les mélangeurs ATEM (UDP 9910). Blackmagic ne documente pas ce protocole : les formats sont ceux de la bibliothèque
//! libre sofie-atem-connection. Le modèle se dit lui-même ; seul ce qu'il annonce est proposé.
use std::{
    collections::{BTreeMap, BTreeSet},
    net::UdpSocket,
    time::{Duration, Instant},
};

use super::{at, Desk, Order, Slot};

const PORT: u16 = 9910;
const HELLO: [u8; 20] = [0x10, 0x14, 0x53, 0xAB, 0, 0, 0, 0, 0, 0x3A, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0];
const ASK: u8 = 0x01;
const NEW: u8 = 0x02;
const AGAIN: u8 = 0x08;
const ACK: u8 = 0x10;
/// Renvoyé sans réponse, puis abandonné.
const RETRY: Duration = Duration::from_millis(80);
const TRIES: u8 = 12;
/// Plus rien : la liaison est tombée.
const LOST: Duration = Duration::from_secs(5);

fn be(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_be_bytes([x[0], x[1]]))
}

fn packet(flags: u8, session: u16, ack: u16, id: u16, body: &[u8]) -> Vec<u8> {
    let head = (flags as u16) << 11 | (12 + body.len()) as u16;
    let mut p = Vec::with_capacity(12 + body.len());
    for w in [head, session, ack, 0, 0, id] {
        p.extend(w.to_be_bytes());
    }
    p.extend(body);
    p
}

fn command(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut c = ((8 + data.len()) as u16).to_be_bytes().to_vec();
    c.extend([0, 0]);
    c.extend(name);
    c.extend(data);
    c
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// Un numéro de 15 bits en suit un autre.
fn after(a: u16, b: u16) -> bool {
    a != b && (a.wrapping_sub(b) & 0x7FFF) < 0x4000
}

#[derive(Default)]
struct State {
    inputs: BTreeMap<u16, String>,
    /// Le son de chaque entrée : ses sources (Fairlight) ; vide : l'ancien mélangeur de son.
    sounds: BTreeMap<u16, BTreeSet<i64>>,
    macros: BTreeMap<u16, String>,
    records: bool,
    full: bool,
}

/// Le nom d'une entrée qui n'a que du son.
fn sound(id: u16) -> Option<String> {
    Some(match id {
        1001 => "XLR".into(),
        1101 => "AES/EBU".into(),
        1201 => "RCA".into(),
        1301..=1399 => format!("Micro {}", id - 1300),
        1401 => "TRS".into(),
        1501..=1599 => format!("MADI {}", id - 1500),
        _ => return None,
    })
}

impl State {
    fn hear(&mut self, desk: &Desk, name: &[u8], d: &[u8]) {
        match name {
            b"_pin" => desk.note(|s| s.detail = text(d.get(..40).unwrap_or(d))),
            b"InPr" if d.len() >= 22 => {
                self.inputs.insert(be(d, 0), text(&d[2..22]));
            }
            b"PrgI" if d.first() == Some(&0) && d.len() >= 4 => desk.program(be(d, 2) as u32),
            b"PrvI" if d.first() == Some(&0) && d.len() >= 4 => desk.note(|s| s.preview = Some(be(d, 2) as u32)),
            b"FASP" if d.len() >= 16 => {
                let source = i64::from_be_bytes(d[8..16].try_into().unwrap_or_default());
                self.sounds.entry(be(d, 0)).or_default().insert(source);
            }
            b"AMIP" if d.len() >= 2 => {
                self.sounds.entry(be(d, 0)).or_default();
            }
            b"MPrp" if d.len() >= 8 => {
                let name = text(d.get(8..8 + be(d, 4) as usize).unwrap_or(&[]));
                if d[2] != 0 {
                    self.macros.insert(be(d, 0), name);
                } else {
                    self.macros.remove(&be(d, 0));
                }
            }
            b"RMSu" => self.records = true,
            b"RTMS" if d.len() >= 8 => {
                self.records = true;
                let left = u32::from_be_bytes([d[4], d[5], d[6], d[7]]);
                desk.note(|s| {
                    s.recording = Some(be(d, 0) & 1 != 0);
                    s.left = Some(left as i64);
                });
            }
            b"InCm" => {
                self.full = true;
                desk.note(|s| s.online = true);
            }
            _ => {}
        }
    }

    fn tell(&self, desk: &Desk) {
        let seen = |(id, name): (&u16, &String)| {
            (1..=60).contains(id).then(|| Slot { n: *id as u32, name: name.clone(), ..Slot::default() })
        };
        let mut l: Vec<Slot> = self.inputs.iter().filter_map(seen).collect();
        let heard = |id: &u16| sound(*id).map(|name| Slot { n: *id as u32, name, sound: true, ..Slot::default() });
        l.extend(self.sounds.keys().filter_map(heard));
        let macros = self.macros.iter().map(|(n, s)| (*n as u32, s.clone())).collect();
        desk.note(|s| (s.inputs, s.macros) = (l, macros));
    }

    /// Un ordre, en commandes.
    fn say(&self, o: &Order) -> Vec<u8> {
        let on = |b: bool| [b as u8, 0, 0, 0];
        match o {
            Order::Cut(n) => {
                let n = (*n as u16).to_be_bytes();
                command(b"CPgI", &[0, 0, n[0], n[1]])
            }
            Order::Sound(n, open) => {
                let id = (*n as u16).to_be_bytes();
                match self.sounds.get(&(*n as u16)).filter(|l| !l.is_empty()) {
                    Some(l) => {
                        let one = |source: &i64| {
                            let mut d = [0u8; 48];
                            d[0] = 1;
                            d[2..4].copy_from_slice(&id);
                            d[8..16].copy_from_slice(&source.to_be_bytes());
                            d[44] = if *open { 2 } else { 1 };
                            command(b"CFSP", &d)
                        };
                        l.iter().flat_map(one).collect()
                    }
                    None => {
                        let mut d = [0u8; 12];
                        d[0] = 1;
                        d[2..4].copy_from_slice(&id);
                        d[4] = *open as u8;
                        command(b"CAMI", &d)
                    }
                }
            }
            Order::Aux(n, from) => {
                let from = (*from as u16).to_be_bytes();
                command(b"CAuS", &[1, n.saturating_sub(1), from[0], from[1]])
            }
            Order::Play { .. } | Order::Halt | Order::Cue => vec![],
            Order::Record { .. } | Order::Stop if !self.records => vec![],
            Order::Record { name, iso } => {
                let mut d = [0u8; 144];
                d[0] = 1;
                let n = super::plain(name);
                let n = &n.as_bytes()[..n.len().min(127)];
                d[1..1 + n.len()].copy_from_slice(n);
                let mut l = command(b"CRMS", &d);
                l.extend(command(b"ISOi", &on(*iso)));
                l.extend(command(b"RcTM", &on(true)));
                l
            }
            Order::Stop => command(b"RcTM", &on(false)),
            Order::Setup(m) => match m.parse::<u16>() {
                Ok(n) if self.macros.contains_key(&n) => {
                    let n = n.to_be_bytes();
                    command(b"MAct", &[n[0], n[1], 0, 0])
                }
                _ => vec![],
            },
        }
    }
}

/// La liaison, jusqu'à ce qu'elle tombe (Err) ou qu'on n'en veuille plus.
pub fn run(address: &str, desk: &Desk, stay: &dyn Fn() -> bool) -> Result<(), String> {
    let to = at(address, PORT)?;
    let sock = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect(to).map(|_| s)).map_err(|e| e.to_string())?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(15)));
    let mut st = State::default();
    let (mut session, mut last, mut id) = (0u16, 0u16, 0u16);
    let mut met = false;
    let mut wait: Vec<(u16, Vec<u8>, Instant, u8)> = vec![];
    let (mut heard, mut hello) = (Instant::now(), Instant::now() - Duration::from_secs(9));
    let mut buf = [0u8; 2048];
    while stay() {
        if !met && hello.elapsed() > Duration::from_secs(1) {
            let _ = sock.send(&HELLO);
            hello = Instant::now();
        }
        if heard.elapsed() > LOST {
            return Err("Ne répond pas".into());
        }
        let mut changed = false;
        while let Ok(n) = sock.recv(&mut buf) {
            let b = &buf[..n];
            if n < 12 || (be(b, 0) & 0x7FF) as usize != n {
                continue;
            }
            let flags = b[0] >> 3;
            heard = Instant::now();
            session = be(b, 2);
            let got = be(b, 10);
            if flags & NEW != 0 {
                (met, last) = (true, got);
                let _ = sock.send(&packet(ACK, session, got, 0, &[]));
                continue;
            }
            if flags & ACK != 0 {
                let a = be(b, 4);
                wait.retain(|w| after(w.0, a));
            }
            if flags & AGAIN != 0 {
                wait.iter_mut().for_each(|w| w.2 = Instant::now() - RETRY);
            }
            if flags & ASK == 0 {
                continue;
            }
            // Dans l'ordre : un paquet manqué revient, ceux d'après aussi.
            if got == (last + 1) & 0x7FFF {
                last = got;
                let mut p = &b[12..];
                while p.len() >= 8 {
                    let l = be(p, 0) as usize;
                    if l < 8 || l > p.len() {
                        break;
                    }
                    st.hear(desk, &p[4..8], &p[8..l]);
                    p = &p[l..];
                }
                changed = true;
            }
            let _ = sock.send(&packet(ACK, session, last, 0, &[]));
        }
        if changed && st.full {
            st.tell(desk);
        }
        if st.full {
            while let Some(o) = desk.next() {
                let body = st.say(&o);
                if body.is_empty() {
                    continue;
                }
                id = (id + 1) & 0x7FFF;
                let p = packet(ASK, session, 0, id, &body);
                let _ = sock.send(&p);
                wait.push((id, p, Instant::now(), 1));
            }
        }
        for w in wait.iter_mut().filter(|w| w.2.elapsed() >= RETRY) {
            if w.3 >= TRIES {
                return Err("Ne répond plus aux commandes".into());
            }
            let mut p = w.1.clone();
            // Dit qu'il a déjà été envoyé.
            p[0] |= 0x04 << 3;
            let _ = sock.send(&p);
            (w.2, w.3) = (Instant::now(), w.3 + 1);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };

    #[test]
    fn packets() {
        assert_eq!(packet(ACK, 0x1234, 7, 0, &[])[..6], [0x80, 0x0C, 0x12, 0x34, 0, 7]);
        assert_eq!(packet(ASK, 0, 0, 1, &command(b"CPgI", &[0, 0, 0, 5]))[..2], [0x08, 24]);
        assert!(after(1, 0x7FFF) && !after(5, 5) && !after(4, 5));
        let mut st = State::default();
        let d = Desk::default();
        // Fairlight ou l'ancien son ; pas d'enregistrement si l'appareil n'en dit rien.
        let l = st.say(&Order::Sound(1301, false));
        assert_eq!((&l[4..8], l.len(), l[12]), (&b"CAMI"[..], 20, 0));
        let mut f = [0u8; 50];
        f[..2].copy_from_slice(&1301u16.to_be_bytes());
        f[8..16].copy_from_slice(&(-65280i64).to_be_bytes());
        st.hear(&d, b"FASP", &f);
        let l = st.say(&Order::Sound(1301, false));
        assert_eq!((&l[4..8], l.len(), l[8 + 44]), (&b"CFSP"[..], 56, 1));
        assert!(st.say(&Order::Stop).is_empty() && st.say(&Order::Setup("3".into())).is_empty());
        st.tell(&d);
        assert_eq!(d.seen().inputs, [Slot { n: 1301, name: "Micro 1".into(), sound: true, ..Slot::default() }]);
    }

    /// Un ATEM simulé, qui perd une commande sur trois.
    #[test]
    fn a_session() {
        let atem = UdpSocket::bind("127.0.0.1:0").unwrap();
        atem.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        let to = atem.local_addr().unwrap().to_string();
        let (desk, stop) = (Arc::new(Desk::default()), Arc::new(AtomicBool::new(false)));
        let got = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let (off, seen) = (stop.clone(), got.clone());
        let server = std::thread::spawn(move || {
            let (mut b, mut id, mut got, mut had) = ([0u8; 2048], 0u16, 0, 0u16);
            while !off.load(Ordering::Relaxed) {
                let Ok((n, who)) = atem.recv_from(&mut b) else { continue };
                let send = |p: &[u8]| atem.send_to(p, who).map(|_| ()).unwrap();
                if n == 20 {
                    send(&packet(NEW, 0x8001, 0, 0, &[2, 0, 0, 0, 0, 0, 0, 0]));
                    let mut pin = [0u8; 44];
                    pin[..13].copy_from_slice(b"ATEM Mini Pro");
                    let input = |i: u8, s: &str| {
                        let mut d = [0u8; 36];
                        d[1] = i;
                        d[2..2 + s.len()].copy_from_slice(s.as_bytes());
                        command(b"InPr", &d)
                    };
                    let mut all = command(b"_pin", &pin);
                    all.extend(input(1, "Camera 1"));
                    all.extend(input(2, "Camera 2"));
                    all.extend(command(b"MPrp", &[0, 3, 1, 0, 0, 4, 0, 0, b'B', b'a', b's', b'e']));
                    all.extend(command(b"RTMS", &[0, 2, 0, 0, 0, 0, 14, 16]));
                    all.extend(command(b"PrgI", &[0, 0, 0, 1]));
                    all.extend(command(b"PrvI", &[0, 0, 0, 2, 0, 0, 0, 0]));
                    id += 1;
                    send(&packet(ASK, 0x8001, 0, id, &all));
                    id += 1;
                    send(&packet(ASK, 0x8001, 0, id, &command(b"InCm", &[1, 0, 0, 0])));
                } else if (b[0] >> 3) & ASK != 0 {
                    got += 1;
                    // Comme l'appareil : dans l'ordre, sinon il attend la suite.
                    if got % 3 == 1 || be(&b, 10) != had + 1 {
                        continue;
                    }
                    had += 1;
                    send(&packet(ACK, 0x8001, be(&b, 10), 0, &[]));
                    seen.lock().unwrap().push(b[12..n].to_vec());
                    if &b[16..20] == b"CPgI" {
                        id += 1;
                        send(&packet(ASK, 0x8001, 0, id, &command(b"PrgI", &[0, 0, b[22], b[23]])));
                    }
                }
            }
        });
        let (d, s) = (desk.clone(), stop.clone());
        let client = std::thread::spawn(move || run(&to, &d, &|| !s.load(Ordering::Relaxed)));
        let until = |f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(f());
        };
        until(&|| desk.online() && desk.seen().inputs.len() == 2);
        let s = desk.seen();
        assert_eq!((s.detail.as_str(), s.program, s.preview, s.left), ("ATEM Mini Pro", Some(1), Some(2), Some(3600)));
        assert_eq!(s.macros, [(3, "Base".to_string())]);
        desk.order(Order::Cut(2));
        until(&|| desk.seen().program == Some(2));
        assert_eq!(desk.foreign(), None);
        desk.order(Order::Setup("3".into()));
        desk.order(Order::Record { name: "Débat".into(), iso: true });
        until(&|| got.lock().unwrap().len() == 3);
        stop.store(true, Ordering::Relaxed);
        client.join().unwrap().unwrap();
        server.join().unwrap();
        let l = got.lock().unwrap();
        assert_eq!((&l[1][4..8], &l[1][8..12]), (&b"MAct"[..], &[0u8, 3, 0, 0][..]));
        assert_eq!((&l[2][4..8], &l[2][9..14]), (&b"CRMS"[..], &b"Debat"[..]));
    }
}
