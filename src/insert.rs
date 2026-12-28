//! Ce qui remplace le plateau un moment : l'ordinateur, en grand ou à côté de la personne, et les jingles. Le programme
//! ([`crate::mix`]) les prend image par image ; avec un mélangeur, Studio les lui envoie sur son entrée à lui.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{sync_channel, Receiver, TryRecvError},
        Arc, Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};
use strata_mxl::Video;

use crate::{
    gear::Order,
    mix::{self, frame},
    model::{Jingle, Show},
    now_ms,
    paint::{corner, Canvas, Color},
    rig,
    scale::{fit, Fit, Pic, Plan, Rect, Scan, ALL},
    App,
};

/// Un jingle dure au plus dix minutes.
const LONG: i64 = 600_000;
/// Prêts d'avance, pour partir dès qu'on appuie : tant de jingles, d'au plus deux minutes.
const READY: usize = 6;
const SHORT: i64 = 120_000;
/// Le temps que le mélangeur passe sur Studio, la première image attend.
const LEAD: i64 = 200;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Doc {
    #[default]
    Off,
    /// En grand.
    Full,
    /// À côté de la personne.
    Side,
}

impl Doc {
    pub fn of(s: &str) -> Doc {
        match s {
            "full" => Doc::Full,
            "side" => Doc::Side,
            _ => Doc::Off,
        }
    }

    pub fn said(self) -> &'static str {
        match self {
            Doc::Off => "",
            Doc::Full => "full",
            Doc::Side => "side",
        }
    }
}

/// Un jingle qui passe.
struct Play {
    j: Jingle,
    /// Sa première image à cet instant (ms).
    at: i64,
    frames: Option<Receiver<Vec<u8>>>,
    child: Option<Child>,
    /// La dernière image, et combien sont passées.
    last: Vec<u8>,
    seen: usize,
    pcm: Vec<f32>,
    pos: usize,
}

impl Drop for Play {
    fn drop(&mut self) {
        self.frames = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[derive(Default)]
pub struct Insert {
    doc: Mutex<Doc>,
    play: Mutex<Option<Play>>,
    /// Le jingle demandé, le temps qu'il s'ouvre.
    opening: Mutex<Option<String>>,
    /// Les micros sont coupés sur le mélangeur.
    muted: Mutex<bool>,
    /// Les jingles de l'émission, ouverts d'avance, et le format de leurs images.
    ready: Mutex<Vec<(Video, Play)>>,
}

impl Insert {
    pub fn doc(&self) -> Doc {
        *self.doc.lock().unwrap()
    }

    pub fn show(&self, d: Doc) {
        *self.doc.lock().unwrap() = d;
    }

    /// Un jingle qui a une image est à l'écran.
    pub fn film(&self) -> bool {
        self.play.lock().unwrap().as_ref().is_some_and(|p| p.j.video)
    }

    /// Les micros se taisent.
    pub fn mute(&self) -> bool {
        self.play.lock().unwrap().as_ref().is_some_and(|p| p.j.mute)
    }

    pub fn stop(&self) {
        *self.opening.lock().unwrap() = None;
        *self.play.lock().unwrap() = None;
    }

    /// L'image du jingle, `n` images après la dernière demandée ; ce qui n'est pas prêt répète la précédente.
    pub fn picture(&self, out: &mut Vec<u8>) -> bool {
        let mut p = self.play.lock().unwrap();
        let Some(p) = p.as_mut().filter(|p| p.j.video) else { return false };
        if now_ms() >= p.at {
            let mut over = false;
            if let Some(f) = &p.frames {
                p.seen += 1;
                // En retard sur son propre son : il rattrape.
                while p.seen > 0 {
                    match f.try_recv() {
                        Ok(b) => (p.last, p.seen) = (b, p.seen - 1),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            over = true;
                            break;
                        }
                    }
                }
            }
            if over {
                p.frames = None;
            }
        }
        out.clear();
        out.extend_from_slice(&p.last);
        true
    }

    /// Le son du jingle, ajouté ; fini, il s'en va.
    pub fn sound(&self, out: &mut [f32]) {
        let mut l = self.play.lock().unwrap();
        let Some(p) = l.as_mut().filter(|p| now_ms() >= p.at) else { return };
        if let Some(b) = p.pcm.get(p.pos..) {
            out.iter_mut().zip(b).for_each(|(o, v)| *o = (*o + v).clamp(-1.0, 1.0));
        }
        p.pos += out.len();
        if p.pos as i64 / 96 >= p.j.ms && (p.frames.is_none() || p.pos as i64 / 96 >= p.j.ms + 1000) {
            *l = None;
        }
    }

    pub fn view(&self) -> Value {
        let p = self.play.lock().unwrap();
        json!({
            "doc": self.doc().said(),
            "jingle": p.as_ref().map(|p| json!({ "id": p.j.id, "name": p.j.name, "at": p.at, "ms": p.j.ms, "mute": p.j.mute })),
            "opening": *self.opening.lock().unwrap(),
        })
    }
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("jingles")
}

/// L'ordinateur du studio : son entrée.
pub fn computer(app: &App) -> Option<String> {
    let s = app.studio();
    s.computer.then(|| rig::extra(&s.id, "pc"))
}

/// Montre l'ordinateur, ou le retire.
pub fn show(app: &App, d: Doc) -> Result<(), String> {
    if d != Doc::Off {
        let pc = computer(app).ok_or("this studio has no computer")?;
        if !app.air.lock().unwrap().signal.contains(&pc) {
            return Err("the computer has no picture".into());
        }
    }
    app.insert.show(d);
    Ok(())
}

fn ffmpeg() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin"]).stdin(Stdio::null()).stderr(Stdio::null());
    c
}

/// Tout son son, stéréo.
fn pcm(file: &Path) -> Vec<f32> {
    let o = ffmpeg()
        .arg("-i")
        .arg(file)
        .args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-t", "600", "-f", "f32le", "pipe:1"])
        .output();
    let b = o.map(|o| o.stdout).unwrap_or_default();
    b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Ses images au format du programme, lues en avance.
fn film(file: &Path, v: &Video) -> Result<(Child, Receiver<Vec<u8>>), String> {
    let (w, h) = (v.width, v.height);
    let rate = v.rate.0 * if v.interlaced { 2 } else { 1 };
    let mut vf = format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:-1:-1,setsar=1,fps={rate}/{}",
        v.rate.1
    );
    if v.interlaced {
        vf += ",interlace=scan=tff";
    }
    vf += ",format=yuv422p10le";
    let mut c = ffmpeg()
        .arg("-i")
        .arg(file)
        .args(["-map", "0:v:0", "-vf", &vf, "-c:v", "v210", "-f", "rawvideo", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "ffmpeg is not on this server".to_string())?;
    let mut o = c.stdout.take().ok_or("no pipe")?;
    let len = frame(v);
    let (tx, rx) = sync_channel(12);
    std::thread::spawn(move || loop {
        let mut b = vec![0u8; len];
        if o.read_exact(&mut b).is_err() || tx.send(b).is_err() {
            return;
        }
    });
    Ok((c, rx))
}

/// Ouvre un jingle : ses premières images et tout son son.
fn open(file: &Path, j: Jingle, v: &Video) -> Result<Play, String> {
    // Dès qu'il est lancé, ffmpeg s'arrête avec ceci.
    let mut p = Play { j, at: 0, frames: None, child: None, last: vec![], seen: 0, pcm: vec![], pos: 0 };
    if p.j.video {
        let (c, rx) = film(file, v)?;
        p.child = Some(c);
        p.last = rx.recv_timeout(Duration::from_secs(6)).map_err(|_| "ce fichier ne se lit pas")?;
        p.frames = Some(rx);
    }
    p.pcm = pcm(file);
    Ok(p)
}

/// Le fil qui tient prêts les jingles de l'émission, studio allumé.
pub fn follow(app: &Arc<App>) {
    let mut bad: Vec<String> = vec![];
    while !app.gone() {
        std::thread::sleep(Duration::from_millis(300));
        let v = (*app.out.video.lock().unwrap()).filter(|_| app.lit());
        let c = app.config();
        let short = |j: &&Jingle| j.ms <= SHORT;
        let want: Vec<&Jingle> = c
            .current()
            .filter(|_| v.is_some())
            .map_or(vec![], |s| s.jingles.iter().filter(short).take(READY).collect());
        let next = {
            let mut l = app.insert.ready.lock().unwrap();
            l.retain(|(f, p)| Some(*f) == v && want.iter().any(|j| j.file == p.j.file));
            want.iter().find(|j| !bad.contains(&j.file) && !l.iter().any(|(_, p)| p.j.file == j.file)).copied()
        };
        let (Some(j), Some(v)) = (next, v) else { continue };
        // Celui qu'on vient de lancer se rouvre après.
        if app.insert.play.lock().unwrap().is_some() || app.insert.opening.lock().unwrap().is_some() {
            continue;
        }
        match open(&folder(&app.data_dir).join(&j.file), j.clone(), &v) {
            Ok(p) => app.insert.ready.lock().unwrap().push((v, p)),
            Err(_) => bad.push(j.file.clone()),
        }
    }
}

/// Lance un jingle ; vide : arrête celui qui passe.
pub fn play(app: &Arc<App>, id: &str) -> Result<(), String> {
    app.insert.stop();
    if id.is_empty() {
        return Ok(());
    }
    let c = app.config();
    let j = c.current().and_then(|s| s.jingles.iter().find(|j| j.id == id)).cloned().ok_or("this is no longer here")?;
    let v = app.out.video.lock().unwrap().ok_or("no camera has a picture")?;
    let file = folder(&app.data_dir).join(&j.file);
    if !file.is_file() {
        return Err("this is no longer here".into());
    }
    let go = |app: &App, mut p: Play| {
        p.at = now_ms() + if p.j.video && app.studio().mixer.on() { LEAD } else { 0 };
        *app.insert.play.lock().unwrap() = Some(p);
    };
    let ready = {
        let mut l = app.insert.ready.lock().unwrap();
        l.iter().position(|(f, p)| *f == v && p.j.file == j.file).map(|i| l.swap_remove(i).1)
    };
    if let Some(p) = ready {
        // Son nom et sa coupure des micros ont pu changer depuis.
        let mut p = p;
        p.j = j;
        go(app, p);
        return Ok(());
    }
    *app.insert.opening.lock().unwrap() = Some(id.into());
    let app = app.clone();
    std::thread::spawn(move || {
        let r = open(&file, j.clone(), &v);
        let mut wanted = app.insert.opening.lock().unwrap();
        // Arrêté, ou un autre demandé entre-temps.
        if wanted.as_ref() != Some(&j.id) {
            return;
        }
        *wanted = None;
        drop(wanted);
        match r {
            Ok(p) => go(&app, p),
            Err(e) => app.tell(&format!("{} : {e}", j.name)),
        }
    });
    Ok(())
}

/// Les micros du mélangeur suivent le jingle.
pub fn mics(app: &App) {
    let mut was = app.insert.muted.lock().unwrap();
    let mute = app.insert.mute();
    if *was != mute {
        *was = mute;
        sound(app, !mute);
    }
}

/// Ouvre ou coupe les micros sur le mélangeur.
pub fn sound(app: &App, on: bool) {
    let m = &app.studio().mixer;
    for p in m.inputs.iter().filter(|p| p.what == "mics") {
        app.desk.order(Order::Sound(app.slot(p), on));
    }
}

/// Un fichier envoyé par une page : sa durée, s'il a une image.
pub fn read(file: &Path) -> Result<(i64, bool), String> {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type:stream_disposition=attached_pic"])
        .args(["-of", "json"])
        .arg(file)
        .output()
        .map_err(|_| "ffmpeg is not on this server".to_string())?;
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
    let l = v["streams"].as_array().cloned().unwrap_or_default();
    // La pochette d'un MP3 n'est pas une image.
    let video = l.iter().any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = l.iter().any(|s| s["codec_type"] == "audio");
    let ms = v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).map_or(0, |d| (d * 1000.0) as i64);
    if !(video || audio) || ms < 100 {
        return Err("this is not a video or a sound".into());
    }
    if ms > LONG {
        return Err("a jingle lasts ten minutes at most".into());
    }
    Ok((ms, video))
}

/// Les fichiers dont plus aucune émission ne se sert.
pub fn sweep(data: &Path, shows: &[Show]) {
    let used = |n: &str| shows.iter().flat_map(|s| &s.jingles).any(|j| j.file == n);
    for f in std::fs::read_dir(folder(data)).into_iter().flatten().flatten() {
        if !used(&f.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Le fond de « À côté » : bleu nuit, un peu plus clair en haut.
fn night(y: usize, h: usize) -> u8 {
    (40 - y * 20 / h.max(1)) as u8
}

/// Le document et la personne, l'un à côté de l'autre, au format du programme.
pub fn beside(doc: &[u8], face: &[u8], v: &Video, u: &mut Vec<u8>, out: &mut Vec<u8>) {
    let (w, h) = (v.width as usize, v.height as usize);
    u.resize(w * h * 2, 0);
    for (y, l) in u.chunks_mut(w * 2).enumerate() {
        let k = night(y, h);
        l.as_chunks_mut::<4>().0.fill([138, k, 124, k]);
    }
    let z = |n: usize| (n * h / 1080) & !1;
    let (dw, dh) = (z(1216), z(684));
    let top = ((h - dh) / 2) & !1;
    let (left, gap) = (((w - z(1216) - z(560) - z(32)) / 2) & !1, z(32));
    let at =
        [(doc, Rect { x: left, y: top, w: dw, h: dh }), (face, Rect { x: left + dw + gap, y: top, w: z(560), h: dh })];
    std::thread::scope(|sc| {
        // Les deux se lisent en parallèle, puis se posent l'un après l'autre.
        let l = at.map(|(b, r)| {
            sc.spawn(move || {
                let fields: &[Option<u8>] = if v.interlaced { &[Some(0), Some(1)] } else { &[None] };
                let l: Vec<(Pic, Plan)> = fields
                    .iter()
                    .map(|f| {
                        let p = mix::pic(b, v, *f);
                        let (r, crop) = fit(r, p.w, p.h, Fit::Fill);
                        let scan = f.map_or(ALL, |f| Scan { first: f as usize, step: 2 });
                        let plan = Plan::new(r, crop, &p, scan);
                        (p, plan)
                    })
                    .collect();
                l
            })
        });
        for t in l {
            for (p, plan) in t.join().unwrap_or_default() {
                plan.draw(&p, u, w * 2, 0..h, &mut Vec::new());
            }
        }
    });
    let r = z(20) as i32;
    for (_, a) in at {
        round_off(u, w, h, a, r);
    }
    let pitch = strata_mxl::v210_stride(v.width);
    out.resize(frame(v), 0);
    for (o, r) in out.chunks_mut(pitch).zip(u.chunks(w * 2)) {
        strata_mxl::uyvy_to_v210(r, o, w);
    }
}

/// Arrondit une image posée sur le fond.
fn round_off(u: &mut [u8], w: usize, h: usize, a: Rect, r: i32) {
    let back = |y: i32| Color(night(y as usize, h), 138, 124);
    let (x0, x1) = (a.x as i32, (a.x + a.w) as i32 - 1);
    let mut c = Canvas::new(u, w, 0..h);
    for i in 0..r {
        for (y, cov) in [(a.y as i32 + i, corner(r, i)), ((a.y + a.h) as i32 - 1 - i, corner(r, i))] {
            for (k, v) in cov.iter().enumerate().filter(|(_, v)| **v < 255) {
                c.shade(x0 + k as i32, y, 1, 1, back(y), 255 - v);
                c.shade(x1 - k as i32, y, 1, 1, back(y), 255 - v);
            }
        }
    }
}
