//! Le programme : à l'instant de chaque image, celle de la caméra à l'antenne, l'habillage par-dessus, et le son des
//! micros. Écrit dans MXL, que Studio tourne ou non : `studio/pgm` et, sans habillage, `studio/clean`
//! (`studio/<studio>.pgm` dans les autres studios que celui de départ).
//!
//! Tout est lu avec le même retard (120 ms) : les lèvres restent justes quelle que soit la caméra.
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    time::Duration,
};

use strata_mxl::{AudioWriter, Follow, Mxl, Pacer, Video, VideoReader, VideoWriter};

use crate::{
    feeds::flow_uuid,
    insert::{self, Doc},
    key,
    model::{Config, Show},
    now_ms,
    rec::{Shot, SPARE},
    scale::{fit, halve, Fit, Pic, Plan, Rect, ALL},
    voice::{mono, Ear, Mix},
    App,
};

/// Le retard de tout ce qui est lu.
pub const LATE_NS: u64 = 120_000_000;
/// La largeur de l'image verticale tirée de 1080 lignes (9:16).
pub const TALL: usize = 608;

/// Ce que le programme dit au reste.
#[derive(Default)]
pub struct Out {
    /// Son format.
    pub video: Mutex<Option<Video>>,
    /// Qui veut l'image verticale.
    /// Les images verticales (UYVY, `TALL` de large) de qui les enregistre.
    tall: Mutex<Option<SyncSender<Shot>>>,
    /// L'écran de contrôle s'écrit (une sortie du serveur le demande).
    pub screen: AtomicBool,
    /// Il sort des images.
    pub alive: AtomicBool,
    /// L'image d'attente au format du programme (et de quoi elle est faite) ; montrée maintenant.
    still: Mutex<Option<(String, Arc<Vec<u8>>)>>,
    held: AtomicBool,
    /// Le niveau de chaque retour (dBFS), et quand il a été entendu.
    loud: Mutex<HashMap<String, (f32, i64)>>,
}

impl Out {
    fn heard(&self, id: &str, pcm: &[f32]) {
        let peak = pcm.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let db = if peak > 1e-6 { 20.0 * peak.log10() } else { -120.0 };
        let mut l = self.loud.lock().unwrap();
        let e = l.entry(id.into()).or_insert((-120.0, 0));
        *e = (db.max(e.0 - 1.0), now_ms());
    }

    /// Les retours qui s'écrivent : leur niveau.
    pub fn levels(&self) -> serde_json::Map<String, serde_json::Value> {
        let l = self.loud.lock().unwrap();
        let now = l.iter().filter(|(_, v)| now_ms() - v.1 < 2000);
        now.map(|(k, v)| (k.clone(), serde_json::json!([(v.0 * 10.0).round() / 10.0]))).collect()
    }

    pub fn tall(&self) -> Receiver<Shot> {
        let (tx, rx) = sync_channel(SPARE);
        *self.tall.lock().unwrap() = Some(tx);
        rx
    }

    /// Prépare l'image d'attente : celle des réglages, sinon un fond neutre.
    pub fn prepare(&self, app: &App) -> Result<(), String> {
        let v = self.video.lock().unwrap().ok_or("no camera has a picture")?;
        let file = still(&app.data_dir);
        let when = file.metadata().and_then(|m| m.modified()).ok();
        let key = format!("{}x{} {when:?}", v.width, v.height);
        if self.still.lock().unwrap().as_ref().is_some_and(|s| s.0 == key) {
            return Ok(());
        }
        let own = when.and_then(|_| drawn(&file, &v).inspect_err(|e| tracing::warn!("WARN the hold image: {e}")).ok());
        *self.still.lock().unwrap() = Some((key, Arc::new(own.unwrap_or_else(|| neutral(&v)))));
        Ok(())
    }

    pub fn hold(&self, on: bool) {
        self.held.store(on, Ordering::SeqCst);
    }

    pub fn holds(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    fn holding(&self) -> Option<Arc<Vec<u8>>> {
        let s = self.held.load(Ordering::SeqCst).then(|| self.still.lock().unwrap().clone())?;
        s.map(|s| s.1)
    }

    pub fn no_tall(&self) {
        *self.tall.lock().unwrap() = None;
    }
}

pub fn frame(v: &Video) -> usize {
    strata_mxl::v210_stride(v.width) * v.height as usize
}

pub fn black(v: &Video) -> Vec<u8> {
    let row = [128u8, 16, 128, 16].repeat(v.width as usize / 2);
    let mut one = vec![0u8; strata_mxl::v210_stride(v.width)];
    strata_mxl::uyvy_to_v210(&row, &mut one, v.width as usize);
    one.repeat(v.height as usize)
}

/// Le fichier de l'image d'attente.
pub fn still(data: &std::path::Path) -> std::path::PathBuf {
    data.join("attente.png")
}

/// Une image du disque, au format du programme.
fn drawn(file: &std::path::Path, v: &Video) -> Result<Vec<u8>, String> {
    let (w, h) = (v.width, v.height);
    let vf = format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},format=yuv422p10le");
    let o = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "image2", "-c:v", "png", "-i"])
        .arg(file)
        .args(["-vf", &vf, "-frames:v", "1", "-c:v", "v210", "-f", "rawvideo", "pipe:1"])
        .output()
        .map_err(|e| e.to_string())?;
    if o.stdout.len() != frame(v) {
        return Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("not a picture").to_string());
    }
    Ok(o.stdout)
}

/// Un fond bleu nuit, un peu plus clair en haut.
pub fn neutral(v: &Video) -> Vec<u8> {
    let (w, h) = (v.width as usize, v.height as usize);
    let mut out = vec![0u8; frame(v)];
    for (y, l) in out.chunks_mut(strata_mxl::v210_stride(v.width)).enumerate() {
        let luma = (44 - y * 22 / h.max(1)) as u8;
        strata_mxl::uyvy_to_v210(&[138, luma, 124, luma].repeat(w / 2), l, w);
    }
    out
}

/// « 1080i50 ».
pub fn said(v: &Video) -> String {
    let r = v.rate.0 as f64 / v.rate.1.max(1) as f64 * if v.interlaced { 2.0 } else { 1.0 };
    let r = format!("{r:.2}");
    let r = r.trim_end_matches('0').trim_end_matches('.');
    format!("{}{}{r}", v.height, if v.interlaced { 'i' } else { 'p' })
}

/// Une image v210 en UYVY, avec ses réductions : entière, ou une seule de ses trames.
pub fn pic(b: &[u8], v: &Video, field: Option<u8>) -> Pic {
    let (w, pitch) = (v.width as usize, strata_mxl::v210_stride(v.width));
    let (step, first) = (1 + field.is_some() as usize, field.unwrap_or(0) as usize);
    let mut p = Pic { w, h: v.height as usize, full: true, field, ..Pic::default() };
    let lines = p.lines();
    p.levels[0].resize(w * 2 * lines, 0);
    for (y, o) in p.levels[0].chunks_mut(w * 2).enumerate() {
        strata_mxl::v210_to_uyvy(&b[(y * step + first) * pitch..][..pitch], o, w);
    }
    for l in 0..2 {
        let (a, b) = (((w >> l) & !1) * 2, ((w >> (l + 1)) & !1) * 2);
        let mut to = vec![0u8; b * (lines >> (l + 1))];
        for (y, o) in to.chunks_mut(b).enumerate() {
            let two = &p.levels[l][y * 2 * a..][..a * 2];
            halve(&two[..a], &two[a..], o);
        }
        p.levels[l + 1] = to;
    }
    p
}

/// L'image d'une autre taille ou d'une autre cadence, au format du programme.
fn convert(b: &[u8], from: &Video, to: &Video, out: &mut Vec<u8>) {
    let p = pic(b, from, (from.interlaced && !to.interlaced).then_some(0));
    let (w, h) = (to.width as usize, to.height as usize);
    let mut u = [128u8, 16].repeat(w * h);
    let (at, crop) = fit(Rect { x: 0, y: 0, w, h }, p.w, p.h, Fit::Fill);
    Plan::new(at, crop, &p, ALL).draw(&p, &mut u, w * 2, 0..h, &mut Vec::new());
    let pitch = strata_mxl::v210_stride(to.width);
    out.resize(frame(to), 0);
    for (o, r) in out.chunks_mut(pitch).zip(u.chunks(w * 2)) {
        strata_mxl::uyvy_to_v210(r, o, w);
    }
}

/// `a` donne deux images pendant une de `b`.
fn twice(a: &Video, b: &Video) -> bool {
    a.rate.0 as u64 * b.rate.1 as u64 == 2 * b.rate.0 as u64 * a.rate.1 as u64
}

fn same(a: &Video, b: &Video) -> bool {
    (a.width, a.height, a.interlaced) == (b.width, b.height, b.interlaced)
        && a.rate.0 as u64 * b.rate.1 as u64 == b.rate.0 as u64 * a.rate.1 as u64
}

/// L'image d'une source à l'instant `t` (ns TAI), au format du programme. Faux : elle n'en a pas.
pub fn grab(r: &VideoReader, t: u64, v: &Video, raw: &mut Vec<u8>, out: &mut Vec<u8>) -> bool {
    let step = 1 + r.video.interlaced as u64;
    let at = strata_mxl::grain_at(t, r.grain_rate(), r.video.interlaced);
    let alike = same(&r.video, v);
    // Même taille, en progressif : rien à recalculer ; au double de la cadence, chaque trame vient de son image.
    let plain = !r.video.interlaced && (r.video.width, r.video.height) == (v.width, v.height);
    let fields = plain && v.interlaced && twice(&r.video, v);
    // Celle de l'instant, sinon la plus proche avant (une image perdue), puis après (un écrivain en avance).
    for i in [0i64, -1, -2, -3, 1, 2] {
        let i = at.saturating_add_signed(i * step as i64);
        if alike || plain {
            if r.grain_into(i, out) {
                if fields && r.grain_into(i + 1, raw) && raw.len() == out.len() {
                    let pitch = strata_mxl::v210_stride(v.width);
                    let odd = |b: usize| (b / pitch) % 2 == 1;
                    (0..out.len()).step_by(pitch).filter(|b| odd(*b)).for_each(|b| {
                        out[b..b + pitch].copy_from_slice(&raw[b..b + pitch]);
                    });
                }
                return true;
            }
        } else if r.grain_into(i, raw) {
            convert(raw, &r.video, v, out);
            return true;
        }
    }
    false
}

/// Le format du programme : celui de la première caméra de l'émission qui a une image.
fn format(app: &App, mxl: &Mxl, s: &Show) -> Option<Video> {
    // Personne à table : n'importe quelle caméra reliée donne le format.
    let (c, st) = (app.config(), app.studio());
    let l: Vec<String> = app.cams(s).into_iter().chain(c.pictures(&st).map(|i| i.id.clone())).collect();
    l.into_iter().find_map(|id| {
        let f = app.feeds.get(&id)?;
        let id = f.source.video.as_deref().and_then(flow_uuid)?;
        mxl.is_active(id).then(|| mxl.video_of(id)).flatten()
    })
}

struct Writers {
    v: Video,
    pgm: VideoWriter,
    clean: VideoWriter,
    sound: [Option<AudioWriter>; 2],
    /// Les retours ([`crate::dests::returns`]).
    back: Vec<(String, Option<u8>, AudioWriter)>,
}

/// Ouvre les retours qui manquent, ferme ceux qui n'ont plus lieu d'être.
fn backs(app: &App, mxl: &Mxl, l: &mut Vec<(String, Option<u8>, AudioWriter)>) {
    let want = crate::dests::returns(app);
    l.retain(|x| want.iter().any(|w| w.0 == x.0));
    for (id, name, ch) in want {
        if l.iter().any(|x| x.0 == id) {
            continue;
        }
        let flow = strata_mxl::flow_id(&format!("{}/audio", app.flow(&id)));
        match mxl.audio_writer(flow, &format!("{} · {name}", app.studio().name), 2) {
            Ok(w) => l.push((id, ch, w)),
            Err(e) => tracing::debug!("the return {id}: {e}"),
        }
    }
}

fn open(app: &App, mxl: &Mxl, v: Video) -> Result<Writers, String> {
    let of = app.studio().name.clone();
    let w = |id: &str, name: &str| mxl.video_writer(strata_mxl::flow_id(&app.flow(id)), &format!("{of} · {name}"), &v);
    let a = |id: &str, name: &str| {
        let id = strata_mxl::flow_id(&format!("{}/audio", app.flow(id)));
        mxl.audio_writer(id, &format!("{of} · {name}"), 2)
            .inspect_err(|e| tracing::warn!("WARN the sound of the programme: {e}"))
            .ok()
    };
    Ok(Writers {
        pgm: w("pgm", "PGM")?,
        clean: w("clean", "CLEAN")?,
        sound: [a("pgm", "PGM"), a("clean", "CLEAN")],
        back: vec![],
        v,
    })
}

/// La caméra que montre l'image verticale : celle de qui parle, plutôt que le large.
fn tall_cam(app: &App, s: &Show, on: &str) -> String {
    let d = app.air.lock().unwrap();
    let own = s.people.iter().filter(|p| !p.cam.is_empty());
    let one = own.clone().filter(|p| p.cam == on).count() == 1;
    let speaks = d.speaker.as_deref().and_then(|id| own.clone().find(|p| p.id == id));
    match speaks {
        Some(p) if !one => p.cam.clone(),
        _ => on.to_string(),
    }
}

/// Le milieu de l'image, 608 points pour 1080 lignes, à l'échelle du programme.
fn middle(b: &[u8], v: &Video) -> Vec<u8> {
    let (w, h, pitch) = (v.width as usize, v.height as usize, strata_mxl::v210_stride(v.width));
    let tw = tall_width(v);
    let x = ((w - tw) / 2) & !1;
    let mut out = Vec::with_capacity(tw * h * 2);
    let mut row = vec![0u8; w * 2];
    for l in b.chunks(pitch).take(h) {
        strata_mxl::v210_to_uyvy(l, &mut row, w);
        out.extend_from_slice(&row[x * 2..][..tw * 2]);
    }
    out
}

/// Une note d'essai dans l'oreillette, `at` ms après l'avoir demandée.
fn bip(at: i64, out: &mut [f32]) {
    if !(0..900).contains(&at) {
        return;
    }
    for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let t = at as f32 / 1000.0 + i as f32 / 48_000.0;
        let v = (t * 880.0 * std::f32::consts::TAU).sin() * 0.12;
        f.iter_mut().for_each(|x| *x += v);
    }
}

pub fn tall_width(v: &Video) -> usize {
    (TALL * v.height as usize / 1080).min(v.width as usize) & !3
}

/// Le fil appelant en temps réel, à la priorité que donne le Core aux fils de cadence (`STRATA_RT_PRIORITY`) ; pas
/// permis, il passe au moins devant les encodeurs.
pub fn realtime() {
    let given = std::env::var("STRATA_RT_PRIORITY").ok().and_then(|v| v.trim().parse::<i32>().ok());
    let off = std::env::var("STRATA_NO_REALTIME").is_ok_and(|v| !v.is_empty() && v != "0");
    crate::rec::ahead(-10);
    let Some(sched_priority) = given.filter(|p| !off && (1..=99).contains(p)) else { return };
    let p = libc::sched_param { sched_priority };
    // SAFETY: a system call on the calling thread, with an initialised argument; its children do not inherit it.
    let ok = unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK, &p) } == 0;
    tracing::info!("programme: {}", if ok { "in real time" } else { "at normal priority" });
}

/// Le fil du programme.
pub fn run(app: &Arc<App>) {
    realtime();
    let mut out: Option<Writers> = None;
    let mut pacer = Pacer::new();
    let mut follow: HashMap<String, (String, Follow)> = HashMap::new();
    let mut ears = Ears::new();
    let mut mix = Mix::default();
    let (mut raw, mut clean, mut other) = (Vec::new(), Vec::<u8>::new(), Vec::new());
    let (mut fill, mut keyb, mut pgm) = (Vec::new(), Vec::new(), Vec::<u8>::new());
    let (mut page, mut two, mut gain) = (Vec::<u8>::new(), Vec::<u8>::new(), 1.0f32);
    let (mut last_ok, mut said_e, mut idle, mut looked) = (0i64, String::new(), 0i64, 0i64);
    while !app.gone() {
        let c = app.config();
        let (Some(mxl), Some(s)) = (app.mxl(), c.current()) else {
            out = None;
            app.out.alive.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        // Le format ne change jamais pendant un tournage.
        if out.is_none() || (!app.rolling() && now_ms() - idle > 1000) {
            idle = now_ms();
            let want = format(app, &mxl, s).or(out.as_ref().map(|o| o.v));
            if let Some(v) = want.filter(|v| out.as_ref().is_none_or(|o| !same(&o.v, v))) {
                drop(out.take());
                match open(app, &mxl, v) {
                    Ok(w) => {
                        tracing::info!("programme: {}", said(&v));
                        *app.out.video.lock().unwrap() = Some(v);
                        (clean, pacer) = (black(&v), Pacer::new());
                        out = Some(w);
                    }
                    Err(e) if e != said_e => {
                        tracing::warn!("WARN programme: {e}");
                        said_e = e;
                    }
                    Err(_) => {}
                }
            }
        }
        let Some(o) = &mut out else {
            app.out.alive.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        let v = o.v;
        if now_ms() - looked > 1000 {
            looked = now_ms();
            backs(app, &mxl, &mut o.back);
        }
        let at = pacer.wait(&o.pgm);
        let t = o.pgm.time_of(at).saturating_sub(LATE_NS);
        // Chaque caméra garde son lecteur ouvert : une coupe ne perd pas une image.
        follow.retain(|id, (f, _)| app.feeds.get(id).is_some_and(|x| x.source.video.as_ref() == Some(f)));
        for i in &c.inputs {
            if let Some(f) = app.feeds.get(&i.id).and_then(|f| f.source.video.clone()) {
                if let (false, Some(u)) = (follow.contains_key(&i.id), flow_uuid(&f)) {
                    follow.insert(i.id.clone(), (f, Follow::new(u)));
                }
            }
        }
        let mut picture = |id: &str, raw: &mut Vec<u8>, b: &mut Vec<u8>| {
            follow.get_mut(id).and_then(|(_, f)| f.reader(&mxl)).is_some_and(|r| grab(r, t, &v, raw, b))
        };
        let on = app.air.lock().unwrap().cam.clone();
        // Une source en grand prend la place de la caméra ; à côté, elle lui en laisse une.
        let (doc, source) = app.insert.doc();
        let shown = doc != Doc::Off && picture(&source, &mut raw, &mut page) && page.len() == frame(&v);
        if shown && doc == Doc::Full {
            clean.clone_from(&page);
            last_ok = now_ms();
        } else if picture(&on, &mut raw, &mut clean) && clean.len() == frame(&v) {
            last_ok = now_ms();
        } else if now_ms() - last_ok > 1000 || clean.len() != frame(&v) {
            // Plus rien depuis une seconde : du noir, pas une image figée.
            clean = black(&v);
        }
        if shown && doc == Doc::Side && clean.len() == frame(&v) {
            insert::beside(&page, &clean, &v, &mut two, &mut other);
            std::mem::swap(&mut clean, &mut other);
        }
        let playing = app.insert.picture(&mut page) && page.len() == frame(&v);
        let film = playing && !app.insert.aside();
        if film {
            clean.clone_from(&page);
            last_ok = now_ms();
        } else if playing && clean.len() == frame(&v) {
            insert::beside(&page, &clean, &v, &mut two, &mut other);
            std::mem::swap(&mut clean, &mut other);
        }
        // L'image d'attente : le plateau est caché, l'habillage aussi.
        let hold = app.out.holding().filter(|h| h.len() == frame(&v));
        if let Some(h) = &hold {
            clean.copy_from_slice(h);
            last_ok = now_ms();
        }
        let on = if hold.is_some() || film { String::new() } else { on };
        tall(app, s, &on, at, &v, &clean, &mut raw, &mut other, &mut picture);
        // L'habillage : l'image de Graphics et sa transparence, au même instant.
        pgm.clear();
        pgm.extend_from_slice(&clean);
        if hold.is_none() && !film && s.dress.on && !s.dress.input.is_empty() {
            dress(app, &mxl, &s.dress.input, t, &v, (&mut raw, &mut fill, &mut keyb), &mut pgm);
        }
        let stride = strata_mxl::v210_stride(v.width);
        let r = o.pgm.write_v210_at(&pgm, stride, at).and_then(|_| o.clean.write_v210_at(&clean, stride, at));
        if let Err(e) = r {
            tracing::warn!("WARN programme: {e}");
            out = None;
            continue;
        }
        app.out.alive.store(now_ms() - last_ok < 1000, Ordering::Relaxed);
        // Son son : les échantillons de cette image, exactement.
        let (num, den) = o.pgm.grain_rate();
        let sample = |i: u64| (i as u128 * 48_000 * den as u128 / num.max(1) as u128) as u64;
        let (from, to) = (sample(at), sample(at + 1 + v.interlaced as u64));
        let (mut pcm, voices) = sound(app, &mxl, &c, s, &mut ears, &mut mix, from, (to - from) as usize);
        // Les micros se coupent et reviennent en 40 ms, sans claquement.
        let goal = if insert::mutes(app) { 0.0f32 } else { 1.0 };
        for f in pcm.as_chunks_mut::<2>().0 {
            gain += (goal - gain).clamp(-1.0 / 1920.0, 1.0 / 1920.0);
            f.iter_mut().for_each(|v| *v *= gain);
        }
        let direct = pcm.clone();
        if shown && s.sound.is_empty() {
            // Une source s'entend quand elle se voit.
            let l = listen(app, &mxl, &mut ears, &source, from, (to - from) as usize);
            let side = |i: usize| l.get(i).or(l.first());
            for (i, f) in pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                for (k, o) in f.iter_mut().enumerate() {
                    *o = (*o + side(k).map_or(0.0, |x| x[i])).clamp(-1.0, 1.0);
                }
            }
        }
        app.insert.sound(&mut pcm);
        app.walls.sound(&mut pcm);
        // Les retours : ce qui n'est pas un micro, et les voix de ceux qu'on n'est pas.
        for (id, ch, w) in &mut o.back {
            let mut b: Vec<f32> = pcm.iter().zip(&direct).map(|(a, d)| a - d).collect();
            let hears = |from: Option<u8>| ch.map_or(from.is_some(), |n| from != Some(n));
            for (_, x) in voices.iter().filter(|v| hears(v.0)) {
                b.iter_mut().zip(x).for_each(|(o, v)| *o += v * gain);
            }
            if ch.is_none() {
                bip(now_ms() - app.beep.load(Ordering::Relaxed), &mut b);
            }
            b.iter_mut().for_each(|v| *v = v.clamp(-0.89, 0.89));
            app.out.heard(id, &b);
            let _ = w.write_at(from, &b);
        }
        if hold.is_some() {
            pcm.fill(0.0);
        }
        for w in o.sound.iter_mut().flatten() {
            let _ = w.write_at(from, &pcm);
        }
    }
}

type Grab<'a> = dyn FnMut(&str, &mut Vec<u8>, &mut Vec<u8>) -> bool + 'a;

/// L'image verticale, si quelqu'un l'enregistre.
#[allow(clippy::too_many_arguments)]
fn tall(
    app: &App,
    s: &Show,
    on: &str,
    at: u64,
    v: &Video,
    clean: &[u8],
    raw: &mut Vec<u8>,
    other: &mut Vec<u8>,
    picture: &mut Grab,
) {
    let mut tx = app.out.tall.lock().unwrap();
    let Some(to) = tx.as_ref() else { return };
    let cam = if on.is_empty() { String::new() } else { tall_cam(app, s, on) };
    let b = if cam != on && picture(&cam, raw, other) { &other[..] } else { clean };
    if b.len() == frame(v) {
        // Un encodeur en retard en manque une : il répète la précédente.
        if let Err(std::sync::mpsc::TrySendError::Disconnected(_)) = to.try_send((at, Arc::new(middle(b, v)))) {
            *tx = None;
        }
    }
}

thread_local! {
    static KEYS: std::cell::RefCell<HashMap<String, Follow>> = Default::default();
}

fn dress(
    app: &App,
    mxl: &Mxl,
    input: &str,
    t: u64,
    v: &Video,
    (raw, fill, keyb): (&mut Vec<u8>, &mut Vec<u8>, &mut Vec<u8>),
    pgm: &mut [u8],
) {
    let Some(name) = app.feeds.get(input).and_then(|f| f.source.video.clone()) else { return };
    let base = app.config().input(input).and_then(|i| dressing(&i.source)).unwrap_or(name.clone());
    KEYS.with_borrow_mut(|k| {
        let mut read = |name: String, out: &mut Vec<u8>| {
            let Some(id) = flow_uuid(&name) else { return false };
            let f = k.entry(name).or_insert_with(|| Follow::new(id));
            f.reader(mxl)
                .is_some_and(|r| r.video.width == v.width && r.video.height == v.height && grab(r, t, v, raw, out))
        };
        if read(format!("{base}/key"), keyb) && read(name, fill) {
            key::over(pgm, fill, keyb, strata_mxl::v210_stride(v.width));
        }
    });
}

/// Le nom des flux d'un canal de Graphics (`plugin/graphics/main` → `graphics/main/main`) : le Core ne donne que le
/// numéro de son image, pas de quoi trouver sa transparence.
fn dressing(source: &str) -> Option<String> {
    let c = source.strip_prefix("plugin/graphics/")?;
    Some(if c.contains('/') { format!("graphics/{c}") } else { format!("graphics/{c}/main") })
}

type Ears = HashMap<String, (Vec<String>, Ear)>;

/// Le son d'une entrée, pour les échantillons `from` du programme.
fn listen(app: &App, mxl: &Mxl, ears: &mut Ears, id: &str, from: u64, len: usize) -> Vec<Vec<f32>> {
    let Some(flows) = app.feeds.get(id).map(|f| f.source.audio.clone()) else { return vec![] };
    let e = ears.entry(id.into()).or_insert_with(|| (flows.clone(), Ear::new(&flows)));
    if e.0 != flows {
        *e = (flows.clone(), Ear::new(&flows));
    }
    e.1.read(mxl, from.saturating_sub(LATE_NS * 48 / 1_000_000), len)
}

/// Un son qui repart : le canal de l'invité (None : l'oreillette), et ses échantillons.
type Return = (Option<u8>, Vec<f32>);

/// Le son d'une image : les micros mélangés, ou celui de la console ; et la voix de chacun, avec son canal de Call.
#[allow(clippy::too_many_arguments)]
fn sound(
    app: &App,
    mxl: &Mxl,
    c: &Config,
    s: &Show,
    ears: &mut Ears,
    mix: &mut Mix,
    from: u64,
    len: usize,
) -> (Vec<f32>, Vec<Return>) {
    ears.retain(|id, _| c.input(id).is_some());
    let mut heard: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
    let mut read = |id: &str| -> Vec<Vec<f32>> {
        if let Some(x) = heard.get(id) {
            return x.clone();
        }
        let x = listen(app, mxl, ears, id, from, len);
        heard.insert(id.into(), x.clone());
        x
    };
    let mut out = vec![0.0f32; len * 2];
    let on = app.air.lock().unwrap().voices.clone();
    let mut voices = vec![];
    for p in s.people.iter().filter(|p| !p.mic.is_empty()) {
        if let Some(pcm) = mono(&read(&p.mic), p.channel) {
            let mut one = vec![0.0f32; len * 2];
            mix.add(&p.id, &pcm, on.contains(&p.id), &mut one);
            out.iter_mut().zip(&one).for_each(|(o, v)| *o += v);
            voices.push((c.input(&p.mic).and_then(crate::calls::canal), one));
        }
    }
    if !s.sound.is_empty() {
        let l = read(&s.sound);
        let side = |i: usize| l.get(i).or(l.first());
        for (i, o) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *o = [side(0).map_or(0.0, |x| x[i]), side(1).map_or(0.0, |x| x[i])];
        }
        return (out, voices);
    }
    mix.limit(&mut out);
    (out, voices)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Video = Video { width: 1920, height: 1080, rate: (25, 1), interlaced: true };

    #[test]
    fn the_flows_of_graphics() {
        assert_eq!(dressing("plugin/graphics/main").as_deref(), Some("graphics/main/main"));
        assert_eq!(dressing("plugin/graphics/main/web").as_deref(), Some("graphics/main/web"));
        assert_eq!(dressing("stream-in/a"), None);
    }

    #[test]
    fn formats_are_said() {
        assert_eq!(said(&HD), "1080i50");
        assert_eq!(said(&Video { rate: (60_000, 1001), interlaced: false, ..HD }), "1080p59.94");
        assert!(same(&HD, &Video { rate: (50, 2), ..HD }) && !same(&HD, &Video { interlaced: false, ..HD }));
    }

    #[test]
    fn another_size_becomes_the_programme() {
        let small = Video { width: 1280, height: 720, rate: (50, 1), interlaced: false };
        let row = [100u8, 90, 140, 90].repeat(640);
        let mut line = vec![0u8; strata_mxl::v210_stride(1280)];
        strata_mxl::uyvy_to_v210(&row, &mut line, 1280);
        let mut out = Vec::new();
        convert(&line.repeat(720), &small, &HD, &mut out);
        assert_eq!(out.len(), frame(&HD));
        let mut back = vec![0u8; 3840];
        strata_mxl::v210_to_uyvy(
            &out[500 * strata_mxl::v210_stride(1920)..][..strata_mxl::v210_stride(1920)],
            &mut back,
            1920,
        );
        assert_eq!(&back[..4], [100, 90, 140, 90]);
    }

    #[test]
    fn the_hold_image() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = still(&d);
        assert!(drawn(&f, &HD).is_err() && neutral(&HD).len() == frame(&HD));
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=white:s=400x400", "-frames:v", "1"])
            .arg(&f)
            .status()
            .unwrap();
        assert!(ok.success());
        let b = drawn(&f, &HD).unwrap();
        let mut row = vec![0u8; 3840];
        strata_mxl::v210_to_uyvy(&b[..strata_mxl::v210_stride(1920)], &mut row, 1920);
        assert!(row[1] > 230 && row[0].abs_diff(128) < 3);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_vertical_picture_is_the_middle() {
        let m = middle(&black(&HD), &HD);
        assert_eq!((tall_width(&HD), m.len()), (608, 608 * 1080 * 2));
        assert_eq!(&m[..4], [128, 16, 128, 16]);
    }
}
