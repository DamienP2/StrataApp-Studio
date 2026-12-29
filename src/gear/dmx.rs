//! Un node DMX piloté directement (sACN ou Art-Net) : ce que donne chaque projecteur dans une ambiance, les fondus, et
//! l'envoi. Studio n'envoie que les univers du plan d'adressage, et seulement tant qu'une ambiance est allumée : éteint,
//! il se tait et une autre console reprend le plateau.
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use crate::{
    rig::{Fixture, Lights, Look},
    App,
};

const SACN: u16 = 5568;
const ARTNET: u16 = 6454;
/// Quarante trames par seconde pendant un fondu ; ensuite, de quoi rester la source du node.
const TICK: Duration = Duration::from_millis(25);
const IDLE: Duration = Duration::from_millis(800);
/// Un projecteur à repérer clignote ce temps-là.
const BLINK: Duration = Duration::from_millis(3600);
/// Un essai tient tant que la page le redemande.
const HOLD: Duration = Duration::from_secs(10);

type Frames = BTreeMap<u16, Vec<f32>>;

#[derive(Default)]
struct Want {
    /// L'ambiance demandée ; vide : éteint. Et le niveau des projecteurs que l'émission change.
    scene: String,
    levels: BTreeMap<String, u8>,
    /// Un essai depuis les réglages, avec des lumières peut-être pas enregistrées.
    look: Option<(Lights, String, Instant)>,
    blink: Option<(Lights, String, Instant)>,
}

/// Ce que Studio demande au node.
#[derive(Default)]
pub struct Dmx {
    want: Mutex<Want>,
    wake: Condvar,
}

impl Dmx {
    fn set(&self, f: impl FnOnce(&mut Want)) {
        f(&mut self.want.lock().unwrap());
        self.wake.notify_all();
    }

    pub fn scene(&self, id: &str) {
        self.set(|w| w.scene = id.into());
    }

    pub fn look(&self, l: Lights, id: &str) {
        self.set(|w| w.look = Some((l, id.into(), Instant::now())));
    }

    pub fn locate(&self, l: Lights, id: &str) {
        self.set(|w| w.blink = Some((l, id.into(), Instant::now())));
    }

    pub fn levels(&self, l: BTreeMap<String, u8>) {
        self.set(|w| w.levels = l);
    }

    pub fn stop(&self) {
        self.set(|w| (w.look, w.blink) = (None, None));
    }
}

/// La couleur d'un blanc, de 0 à 1 (approximation du corps noir).
fn kelvin(k: f32) -> [f32; 3] {
    let t = k.clamp(1000.0, 20_000.0) / 100.0;
    let r = if t <= 66.0 { 255.0 } else { 329.7 * (t - 60.0).powf(-0.133_2) };
    let g = if t <= 66.0 { 99.47 * t.ln() - 161.12 } else { 288.12 * (t - 60.0).powf(-0.075_5) };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.52 * (t - 10.0).ln() - 305.04
    };
    [r, g, b].map(|v| (v / 255.0).clamp(0.0, 1.0))
}

fn rgb(hex: &str) -> Option<[f32; 3]> {
    let n = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    Some([n >> 16, n >> 8, n].map(|v| (v & 255) as f32 / 255.0))
}

/// Les canaux d'un projecteur.
fn channels(f: &Fixture, l: &Look) -> Vec<f32> {
    let has = |c: &str| f.channels.iter().any(|x| x == c);
    let level = l.level.min(100) as f32 / 100.0;
    let color = rgb(&l.color).filter(|_| has("r"));
    // Du blanc sur un projecteur qui n'a que des couleurs : elles le composent.
    let mixed = color.or((has("r") && !has("cct")).then(|| kelvin(l.white as f32)));
    let mut c = mixed.unwrap_or([0.0; 3]);
    let mut w = 0.0;
    if color.is_none() && has("w") && mixed.is_some() {
        w = c.iter().copied().fold(1.0, f32::min);
        c = c.map(|v| v - w);
    }
    // Sans canal d'intensité, ce sont les couleurs qui baissent.
    let dim = if has("dim") { 1.0 } else { level };
    let [k0, k1] = f.white.map(|k| k as f32);
    let cct = if k0 == k1 { 0.0 } else { ((l.white as f32 - k0) / (k1 - k0)).clamp(0.0, 1.0) };
    f.channels
        .iter()
        .map(|x| match x.as_str() {
            "dim" => level * 255.0,
            "cct" => cct * 255.0,
            // Ni vert ni magenta : le milieu.
            "gm" => 128.0,
            "x" => color.map_or(0.0, |_| 255.0),
            "r" => c[0] * dim * 255.0,
            "g" => c[1] * dim * 255.0,
            "b" => c[2] * dim * 255.0,
            "w" => w * dim * 255.0,
            n => n.parse().unwrap_or(0.0),
        })
        .collect()
}

/// Le dernier réglage de chaque projecteur : en s'éteignant, il garde sa couleur.
type Held = BTreeMap<String, Look>;

/// Les univers d'une ambiance ; sans elle, tout est éteint.
fn frames(
    l: &Lights,
    scene: &str,
    held: &Held,
    levels: &BTreeMap<String, u8>,
    blink: Option<(&str, bool)>,
) -> Frames {
    let looks = l.scenes.iter().find(|s| s.id == scene).map_or(&[][..], |s| &s.looks);
    let mut out = Frames::new();
    for f in &l.fixtures {
        let dark = || Look { level: 0, ..held.get(&f.id).cloned().unwrap_or(Look { white: 4300, ..Look::default() }) };
        let mut look = looks.iter().find(|x| x.fixture == f.id).cloned().unwrap_or_else(dark);
        if let Some(n) = levels.get(&f.id).filter(|_| !scene.is_empty()) {
            look.level = *n;
        }
        if let Some((_, on)) = blink.filter(|(id, _)| *id == f.id) {
            look.level = if on { 100 } else { 0 };
        }
        let u = out.entry(f.universe).or_insert_with(|| vec![0.0; 512]);
        for (i, v) in channels(f, &look).into_iter().enumerate() {
            if let Some(x) = u.get_mut((f.address as usize + i).wrapping_sub(1)) {
                *x = v;
            }
        }
    }
    out
}

/// Une trame sACN (ANSI E1.31).
fn sacn(cid: &[u8; 16], universe: u16, priority: u8, seq: u8, last: bool, data: &[u8; 512]) -> Vec<u8> {
    let mut b = Vec::with_capacity(638);
    b.extend([0, 0x10, 0, 0]);
    b.extend(b"ASC-E1.17\0\0\0");
    b.extend([0x72, 0x6e, 0, 0, 0, 4]);
    b.extend(cid);
    b.extend([0x72, 0x58, 0, 0, 0, 2]);
    b.extend(b"Strata Studio");
    b.resize(108, 0);
    b.extend([priority, 0, 0, seq, if last { 0x40 } else { 0 }]);
    b.extend(universe.to_be_bytes());
    b.extend([0x72, 0x0b, 2, 0xa1, 0, 0, 0, 1, 2, 1, 0]);
    b.extend(data);
    b
}

/// Une trame Art-Net 4. L'univers 1 de Studio est le premier du node (0).
fn artnet(universe: u16, seq: u8, data: &[u8; 512]) -> Vec<u8> {
    let mut b = b"Art-Net\0".to_vec();
    b.extend([0, 0x50, 0, 14, seq.max(1), 0]);
    b.extend((universe.saturating_sub(1) & 0x7fff).to_le_bytes());
    b.extend([2, 0]);
    b.extend(data);
    b
}

/// Où part un univers.
fn to(l: &Lights, universe: u16) -> Result<SocketAddr, String> {
    if l.protocol != "artnet" && l.multicast {
        let [hi, lo] = universe.to_be_bytes();
        return Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, hi, lo)), SACN));
    }
    super::at(&l.address, if l.protocol == "artnet" { ARTNET } else { SACN })
}

/// La prise d'où partent les trames ; en multicast, celle de la carte qui voit le node.
fn open(l: &Lights) -> Result<UdpSocket, String> {
    let e = |e: std::io::Error| e.to_string();
    let any = UdpSocket::bind("0.0.0.0:0").map_err(e)?;
    if !l.multicast || l.protocol == "artnet" || l.address.is_empty() {
        return Ok(any);
    }
    any.connect(super::at(&l.address, SACN)?).map_err(e)?;
    UdpSocket::bind((any.local_addr().map_err(e)?.ip(), 0)).map_err(e)
}

/// La même source d'un démarrage à l'autre.
fn source(studio: &str) -> [u8; 16] {
    let machine = std::fs::read_to_string("/etc/machine-id").unwrap_or_default();
    let mut id = md5::compute(format!("strata-studio {} {studio}", machine.trim())).0;
    id[6] = id[6] & 0x0f | 0x30;
    id[8] = id[8] & 0x3f | 0x80;
    id
}

/// Où part une liaison ; elle se rouvre quand ça change.
type Way = (String, String, bool);

struct Sender {
    way: Way,
    sock: UdpSocket,
    lights: Lights,
    seq: BTreeMap<u16, u8>,
}

impl Sender {
    fn send(&mut self, cid: &[u8; 16], now: &Frames, last: bool) -> Result<(), String> {
        for (u, v) in now {
            let mut data = [0u8; 512];
            data.iter_mut().zip(v).for_each(|(d, v)| *d = v.round().clamp(0.0, 255.0) as u8);
            let seq = self.seq.entry(*u).or_default();
            *seq = seq.wrapping_add(1);
            let art = self.lights.protocol == "artnet";
            if art && *seq == 0 {
                *seq = 1;
            }
            let b = if art { artnet(*u, *seq, &data) } else { sacn(cid, *u, self.lights.priority, *seq, last, &data) };
            self.sock.send_to(&b, to(&self.lights, *u)?).map_err(|_| "Le node n’est pas joignable".to_string())?;
        }
        Ok(())
    }

    /// Rend les univers : le node n'attend plus Studio.
    fn end(&mut self, cid: &[u8; 16], now: &Frames) {
        if self.lights.protocol != "artnet" {
            for _ in 0..3 {
                let _ = self.send(cid, now, true);
            }
        }
    }
}

fn mix(from: &Frames, to: &Frames, t: f32) -> Frames {
    let one = |u: &u16, b: &Vec<f32>| {
        let a = from.get(u);
        b.iter().enumerate().map(|(i, b)| a.map_or(0.0, |a| a[i]) * (1.0 - t) + b * t).collect()
    };
    to.iter().map(|(u, b)| (*u, one(u, b))).collect()
}

/// Le fil des lumières d'un studio.
pub fn run(app: &Arc<App>) {
    let cid = source(&app.id);
    let mut held = Held::new();
    let mut link: Option<Sender> = None;
    // Studio vient de repartir : l'ambiance en cours continue, sans repasser par le noir.
    let mut was = app.scene.lock().unwrap().clone();
    app.dmx.scene(&was);
    app.dim();
    let levels = app.dmx.want.lock().unwrap().levels.clone();
    let mut now = frames(&app.studio().lights, &was, &held, &levels, None);
    let (mut from, mut goal) = (now.clone(), now.clone());
    let (mut since, mut fade, mut sent) = (Instant::now(), Duration::ZERO, None::<Instant>);
    loop {
        if app.gone() {
            if let Some(mut l) = link.take() {
                l.end(&cid, &now);
            }
            return;
        }
        let st = app.studio();
        let (lights, scene, levels, blink, trying) = {
            let mut w = app.dmx.want.lock().unwrap();
            w.look = w.look.take().filter(|l| l.2.elapsed() < HOLD);
            w.blink = w.blink.take().filter(|b| b.2.elapsed() < BLINK);
            let blink =
                w.blink.as_ref().map(|(l, id, at)| (l.clone(), id.clone(), at.elapsed().as_millis() / 300 % 2 == 0));
            let trying = w.look.is_some() || blink.is_some();
            match (&w.look, &blink) {
                (Some((l, id, _)), _) => (l.clone(), id.clone(), BTreeMap::new(), blink, trying),
                (_, Some((l, ..))) => (l.clone(), w.scene.clone(), w.levels.clone(), blink, trying),
                _ => (st.lights.clone(), w.scene.clone(), w.levels.clone(), blink, trying),
            }
        };
        let node = lights.kind == "node";
        // Une ambiance retirée du Core, ou celle d'une autre console : rien à allumer.
        let scene = if lights.scenes.iter().any(|s| s.id == scene) { scene } else { String::new() };
        for x in lights.scenes.iter().filter(|s| s.id == scene).flat_map(|s| &s.looks) {
            held.insert(x.fixture.clone(), x.clone());
        }
        let next = if node {
            frames(&lights, &scene, &held, &levels, blink.as_ref().map(|(_, id, on)| (id.as_str(), *on)))
        } else {
            Frames::new()
        };
        // Rien d'allumé, et plus rien à éteindre : Studio se tait.
        let idle = scene.is_empty() && !trying && now == next;
        if !node || idle {
            if let Some(mut l) = link.take() {
                if !node {
                    now.values_mut().for_each(|v| v.fill(0.0));
                    let _ = l.send(&cid, &now, false);
                }
                l.end(&cid, &now);
                sent = None;
            }
            (now, from, goal) = (next.clone(), next.clone(), next);
            was = scene;
            let w = app.dmx.want.lock().unwrap();
            if (w.scene == was || !node) && w.look.is_none() && w.blink.is_none() {
                drop(app.dmx.wake.wait_timeout(w, Duration::from_millis(400)));
            }
            continue;
        }
        if next != goal {
            let of = |id: &str| lights.scenes.iter().find(|s| s.id == id).map(|s| Duration::from_millis(s.fade as u64));
            // Une ambiance arrive avec son fondu ; éteindre prend celui de l'ambiance quittée ; un réglage est immédiat.
            fade = match () {
                _ if trying => Duration::ZERO,
                _ if scene == was => fade.saturating_sub(since.elapsed()).min(Duration::from_millis(300)),
                _ if scene.is_empty() => of(&was).unwrap_or_default(),
                _ => of(&scene).unwrap_or_default(),
            };
            (from, goal, since) = (now.clone(), next, Instant::now());
        }
        was = scene;
        let t = if fade.is_zero() { 1.0 } else { (since.elapsed().as_secs_f32() / fade.as_secs_f32()).min(1.0) };
        let step = if t >= 1.0 { goal.clone() } else { mix(&from, &goal, t) };
        let moved = step != now;
        now = step;
        let way: Way = (lights.protocol.clone(), lights.address.clone(), lights.multicast);
        if link.as_ref().is_none_or(|l| l.way != way) {
            if let Some(mut l) = link.take() {
                l.end(&cid, &now);
            }
            link = open(&lights).map(|sock| Sender { way, sock, lights: lights.clone(), seq: Default::default() }).ok();
        }
        if moved || sent.is_none_or(|t| t.elapsed() >= IDLE) {
            let said = link.as_mut().map_or(Err("Adresse inconnue".into()), |l| {
                l.lights = lights;
                l.send(&cid, &now, false)
            });
            if !trying {
                *app.dark.lock().unwrap() = said.err();
            }
            sent = Some(Instant::now());
        }
        let rest = if t < 1.0 || blink.is_some() { TICK } else { Duration::from_millis(100) };
        let w = app.dmx.want.lock().unwrap();
        drop(app.dmx.wake.wait_timeout(w, rest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Scene;

    fn fixture(id: &str, address: u16, channels: &[&str]) -> Fixture {
        let channels = channels.iter().map(|c| c.to_string()).collect();
        Fixture { id: id.into(), universe: 1, address, channels, white: [2800, 10_000], ..Fixture::default() }
    }

    fn look(id: &str, level: u8, white: u16, color: &str) -> Look {
        Look { fixture: id.into(), level, white, color: color.into() }
    }

    #[test]
    fn what_each_fixture_receives() {
        let sky = fixture("a", 1, &["dim", "cct", "gm", "x", "r", "g", "b", "w", "0"]);
        let v = |f: &Fixture, l: Look| channels(f, &l).iter().map(|v| v.round() as u8).collect::<Vec<_>>();
        assert_eq!(v(&sky, look("a", 100, 6400, "")), [255, 128, 128, 0, 0, 0, 0, 0, 0]);
        assert_eq!(v(&sky, look("a", 50, 2800, "#ff8000")), [128, 0, 128, 255, 255, 128, 0, 0, 0]);
        // Sans canal d'intensité.
        assert_eq!(v(&fixture("a", 1, &["r", "g", "b"]), look("a", 50, 0, "#ff0000")), [128, 0, 0]);
        // Un blanc fait de couleurs, chaud puis froid.
        let warm = v(&fixture("a", 1, &["dim", "r", "g", "b"]), look("a", 100, 3000, ""));
        let cold = v(&fixture("a", 1, &["dim", "r", "g", "b"]), look("a", 100, 9000, ""));
        assert!(warm[1] == 255 && warm[3] < 130 && cold[3] == 255 && cold[1] < 230, "{warm:?} {cold:?}");
        // Le blanc du projecteur d'abord.
        assert!(v(&fixture("a", 1, &["r", "g", "b", "w"]), look("a", 100, 6500, ""))[3] > 240);
        // Une température que le projecteur n'a pas : la plus proche.
        assert_eq!(v(&fixture("a", 1, &["dim", "cct"]), look("a", 10, 1500, ""))[1], 0);
    }

    #[test]
    fn an_ambiance_and_its_fade() {
        let l = Lights {
            kind: "node".into(),
            fixtures: vec![fixture("a", 1, &["dim", "cct"]), fixture("b", 511, &["dim", "cct"])],
            scenes: vec![Scene { id: "s".into(), looks: vec![look("b", 100, 10_000, "")], ..Scene::default() }],
            ..Lights::default()
        };
        // Un projecteur réglé à la main dans l'émission ; pas quand tout est éteint.
        let hand = BTreeMap::from([("a".to_string(), 0u8)]);
        assert_eq!(frames(&l, "s", &Held::new(), &hand, None)[&1][0], 0.0);
        assert_eq!(frames(&l, "", &Held::new(), &BTreeMap::from([("a".into(), 80)]), None)[&1][0], 0.0);
        let on = frames(&l, "s", &Held::new(), &BTreeMap::new(), None);
        assert_eq!((on[&1][0], on[&1][510], on[&1][511]), (0.0, 255.0, 255.0));
        assert_eq!(frames(&l, "", &Held::new(), &BTreeMap::new(), Some(("a", true)))[&1][0], 255.0);
        let half = mix(&frames(&l, "", &Held::new(), &BTreeMap::new(), None), &on, 0.5);
        assert_eq!(half[&1][510], 127.5);
        // En s'éteignant, il garde sa teinte.
        let held = Held::from([("b".to_string(), l.scenes[0].looks[0].clone())]);
        let off = frames(&l, "", &held, &BTreeMap::new(), None);
        assert_eq!((off[&1][510], off[&1][511]), (0.0, 255.0));
    }

    #[test]
    fn the_frames_as_a_node_reads_them() {
        let mut data = [0u8; 512];
        (data[0], data[511]) = (255, 7);
        let b = sacn(&[9; 16], 258, 90, 3, false, &data);
        assert_eq!(b.len(), 638);
        assert_eq!(
            (&b[4..13], &b[44..57], b[108], b[111], b[112]),
            (&b"ASC-E1.17"[..], &b"Strata Studio"[..], 90, 3, 0)
        );
        assert_eq!(
            (&b[113..118], b[123], b[124], b[125], b[126], b[637]),
            (&[1, 2, 0x72, 0x0b, 2][..], 2, 1, 0, 255, 7)
        );
        assert_eq!(sacn(&[9; 16], 1, 90, 3, true, &data)[112], 0x40);
        let a = artnet(18, 1, &data);
        assert_eq!(
            (a.len(), &a[..18]),
            (530, &[b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, 0x50, 0, 14, 1, 0, 17, 0, 2, 0][..])
        );
        assert_eq!((a[18], a[529]), (255, 7));
        let l = Lights { multicast: true, protocol: "sacn".into(), ..Lights::default() };
        assert_eq!(to(&l, 258).unwrap().to_string(), "239.255.1.2:5568");
    }
}
