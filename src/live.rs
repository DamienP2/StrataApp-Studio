//! Le direct des pages (`/api/live`, un WebSocket) : les images des sources montrées, leurs niveaux, le son de
//! celle qu'on écoute. Rien n'est lu ni encodé quand aucune page ne regarde.
//!
//! La page dit ce qu'elle montre (`{"sources": ["…"], "levels": ["…"], "listen": "…"}`) et répond « a » par
//! image reçue : au plus `FLIGHT` en route, une liaison trop lente en saute, elle ne prend pas de retard.
//!
//! Un message binaire : son type (2 une image, 4 du son), la longueur de l'id, l'id, puis le JPEG ou le son
//! (16 bits, stéréo, 48 kHz).
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI64, AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};

use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{broadcast, watch};

use crate::{
    hub::Room,
    now_ms,
    scale::{fast, fit, Fit, Pic, Plan, Rect, ALL},
    user::{self, User},
    App,
};

/// Images envoyées à une page et pas encore reçues, au plus.
const FLIGHT: usize = 24;
/// La largeur d'une image, et celle d'une grande (son id finit par « @ »).
const WIDTH: usize = 480;
const LARGE: usize = 960;
/// Une image toutes les 40 ms.
const PERIOD: Duration = Duration::from_millis(40);
/// Les sources qu'une page montre, au plus.
const MANY: usize = 60;

/// Une ligne UYVY (BT.709, plage légale) en trois lignes pour le JPEG (BT.601, pleine plage).
fn convert(row: &[u8], y: &mut [u8], cb: &mut [u8], cr: &mut [u8]) {
    fast! {
        fn run(row: &[u8], y: &mut [u8], cb: &mut [u8], cr: &mut [u8]) {
            let out = y.as_chunks_mut::<2>().0.iter_mut().zip(cb.as_chunks_mut::<2>().0).zip(cr.as_chunks_mut::<2>().0);
            for (p, ((y, cb), cr)) in row.as_chunks::<4>().0.iter().zip(out) {
                let (u, v) = (p[0] as i32 - 128, p[2] as i32 - 128);
                let add = u * 474 + v * 914 + 2048;
                let l = |a: u8| (((a as i32 - 16) * 4769 + add) >> 12).clamp(0, 255) as u8;
                *y = [l(p[1]), l(p[3])];
                *cb = [(((u * 4615 - v * 516 + 2048) >> 12) + 128).clamp(0, 255) as u8; 2];
                *cr = [(((v * 4585 - u * 338 + 2048) >> 12) + 128).clamp(0, 255) as u8; 2];
            }
        }
    }
    run(row, y, cb, cr);
}

struct Uyvy<'a> {
    b: &'a [u8],
    w: usize,
    h: usize,
}

impl jpeg_encoder::ImageBuffer for Uyvy<'_> {
    fn get_jpeg_color_type(&self) -> jpeg_encoder::JpegColorType {
        jpeg_encoder::JpegColorType::Ycbcr
    }
    fn width(&self) -> u16 {
        self.w as u16
    }
    fn height(&self) -> u16 {
        self.h as u16
    }
    fn fill_buffers(&self, y: u16, out: &mut [Vec<u8>; 4]) {
        let [a, b, c, _] = out;
        let at = a.len();
        for v in [&mut *a, &mut *b, &mut *c] {
            v.resize(at + self.w, 0);
        }
        convert(&self.b[y as usize * self.w * 2..][..self.w * 2], &mut a[at..], &mut b[at..], &mut c[at..]);
    }
}

/// Une image réduite à `long` points sur son plus grand côté, en JPEG.
fn jpeg(p: &Pic, long: usize, quality: u8) -> Option<Vec<u8>> {
    // La définition standard est montrée en 16/9.
    let (pw, ph) = if p.w == 720 { (1024, 576) } else { (p.w, p.h) };
    let long = long.min(pw.max(ph));
    let size = |a: usize| (a * long / pw.max(ph)).max(2) & !1;
    let (w, h) = (size(pw), size(ph));
    let mut b = vec![0u8; w * h * 2];
    fill(p, &mut b, w, h);
    small(&b, w, h, quality)
}

/// Une image, de quoi remplir `w` × `h` (UYVY).
pub fn fill(p: &Pic, b: &mut [u8], w: usize, h: usize) {
    let (at, crop) = fit(Rect { x: 0, y: 0, w, h }, p.w, p.h, Fit::Fill);
    Plan::new(at, crop, p, ALL).draw(p, b, w * 2, 0..h, &mut Vec::new());
}

/// Une image UYVY en JPEG.
pub fn small(b: &[u8], w: usize, h: usize, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(w * h / 6);
    let mut e = jpeg_encoder::Encoder::new(&mut out, quality);
    e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    e.encode_image(Uyvy { b, w, h }).ok()?;
    Some(out)
}

/// Une image prête : son numéro, quand, le JPEG.
#[derive(Clone)]
struct Ready {
    n: u64,
    at: Instant,
    jpeg: Arc<Vec<u8>>,
}

#[derive(Default)]
struct Slot {
    /// La dernière fois qu'une page l'a demandée (ms).
    asked: AtomicI64,
    ready: Mutex<Option<Ready>>,
}

pub struct Shots {
    slots: RwLock<HashMap<String, Arc<Slot>>>,
    tick: watch::Sender<u64>,
    count: AtomicU64,
}

impl Default for Shots {
    fn default() -> Shots {
        Shots { slots: RwLock::default(), tick: watch::channel(0).0, count: AtomicU64::new(0) }
    }
}

impl Shots {
    /// Une page la montre.
    fn ask(&self, id: &str) -> Arc<Slot> {
        let found = self.slots.read().unwrap().get(id).cloned();
        let s = found.unwrap_or_else(|| self.slots.write().unwrap().entry(id.into()).or_default().clone());
        s.asked.store(now_ms(), Ordering::Relaxed);
        s
    }
}

/// Le fil des sources montrées par les pages : leur dernière image, 25 fois par seconde.
pub fn sources(app: &App) {
    let mut last: HashMap<String, u64> = HashMap::new();
    let mut next = Instant::now();
    while !app.gone() {
        next = (next + PERIOD).max(Instant::now());
        std::thread::sleep(next - Instant::now());
        let now = now_ms();
        let l: Vec<(String, Arc<Slot>)> =
            app.shots.slots.read().unwrap().iter().map(|(k, s)| (k.clone(), s.clone())).collect();
        let mut todo = vec![];
        for (id, s) in l {
            if now - s.asked.load(Ordering::Relaxed) > 3000 {
                app.shots.slots.write().unwrap().remove(&id);
                last.remove(&id);
                continue;
            }
            let Some(f) = app.feeds.get(id.trim_end_matches('@')) else { continue };
            f.show();
            let Some(p) = f.latest() else { continue };
            let wide = if id.ends_with('@') { LARGE } else { WIDTH };
            if last.insert(id, p.t) != Some(p.t) {
                todo.push((s, p, wide));
            }
        }
        std::thread::scope(|sc| {
            for part in todo.chunks(todo.len().div_ceil(3).max(1)) {
                sc.spawn(move || {
                    for (s, p, wide) in part {
                        let Some(j) = jpeg(p, *wide, 74) else { continue };
                        let n = app.shots.count.fetch_add(1, Ordering::Relaxed) + 1;
                        *s.ready.lock().unwrap() = Some(Ready { n, at: Instant::now(), jpeg: Arc::new(j) });
                        app.shots.tick.send_replace(n);
                    }
                });
            }
        });
    }
}

/// Ce que la page montre.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Want {
    sources: Vec<String>,
    /// Les sources dont les niveaux sont montrés.
    levels: Vec<String>,
    listen: Option<String>,
}

/// Les crêtes de l'instant (dBFS), par source.
fn levels(app: &App, of: &[String]) -> Value {
    let one = |id: &String| {
        // « ~personne » : le niveau de sa voix, celui que juge l'essai.
        if let Some(p) = id.strip_prefix('~') {
            let l = app.air.lock().unwrap().loud.get(p).copied().unwrap_or(-120.0);
            return Some((id.clone(), json!([(l as f64 * 10.0).round() / 10.0])));
        }
        let f = app.feeds.get(id)?;
        f.meter();
        let v: Vec<f64> = f.levels.read().unwrap().iter().map(|l| (l.peak as f64 * 10.0).round() / 10.0).collect();
        Some((id.clone(), json!(v)))
    };
    json!(of.iter().filter_map(one).collect::<serde_json::Map<_, _>>())
}

pub async fn open(Room(app): Room, me: User, ws: WebSocketUpgrade) -> Response {
    let ears = me.can(user::LISTEN);
    ws.max_message_size(64 * 1024).on_upgrade(move |s| show(app, s, ears, true))
}

/// Pour l'écran de contrôle : le programme, les écrans du plateau et la caméra de qui s'essaie, sans le son.
pub fn screen(app: Arc<App>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(4 * 1024).on_upgrade(move |s| show(app, s, false, false))
}

/// La caméra de la personne qui s'essaie.
fn tried(app: &App) -> Option<String> {
    let who = app.guide.lock().unwrap().who.clone();
    let c = app.config();
    let s = c.current()?;
    s.people.iter().find(|p| p.id == who).map(|p| app.shows(s, p)).filter(|c| !c.is_empty())
}

fn message(kind: u8, id: &str, body: &[u8]) -> Message {
    let mut m = Vec::with_capacity(body.len() + id.len() + 2);
    m.push(kind);
    m.push(id.len() as u8);
    m.extend_from_slice(id.as_bytes());
    m.extend_from_slice(body);
    Message::Binary(m.into())
}

type Sound = Option<(String, broadcast::Receiver<Arc<Vec<i16>>>)>;

/// Le prochain bloc de son, ou jamais quand on n'écoute rien.
async fn hear(rx: &mut Sound) -> (String, Arc<Vec<i16>>) {
    loop {
        let Some((id, r)) = rx else { return std::future::pending().await };
        match r.recv().await {
            Ok(b) => return (id.clone(), b),
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => *rx = None,
        }
    }
}

async fn show(app: Arc<App>, socket: WebSocket, ears: bool, all: bool) {
    let (mut sink, mut stream) = socket.split();
    let mut tick = app.shots.tick.subscribe();
    let mut beat = tokio::time::interval(Duration::from_secs(1));
    let mut fast = tokio::time::interval(Duration::from_millis(40));
    fast.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut want = Want::default();
    let mut slots: Vec<(String, Arc<Slot>)> = vec![];
    let mut sent: HashMap<String, u64> = HashMap::new();
    let mut flight = 0usize;
    let mut sound: Sound = None;
    let mut told = (Value::Null, Instant::now());
    loop {
        tokio::select! {
            m = stream.next() => match m {
                Some(Ok(Message::Text(t))) if t.as_str() == "a" => flight = flight.saturating_sub(1),
                Some(Ok(Message::Text(t))) => {
                    let Ok(mut w) = serde_json::from_str::<Want>(&t) else { continue };
                    w.sources.truncate(MANY);
                    w.levels.truncate(MANY);
                    w.listen = w.listen.filter(|_| ears);
                    if !all {
                        let cam = tried(&app);
                        let own = |k: &str| k == "pgm" || k.starts_with("set-") || Some(k) == cam.as_deref();
                        w.sources.retain(|k| own(k.trim_end_matches('@')));
                        let who = format!("~{}", app.guide.lock().unwrap().who);
                        w.levels.retain(|k| *k == who);
                    }
                    want = w;
                    sent.retain(|k, _| want.sources.contains(k));
                    slots = want.sources.iter().map(|k| (k.clone(), app.shots.ask(k))).collect();
                    if sound.as_ref().map(|(id, _)| id) != want.listen.as_ref() {
                        sound = None;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                _ => {}
            },
            _ = beat.tick() => {
                slots = want.sources.iter().map(|k| (k.clone(), app.shots.ask(k))).collect();
                // Une source reliée à nouveau : son fil a changé.
                if sound.is_none() {
                    sound = want.listen.clone().and_then(|id| app.feeds.get(&id).map(|f| (id, f.sound.subscribe())));
                }
            }
            _ = fast.tick(), if !want.levels.is_empty() => {
                let l = levels(&app, &want.levels);
                if l != told.0 || told.1.elapsed() > Duration::from_millis(200) {
                    if sink.send(Message::Text(l.to_string().into())).await.is_err() {
                        return;
                    }
                    told = (l, Instant::now());
                }
            }
            (id, b) = hear(&mut sound) => {
                let pcm: Vec<u8> = b.iter().flat_map(|v| v.to_le_bytes()).collect();
                if sink.send(message(4, &id, &pcm)).await.is_err() {
                    return;
                }
            }
            r = tick.changed(), if flight < FLIGHT => if r.is_err() { return },
        }
        if sound.is_none() && want.listen.is_some() {
            sound = want.listen.clone().and_then(|id| app.feeds.get(&id).map(|f| (id, f.sound.subscribe())));
        }
        while flight < FLIGHT {
            // La plus ancienne d'abord : aucune n'attend derrière les autres.
            let next = slots
                .iter()
                .filter_map(|(k, s)| {
                    let r = s.ready.lock().unwrap().clone()?;
                    let new = r.n > sent.get(k).copied().unwrap_or(0) && r.at.elapsed() < Duration::from_secs(2);
                    new.then_some((k, r))
                })
                .min_by_key(|(_, r)| r.n);
            let Some((k, r)) = next else { break };
            if sink.send(message(2, k, &r.jpeg)).await.is_err() {
                return;
            }
            sent.insert(k.clone(), r.n);
            flight += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::tests::pic;

    #[test]
    fn a_picture_becomes_a_jpeg() {
        let p = pic(1920, 1080, Some(0), |x, _| [(x / 10) as u8, 128, 128]);
        let j = jpeg(&p, WIDTH, 74).unwrap();
        assert!(j.starts_with(&[0xFF, 0xD8]) && j.len() > 1000);
        assert!(jpeg(&pic(720, 576, None, |_, _| [100, 128, 128]), WIDTH, 74).is_some());
    }
}
