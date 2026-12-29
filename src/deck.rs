//! Les Stream Deck branchés sur le réseau (Network Dock, Stream Deck Studio) : une commande du studio, sans ordinateur
//! ni logiciel d'Elgato. Studio dessine les touches selon ce qui se passe et reçoit les appuis, sur le port TCP 5343.
//!
//! Avant : l'émission, l'essai de chacun, Commencer. Pendant : les caméras en image, les gestes du tournage.
use std::{
    collections::{HashMap, VecDeque},
    io::{ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    ops::Range,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::{
    core::Hand,
    dests, engine, guide, insert, live,
    model::Person,
    now_ms,
    paint::{rgb, Align, Cache, Canvas, Color, Face, Icon, WHITE},
    power,
    scale::Pic,
    screen, takes, App,
};

const PORT: u16 = 5343;
const LOST: Duration = Duration::from_secs(5);
/// Maintenir : terminer, passer en direct.
const HOLD: Duration = Duration::from_millis(1200);

/// Un modèle : ses touches, leur image.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Model {
    name: &'static str,
    cols: usize,
    rows: usize,
    w: usize,
    h: usize,
    /// L'image est montée à l'envers.
    flip: bool,
    /// Les plus petits : des BMP, tournés d'un quart.
    mini: bool,
}

fn model(product: u16) -> Option<Model> {
    let m = |name, cols, rows, w, h| Model { name, cols, rows, w, h, flip: true, mini: false };
    Some(match product {
        0x0063 | 0x0090 | 0x00B3 | 0x00B8 => Model { mini: true, ..m("Stream Deck Mini", 3, 2, 80, 80) },
        0x006D | 0x0080 | 0x00A5 | 0x00B9 | 0x00E4 => m("Stream Deck", 5, 3, 72, 72),
        0x006C | 0x008F | 0x00BA => m("Stream Deck XL", 8, 4, 96, 96),
        0x0084 => Model { flip: false, ..m("Stream Deck +", 4, 2, 120, 120) },
        0x009A => m("Stream Deck Neo", 4, 2, 96, 96),
        0x00AA => Model { flip: false, ..m("Stream Deck Studio", 16, 2, 144, 112) },
        0x00C6 => m("Stream Deck + XL", 9, 4, 112, 112),
        _ => return None,
    })
}

/// Un message reçu : s'il vient tel quel de l'appareil branché derrière le port, et ce qu'il dit.
type Said = (bool, Vec<u8>);

/// Une connexion. Deux façons de parler selon l'âge du programme de l'appareil : la première réponse dit laquelle.
struct Link {
    s: TcpStream,
    buf: Vec<u8>,
    cora: Option<bool>,
    heard: Instant,
    turn: u32,
    /// L'appareil branché derrière (et non le socle lui-même).
    child: bool,
}

const CORA: [u8; 4] = [0x43, 0x93, 0x8A, 0x41];
const VERBATIM: u16 = 0x8000;
const ACK: u16 = 0x0200;

impl Link {
    fn open(host: &str, port: u16) -> Result<Link, String> {
        let to = (host, port).to_socket_addrs().ok().and_then(|mut l| l.find(|a| a.is_ipv4()));
        let to = to.ok_or("Adresse introuvable")?;
        let s = TcpStream::connect_timeout(&to, Duration::from_secs(3)).map_err(|_| "Ne répond pas")?;
        let _ = s.set_nodelay(true);
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        Ok(Link { s, buf: vec![], cora: None, heard: Instant::now(), turn: 0, child: false })
    }

    fn send(&mut self, flags: u16, op: u8, id: u32, body: &[u8]) -> Result<(), String> {
        let p = if self.cora == Some(true) {
            let mut p = Vec::with_capacity(16 + body.len());
            p.extend(CORA);
            p.extend(flags.to_le_bytes());
            p.extend([op, 0]);
            p.extend(id.to_le_bytes());
            p.extend((body.len() as u32).to_le_bytes());
            p.extend(body);
            p
        } else {
            let mut p = body.to_vec();
            p.resize(1024, 0);
            p
        };
        self.s.write_all(&p).map_err(|_| "La connexion est coupée".into())
    }

    /// Demande au socle (`host`), ou à l'appareil branché derrière.
    fn ask(&mut self, cmd: u8, host: bool) -> Result<(), String> {
        self.turn += 1;
        if host {
            self.send(0, 2, self.turn, &[3, cmd])
        } else {
            self.send(VERBATIM, 2, self.turn, &[cmd])
        }
    }

    /// Ce qui est arrivé, sans attendre plus que `wait` ; répond aux « es-tu là ? ».
    fn poll(&mut self, wait: Duration) -> Result<Vec<Said>, String> {
        let _ = self.s.set_read_timeout(Some(wait.max(Duration::from_millis(1))));
        let mut b = [0u8; 4096];
        match self.s.read(&mut b) {
            Ok(0) => return Err("La connexion est coupée".into()),
            Ok(n) => {
                self.heard = Instant::now();
                self.buf.extend(&b[..n]);
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return Err("La connexion est coupée".into()),
        }
        if self.heard.elapsed() > LOST {
            return Err("Ne répond plus".into());
        }
        let mut out = vec![];
        while let Some((flags, op, id, p)) = self.cut() {
            if p.len() > 5 && p[..2] == [1, 0x0A] {
                if self.cora == Some(true) {
                    let mut a = [0u8; 32];
                    (a[0], a[1], a[2]) = (3, 0x1A, p[5]);
                    self.send(ACK, op, id, &a)?;
                } else {
                    self.child |= p.len() > 6 && p[2] >= 3 && p[6] == 1;
                    self.send(0, 0, 0, &[3, 0x1A, p[5]])?;
                }
                continue;
            }
            out.push((flags & VERBATIM != 0, p));
        }
        Ok(out)
    }

    /// Le prochain message entier.
    fn cut(&mut self) -> Option<(u16, u8, u32, Vec<u8>)> {
        if self.cora.is_none() && self.buf.len() >= 4 {
            self.cora = Some(self.buf[..4] == CORA);
        }
        if self.cora? {
            // Repris au prochain début de message si quelque chose s'est perdu.
            let at = self.buf.windows(4).position(|w| w == CORA)?;
            self.buf.drain(..at);
            let b = self.buf.get(..16)?;
            let long = u32::from_le_bytes([b[12], b[13], b[14], b[15]]) as usize;
            if long > 1 << 20 {
                self.buf.drain(..4);
                return self.cut();
            }
            let head = (u16::from_le_bytes([b[4], b[5]]), b[6], u32::from_le_bytes([b[8], b[9], b[10], b[11]]));
            let p = self.buf.get(16..16 + long)?.to_vec();
            self.buf.drain(..16 + long);
            Some((head.0, head.1, head.2, p))
        } else {
            let p = self.buf.get(..512)?.to_vec();
            self.buf.drain(..512);
            Some((0, 0, 0, p))
        }
    }
}

fn word(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

/// Ce qui est branché derrière : son modèle, son port ; None : rien.
fn behind(p: &[u8]) -> Option<(u16, u16)> {
    (p.get(4) == Some(&2)).then(|| (word(p, 28), word(p, 126)))
}

/// Qui répond : un appareil avec ses touches, ou un socle et le port de ce qui y est branché.
fn meet(l: &mut Link, stop: &AtomicBool) -> Result<(u16, Option<u16>), String> {
    let t = Instant::now();
    let (mut asked, mut product) = (false, None);
    while t.elapsed() < Duration::from_secs(6) && !stop.load(Ordering::Relaxed) {
        for (raw, p) in l.poll(Duration::from_millis(50))? {
            match p[..] {
                [1, 0x0B, ..] => {
                    let b = behind(&p);
                    if l.child {
                        return Ok((b.ok_or("Aucun Stream Deck n’est branché sur le socle")?.0, None));
                    }
                    if let Some(k) = product {
                        return Ok((k, b.map(|b| b.1)));
                    }
                }
                [3, 0x80, ..] if !raw && product.is_none() => {
                    product = Some(word(&p, 14));
                    if product != Some(0xFFFF) {
                        return Ok((word(&p, 14), None));
                    }
                    l.ask(0x1C, true)?;
                }
                [8 | 0xA1, ..] if product.is_none() && !l.child => {
                    l.child = true;
                    l.ask(0x1C, true)?;
                }
                _ => {}
            }
        }
        if l.cora.is_some() && !asked {
            asked = true;
            if l.child {
                l.ask(0x1C, true)?;
            } else {
                l.ask(0x80, true)?;
                l.ask(8, false)?;
                l.ask(0xA1, false)?;
            }
        }
    }
    Err("Ce n’est pas un Stream Deck".into())
}

/// Un appareil tenu par un studio.
pub struct Deck {
    address: String,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Value>>,
}

impl Deck {
    /// Pour la page du Core.
    pub fn said(&self) -> Value {
        self.state.lock().unwrap().clone()
    }
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Tient les Stream Deck que le Core donne à ce studio, et eux seuls.
pub fn follow(app: &Arc<App>) {
    let s = app.studio();
    let want: HashMap<&str, &str> = s
        .controls
        .iter()
        .filter(|c| c.kind == "deck" && !c.address.is_empty())
        .map(|c| (c.id.as_str(), c.address.as_str()))
        .collect();
    let mut l = app.decks.lock().unwrap();
    l.retain(|id, d| want.get(id.as_str()) == Some(&d.address.as_str()));
    for (id, a) in want {
        l.entry(id.into()).or_insert_with(|| hold(app, a));
    }
}

/// Le studio s'en va : ses touches s'éteignent.
pub fn stop(app: &App) {
    app.decks.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(300));
}

fn hold(app: &Arc<App>, address: &str) -> Arc<Deck> {
    let state = Arc::new(Mutex::new(json!({ "online": false })));
    let d = Arc::new(Deck { address: address.into(), stop: Default::default(), state: state.clone() });
    let (app, stop, a) = (app.clone(), d.stop.clone(), address.to_string());
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let e = serve(&app, &a, &stop, &state).err().unwrap_or_default();
            *state.lock().unwrap() = json!({ "online": false, "error": e });
            for _ in 0..30 {
                if !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
    d
}

fn serve(app: &Arc<App>, address: &str, stop: &AtomicBool, state: &Mutex<Value>) -> Result<(), String> {
    let (host, port) = address.rsplit_once(':').map_or((address, PORT), |(h, p)| (h, p.parse().unwrap_or(PORT)));
    let mut l = Link::open(host, port)?;
    let (mut product, child) = meet(&mut l, stop)?;
    // Le socle reste ouvert : il dit quand son appareil est débranché.
    let mut dock = None;
    if product == 0xFFFF {
        let port = child.filter(|p| *p > 0).ok_or("Aucun Stream Deck n’est branché sur le socle")?;
        let mut c = Link::open(host, port)?;
        product = meet(&mut c, stop)?.0;
        dock = Some(std::mem::replace(&mut l, c));
    }
    let m = model(product).ok_or("Ce modèle n’est pas pris en charge")?;
    tracing::info!("{}: {address}", m.name);
    *state.lock().unwrap() = json!({ "online": true, "detail": format!("{}, {} touches", m.name, m.cols * m.rows) });
    // La pleine lumière, ou presque.
    let bright = if m.mini { vec![5, 0x55, 0xAA, 0xD1, 1, 80] } else { vec![3, 8, 80] };
    feature(&mut l, &bright)?;
    let mut b = Board::new(m);
    while !stop.load(Ordering::Relaxed) {
        if let Some(d) = &mut dock {
            for (_, p) in d.poll(Duration::from_millis(1))? {
                if p.starts_with(&[1, 0x0B]) && behind(&p).is_none() {
                    return Err("Aucun Stream Deck n’est branché sur le socle".into());
                }
            }
        }
        for (_, p) in l.poll(Duration::from_millis(20))? {
            if let Some(d) = pressed(&m, &p) {
                b.press(app, &d);
            }
        }
        for (key, px) in b.draw(app) {
            send_key(&mut l, &m, key, &px)?;
        }
    }
    let logo = if m.mini { vec![0x0B, 0x63] } else { vec![3, 2] };
    let _ = feature(&mut l, &logo);
    Ok(())
}

fn feature(l: &mut Link, b: &[u8]) -> Result<(), String> {
    let mut b = b.to_vec();
    b.resize(32, 0);
    l.send(VERBATIM, 1, 0, &b)
}

/// Les touches enfoncées.
fn pressed(m: &Model, p: &[u8]) -> Option<Vec<bool>> {
    let n = m.cols * m.rows;
    let l = if m.mini { p.get(1..1 + n) } else { p.get(4..4 + n).filter(|_| p[1] == 0) }?;
    (p[0] == 1).then(|| l.iter().map(|k| *k != 0).collect())
}

/// Une image de touche (UYVY), dans la forme que veut l'appareil.
fn picture(m: &Model, px: &[u8]) -> Option<Vec<u8>> {
    if !m.mini {
        let mut b = px.to_vec();
        if m.flip {
            // Un demi-tour : les couples à l'envers, et leurs deux points échangés.
            for (o, i) in b.as_chunks_mut::<4>().0.iter_mut().zip(px.as_chunks::<4>().0.iter().rev()) {
                *o = [i[0], i[3], i[2], i[1]];
            }
        }
        return live::small(&b, m.w, m.h, 88);
    }
    let (w, h) = (m.w, m.h);
    let bytes = w * h * 3;
    let mut o = Vec::with_capacity(54 + bytes);
    o.extend(b"BM");
    o.extend((bytes as u32 + 54).to_le_bytes());
    o.extend([0; 4]);
    for v in [54u32, 40, h as u32, w as u32, 1 | (24 << 16), 0, bytes as u32, 2835, 2835, 0, 0] {
        o.extend(v.to_le_bytes());
    }
    for y in 0..w {
        for x in 0..h {
            // Un quart de tour, et de bas en haut.
            let (sx, sy) = (w - 1 - y, x);
            let p = &px[(sy * w + (sx & !1)) * 2..][..4];
            let (c, d, e) = (1.164 * (p[1 + 2 * (sx & 1)] as f32 - 16.0), p[0] as f32 - 128.0, p[2] as f32 - 128.0);
            o.extend(
                [c + 2.112 * d, c - 0.213 * d - 0.533 * e, c + 1.793 * e].map(|v| v.round().clamp(0.0, 255.0) as u8),
            );
        }
    }
    Some(o)
}

fn send_key(l: &mut Link, m: &Model, key: usize, px: &[u8]) -> Result<(), String> {
    let Some(b) = picture(m, px) else { return Ok(()) };
    let head = if m.mini { 16 } else { 8 };
    let parts = b.len().div_ceil(1024 - head);
    for (i, c) in b.chunks(1024 - head).enumerate() {
        let (last, n) = ((i + 1 == parts) as u8, c.len() as u16);
        let mut p = if m.mini {
            vec![2, 1, i as u8, 0, last, key as u8 + 1]
        } else {
            [&[2, 7, key as u8, last][..], &n.to_le_bytes(), &(i as u16).to_le_bytes()].concat()
        };
        p.resize(head, 0);
        p.extend(c);
        p.resize(1024, 0);
        l.send(VERBATIM, 0, 0, &p)?;
    }
    Ok(())
}

/// Ce que fait une touche.
#[derive(Clone, Debug, PartialEq)]
enum Do {
    Nothing,
    /// La liste des émissions, et d'elle en ouvrir une.
    Shows(bool),
    Open(String),
    /// L'essai de quelqu'un (vide : fini).
    Test(String),
    Now,
    Live(bool),
    Start,
    Cancel,
    Cut(String),
    Auto(bool),
    Mark(&'static str),
    Undo,
    Hold(bool),
    Over,
    More,
    /// Allumer, réessayer, continuer sans, éteindre, rester allumé.
    Power(&'static str),
    /// Une autre source : `full`, `side` ; vide : retirée.
    Source(String, &'static str),
    /// Un média (vide : l'arrêter) ; la liste des médias.
    Jingle(String),
    Jingles(bool),
    /// L'automatique reprend la main.
    Resume,
}

/// Un studio qui n'est pas prêt.
#[derive(Clone, Debug, PartialEq)]
enum Rest {
    Off,
    /// Combien d'appareils sont prêts, sur combien ; il en manque.
    Starting(usize, usize, bool),
    Ending,
}

#[derive(Clone, Debug, PartialEq)]
enum Face1 {
    /// Un pictogramme, un mot.
    Sign(Icon, String),
    /// Un grand chiffre, un mot.
    Big(String, String),
    /// Une caméra : son image, son nom.
    Cam(String, String),
    /// Un nom, et ce qu'il en est dessous.
    Name(String, String),
}

#[derive(Clone, Debug, PartialEq)]
struct Key {
    does: Do,
    face: Face1,
    /// Le fond ; le bord de ce qui est à l'antenne ou choisi.
    back: Color,
    edge: Option<Color>,
    ink: Color,
    /// À maintenir.
    long: bool,
}

const BACK: Color = rgb(0x171a26);
const DIM: Color = rgb(0x8b90a5);
const RED: Color = rgb(0xe0284b);
const BLUE: Color = rgb(0x8fa3ff);
const GREEN: Color = rgb(0x3ddc84);
const AMBER: Color = rgb(0xffab5c);
const DARK: Color = rgb(0x0b1236);

fn key(does: Do, face: Face1) -> Key {
    Key { does, face, back: BACK, edge: None, ink: WHITE, long: false }
}

fn sign(does: Do, i: Icon, s: &str) -> Key {
    key(does, Face1::Sign(i, s.into()))
}

/// Ce que l'appareil doit savoir de ce qui se passe.
#[derive(Clone, Default, Debug)]
struct Now {
    show: Option<(String, String)>,
    shows: Vec<(String, String)>,
    people: Vec<(String, String, &'static str)>,
    who: String,
    /// Une sortie réseau est reliée.
    casts: bool,
    ready: bool,
    count: Option<i64>,
    roll: Option<Roll>,
    rest: Option<Rest>,
    /// Il va s'éteindre seul.
    soon: bool,
    /// Les autres sources de l'émission : leur nom, comment les montrer ; celle qui se voit.
    sources: Vec<(String, String, &'static str)>,
    source: String,
    jingles: Vec<(String, String)>,
    /// Le jingle qui passe, et ses secondes.
    playing: Option<(String, i64)>,
    /// La réalisation a la main.
    led: bool,
}

#[derive(Clone, Default, Debug)]
struct Roll {
    /// Une durée est prévue ; sans : `left` descend sous zéro, c'est le temps écoulé.
    long: bool,
    left: i64,
    live: bool,
    guided: bool,
    cams: Vec<(String, String)>,
    on: String,
    manual: bool,
    redo: bool,
    hold: bool,
}

fn first(p: &Person) -> String {
    p.first().to_string()
}

fn now(app: &App) -> Now {
    let c = app.config();
    let s = c.current();
    // Avant de tenir le guide : l'allumage le regarde aussi.
    let power = power::view(app);
    let g = app.guide.lock().unwrap();
    let mut n = Now {
        show: s.map(|s| (s.id.clone(), s.name.clone())),
        who: g.who.clone(),
        count: g.count.map(|c| c.0),
        ready: app.out.video.lock().unwrap().is_some(),
        ..Now::default()
    };
    let mut l: Vec<_> = c.shows.iter().filter(|s| !s.quick).collect();
    l.sort_by_key(|s| -s.last);
    n.shows = l.iter().map(|s| (s.id.clone(), s.name.clone())).collect();
    n.led = app.led().is_some();
    let i = app.insert.view();
    n.playing = i["jingle"].is_object().then(|| {
        let j = &i["jingle"];
        let at = j["at"].as_i64().unwrap_or(0);
        // Ni une image ni une boucle n'a de fin : depuis quand elle passe.
        let endless = j["still"] == true || j["repeat"] == true;
        let left = if endless { now_ms() - at } else { at + j["ms"].as_i64().unwrap_or(0) - now_ms() };
        (j["name"].as_str().unwrap_or("").into(), (left / 1000).max(0))
    });
    let rows = power["rows"].as_array().cloned().unwrap_or_default();
    n.rest = match power["mode"].as_str() {
        Some("on") => None,
        Some("starting") => {
            let ok = rows.iter().filter(|r| r["state"] == "ok").count();
            Some(Rest::Starting(ok, rows.len(), rows.iter().any(|r| r["state"] == "warn")))
        }
        Some("ending") => Some(Rest::Ending),
        _ => Some(Rest::Off),
    };
    n.soon = power["offAt"].is_i64();
    let Some(s) = s else { return n };
    n.jingles = s.jingles.iter().filter(|j| j.kind != "back").map(|j| (j.id.clone(), j.name.clone())).collect();
    let called = |id: &str| c.input(id).map(|i| i.name.clone()).filter(|n| !n.is_empty());
    let one = |(id, how): (String, insert::Doc)| (id.clone(), called(&id).unwrap_or("Source".into()), how.said());
    n.sources = insert::sources(app, s).into_iter().map(one).collect();
    n.source = app.insert.doc().1;
    let mut l: Vec<&Person> = s.people.iter().collect();
    l.sort_by_key(|p| !p.host);
    n.people = l.iter().map(|p| (p.id.clone(), first(p), g.tests.get(&p.id).map_or("", |t| t.state))).collect();
    let (redo, hold) = (g.redo.is_some(), g.hold.is_some());
    drop(g);
    n.casts = !dests::casts(app, s).is_empty();
    let r = app.roll.lock().unwrap().as_ref().map(|r| (r.zero, r.live));
    n.roll = r.map(|(zero, live)| {
        let on = app.air.lock().unwrap().cam.clone();
        // « Plateau · Invité 1 » : la touche est petite, la fin suffit.
        let short = |n: &str| n.rsplit(" · ").next().unwrap_or(n).to_string();
        let name = |id: String| (id.clone(), c.input(&id).map(|i| short(&i.name)).unwrap_or_default());
        Roll {
            long: s.minutes > 0,
            left: (zero + s.minutes as i64 * 60_000 - now_ms()) / 1000,
            live: screen::is_live(app, live, Some(s)),
            guided: live.is_some(),
            cams: app.cams(s).into_iter().map(name).collect(),
            on,
            manual: s.manual,
            redo,
            hold,
        }
    });
    n
}

/// 12:05, ou 1 h 05.
fn time(s: i64) -> String {
    let s = s.abs();
    if s >= 3600 {
        format!("{}h{:02}", s / 3600, s / 60 % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// `l` dans `n` places ; ce qui dépasse se feuillette avec la dernière.
fn pages(mut l: Vec<Key>, n: usize, page: usize) -> Vec<Option<Key>> {
    if l.len() > n && n > 0 {
        let per = (n - 1).max(1);
        let all = l.len().div_ceil(per);
        let at = page % all;
        l = l.into_iter().skip(at * per).take(per).collect();
        let mut o: Vec<_> = l.into_iter().map(Some).collect();
        o.resize(n - 1, None);
        o.push(Some(sign(Do::More, Icon::Right, &format!("{}/{all}", at + 1))));
        return o;
    }
    let mut o: Vec<_> = l.into_iter().map(Some).collect();
    o.resize(n, None);
    o
}

/// Les touches, de gauche à droite et de haut en bas.
fn layout(n: usize, w: &Now, live: bool, shows: bool, page: usize) -> Vec<Option<Key>> {
    let (first, mid, last): (Vec<Key>, Vec<Key>, Vec<Key>) = if let Some(at) = w.count {
        let s = ((at - now_ms()) as f32 / 1000.0).ceil().max(1.0) as i64;
        let k = Key { back: BLUE, ink: DARK, ..key(Do::Nothing, Face1::Big(s.to_string(), String::new())) };
        (vec![k], vec![], vec![sign(Do::Cancel, Icon::Undo, "Annuler")])
    } else if let Some(r) = w.rest.as_ref().filter(|_| w.roll.is_none()) {
        match r {
            Rest::Off => {
                (vec![Key { back: BLUE, ink: DARK, ..sign(Do::Power("on"), Icon::Power, "Allumer") }], vec![], vec![])
            }
            Rest::Ending => (vec![Key { ink: DIM, ..sign(Do::Nothing, Icon::Power, "S’éteint") }], vec![], vec![]),
            Rest::Starting(ok, all, warn) => {
                let k = key(Do::Nothing, Face1::Big(format!("{ok}/{all}"), "S’allume".into()));
                let end = if *warn {
                    vec![
                        sign(Do::Power("again"), Icon::Redo, "Réessayer"),
                        Key { back: BLUE, ink: DARK, ..sign(Do::Power("skip"), Icon::Right, "Continuer sans") },
                    ]
                } else {
                    vec![]
                };
                (vec![Key { ink: if *warn { AMBER } else { WHITE }, ..k }], vec![], end)
            }
        }
    } else if shows && w.roll.is_some() {
        let k = |(id, name): &(String, String)| key(Do::Jingle(id.clone()), Face1::Name(name.clone(), String::new()));
        (vec![sign(Do::Jingles(false), Icon::Left, "Retour")], w.jingles.iter().map(k).collect(), vec![])
    } else if let Some(r) = &w.roll {
        let mut head = vec![];
        if n >= 15 {
            let says = if !r.long {
                "Écoulé"
            } else if r.left < 0 {
                "Dépassé"
            } else {
                "Reste"
            };
            let face = Face1::Big(time(r.left), says.into());
            head.push(Key { ink: if r.long && r.left <= 300 { AMBER } else { WHITE }, ..key(Do::Nothing, face) });
        }
        let cam = |(id, name): &(String, String)| Key {
            edge: (*id == r.on && !r.hold).then_some(RED),
            ..key(Do::Cut(id.clone()), Face1::Cam(id.clone(), name.clone()))
        };
        let on = |k: Key, on: bool, c: Color| if on { Key { back: c, ink: DARK, ..k } } else { k };
        let mut mid: Vec<Key> = r.cams.iter().map(cam).collect();
        for (id, name, how) in &w.sources {
            let on = w.source == *id;
            let k = sign(Do::Source(id.clone(), if on { "" } else { how }), Icon::Screen, name);
            mid.push(Key { edge: on.then_some(RED), ..k });
        }
        if let Some((name, left)) = &w.playing {
            // Un jingle passe : ses secondes ; appuyer l'arrête.
            let k = key(Do::Jingle(String::new()), Face1::Big(time(*left), name.clone()));
            mid.push(Key { edge: Some(RED), ..k });
        } else if !w.jingles.is_empty() {
            mid.push(sign(Do::Jingles(true), Icon::Music, "Médias"));
        }
        let mut end = vec![if w.led {
            // La réalisation a la main : la reprendre se demande.
            Key { back: AMBER, ink: DARK, ..sign(Do::Resume, Icon::Auto, "Reprendre") }
        } else {
            on(sign(Do::Auto(r.manual), Icon::Auto, "Auto"), !r.manual, BLUE)
        }];
        if r.guided {
            if n >= 8 || r.live {
                end.push(sign(Do::Mark("good"), Icon::Star, "Bon moment"));
            }
            end.push(match (r.live, r.redo) {
                (true, _) => {
                    let s = if r.hold { "Revenir" } else { "Attente" };
                    on(sign(Do::Hold(!r.hold), Icon::Hold, s), r.hold, AMBER)
                }
                (_, true) => on(sign(Do::Undo, Icon::Undo, "Annuler"), true, AMBER),
                _ => sign(Do::Mark("redo"), Icon::Redo, "On la refait"),
            });
        }
        end.push(Key { back: RED, long: true, ..sign(Do::Over, Icon::Stop, "Terminer") });
        (head, mid, end)
    } else if shows {
        let k = |(id, name): &(String, String)| {
            let own = w.show.as_ref().is_some_and(|s| s.0 == *id);
            Key { edge: own.then_some(BLUE), ..key(Do::Open(id.clone()), Face1::Name(name.clone(), String::new())) }
        };
        (vec![sign(Do::Shows(false), Icon::Left, "Retour")], w.shows.iter().map(k).collect(), vec![])
    } else {
        let mut head = vec![];
        if let Some((_, name)) = &w.show {
            head.push(key(Do::Shows(true), Face1::Name(name.clone(), "Émission".into())));
        } else if !w.shows.is_empty() {
            head.push(key(Do::Shows(true), Face1::Name("Choisir l’émission".into(), String::new())));
        }
        let one = |(id, name, state): &(String, String, &'static str)| {
            let own = *id == w.who;
            let (s, c) = match *state {
                "ok" => ("C’est bon", GREEN),
                "low" => ("Trop bas", AMBER),
                "loud" => ("Trop fort", AMBER),
                "other" => ("Autre micro", AMBER),
                "mute" => ("Pas de micro", AMBER),
                "dark" => ("Pas d’image", AMBER),
                _ if own => ("On l’écoute", BLUE),
                _ => ("À tester", DIM),
            };
            let does = Do::Test(if own { String::new() } else { id.clone() });
            Key { edge: own.then_some(BLUE), ink: c, ..key(does, Face1::Name(name.clone(), s.into())) }
        };
        let mut end = vec![];
        if w.soon {
            end.push(Key { back: AMBER, ink: DARK, ..sign(Do::Power("stay"), Icon::Power, "Rester allumé") });
        } else if n >= 15 {
            end.push(Key { long: true, ..sign(Do::Power("off"), Icon::Power, "Éteindre") });
        }
        end.push(sign(Do::Now, Icon::Now, "Maintenant"));
        let live = live && w.casts;
        if w.casts {
            let k = sign(Do::Live(!live), Icon::Live, "En direct");
            end.push(if live { Key { back: BLUE, ink: DARK, ..k } } else { k });
        }
        if w.show.is_some() && w.ready {
            // En direct, le public verra : la touche se maintient.
            end.push(Key {
                back: RED,
                long: live,
                ..sign(Do::Start, Icon::Start, if live { "Direct" } else { "Commencer" })
            });
        }
        (head, w.people.iter().map(one).collect(), end)
    };
    let room = n.saturating_sub(first.len() + last.len());
    let mut o: Vec<Option<Key>> = first.into_iter().map(Some).collect();
    o.extend(pages(mid, room, page));
    o.extend(last.into_iter().map(Some));
    o.truncate(n);
    o
}

struct Board {
    m: Model,
    cache: Cache,
    keys: Vec<Option<Key>>,
    down: Vec<Option<Instant>>,
    /// Ce que montre chaque touche ; None : à refaire.
    shown: Vec<Option<(Option<Key>, u8, usize)>>,
    /// « En direct » choisi, la liste des émissions ouverte, la page de ce qui dépasse.
    live: bool,
    shows: bool,
    page: usize,
    seen: Option<Instant>,
    looked: Option<Instant>,
    todo: VecDeque<Do>,
}

impl Board {
    fn new(m: Model) -> Board {
        let n = m.cols * m.rows;
        Board {
            m,
            cache: Cache::default(),
            keys: vec![None; n],
            down: vec![None; n],
            shown: vec![None; n],
            live: false,
            shows: false,
            page: 0,
            seen: None,
            looked: None,
            todo: VecDeque::new(),
        }
    }

    fn press(&mut self, app: &Arc<App>, now: &[bool]) {
        for (i, on) in now.iter().enumerate() {
            match (*on, self.down[i]) {
                (true, None) => {
                    self.down[i] = Some(Instant::now());
                    if let Some(k) = self.keys[i].as_ref().filter(|k| !k.long) {
                        self.todo.push_back(k.does.clone());
                    }
                }
                (false, Some(_)) => self.down[i] = None,
                _ => {}
            }
        }
        self.act(app);
    }

    fn act(&mut self, app: &Arc<App>) {
        while let Some(d) = self.todo.pop_front() {
            match d {
                Do::Nothing => {}
                Do::Shows(on) | Do::Jingles(on) => (self.shows, self.page) = (on, 0),
                Do::Live(on) => self.live = on,
                Do::More => self.page += 1,
                d => {
                    self.shows = false;
                    let live = self.live;
                    if d == Do::Over {
                        self.live = false;
                    }
                    // À part : un geste peut attendre le Core, l'appareil non.
                    let app = app.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = go(&app, d, live) {
                            app.tell(&format!("Stream Deck : {}", guide::said(&e)));
                        }
                    });
                }
            }
        }
    }

    /// Les touches qui changent.
    fn draw(&mut self, app: &Arc<App>) -> Vec<(usize, Vec<u8>)> {
        // Maintenue assez longtemps.
        for i in 0..self.keys.len() {
            let Some(k) = self.keys[i].as_ref().filter(|k| k.long) else { continue };
            if self.down[i].is_some_and(|t| t.elapsed() >= HOLD) {
                self.todo.push_back(k.does.clone());
                self.down[i] = None;
            }
        }
        self.act(app);
        if self.looked.is_none_or(|t| t.elapsed() >= Duration::from_millis(100)) {
            self.looked = Some(Instant::now());
            let n = now(app);
            if n.roll.is_some() != self.keys.iter().flatten().any(|k| k.does == Do::Over) {
                (self.page, self.shows) = (0, false);
            }
            self.keys = layout(self.keys.len(), &n, self.live, self.shows, self.page);
        }
        // Les images des caméras, dix fois par seconde.
        let moves = self.seen.is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
        if moves {
            self.seen = Some(Instant::now());
        }
        let mut out = vec![];
        for i in 0..self.keys.len() {
            let k = &self.keys[i];
            let held = match (k, self.down[i]) {
                (Some(k), Some(t)) if k.long => (t.elapsed().as_millis() * 20 / HOLD.as_millis()).clamp(1, 20) as u8,
                (Some(k), Some(_)) if k.does != Do::Nothing => 1,
                _ => 0,
            };
            let pic = k.as_ref().and_then(|k| match &k.face {
                Face1::Cam(id, _) => {
                    let f = app.feeds.get(id)?;
                    f.show();
                    f.latest()
                }
                _ => None,
            });
            let at = pic.as_ref().map_or(0, |p| p.t as usize);
            let was = self.shown[i].as_ref();
            let same = was.is_some_and(|(a, h, _)| a == k && *h == held);
            if same && (!moves || was.is_some_and(|w| w.2 == at)) {
                continue;
            }
            out.push((i, paint(&mut self.cache, &self.m, k.as_ref(), pic.as_deref(), held)));
            self.shown[i] = Some((k.clone(), held, at));
        }
        out
    }
}

/// Les gestes : ceux de la tablette. Le Stream Deck est déclaré dans le Core, ce studio est à lui.
fn go(app: &Arc<App>, d: Do, live: bool) -> Result<(), String> {
    app.touch();
    let by = "Stream Deck".to_string();
    let free = || (!app.rolling()).then_some(()).ok_or("not while it is running".to_string());
    match d {
        Do::Open(id) => {
            free()?;
            app.change(|c| {
                c.shows.iter().any(|x| x.id == id).then_some(()).ok_or("this is no longer here")?;
                c.show = id.clone();
                Ok(())
            })
            .map_err(|e| e.1)
        }
        Do::Test(who) => {
            guide::try_out(app, &who, "");
            Ok(())
        }
        Do::Now => {
            free()?;
            guide::improvise(app).map_err(|e| e.1)
        }
        Do::Start => guide::count(app, Hand::default(), by, live),
        Do::Cancel => {
            if !app.rolling() {
                guide::uncount(app);
            }
            Ok(())
        }
        Do::Cut(cam) => engine::cut(app, &cam),
        Do::Auto(on) => {
            let r = app.change(|c| {
                c.current_mut().ok_or("no show is open")?.manual = !on;
                Ok(())
            });
            r.map_err(|e| e.1)
        }
        Do::Mark(k) => guide::mark(app, k),
        Do::Undo => guide::undo(app),
        Do::Hold(on) => guide::hold(app, on),
        Do::Over => takes::over(app),
        Do::Power(what) => power::act(app, what),
        Do::Source(id, how) => insert::show(app, &id, insert::Doc::of(how)),
        Do::Jingle(id) => insert::play(app, &id, false),
        Do::Resume => engine::auto(app).map_err(|e| e.1),
        Do::Nothing | Do::Shows(_) | Do::Jingles(_) | Do::Live(_) | Do::More => Ok(()),
    }
}

/// Une touche, en UYVY.
fn paint(c: &mut Cache, m: &Model, k: Option<&Key>, pic: Option<&Pic>, held: u8) -> Vec<u8> {
    let (w, h) = (m.w, m.h);
    let mut b = [128u8, 16].repeat(w * h);
    let Some(k) = k else { return b };
    let u = h as f32 / 72.0;
    let (cx, wide) = (w as f32 / 2.0, w as f32 - 8.0 * u);
    let all: Range<usize> = 0..h;
    if let (Face1::Cam(..), Some(p)) = (&k.face, pic) {
        live::fill(p, &mut b, w, h);
    }
    let mut v = Canvas::new(&mut b, w, all);
    let (iw, ih) = (w as i32, h as i32);
    if !matches!(k.face, Face1::Cam(..)) || pic.is_none() {
        v.fill(0, 0, iw, ih, k.back);
    }
    if k.long && held > 0 {
        // Le blanc monte tant qu'on maintient.
        let up = ih * held as i32 / 20;
        v.shade(0, ih - up, iw, up, WHITE, 90);
    } else if held > 0 {
        v.shade(0, 0, iw, ih, WHITE, 45);
    }
    let small = 11.5 * u;
    match &k.face {
        Face1::Sign(i, s) => {
            let small = fits(c, small, s.split(' ').max_by_key(|w| w.len()).unwrap_or(""), wide);
            let l = c.wrap(Face::Semi, small, s, wide, 2);
            let up = if l.len() > 1 { 22.0 } else { 27.0 };
            let size = if l.len() > 1 { 26.0 } else { 30.0 } * u;
            v.icon(c, *i, cx - size / 2.0, up * u, size, k.ink);
            lines(&mut v, c, Face::Semi, small, cx, (if l.len() > 1 { 50.0 } else { 57.0 }) * u, k.ink, &l);
        }
        Face1::Big(n, s) => {
            let px = if s.is_empty() {
                44.0
            } else if n.len() > 4 {
                21.0
            } else {
                26.0
            } * u;
            let y = if s.is_empty() { 36.0 } else { 30.0 } * u;
            v.text(c, Face::Bold, px, 0.0, cx, y, Align::Center, k.ink, n);
            v.text(c, Face::Semi, small, 0.0, cx, 54.0 * u, Align::Center, if s.is_empty() { k.ink } else { DIM }, s);
        }
        Face1::Cam(_, n) => {
            v.shade(0, ih - (18.0 * u) as i32, iw, (18.0 * u) as i32, rgb(0x07080e), 170);
            let small = fits(c, small, n, wide);
            let s = c.clip(Face::Semi, small, 0.0, n, wide);
            v.text(c, Face::Semi, small, 0.0, cx, h as f32 - 9.0 * u, Align::Center, WHITE, &s);
        }
        Face1::Name(n, s) => {
            let l = c.wrap(Face::Semi, 13.0 * u, n, wide, if s.is_empty() { 4 } else { 2 });
            let y = if s.is_empty() { 36.0 } else { 27.0 } * u - (l.len() as f32 - 1.0) * 7.5 * u;
            lines(&mut v, c, Face::Semi, 13.0 * u, cx, y, WHITE, &l);
            let s = c.clip(Face::Semi, 10.5 * u, 0.0, s, wide);
            let ink = if k.ink == WHITE { DIM } else { k.ink };
            v.text(c, Face::Semi, 10.5 * u, 0.0, cx, 58.0 * u, Align::Center, ink, &s);
        }
    }
    if let Some(e) = k.edge {
        let t = (3.5 * u).round() as i32;
        for (x, y, a, b) in [(0, 0, iw, t), (0, ih - t, iw, t), (0, 0, t, ih), (iw - t, 0, t, ih)] {
            v.fill(x, y, a, b, e);
        }
    }
    b
}

/// Un peu plus petit, pour qu'un mot tienne entier.
fn fits(c: &mut Cache, px: f32, s: &str, wide: f32) -> f32 {
    let w = c.width(Face::Semi, px, 0.0, s);
    if w > wide {
        (px * wide / w).max(px * 0.78) - 0.05
    } else {
        px
    }
}

#[allow(clippy::too_many_arguments)]
fn lines(v: &mut Canvas, c: &mut Cache, f: Face, px: f32, x: f32, y: f32, ink: Color, l: &[String]) {
    for (i, s) in l.iter().enumerate() {
        v.text(c, f, px, 0.0, x, y + i as f32 * px * 1.18, Align::Center, ink, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Allumé, avec une émission : les touches se lisent sans se bloquer sur le guide.
    #[test]
    fn a_lit_studio_is_read() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let core = crate::core::Core::new("http://127.0.0.1:9");
        let a = App::new(Arc::new(crate::hub::Shared::new(core)), crate::rig::Studio::home(), d.clone(), d.join("t"));
        assert_eq!(now(&a).rest, Some(Rest::Off));
        let _ = a.change(|c| {
            c.shows = vec![crate::model::Show { id: "s".into(), name: "Le Débrief".into(), ..Default::default() }];
            c.show = "s".into();
            Ok(())
        });
        power::ready(&a);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(now(&a).rest));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(None));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn said(l: &[Option<Key>]) -> Vec<String> {
        let one = |k: &Option<Key>| match k.as_ref().map(|k| &k.face) {
            None => "-".into(),
            Some(Face1::Sign(_, s) | Face1::Cam(_, s) | Face1::Name(s, _)) => s.clone(),
            Some(Face1::Big(a, _)) => a.clone(),
        };
        l.iter().map(one).collect()
    }

    fn some(n: usize, p: &str) -> Vec<(String, String)> {
        (1..=n).map(|i| (i.to_string(), format!("{p}{i}"))).collect()
    }

    #[test]
    fn the_keys_follow_the_show() {
        let mut w =
            Now { show: Some(("a".into(), "Le Club".into())), shows: some(3, "É"), ready: true, ..Now::default() };
        w.people = vec![("1".into(), "Claire".into(), "ok"), ("2".into(), "Yann".into(), "")];
        let l = layout(6, &w, false, false, 0);
        assert_eq!(said(&l), ["Le Club", "Claire", "Yann", "-", "Maintenant", "Commencer"]);
        w.casts = true;
        let l = layout(15, &w, true, false, 0);
        assert_eq!(said(&l[12..]), ["Maintenant", "En direct", "Direct"]);
        assert_eq!(said(&l[11..12]), ["Éteindre"]);
        assert!(l[14].as_ref().unwrap().long);
        assert_eq!(said(&layout(6, &w, false, true, 0)), ["Retour", "É1", "É2", "É3", "-", "-"]);
        w.roll =
            Some(Roll { long: true, left: 125, guided: true, cams: some(5, "C"), on: "2".into(), ..Roll::default() });
        let l = layout(15, &w, false, false, 0);
        assert_eq!(said(&l[..7]), ["2:05", "C1", "C2", "C3", "C4", "C5", "-"]);
        assert_eq!(said(&l[11..]), ["Auto", "Bon moment", "On la refait", "Terminer"]);
        assert_eq!(l[2].as_ref().unwrap().edge, Some(RED));
        // Six touches : les caméras se feuillettent.
        assert_eq!(said(&layout(6, &w, false, false, 0)), ["C1", "C2", "1/3", "Auto", "On la refait", "Terminer"]);
        assert_eq!(said(&layout(6, &w, false, false, 2)), ["C5", "-", "3/3", "Auto", "On la refait", "Terminer"]);
        // Les autres sources et les jingles suivent les caméras ; la réalisation rend la main d'un appui.
        let mut x = Now {
            sources: vec![("p".into(), "Ordinateur".into(), "side")],
            jingles: some(2, "J"),
            led: true,
            ..w.clone()
        };
        let l = layout(15, &x, false, false, 0);
        assert_eq!(said(&l[6..12]), ["Ordinateur", "Médias", "-", "-", "-", "Reprendre"]);
        assert_eq!(l[6].as_ref().unwrap().does, Do::Source("p".into(), "side"));
        assert_eq!(said(&layout(6, &x, false, true, 0)), ["Retour", "J1", "J2", "-", "-", "-"]);
        x.playing = Some(("J1".into(), 7));
        assert_eq!(said(&layout(15, &x, false, false, 0)[7..8]), ["0:07"]);
        let off = Now { rest: Some(Rest::Off), ..Now::default() };
        assert_eq!(said(&layout(6, &off, false, false, 0))[0], "Allumer");
        let part = Now { rest: Some(Rest::Starting(5, 8, true)), ..Now::default() };
        assert_eq!(said(&layout(6, &part, false, false, 0)), ["5/8", "-", "-", "-", "Réessayer", "Continuer sans"]);
        w.count = Some(now_ms() + 2500);
        assert_eq!(said(&layout(6, &w, false, false, 0)), ["3", "-", "-", "-", "-", "Annuler"]);
        assert_eq!((time(-61).as_str(), time(3900).as_str()), ("1:01", "1h05"));
    }

    #[test]
    fn pictures_are_turned() {
        let m = model(0x80).unwrap();
        let mut c = Cache::default();
        let k = Key { edge: Some(RED), ..sign(Do::Now, Icon::Now, "On la refait") };
        let b = paint(&mut c, &m, Some(&k), None, 0);
        assert_eq!(picture(&m, &b).unwrap()[..2], [0xFF, 0xD8]);
        let mini = model(0x63).unwrap();
        let mut px = [128u8, 16].repeat(80 * 80);
        // Un point blanc en haut à droite de la touche : au début du fichier.
        px[79 * 2 + 1] = 235;
        let b = picture(&mini, &px).unwrap();
        assert_eq!((b.len(), &b[..2], b[54], b[57]), (54 + 80 * 80 * 3, &b"BM"[..], 255, 0));
        assert_eq!(pressed(&m, &[1, 0, 15, 0, 0, 1]), None);
        let mut p = vec![0u8; 512];
        (p[0], p[5]) = (1, 1);
        assert!(pressed(&m, &p).unwrap()[1]);
    }

    /// Un socle simulé, et l'appareil branché derrière.
    #[test]
    fn a_dock_says_what_is_behind() {
        use std::net::TcpListener;
        let (dock, deck) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let (at, port) = (dock.local_addr().unwrap().port(), deck.local_addr().unwrap().port());
        let say = |s: &mut TcpStream, flags: u16, b: &[u8]| {
            let mut p = CORA.to_vec();
            p.extend(flags.to_le_bytes());
            p.extend([0; 6]);
            p.extend((b.len() as u32).to_le_bytes());
            p.extend(b);
            s.write_all(&p).unwrap();
        };
        let mut info = vec![0u8; 128];
        (info[0], info[1], info[4]) = (1, 0x0B, 2);
        info[28..30].copy_from_slice(&0x6Cu16.to_le_bytes());
        info[126..].copy_from_slice(&port.to_le_bytes());
        let of = info.clone();
        std::thread::spawn(move || {
            let mut s = dock.accept().unwrap().0;
            say(&mut s, 0, &[1, 0x0A, 0, 0, 0, 7, 0, 0]);
            let mut a = [0u8; 16 + 32];
            s.read_exact(&mut a).unwrap();
            assert_eq!(a[16..19], [3, 0x1A, 7]);
            let mut p = vec![0u8; 32];
            (p[0], p[1], p[14], p[15]) = (3, 0x80, 0xFF, 0xFF);
            say(&mut s, 0, &p);
            say(&mut s, 0, &of);
            std::thread::sleep(Duration::from_millis(500));
        });
        std::thread::spawn(move || {
            let mut s = deck.accept().unwrap().0;
            say(&mut s, 0, &[1, 0x0A, 0, 0, 0, 1, 0, 0]);
            say(&mut s, VERBATIM, &[8, 1, 2]);
            say(&mut s, 0, &info);
            std::thread::sleep(Duration::from_millis(500));
        });
        let stop = AtomicBool::new(false);
        let mut l = Link::open("127.0.0.1", at).unwrap();
        assert_eq!(meet(&mut l, &stop).unwrap(), (0xFFFF, Some(port)));
        let mut c = Link::open("127.0.0.1", port).unwrap();
        assert_eq!(meet(&mut c, &stop).unwrap(), (0x6C, None));
        assert!(c.child && model(0x6C).unwrap().name == "Stream Deck XL");
    }
}
