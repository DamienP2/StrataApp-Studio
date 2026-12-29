//! Ce qui remplace le plateau un moment : une autre source (un ordinateur), en grand ou à côté de la personne, et les médias. Le programme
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
    player::{self, Ext},
    scale::{fit, Fit, Pic, Plan, Rect, Scan, ALL},
    App,
};

/// Un média dure au plus dix minutes.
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

/// Le son d'un média qui passe.
pub struct Voice {
    pcm: Vec<f32>,
    pos: usize,
    /// Il part à cet instant (ms).
    pub at: i64,
    gain: f32,
    repeat: bool,
    /// Les micros se taisent.
    pub mute: bool,
}

impl Voice {
    pub fn add(&mut self, out: &mut [f32]) {
        if now_ms() < self.at {
            return;
        }
        let n = self.pcm.len();
        if self.gain > 0.0 && n > 0 {
            for (i, o) in out.iter_mut().enumerate() {
                let k = self.pos + i;
                let v = self.pcm.get(if self.repeat { k % n } else { k }).copied().unwrap_or(0.0);
                *o = (*o + v * self.gain).clamp(-1.0, 1.0);
            }
        }
        self.pos += out.len();
    }

    /// Depuis combien de temps il s'entend (ms).
    fn ran(&self) -> i64 {
        self.pos as i64 / 96
    }
}

/// Comment un média se lit : en boucle, sur un écran debout.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct How {
    pub repeat: bool,
    pub tall: bool,
}

/// Un média qui passe.
pub struct Play {
    pub j: Jingle,
    how: How,
    /// Sa première image à cet instant (ms).
    pub at: i64,
    frames: Option<Receiver<Vec<u8>>>,
    child: Option<Child>,
    /// La dernière image, et combien sont passées.
    last: Vec<u8>,
    seen: usize,
    /// Pris par qui le fait entendre.
    pub voice: Option<Voice>,
}

impl Play {
    /// Son image, `n` images après la dernière demandée ; ce qui n'est pas prêt répète la précédente.
    pub fn frame(&mut self, out: &mut Vec<u8>) {
        if now_ms() >= self.at {
            let mut over = false;
            if let Some(f) = &self.frames {
                self.seen += 1;
                // En retard sur son propre son : il rattrape.
                while self.seen > 0 {
                    match f.try_recv() {
                        Ok(b) => (self.last, self.seen) = (b, self.seen - 1),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            over = true;
                            break;
                        }
                    }
                }
            }
            if over {
                self.frames = None;
            }
        }
        out.clear();
        out.extend_from_slice(&self.last);
    }

    /// Fini après `ran` ms : ni une image, ni une boucle ne finit seule.
    pub fn over(&self, ran: i64) -> bool {
        !self.j.still && !self.how.repeat && ran >= self.j.ms && (self.frames.is_none() || ran >= self.j.ms + 1000)
    }

    pub fn start(&mut self, at: i64) {
        self.at = at;
        if let Some(v) = &mut self.voice {
            v.at = at;
        }
    }

    pub fn view(&self) -> Value {
        json!({ "id": self.j.id, "name": self.j.name, "at": self.at, "ms": self.j.ms, "mute": self.j.mutes(), "kind": self.j.kind,
            "still": self.j.still, "repeat": self.how.repeat })
    }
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
    /// La source montrée, et comment.
    doc: Mutex<(Doc, String)>,
    play: Mutex<Option<Play>>,
    /// Le média demandé, le temps qu'il s'ouvre.
    opening: Mutex<Option<String>>,
    /// Un média lu par un autre lecteur ([`crate::player`]).
    ext: Mutex<Option<Ext>>,
    /// Ce qui vient d'y finir ou d'y être arrêté, à rendre.
    left: Mutex<Option<Ext>>,
    /// Les micros sont coupés sur le mélangeur.
    muted: Mutex<bool>,
    /// Les médias de l'émission, ouverts d'avance, et le format de leurs images.
    ready: Mutex<Vec<(Video, Play)>>,
}

impl Insert {
    pub fn doc(&self) -> (Doc, String) {
        self.doc.lock().unwrap().clone()
    }

    pub fn show(&self, d: Doc, id: &str) {
        *self.doc.lock().unwrap() = (d, id.into());
    }

    /// Le plateau revient.
    pub fn hide(&self) {
        self.show(Doc::Off, "");
    }

    /// Un média qui a une image est à l'écran.
    pub fn film(&self) -> bool {
        self.play.lock().unwrap().as_ref().is_some_and(|p| p.j.video)
    }

    /// Il se montre à côté de la personne.
    pub fn aside(&self) -> bool {
        self.play.lock().unwrap().as_ref().is_some_and(|p| p.j.place == "side")
    }

    /// L'entrée du mélangeur où passe un média lu ailleurs.
    pub fn plug(&self) -> Option<String> {
        self.ext.lock().unwrap().as_ref()?.plug()
    }

    /// Quelque chose passe, d'où que ce soit.
    pub fn busy(&self) -> bool {
        self.film() || self.ext.lock().unwrap().is_some()
    }

    /// Un média part (ou s'arrête) sur un autre lecteur.
    pub fn outside(&self, e: Option<Ext>) {
        if let Some(old) = std::mem::replace(&mut *self.ext.lock().unwrap(), e) {
            *self.left.lock().unwrap() = Some(old);
        }
    }

    /// Celui qu'il faut arrêter chez son lecteur.
    pub fn leaves(&self) -> Option<Ext> {
        if self.ext.lock().unwrap().as_ref().is_some_and(Ext::over) {
            self.outside(None);
        }
        self.left.lock().unwrap().take()
    }

    /// Les micros se taisent.
    pub fn mute(&self) -> bool {
        self.play.lock().unwrap().as_ref().is_some_and(|p| p.j.mutes())
            || self.ext.lock().unwrap().as_ref().is_some_and(|e| e.j.mutes())
    }

    pub fn stop(&self) {
        self.outside(None);
        *self.opening.lock().unwrap() = None;
        *self.play.lock().unwrap() = None;
    }

    /// L'image du média.
    pub fn picture(&self, out: &mut Vec<u8>) -> bool {
        let mut p = self.play.lock().unwrap();
        let Some(p) = p.as_mut().filter(|p| p.j.video) else { return false };
        p.frame(out);
        true
    }

    /// Le son du média, ajouté ; fini, il s'en va.
    pub fn sound(&self, out: &mut [f32]) {
        let mut l = self.play.lock().unwrap();
        let Some(p) = l.as_mut().filter(|p| now_ms() >= p.at) else { return };
        let ran = p.voice.as_mut().map_or(0, |v| {
            v.add(out);
            v.ran()
        });
        if p.over(ran) {
            *l = None;
        }
    }

    pub fn view(&self) -> Value {
        let p = self.play.lock().unwrap();
        let (how, id) = self.doc();
        json!({
            "doc": how.said(),
            "source": id,
            "jingle": p.as_ref().map(Play::view).or_else(|| self.ext.lock().unwrap().as_ref().map(Ext::view)),
            "opening": *self.opening.lock().unwrap(),
        })
    }
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("jingles")
}

/// Les sources dont l'émission se sert et qui ont une image, et comment les montrer.
pub fn sources(app: &App, s: &Show) -> Vec<(String, Doc)> {
    let a = app.air.lock().unwrap();
    s.sources.iter().filter(|x| a.signal.contains(x.0)).map(|(id, how)| (id.clone(), Doc::of(how))).collect()
}

/// Montre une source de l'émission, ou la retire.
pub fn show(app: &App, id: &str, d: Doc) -> Result<(), String> {
    if d == Doc::Off {
        app.insert.hide();
        return Ok(());
    }
    if !app.config().current().is_some_and(|s| s.sources.contains_key(id)) {
        return Err("this source is not in the show".into());
    }
    if !app.air.lock().unwrap().signal.contains(id) {
        return Err("this source has no picture".into());
    }
    app.insert.show(d, id);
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

/// Ce que devient son image : entière au milieu (un fond remplit) ; sur un écran debout, couchée comme lui (il est
/// pivoté d'un quart de tour vers la droite).
pub fn shape(j: &Jingle, v: &Video, how: How) -> String {
    let (w, h) = if how.tall { (v.height, v.width) } else { (v.width, v.height) };
    let mut vf = if j.kind == "back" {
        format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}")
    } else {
        // Une image fixe n'a pas les couleurs de la vidéo.
        let c = if j.still { ":out_color_matrix=bt709:out_range=tv" } else { "" };
        format!("scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic{c},pad={w}:{h}:-1:-1")
    };
    vf += ",setsar=1";
    if how.tall {
        vf += ",transpose=cclock";
    }
    if !j.still {
        vf += &format!(",fps={}/{}", v.rate.0 * if v.interlaced { 2 } else { 1 }, v.rate.1);
        if v.interlaced {
            vf += ",interlace=scan=tff";
        }
    }
    vf + ",format=yuv422p10le"
}

/// Ses images au format du programme, lues en avance.
fn film(file: &Path, j: &Jingle, v: &Video, how: How) -> Result<(Child, Receiver<Vec<u8>>), String> {
    let vf = shape(j, v, how);
    let again: &[&str] = if how.repeat && !j.still { &["-stream_loop", "-1"] } else { &[] };
    let mut c = ffmpeg()
        .args(again)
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

/// Ouvre un média : ses premières images et tout son son.
pub fn open(file: &Path, j: Jingle, v: &Video, how: How) -> Result<Play, String> {
    // Dès qu'il est lancé, ffmpeg s'arrête avec ceci.
    let mut p = Play { j, how, at: 0, frames: None, child: None, last: vec![], seen: 0, voice: None };
    if p.j.video {
        let (c, rx) = film(file, &p.j, v, how)?;
        p.child = Some(c);
        p.last = rx.recv_timeout(Duration::from_secs(6)).map_err(|_| "ce fichier ne se lit pas")?;
        p.frames = (!p.j.still).then_some(rx);
    }
    p.voice = Some(speaks(&p.j, how, if p.j.gain() > 0.0 { pcm(file) } else { vec![] }));
    Ok(p)
}

fn speaks(j: &Jingle, how: How, pcm: Vec<f32>) -> Voice {
    Voice { pcm, pos: 0, at: 0, gain: j.gain(), repeat: how.repeat, mute: j.mutes() }
}

/// Le fil qui tient prêts les médias de l'émission pour l'antenne, studio allumé.
pub fn follow(app: &Arc<App>) {
    let mut bad: Vec<String> = vec![];
    while !app.gone() {
        std::thread::sleep(Duration::from_millis(300));
        let v = (*app.out.video.lock().unwrap()).filter(|_| app.lit());
        let c = app.config();
        let short = |j: &&Jingle| j.ms <= SHORT && j.kind != "back" && j.player.is_empty() && !j.file.is_empty();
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
        match open(&folder(&app.data_dir).join(&j.file), j.clone(), &v, How::default()) {
            Ok(p) => app.insert.ready.lock().unwrap().push((v, p)),
            Err(_) => bad.push(j.file.clone()),
        }
    }
}

/// Lance un média à l'antenne ; vide : arrête celui qui passe.
pub fn play(app: &Arc<App>, id: &str, repeat: bool) -> Result<(), String> {
    app.insert.stop();
    if id.is_empty() {
        return Ok(());
    }
    let c = app.config();
    let j = c.current().and_then(|s| s.jingles.iter().find(|j| j.id == id)).cloned().ok_or("this is no longer here")?;
    let how = How { repeat: repeat || j.repeat, tall: false };
    if let Some(screen) = j.place.strip_prefix("wall:") {
        return crate::walls::send(app, screen, id, how.repeat);
    }
    if !j.player.is_empty() {
        return player::play(app, &j, how.repeat);
    }
    let v = app.out.video.lock().unwrap().ok_or("no camera has a picture")?;
    let file = folder(&app.data_dir).join(&j.file);
    if !file.is_file() {
        return Err("this is no longer here".into());
    }
    let go = |app: &App, mut p: Play| {
        p.start(now_ms() + if p.j.video && app.studio().mixer.on() { LEAD } else { 0 });
        *app.insert.play.lock().unwrap() = Some(p);
    };
    let ready = {
        let mut l = app.insert.ready.lock().unwrap();
        let same = |p: &Play| p.j.file == j.file && (j.still || p.how == how);
        l.iter().position(|(f, p)| *f == v && same(p)).map(|i| l.swap_remove(i).1)
    };
    // Son genre a pu changer depuis, et ce qu'on entend avec lui.
    if let Some(mut p) = ready.filter(|p| p.j.gain() > 0.0 || j.gain() == 0.0) {
        let pcm = p.voice.take().map(|v| v.pcm).unwrap_or_default();
        p.voice = Some(speaks(&j, how, pcm));
        (p.j, p.how) = (j, how);
        go(app, p);
        return Ok(());
    }
    *app.insert.opening.lock().unwrap() = Some(id.into());
    let app = app.clone();
    std::thread::spawn(move || {
        let r = open(&file, j.clone(), &v, how);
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

/// Les micros se taisent : un média le demande, à l'antenne ou sur un écran du plateau.
pub fn mutes(app: &App) -> bool {
    app.insert.mute() || app.walls.mute()
}

/// Les micros du mélangeur suivent le média.
pub fn mics(app: &App) {
    let mute = mutes(app);
    let mut was = app.insert.muted.lock().unwrap();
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

/// Un fichier reçu : sa durée, s'il a une image, si elle est fixe.
pub fn read(j: &mut Jingle, file: &Path) -> Result<(), String> {
    let o = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration,format_name:stream=codec_type:stream_disposition=attached_pic",
        ])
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
    let still = v["format"]["format_name"].as_str().is_some_and(|f| f == "image2" || f.ends_with("_pipe"));
    if video && still {
        (j.ms, j.video, j.still) = (0, true, true);
        return Ok(());
    }
    if !(video || audio) || ms < 100 {
        return Err("this is not a video, a sound or a picture".into());
    }
    if ms > LONG {
        return Err("a media lasts ten minutes at most".into());
    }
    (j.ms, j.video, j.still) = (ms, video, false);
    Ok(())
}

/// Sa vignette : à côté de son fichier, faite une fois.
pub fn thumb(data: &Path, j: &Jingle) -> Option<PathBuf> {
    let to = folder(data).join(format!("{}.jpg", j.id));
    if j.video && !j.file.is_empty() && !to.is_file() {
        let at = format!("{:.2}", (j.ms as f64 / 3000.0).min(3.0));
        let new = to.with_extension("new");
        let vf = "scale=480:270:force_original_aspect_ratio=decrease,pad=480:270:-1:-1,setsar=1";
        let mut c = ffmpeg();
        if !j.still {
            c.args(["-ss", &at]);
        }
        c.arg("-i").arg(folder(data).join(&j.file)).args([
            "-vf",
            vf,
            "-frames:v",
            "1",
            "-q:v",
            "4",
            "-f",
            "mjpeg",
            "-y",
        ]);
        if !c.arg(&new).status().is_ok_and(|s| s.success()) || std::fs::rename(&new, &to).is_err() {
            let _ = std::fs::remove_file(new);
        }
    }
    to.is_file().then_some(to)
}

/// Les fichiers dont plus aucune émission ne se sert.
pub fn sweep(data: &Path, shows: &[Show]) {
    let used = |n: &str| {
        let own = |j: &Jingle| (!j.file.is_empty() && j.file == n) || n.strip_suffix(".jpg") == Some(&j.id);
        shows.iter().flat_map(|s| &s.jingles).any(own)
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_media_and_the_sound_around_it() {
        let j = |kind: &str| Jingle { kind: kind.into(), video: true, ms: 1000, ..Jingle::default() };
        assert!(j("in").mutes() && j("jingle").mutes() && !j("off").mutes() && !j("back").mutes());
        let how = How { repeat: true, tall: false };
        let mut v = speaks(&j("off"), how, vec![0.4, 0.8]);
        let mut out = vec![0.1; 4];
        v.add(&mut out);
        let near = out.iter().zip([0.2, 0.3, 0.2, 0.3]).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near && !v.mute, "{out:?}");
        // Un fond se tait.
        let mut out = vec![0.1; 2];
        speaks(&j("back"), how, vec![0.9; 2]).add(&mut out);
        assert_eq!(out, [0.1, 0.1]);
    }

    #[test]
    fn the_picture_of_a_standing_screen_lies_down() {
        let v = Video { width: 1920, height: 1080, rate: (25, 1), interlaced: true };
        let j = Jingle { kind: "back".into(), video: true, ..Jingle::default() };
        let s = shape(&j, &v, How { repeat: true, tall: true });
        assert!(s.starts_with("scale=1080:1920:") && s.contains("crop=1080:1920") && s.contains("transpose"));
        let j = Jingle { still: true, kind: "image".into(), ..j };
        let s = shape(&j, &v, How::default());
        assert!(s.starts_with("scale=1920:1080:") && !s.contains("fps") && !s.contains("transpose"));
    }
}
