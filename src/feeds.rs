//! Les sources reliées, lues une fois pour toutes les pages (comme dans Multiview), le programme avec elles.
//!
//! - L'image : un fil par source, tant qu'une page la montre ; seulement ses tailles réduites.
//! - Le son : un seul fil, des blocs de 20 ms ; ses crêtes, et le son lui-même pour qui l'écoute.
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
        Arc, RwLock,
    },
    time::{Duration, Instant},
};

use strata_mxl::{AudioReader, Follow};
use tokio::sync::broadcast;

use crate::{
    core::Source,
    now_ms,
    scale::{halve, Pic},
    App,
};

/// Un bloc de son : 20 ms.
pub const BLOCK: u64 = 960;

/// L'identifiant MXL d'un flux du Core.
pub fn flow_uuid(name: &str) -> Option<uuid::Uuid> {
    match name.strip_prefix("uuid:") {
        Some(u) => uuid::Uuid::parse_str(u).ok(),
        None if !name.is_empty() => Some(strata_mxl::flow_id(name)),
        None => None,
    }
}

/// Le niveau d'un canal, en dBFS (comme dans Probe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// La crête des 40 dernières ms : elle suit le son, sans redescente.
    pub peak: f32,
    /// La crête du dernier bloc.
    last: f32,
}

impl Level {
    pub const NONE: Level = Level { peak: -120.0, last: -120.0 };

    /// La crête (0 à 1) d'un bloc de plus.
    fn push(&mut self, peak: f32) {
        let db = if peak > 1e-6 { 20.0 * peak.log10() } else { -120.0 };
        self.peak = db.max(self.last);
        self.last = db;
    }
}

pub struct Feed {
    pub id: String,
    pub source: Source,
    last: RwLock<Option<Arc<Pic>>>,
    /// Le retard de son image (ms) : son son a le même.
    late: AtomicI64,
    /// La dernière fois qu'une page a montré son image, ses niveaux (ms).
    used: AtomicI64,
    heard: AtomicI64,
    stop: AtomicBool,
    pub levels: RwLock<Vec<Level>>,
    /// Ses voies de son, connues sans l'écouter.
    pub voices: AtomicUsize,
    pub sound: broadcast::Sender<Arc<Vec<i16>>>,
}

impl Feed {
    fn new(id: &str, source: Source) -> Feed {
        Feed {
            id: id.into(),
            source,
            last: RwLock::default(),
            late: AtomicI64::new(40),
            used: AtomicI64::new(0),
            heard: AtomicI64::new(0),
            voices: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            levels: RwLock::default(),
            sound: broadcast::channel(64).0,
        }
    }

    /// Une page montre son image.
    pub fn show(&self) {
        self.used.store(now_ms(), Ordering::Relaxed);
    }

    /// Une page montre ses niveaux.
    pub fn meter(&self) {
        self.heard.store(now_ms(), Ordering::Relaxed);
    }

    /// Sa dernière image ; aucune depuis une seconde : le signal est perdu.
    pub fn latest(&self) -> Option<Arc<Pic>> {
        self.last.read().unwrap().clone()
    }
}

#[derive(Default)]
pub struct Feeds {
    list: RwLock<HashMap<String, Arc<Feed>>>,
}

impl Feeds {
    pub fn get(&self, id: &str) -> Option<Arc<Feed>> {
        self.list.read().unwrap().get(id).cloned()
    }

    /// Suit les entrées reliées : (id, source du Core). Une source dont les flux changent repart.
    pub fn follow(&self, app: &Arc<App>, want: Vec<(String, Source)>) {
        let mut l = self.list.write().unwrap();
        l.retain(|id, f| {
            let same = |s: &Source| s.video == f.source.video && s.audio == f.source.audio;
            let keep = want.iter().any(|(w, s)| w == id && same(s));
            f.stop.store(!keep, Ordering::Relaxed);
            keep
        });
        for (id, s) in want {
            if l.contains_key(&id) {
                continue;
            }
            let f = Arc::new(Feed::new(&id, s));
            l.insert(id, f.clone());
            if f.source.video.is_some() {
                let app = app.clone();
                let _ = std::thread::Builder::new().name("std-image".into()).spawn(move || read(&app, &f));
            }
        }
    }
}

/// Le fil d'une source : ses images, dès qu'elles sont écrites.
fn read(app: &App, f: &Feed) {
    let Some(id) = f.source.video.as_deref().and_then(flow_uuid) else { return };
    let mut follow = Follow::new(id);
    let mut next: Option<u64> = None;
    let mut seen = Instant::now();
    let pause = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    while !f.stop.load(Ordering::Relaxed) {
        if now_ms() - f.used.load(Ordering::Relaxed) > 2000 {
            follow.reset();
            next = None;
            *f.last.write().unwrap() = None;
            pause(40);
            continue;
        }
        if seen.elapsed() > Duration::from_secs(1) {
            *f.last.write().unwrap() = None;
        }
        let Some(mxl) = app.mxl() else {
            pause(300);
            continue;
        };
        let Some(r) = follow.reader(&mxl) else {
            next = None;
            pause(20);
            continue;
        };
        let v = r.video;
        let step = 1 + v.interlaced as u64;
        let rate = r.grain_rate();
        let Some(head) = r.head() else {
            pause(20);
            continue;
        };
        let top = (head + 1).saturating_sub(step) / step * step;
        let at = match next {
            // Trop loin derrière, ou l'écrivain est reparti plus tôt : on reprend à la tête.
            Some(n) if n <= top + step && top < n + 5 * step => n,
            _ => top,
        };
        if at > top {
            pause(4);
            continue;
        }
        // À plus de 30 images par seconde, une sur deux suffit à la page.
        next = Some(at + step * if !v.interlaced && rate.0 > 30 * rate.1 { 2 } else { 1 });
        let pitch = strata_mxl::v210_stride(v.width);
        // La trame du haut seulement : l'image ne bouge pas d'une ligne.
        let made = r.with_grain(at, |a, _| {
            let mut p = Pic { w: v.width as usize, h: v.height as usize, t: at, ..Pic::default() };
            p.field = v.interlaced.then_some(0);
            convert(&mut p, a, pitch);
            p
        });
        let Some(p) = made else { continue };
        let t = at as u128 * rate.1 as u128 * 1_000_000_000 / rate.0.max(1) as u128;
        let late = (mxl.now_ns() as u128).saturating_sub(t) / 1_000_000;
        f.late.store(late.clamp(20, 160) as i64, Ordering::Relaxed);
        seen = Instant::now();
        *f.last.write().unwrap() = Some(Arc::new(p));
    }
}

/// Un grain v210 en UYVY, réduit de moitié et au quart, sans repasser sur l'image.
fn convert(p: &mut Pic, g: &[u8], pitch: usize) {
    let lines = p.lines();
    let (w0, w1, w2) = (p.w * 2, ((p.w >> 1) & !1) * 2, ((p.w >> 2) & !1) * 2);
    let [_, l1, l2] = &mut p.levels;
    l1.resize(w1 * (lines >> 1), 0);
    l2.resize(w2 * (lines >> 2), 0);
    let mut scratch = vec![0u8; w0 * 2];
    for y in (0..lines & !1).step_by(2) {
        let (a, b) = scratch.split_at_mut(w0);
        strata_mxl::v210_to_uyvy(&g[y * pitch..][..pitch], a, p.w);
        strata_mxl::v210_to_uyvy(&g[(y + 1) * pitch..][..pitch], b, p.w);
        halve(a, b, &mut l1[(y >> 1) * w1..][..w1]);
        if y % 4 == 2 {
            let k = y >> 2;
            let (a, b) = l1[k * 2 * w1..][..w1 * 2].split_at(w1);
            halve(a, b, &mut l2[k * w2..][..w2]);
        }
    }
}

/// Le son d'une source : ses flux ouverts.
struct Ears {
    readers: Vec<Option<AudioReader>>,
    tried: Instant,
    /// Des blocs manqués d'affilée.
    missed: u32,
}

/// Le fil du son de toutes les sources écoutées ou dont une page montre les niveaux.
pub fn listen(app: &App) {
    let mut ears: HashMap<String, (Arc<Feed>, Ears)> = HashMap::new();
    let mut last = 0u64;
    let mut one = Vec::<f32>::new();
    while !app.gone() {
        let Some(mxl) = app.mxl() else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let tick = mxl.now_ns() / 20_000_000;
        if tick == last {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        // Au plus cinq blocs de rattrapage.
        let from = if last == 0 || tick < last { tick } else { (last + 1).max(tick.saturating_sub(4)) };
        last = tick;
        let wanted = |f: &Arc<Feed>| now_ms() - f.heard.load(Ordering::Relaxed) < 2000 || f.sound.receiver_count() > 0;
        let feeds: Vec<Arc<Feed>> = app.feeds.list.read().unwrap().values().filter(|f| wanted(f)).cloned().collect();
        ears.retain(|id, (f, _)| feeds.iter().any(|x| x.id == *id && Arc::ptr_eq(x, f)));
        if feeds.is_empty() {
            std::thread::sleep(Duration::from_millis(40));
        }
        for f in feeds {
            let flows = &f.source.audio;
            let (_, e) = ears.entry(f.id.clone()).or_insert_with(|| {
                let old = Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now);
                (f.clone(), Ears { readers: flows.iter().map(|_| None).collect(), tried: old, missed: 0 })
            });
            if e.readers.iter().any(Option::is_none) && e.tried.elapsed() > Duration::from_millis(700) {
                e.tried = Instant::now();
                for (r, name) in e.readers.iter_mut().zip(flows).filter(|(r, _)| r.is_none()) {
                    *r = flow_uuid(name).filter(|id| mxl.is_active(*id)).and_then(|id| mxl.audio_reader(id).ok());
                }
            }
            for t in from..=tick {
                // Le son de l'image montrée ; deux blocs au moins, il s'écrit par paquets.
                let late = f.late.load(Ordering::Relaxed) as u64 * 48;
                let start = (t * BLOCK).saturating_sub(late.max(2 * BLOCK));
                let mut all: Vec<Vec<f32>> = Vec::new();
                for r in e.readers.iter().flatten() {
                    if r.read_at(start, BLOCK as usize, &mut one) {
                        for c in 0..r.channels {
                            all.push(one.iter().skip(c).step_by(r.channels).copied().collect());
                        }
                    }
                }
                all.truncate(16);
                e.missed = if all.is_empty() { e.missed + 1 } else { 0 };
                hear(&f, &all, e.missed);
                if f.sound.receiver_count() > 0 {
                    let s16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                    let side = |c: usize, i: usize| all.get(c).or(all.first()).map_or(0, |l| s16(l[i]));
                    let pcm = (0..BLOCK as usize).flat_map(|i| [side(0, i), side(1, i)]).collect();
                    let _ = f.sound.send(Arc::new(pcm));
                }
            }
            if e.missed > 50 {
                // L'écrivain est parti, ou a recréé son flux : rouvert.
                e.missed = 0;
                e.readers.iter_mut().for_each(|r| *r = None);
            }
        }
    }
}

/// Les crêtes d'un bloc. Un bloc pas encore là : les niveaux restent, le temps de trois.
fn hear(f: &Feed, all: &[Vec<f32>], missed: u32) {
    if (1..=3).contains(&missed) {
        return;
    }
    let mut l = f.levels.write().unwrap();
    l.resize(all.len(), Level::NONE);
    for (v, s) in l.iter_mut().zip(all) {
        v.push(s.iter().fold(0f32, |m, x| m.max(x.abs())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_follows_the_sound() {
        let mut l = Level::NONE;
        l.push(0.1);
        l.push(0.0);
        assert_eq!(l.peak, -20.0, "a peak stays two blocks");
        l.push(0.01);
        assert_eq!(l.peak, -40.0);
    }

    #[test]
    fn a_grain_is_reduced_as_it_is_read() {
        let (w, h) = (96usize, 32usize);
        let row = [128u8, 90, 128, 90].repeat(w / 2);
        let pitch = strata_mxl::v210_stride(w as u32);
        let mut g = vec![0u8; pitch * h];
        g.chunks_mut(pitch).for_each(|l| strata_mxl::uyvy_to_v210(&row, l, w));
        let mut p = Pic { w, h, ..Pic::default() };
        convert(&mut p, &g, pitch);
        assert_eq!((p.levels[0].len(), p.levels[1].len(), p.levels[2].len()), (0, 48 * 16 * 2, 24 * 8 * 2));
        assert!(p.levels[2].iter().skip(1).step_by(2).all(|v| *v == 90));
    }
}
