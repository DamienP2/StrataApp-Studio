//! Les caméras motorisées Sony (FR7, AM7), par le réseau : VISCA over IP. Cadrer pendant l'essai, garder le cadre de
//! chacun et y revenir, allumer le voyant rouge de celle qui est à l'antenne.
//!
//! Un seul fil pour tous les studios : une caméra répond toujours au port 52381, quel que soit celui de la demande.
//! Dans la caméra, VISCA over IP doit être allumé (SETUP, éteinte puis rallumée) et le mot de passe de sa page réglé.
use std::{
    collections::{HashMap, VecDeque},
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::{
    hub::{Camera, Hub},
    sony::Accounts,
};

pub const PORT: u16 = 52381;
/// Sans réponse depuis : elle n'est plus là.
const LOST: Duration = Duration::from_secs(5);
/// Une demande sans réponse est refaite.
const AGAIN: Duration = Duration::from_millis(400);
/// Sony : pas deux mouvements en moins de 200 ms.
const GAP: Duration = Duration::from_millis(210);
/// Un mouvement s'arrête seul si la tablette ne dit plus rien.
const TOUCH: Duration = Duration::from_millis(900);
/// La caméra ne bouge plus depuis : son cadre se garde.
const STILL: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Reset,
    Model,
    Speeds,
    Place,
    Zoom,
    Power,
    Act,
}

struct Head {
    address: String,
    to: Option<SocketAddr>,
    looked: Option<Instant>,
    seq: u32,
    queue: VecDeque<(Kind, Vec<u8>)>,
    /// Ce qui attend sa réponse : quoi, son numéro, quand, combien de fois.
    flight: Option<(Kind, u32, Instant, u8, Vec<u8>)>,
    asked: Option<Instant>,
    heard: Option<Instant>,
    model: Option<u16>,
    /// Allumée, ou en veille.
    awake: Option<bool>,
    /// Les vitesses les plus grandes (horizontale, verticale).
    max: (u8, u8),
    /// Ce que veut le doigt (horizontal, vertical, zoom ; -1 à 1), et jusqu'à quand ; ce que fait la caméra.
    want: ([f32; 3], Instant),
    does: [f32; 3],
    sent: Option<Instant>,
    /// Cadrée à la main pour cette personne, arrêtée depuis.
    who: Option<(String, Instant)>,
    place: String,
    frame: Option<(String, String)>,
    /// Le voyant voulu ; celui qui a été demandé, et quand.
    tally: bool,
    lit: Option<(bool, Instant)>,
}

impl Head {
    fn new(address: &str) -> Head {
        Head {
            address: address.into(),
            to: None,
            looked: None,
            seq: 0,
            queue: VecDeque::new(),
            flight: None,
            asked: None,
            heard: None,
            model: None,
            awake: None,
            max: (0x18, 0x18),
            want: ([0.0; 3], Instant::now()),
            does: [0.0; 3],
            sent: None,
            who: None,
            place: String::new(),
            frame: None,
            tally: false,
            lit: None,
        }
    }

    fn online(&self) -> bool {
        self.model.is_some() && self.heard.is_some_and(|t| t.elapsed() < LOST)
    }

    fn forget(&mut self) {
        (self.model, self.flight, self.lit, self.sent, self.awake) = (None, None, None, None, None);
        self.queue.clear();
        self.does = [0.0; 3];
    }

    /// Le prochain paquet à envoyer.
    fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        if let Some((kind, seq, at, tries, body)) = &mut self.flight {
            if now - *at < AGAIN {
                return None;
            }
            if *tries < 3 && *kind != Kind::Reset {
                (*at, *tries) = (now, *tries + 1);
                return Some(packet(*kind, *seq, body));
            }
            self.flight = None;
        }
        if self.model.is_some() && !self.online() {
            self.forget();
        }
        if self.model.is_none() && self.queue.is_empty() {
            // Rien, ou plus rien : on recommence les numéros, puis on demande qui elle est.
            if self.asked.is_some_and(|t| now - t < Duration::from_secs(1)) {
                return None;
            }
            self.asked = Some(now);
            self.queue.extend([(Kind::Reset, vec![1]), (Kind::Model, vec![0x81, 0x09, 0x00, 0x02, 0xFF])]);
            self.queue.push_back((Kind::Speeds, vec![0x81, 0x09, 0x06, 0x11, 0xFF]));
        } else if self.model.is_some() {
            self.plan(now);
        }
        let (kind, body) = self.queue.pop_front()?;
        if kind == Kind::Reset {
            self.seq = 0;
        } else {
            self.seq = self.seq.wrapping_add(1);
        }
        self.flight = Some((kind, self.seq, now, 1, body.clone()));
        Some(packet(kind, self.seq, &body))
    }

    /// Ce que la situation demande.
    fn plan(&mut self, now: Instant) {
        if now > self.want.1 {
            self.want.0 = [0.0; 3];
        }
        let w = self.want.0;
        if w != self.does && self.sent.is_none_or(|t| now - t >= GAP) {
            if w[..2] != self.does[..2] {
                self.queue.push_front((Kind::Act, drive(w[0], w[1], self.max)));
            }
            if w[2] != self.does[2] {
                self.queue.push_front((Kind::Act, zoom(w[2])));
            }
            (self.does, self.sent) = (w, Some(now));
        }
        if w != [0.0; 3] {
            if let Some((_, t)) = &mut self.who {
                *t = now;
            }
        } else if self.who.as_ref().is_some_and(|(_, t)| now - *t > STILL) && self.place.is_empty() {
            self.place = "?".into();
            self.queue.push_back((Kind::Place, vec![0x81, 0x09, 0x06, 0x12, 0xFF]));
            self.queue.push_back((Kind::Zoom, vec![0x81, 0x09, 0x04, 0x47, 0xFF]));
        }
        // Le voyant s'éteint seul après quinze secondes.
        let old = self.lit.is_none_or(|(on, t)| on != self.tally || (on && now - t > Duration::from_secs(5)));
        if old && (self.tally || self.lit.is_some()) {
            self.lit = Some((self.tally, now));
            let on = if self.tally { 2 } else { 3 };
            self.queue.push_back((Kind::Act, vec![0x81, 0x01, 0x7E, 0x01, 0x0A, 0x00, on, 0xFF]));
        }
        if self.queue.is_empty() && self.heard.is_none_or(|t| now - t > Duration::from_millis(1500)) {
            self.queue.push_back((Kind::Model, vec![0x81, 0x09, 0x00, 0x02, 0xFF]));
            self.queue.push_back((Kind::Power, vec![0x81, 0x09, 0x04, 0x00, 0xFF]));
        }
    }

    /// Une réponse.
    fn hear(&mut self, b: &[u8], now: Instant) {
        let (Some(head), Some(body)) = (b.get(..8), b.get(8..)) else { return };
        let seq = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        self.heard = Some(now);
        if head[..2] == [0x02, 0x01] {
            if body.first() == Some(&0x0F) {
                // Les numéros ne vont plus : tout recommence.
                self.forget();
                self.asked = None;
            } else if self.flight.as_ref().is_some_and(|f| f.0 == Kind::Reset) {
                self.flight = None;
            }
            return;
        }
        let Some(kind) = self.flight.as_ref().filter(|f| f.1 == seq).map(|f| f.0) else { return };
        match (kind, body) {
            (Kind::Model, [0x90, 0x50, _, _, a, c, ..]) => {
                let m = u16::from_be_bytes([*a, *c]);
                if self.model != Some(m) {
                    tracing::info!("camera {}: {}", self.address, said(m));
                    // Au double au plus des anciennes : elle démarre doucement même si elle ne dit pas ses vitesses.
                    self.lit = Some((!self.tally, now));
                }
                self.model = Some(m);
            }
            (Kind::Power, [0x90, 0x50, p, 0xFF]) => self.awake = Some(*p == 2),
            (Kind::Speeds, [0x90, 0x50, p, t, 0xFF]) => self.max = ((*p).max(1), (*t).max(1)),
            (Kind::Place, [0x90, 0x50, l @ .., 0xFF]) if l.len() == 10 => self.place = nibbles(l),
            (Kind::Zoom, [0x90, 0x50, l @ .., 0xFF]) if l.len() == 4 => {
                if let Some((who, _)) = self.who.take().filter(|_| self.place.len() == 10) {
                    self.frame = Some((who, format!("{}{}", self.place, nibbles(l))));
                }
                self.place.clear();
            }
            // Un refus : la demande est finie, sans effet.
            (Kind::Place | Kind::Zoom, _) => {
                self.who = None;
                self.place.clear();
            }
            _ => {}
        }
        self.flight = None;
    }
}

fn nibbles(l: &[u8]) -> String {
    l.iter().map(|n| char::from_digit((n & 15) as u32, 16).unwrap_or('0')).collect()
}

fn packet(kind: Kind, seq: u32, body: &[u8]) -> Vec<u8> {
    let t: [u8; 2] = match kind {
        Kind::Reset => [0x02, 0x00],
        Kind::Act => [0x01, 0x00],
        _ => [0x01, 0x10],
    };
    let mut p = Vec::with_capacity(8 + body.len());
    p.extend(t);
    p.extend((body.len() as u16).to_be_bytes());
    p.extend(seq.to_be_bytes());
    p.extend(body);
    p
}

/// Une vitesse : de doucement à un tiers de la plus grande, un visage se cadre sans la dépasser.
fn speed(v: f32, max: u8) -> u8 {
    let top = (max as f32 * 0.35).max(1.0);
    (1.0 + v.abs().min(1.0) * (top - 1.0)).round() as u8
}

fn drive(pan: f32, tilt: f32, max: (u8, u8)) -> Vec<u8> {
    let way = |v: f32, neg: u8, pos: u8| {
        if v < 0.0 {
            neg
        } else if v > 0.0 {
            pos
        } else {
            3
        }
    };
    // Vers la gauche 01, la droite 02 ; vers le haut 01, le bas 02.
    let d = [way(pan, 1, 2), way(tilt, 2, 1)];
    vec![0x81, 0x01, 0x06, 0x01, speed(pan, max.0), speed(tilt, max.1), d[0], d[1], 0xFF]
}

fn zoom(v: f32) -> Vec<u8> {
    let p = (v.abs().min(1.0) * 4.0) as u8;
    let b = if v > 0.0 {
        0x20 | p
    } else if v < 0.0 {
        0x30 | p
    } else {
        0
    };
    vec![0x81, 0x01, 0x04, 0x07, b, 0xFF]
}

fn said(model: u16) -> &'static str {
    match model {
        0x051E => "Sony FR7",
        0x051F => "Sony AM7",
        _ => "Sony",
    }
}

#[derive(Default)]
pub struct Heads {
    list: Mutex<HashMap<String, Head>>,
    /// Le port est pris par un autre programme.
    blocked: Mutex<bool>,
}

impl Heads {
    /// Les caméras motorisées de tous les studios.
    pub fn set<'a>(&self, l: impl Iterator<Item = &'a Camera>) {
        let want: HashMap<String, String> =
            l.filter(|c| !c.address.is_empty()).map(|c| (c.id.clone(), c.visca())).collect();
        let mut h = self.list.lock().unwrap();
        h.retain(|id, x| want.get(id) == Some(&x.address));
        for (id, a) in want {
            h.entry(id).or_insert_with(|| Head::new(&a));
        }
    }

    fn with<T>(&self, id: &str, f: impl FnOnce(&mut Head) -> T) -> Option<T> {
        self.list.lock().unwrap().get_mut(id).map(f)
    }

    pub fn online(&self, id: &str) -> bool {
        self.with(id, |h| h.online()) == Some(true)
    }

    /// L'allume, ou la met en veille.
    pub fn power(&self, id: &str, on: bool) {
        let b = if on { 2 } else { 3 };
        self.with(id, |h| {
            h.queue.push_back((Kind::Act, vec![0x81, 0x01, 0x04, 0x00, b, 0xFF]));
            h.queue.push_back((Kind::Power, vec![0x81, 0x09, 0x04, 0x00, 0xFF]));
        });
    }

    /// Revient à sa position de départ.
    pub fn home(&self, id: &str) {
        self.with(id, |h| h.queue.push_back((Kind::Act, vec![0x81, 0x01, 0x06, 0x04, 0xFF])));
    }

    /// Allumée ou en veille ; None : elle ne le dit pas.
    pub fn awake(&self, id: &str) -> Option<bool> {
        self.with(id, |h| h.awake.filter(|_| h.online())).flatten()
    }

    /// Pour la page du Core.
    pub fn said(&self, id: &str, accounts: &Accounts) -> Value {
        if accounts.refused(id) {
            return json!({ "online": false, "error": "Mot de passe refusé" });
        }
        let blocked = *self.blocked.lock().unwrap();
        self.with(id, |h| {
            if h.online() {
                json!({ "online": true, "detail": h.model.map_or("Sony", said) })
            } else if blocked {
                json!({ "online": false, "error": "Le port 52381 de ce serveur est pris par un autre programme" })
            } else {
                json!({ "online": false, "error": "VISCA over IP est-il allumé dans la caméra ?" })
            }
        })
        .unwrap_or_else(|| json!({ "online": false, "error": "Adresse à donner" }))
    }

    /// Le doigt sur la tablette, pour cadrer cette personne ; redit tant qu'il reste posé.
    pub fn drive(&self, id: &str, who: &str, v: [f32; 3]) -> bool {
        self.with(id, |h| {
            let now = Instant::now();
            h.want = (v.map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 }), now + TOUCH);
            h.who = Some((who.into(), now));
            h.online()
        }) == Some(true)
    }

    /// Le cadre que vient de recevoir quelqu'un, une fois.
    pub fn framed(&self, id: &str) -> Option<(String, String)> {
        self.with(id, |h| h.frame.take()).flatten()
    }

    /// Revient à un cadre gardé.
    pub fn recall(&self, id: &str, frame: &str) {
        let n: Vec<u8> = frame.chars().filter_map(|c| c.to_digit(16)).map(|d| d as u8).collect();
        if n.len() != 14 {
            return;
        }
        self.with(id, |h| {
            let mut go = vec![0x81, 0x01, 0x06, 0x02, speed(1.0, h.max.0), 0x00];
            go.extend(&n[..10]);
            go.push(0xFF);
            h.queue.push_back((Kind::Act, go));
            h.queue.push_back((Kind::Act, vec![0x81, 0x01, 0x04, 0x47, n[10], n[11], n[12], n[13], 0xFF]));
        });
    }

    /// Le voyant rouge.
    pub fn tally(&self, id: &str, on: bool) {
        self.with(id, |h| h.tally = on);
    }

    /// Un tour : ce qui est arrivé, puis ce qui part.
    fn turn(&self, sock: &UdpSocket) {
        let mut b = [0u8; 64];
        while let Ok((n, from)) = sock.recv_from(&mut b) {
            let mut l = self.list.lock().unwrap();
            // La même machine peut en simuler plusieurs : le port d'abord.
            let exact = l.values().any(|h| h.to == Some(from));
            for h in l.values_mut().filter(|h| h.to.is_some_and(|t| t == from || (!exact && t.ip() == from.ip()))) {
                h.hear(&b[..n], Instant::now());
            }
        }
        let now = Instant::now();
        let lost: Vec<(String, String)> = {
            let mut l = self.list.lock().unwrap();
            l.iter_mut()
                .filter(|(_, h)| h.to.is_none() && h.looked.is_none_or(|t| now - t > Duration::from_secs(10)))
                .map(|(id, h)| {
                    h.looked = Some(now);
                    (id.clone(), h.address.clone())
                })
                .collect()
        };
        // Un nom se cherche sans retenir les autres.
        for (id, a) in lost {
            let full = if a.contains(':') { a.clone() } else { format!("{a}:{PORT}") };
            let to = full.to_socket_addrs().ok().and_then(|mut l| l.find(|x| x.is_ipv4()));
            self.with(&id, |h| h.to = to.filter(|_| h.address == a));
        }
        for h in self.list.lock().unwrap().values_mut() {
            let Some(to) = h.to else { continue };
            if let Some(p) = h.next(now) {
                let _ = sock.send_to(&p, to);
            }
        }
    }
}

pub fn run(hub: &Arc<Hub>) {
    let h = &hub.shared.heads;
    let mut sock: Option<UdpSocket> = None;
    loop {
        if h.list.lock().unwrap().is_empty() {
            sock = None;
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let Some(s) = &sock else {
            let r = UdpSocket::bind(("0.0.0.0", PORT));
            let was = std::mem::replace(&mut *h.blocked.lock().unwrap(), r.is_err());
            match r {
                Ok(s) => {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(15)));
                    sock = Some(s);
                }
                Err(e) => {
                    if !was {
                        tracing::warn!("WARN motorised cameras: port {PORT}: {e}");
                    }
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
            continue;
        };
        h.turn(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sent() {
        assert_eq!(packet(Kind::Reset, 0, &[1]), [2, 0, 0, 1, 0, 0, 0, 0, 1]);
        assert_eq!(drive(-1.0, 0.0, (0x32, 0x32)), [0x81, 1, 6, 1, 18, 1, 1, 3, 0xFF]);
        assert_eq!(drive(0.0, 0.0, (0x32, 0x32))[6..8], [3, 3]);
        assert_eq!(drive(0.0, 1.0, (0x18, 0x18))[6..8], [3, 1]);
        assert_eq!((zoom(1.0)[4], zoom(-1.0)[4], zoom(0.0)[4]), (0x24, 0x34, 0));
    }

    /// Une caméra simulée : elle bouge, elle dit où elle est.
    #[test]
    fn a_face_is_framed_and_found_again() {
        let cam = UdpSocket::bind("127.0.0.1:0").unwrap();
        cam.set_read_timeout(Some(Duration::from_millis(10))).unwrap();
        let at = cam.local_addr().unwrap();
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(2))).unwrap();
        let h = Heads::default();
        let c = Camera { id: "c1".into(), kind: "ptz".into(), address: at.to_string(), ..Camera::default() };
        h.set([&c].into_iter());
        assert_eq!(h.said("c1", &Accounts::default())["online"], false);
        let mut seen: Vec<Vec<u8>> = vec![];
        let mut go = |h: &Heads, ms: u64| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(ms) {
                h.turn(&sock);
                let mut b = [0u8; 64];
                let Ok((n, from)) = cam.recv_from(&mut b) else { continue };
                let (head, body) = b[..n].split_at(8);
                let say = |kind: [u8; 2], l: &[u8]| {
                    let mut p = [&kind[..], &(l.len() as u16).to_be_bytes(), &head[4..8]].concat();
                    p.extend(l);
                    cam.send_to(&p, from).unwrap();
                };
                match body {
                    [1] => say([2, 1], &[1]),
                    [0x81, 0x09, 0x00, 0x02, _] => say([1, 0x11], &[0x90, 0x50, 0, 1, 5, 0x1E, 1, 0, 2, 0xFF]),
                    [0x81, 0x09, 0x06, 0x11, _] => say([1, 0x11], &[0x90, 0x50, 0x32, 0x32, 0xFF]),
                    [0x81, 0x09, 0x06, 0x12, _] => {
                        say([1, 0x11], &[0x90, 0x50, 0xF, 1, 2, 3, 4, 0, 0, 0xA, 0xB, 0xC, 0xFF])
                    }
                    [0x81, 0x09, 0x04, 0x00, _] => say([1, 0x11], &[0x90, 0x50, 2, 0xFF]),
                    [0x81, 0x09, 0x04, 0x47, _] => say([1, 0x11], &[0x90, 0x50, 1, 2, 3, 4, 0xFF]),
                    _ => {
                        seen.push(body.to_vec());
                        say([1, 0x11], &[0x90, 0x41, 0xFF]);
                        say([1, 0x11], &[0x90, 0x51, 0xFF]);
                    }
                }
            }
            std::mem::take(&mut seen)
        };
        go(&h, 250);
        assert_eq!(h.said("c1", &Accounts::default()), json!({ "online": true, "detail": "Sony FR7" }));
        h.power("c1", true);
        let l = go(&h, 100);
        assert!(l.contains(&vec![0x81, 1, 4, 0, 2, 0xFF]) && h.awake("c1") == Some(true), "{l:x?}");
        assert!(h.drive("c1", "claire", [1.0, 0.0, 0.0]));
        let l = go(&h, 100);
        assert!(l.contains(&vec![0x81, 1, 6, 1, 18, 1, 2, 3, 0xFF]), "{l:x?}");
        h.drive("c1", "claire", [0.0; 3]);
        let l = go(&h, 1600);
        assert!(l.contains(&vec![0x81, 1, 6, 1, 1, 1, 3, 3, 0xFF]), "{l:x?}");
        let (who, frame) = h.framed("c1").unwrap();
        assert_eq!((who.as_str(), frame.as_str()), ("claire", "f123400abc1234"));
        h.recall("c1", &frame);
        h.tally("c1", true);
        let l = go(&h, 200);
        assert!(l.contains(&vec![0x81, 1, 6, 2, 18, 0, 0xF, 1, 2, 3, 4, 0, 0, 0xA, 0xB, 0xC, 0xFF]), "{l:x?}");
        assert!(l.contains(&vec![0x81, 1, 4, 0x47, 1, 2, 3, 4, 0xFF]));
        assert!(l.contains(&vec![0x81, 1, 0x7E, 1, 0xA, 0, 2, 0xFF]));
        // Le doigt parti sans prévenir : elle s'arrête.
        h.drive("c1", "claire", [0.0, 1.0, 0.0]);
        let l = go(&h, 1300);
        assert_eq!(l.iter().rfind(|b| b[..4] == [0x81, 1, 6, 1]).unwrap()[6..8], [3, 3]);
        // Débranchée.
        h.set([].into_iter());
        assert_eq!(h.said("c1", &Accounts::default())["error"], "Adresse à donner");
    }
}
