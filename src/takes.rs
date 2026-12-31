//! Les tournages : ce qui s'enregistre en ce moment, et les fichiers de chacun (un dossier par tournage, sa fiche
//! `take.json` à côté).
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    core::{app_id, Hand},
    dests, dress, finish,
    gear::Order,
    gpu,
    insert::Doc,
    load, mix,
    model::{self, Show},
    new_id, now_ms, project,
    rec::{self, Job, Pic, Snd},
    rig::Recorder,
    screen, speech, spool, App,
};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// « Programme », « Cam 2 », « Micro de Claire ».
    pub name: String,
    /// Sa place parmi `model::RECORDS` ; `mp3`, `project`, `deck` (un HyperDeck).
    pub kind: String,
    pub file: String,
    /// La caméra filmée.
    pub cam: String,
    pub size: u64,
    /// Encore en train de s'écrire.
    pub busy: bool,
    pub error: String,
    pub lost: u64,
    /// Copié sur un serveur : `wait`, `ok`, `error`.
    pub sent: Vec<Sent>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Sent {
    pub server: String,
    pub name: String,
    pub state: String,
    pub error: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Take {
    pub id: String,
    pub name: String,
    pub at: i64,
    /// 0 : il tourne.
    pub end: i64,
    pub by: String,
    pub items: Vec<Item>,
    pub show: String,
    /// Les plans à l'antenne (ms depuis le début des fichiers, la caméra ; vide : autre chose qu'une caméra).
    pub cuts: Vec<(i64, String)>,
    /// Tout est rangé : rien ne s'ajoutera plus.
    pub done: bool,
}

/// Le tournage en cours.
pub struct Roll {
    pub id: String,
    pub show: String,
    pub at: i64,
    /// Le début des fichiers.
    pub zero: i64,
    /// Lancé par le journaliste : en direct, ou non ; None : par la régie.
    pub live: Option<bool>,
    pub by: String,
    jobs: Vec<(String, Arc<Job>)>,
    cuts: Vec<(i64, String)>,
}

pub struct Takes {
    pub dir: PathBuf,
    list: Mutex<Vec<Take>>,
}

/// Un nom de fichier.
pub fn file_name(name: &str, ext: &str) -> String {
    let s: String =
        name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).take(110).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| c == '.' || c == ' ');
    format!("{}.{ext}", if s.is_empty() { "Fichier" } else { s })
}

/// Un dossier sur un serveur : relatif, sans remonter.
pub fn clean_dir(d: &str) -> Result<String, String> {
    let parts: Vec<&str> = d.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let bad = |p: &&str| *p == ".." || *p == "." || p.contains('\\') || p.chars().any(char::is_control);
    if d.chars().count() > 300 || parts.iter().any(bad) {
        return Err("the folder is not valid".into());
    }
    Ok(parts.join("/"))
}

/// Un fichier coupé par l'arrêt de Studio.
pub const STOPPED: &str = "Studio s’est arrêté";

impl Takes {
    pub fn open(dir: PathBuf) -> Takes {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::error!("ERROR cannot create {}: {e}", dir.display());
        }
        let read = |p: PathBuf| -> Option<Take> {
            let mut t: Take = serde_json::from_slice(&std::fs::read(p.join("take.json")).ok()?).ok()?;
            if p.file_name()?.to_str()? != t.id {
                return None;
            }
            // Studio s'est arrêté pendant le tournage : ce qui est écrit est gardé.
            if t.end == 0 || t.items.iter().any(|i| i.busy) {
                // Les images qui attendaient un encodeur.
                for f in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                    if f.path().extension().is_some_and(|e| e == "attente") {
                        let _ = std::fs::remove_file(f.path());
                    }
                }
                for i in t.items.iter_mut().filter(|i| i.busy) {
                    (i.busy, i.error) = (false, STOPPED.into());
                    i.size = p.join(&i.file).metadata().map_or(0, |m| m.len());
                }
                if t.end == 0 {
                    let wrote = t.items.iter().filter_map(|i| p.join(&i.file).metadata().ok()?.modified().ok()).max();
                    let ms = wrote.and_then(|w| w.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis());
                    t.end = ms.map_or(t.at, |m| m as i64);
                }
                let _ = model::write(&p.join("take.json"), &t);
            }
            t.done = true;
            for s in t.items.iter_mut().flat_map(|i| &mut i.sent).filter(|s| s.state == "wait") {
                (s.state, s.error) = ("error".into(), "stopped".into());
            }
            Some(t)
        };
        let mut l: Vec<Take> =
            std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| read(e.path())).collect();
        l.sort_by_key(|t| -t.at);
        Takes { dir, list: Mutex::new(l) }
    }

    pub fn all(&self) -> Vec<Take> {
        self.list.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Take> {
        self.list.lock().unwrap().iter().find(|t| t.id == id).cloned()
    }

    pub fn folder(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// Le fichier d'un tournage, s'il est là.
    pub fn path(&self, take: &str, item: &str) -> Option<(PathBuf, Take, Item)> {
        let t = self.get(take)?;
        let i = t.items.iter().find(|i| i.id == item)?.clone();
        let p = self.folder(&t.id).join(&i.file);
        p.is_file().then_some((p, t, i))
    }

    pub fn edit(&self, id: &str, f: impl FnOnce(&mut Take)) {
        let mut l = self.list.lock().unwrap();
        let Some(t) = l.iter_mut().find(|t| t.id == id) else { return };
        f(t);
        if let Err(e) = model::write(&self.folder(id).join("take.json"), t) {
            tracing::warn!("WARN take {id}: {e}");
        }
    }

    pub fn item(&self, take: &str, item: &str, f: impl FnOnce(&mut Item)) {
        self.edit(take, |t| {
            if let Some(i) = t.items.iter_mut().find(|i| i.id == item) {
                f(i);
            }
        });
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut l = self.list.lock().unwrap();
        let i = l.iter().position(|t| t.id == id).ok_or("this is no longer here")?;
        if l[i].end == 0 || l[i].items.iter().any(|i| i.busy) {
            return Err("this is still being recorded".into());
        }
        std::fs::remove_dir_all(self.folder(id)).map_err(|e| e.to_string())?;
        l.remove(i);
        Ok(())
    }
}

/// La place libre du disque (octets).
pub fn free(dir: &Path) -> Option<u64> {
    let c = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()).ok()?;
    // SAFETY: a plain structure the call fills.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a valid path and a valid structure.
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail * s.f_frsize)
}

struct Want {
    name: String,
    kind: &'static str,
    cam: String,
    pic: Option<PicOf>,
    snd: Option<Snd>,
}

enum PicOf {
    Programme(&'static str),
    Cam(String),
    Tall,
}

/// Les fichiers d'une émission.
fn wants(app: &App, s: &Show, guided: bool) -> Vec<Want> {
    let c = app.config();
    // Ce que cet enregistreur-ci garde : le reste ne va que sur les autres.
    let here = |flow: &str| s.to(&app.studio(), flow).iter().any(|x| x == "strata");
    // Le journaliste relit l'émission et reçoit ses extraits verticaux : ces deux-là sont toujours enregistrés.
    let upright = guided && rec::upright(&app.profiles.read().unwrap(), &c.video).is_some();
    let on =
        |k: &str| s.record.iter().any(|r| r == k) || (guided && k == "pgm") || ((upright || s.tall) && k == "vertical");
    let mut l = vec![];
    let ours = |id: &str| Snd(vec![format!("{}/audio", app.flow(id))], None, 0);
    let st = app.studio();
    for (kind, name, back) in [("pgm", "PGM", "mpgm"), ("clean", "CLEAN", "mclean")] {
        if (!on(kind) || !here(kind)) && !(kind == "pgm" && on("mp3")) {
            continue;
        }
        // Ce que sort le mélangeur, s'il arrive sur le serveur ; sinon Studio le fait lui-même.
        let id = crate::rig::extra(&st.id, back);
        let feed = app.feeds.get(&id).filter(|_| app.air.lock().unwrap().signal.contains(&id));
        let (pic, snd) = match feed {
            Some(f) => {
                let own = Some(f.source.audio.clone()).filter(|a| !a.is_empty());
                (PicOf::Cam(id), own.map_or_else(|| ours(kind), |a| Snd(a, None, mix::LATE_NS)))
            }
            None => (PicOf::Programme(kind), ours(kind)),
        };
        l.push(Want { name: name.into(), kind, cam: String::new(), pic: Some(pic), snd: Some(snd) });
    }
    if on("vertical") {
        l.push(Want {
            name: "Version 9:16".into(),
            kind: "vertical",
            cam: String::new(),
            pic: Some(PicOf::Tall),
            snd: Some(ours("clean")),
        });
    }
    if on("cams") {
        let more = crate::insert::sources(app, s).into_iter().map(|x| x.0);
        for id in app.cams(s).into_iter().chain(more).filter(|id| !s.noiso.contains(id) && here(id)) {
            let Some(i) = c.input(&id) else { continue };
            let flows = app.feeds.get(&id).map(|f| f.source.audio.clone()).filter(|a| !a.is_empty());
            // Une caméra sans son garde celui de l'émission : de quoi la caler au montage.
            let snd = flows.map_or_else(|| ours("clean"), |f| Snd(f, None, mix::LATE_NS));
            l.push(Want {
                name: i.name.clone(),
                kind: "cams",
                cam: id.clone(),
                pic: Some(PicOf::Cam(id)),
                snd: Some(snd),
            });
        }
    }
    if on("mics") {
        let mut seen = vec![];
        for p in s.people.iter().filter(|p| !p.mic.is_empty()) {
            let key = (p.mic.clone(), p.channel);
            let Some(f) = app.feeds.get(&p.mic).filter(|_| !seen.contains(&key)) else { continue };
            seen.push(key);
            let snd = Snd(f.source.audio.clone(), Some(p.channel), mix::LATE_NS);
            l.push(Want {
                name: format!("Micro de {}", p.first()),
                kind: "mics",
                cam: String::new(),
                pic: None,
                snd: Some(snd),
            });
        }
    }
    l
}

/// Le débit de tout ce qui s'enregistrerait (bits par seconde).
pub fn rate(app: &App, s: &Show) -> f64 {
    let c = app.config();
    let all = app.profiles.read().unwrap();
    let one = |w: Want| match w.kind {
        "mics" => rec::rate(rec::audio(&all, &c.audio)),
        "vertical" => rec::rate(rec::upright(&all, &c.video)),
        _ => rec::rate(rec::video(&all, &c.video)),
    };
    wants(app, s, true).into_iter().map(one).sum()
}

/// Le tournage peut-il partir ? Dit avant le décompte.
pub fn check(app: &App, live: bool) -> Result<(), String> {
    let c = app.config();
    let s = c.current().ok_or("no show is open")?;
    app.mxl().ok_or("the server does not answer")?;
    app.out.video.lock().unwrap().ok_or("no camera has a picture")?;
    if app.rolling() {
        return Err("it is already running".into());
    }
    if *app.full.lock().unwrap() {
        return Err("the storage is full".into());
    }
    if rec::video(&app.profiles.read().unwrap(), &c.video).is_none() {
        return Err("no encoding profile of the Core fits".into());
    }
    if live && dests::casts(app, s).is_empty() {
        return Err("no network output is linked".into());
    }
    Ok(())
}

/// Le temps d'ouvrir tous les fichiers avant la première image (ms).
pub const LEAD: i64 = 1200;

/// Lance le tournage : tous les fichiers partent du même instant, `at` (ms) ou dès que possible. `live` : lancé par le
/// journaliste, en direct ou non.
pub fn start(app: &Arc<App>, hand: &Hand, by: &str, live: Option<bool>, at: i64) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if app.rolling() || app.starting.swap(true, Ordering::SeqCst) {
        return Err("it is already running".into());
    }
    // Le programme demande sans cesse si l'on tourne : rien n'est retenu pendant que les fichiers s'ouvrent.
    let r = launch(app, hand, by, live, at);
    app.starting.store(false, Ordering::SeqCst);
    r
}

fn launch(app: &Arc<App>, hand: &Hand, by: &str, live: Option<bool>, zero: i64) -> Result<(), String> {
    let c = app.config();
    let s = c.current().ok_or("no show is open")?;
    let mxl = app.mxl().ok_or("the server does not answer")?;
    let v = app.out.video.lock().unwrap().ok_or("no camera has a picture")?;
    let l = wants(app, s, live.is_some());
    if !l.is_empty() && *app.full.lock().unwrap() {
        return Err("the storage is full".into());
    }
    // Une carte graphique par fichier si le Core en prête une ; ce qui reste au processeur se règle sur leur nombre.
    let all = app.profiles.read().unwrap().clone();
    let pics = l.iter().filter(|w| w.pic.is_some()).count().max(1);
    let cards: Vec<Option<gpu::Lease>> = l
        .iter()
        .map(|w| {
            let p = if w.kind == "vertical" { rec::upright(&all, &c.video) } else { rec::video(&all, &c.video) };
            w.pic.as_ref().and(p).filter(|p| rec::cardable(p)).and_then(|_| gpu::ask(app, &w.name))
        })
        .collect();
    let left = pics.saturating_sub(cards.iter().flatten().count());
    let speed = rec::pace(left, load::free());
    let most = (spool::memory() / pics / (strata_mxl::v210_stride(v.width) * v.height as usize)).clamp(25, 250);
    let (id, at, ns) = (new_id(), now_ms(), mxl.now_ns());
    let from = rec::align(ns + (zero - at).max(LEAD - 200) as u64 * 1_000_000, &v);
    let zero = at + (from.saturating_sub(ns) / 1_000_000) as i64;
    let dir = app.takes.folder(&id);
    let day = app.now().strftime("%Y-%m-%d").to_string();
    let mut t = Take {
        id: id.clone(),
        name: format!("{} {day}", s.name),
        at,
        by: by.into(),
        show: s.id.clone(),
        ..Take::default()
    };
    let mut jobs = vec![];
    if !l.is_empty() {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for (w, card) in l.into_iter().zip(cards) {
            let p = match w.kind {
                "mics" => rec::audio(&all, &c.audio),
                "vertical" => rec::upright(&all, &c.video),
                _ => rec::video(&all, &c.video),
            };
            let ext = match (w.kind, p) {
                (_, Some(p)) => p["ext"].as_str().unwrap_or("mp4").to_string(),
                ("mics", None) => "wav".into(),
                _ => return Err("no encoding profile of the Core fits".into()),
            };
            let key = new_id();
            let mut item = Item {
                id: key.clone(),
                name: w.name.clone(),
                kind: w.kind.into(),
                cam: w.cam,
                busy: true,
                ..Item::default()
            };
            item.file = file_name(&w.name, &ext);
            for n in 2.. {
                if t.items.iter().all(|i| i.file != item.file) {
                    break;
                }
                item.file = file_name(&format!("{} {n}", w.name), &ext);
            }
            let pic = match w.pic {
                Some(PicOf::Programme(f)) => Some(Pic::Flow(app.flow(f), v, 0)),
                Some(PicOf::Tall) => Some(Pic::Tall(app.out.tall(), v)),
                Some(PicOf::Cam(cam)) => {
                    let flow = app.feeds.get(&cam).and_then(|f| f.source.video.clone()).unwrap_or_default();
                    let own =
                        crate::feeds::flow_uuid(&flow).filter(|i| mxl.is_active(*i)).and_then(|i| mxl.video_of(i));
                    match own {
                        Some(own) => Some(Pic::Flow(flow, own, mix::LATE_NS)),
                        // Pas d'image : pas de fichier noir, la page le dit.
                        None => {
                            (item.busy, item.error) = (false, "pas d’image au lancement".into());
                            t.items.push(item);
                            continue;
                        }
                    }
                }
                None => None,
            };
            let first = w.kind == "pgm";
            let by = card.as_ref().map_or(rec::By::Cpu(speed), |l| rec::By::Card(l.card));
            let (a, take, k) = (app.clone(), id.clone(), key.clone());
            let file = dir.join(&item.file);
            let path = file.clone();
            let ended = move |j: &Job, e: Option<String>| {
                drop(card);
                let size = path.metadata().map_or(0, |m| m.len());
                let late = j.late.load(std::sync::atomic::Ordering::Relaxed);
                if late > 0 {
                    tracing::warn!("WARN {}: {late} pictures the encoder had no room for", path.display());
                }
                if let Some(e) = &e {
                    tracing::warn!("WARN {}: {e}", path.display());
                    a.tell(&format!("Un enregistrement s’est arrêté : {e}"));
                }
                a.takes.item(&take, &k, |i| {
                    (i.busy, i.size, i.lost) = (false, size, j.lost.load(std::sync::atomic::Ordering::Relaxed));
                    i.error = e.unwrap_or_default();
                });
            };
            match rec::start(&mxl, file, pic, w.snd, rec::How { profile: p, by, most, first }, from, ended) {
                Ok(j) => jobs.push((key, j)),
                Err(e) => {
                    app.tell(&format!("{} n’est pas enregistré : {e}", w.name));
                    (item.busy, item.error) = (false, e);
                }
            }
            t.items.push(item);
        }
        app.takes.list.lock().unwrap().insert(0, t);
        app.takes.edit(&id, |_| {});
    }
    if !hand.user.is_empty() {
        *app.hand.lock().unwrap() = hand.clone();
    }
    let mut n = dress::Names { hand: hand.clone(), ..dress::Names::default() };
    let named = s.dress.on && s.dress.names && !s.dress.item.is_empty();
    if named && hand.user.is_empty() {
        // Graphics agit au nom de quelqu'un : une touche n'est personne.
        app.tell("Noms automatiques : seulement quand le tournage est lancé depuis une tablette ou un ordinateur");
    } else if named {
        n.item = dress::items(app, hand).ok().and_then(|l| l.into_iter().find(|i| i.id == s.dress.item));
        if n.item.is_none() {
            app.tell("Noms automatiques : cet habillage n’est plus dans Graphics");
        }
        if let Some(i) = &n.item {
            dress::out(&app.core, hand, i);
        }
    }
    *app.names.lock().unwrap() = n;
    if s.dress.on && !s.dress.hand && !hand.user.is_empty() && !s.dress.items.is_empty() {
        let a = app.clone();
        std::thread::spawn(move || dress::opening(&a));
    }
    tracing::info!("{by} started « {} » ({} files)", s.name, jobs.len());
    let title = clip_name(app, &s.name, at);
    let cuts = vec![(0, app.air.lock().unwrap().cam.clone())];
    *app.roll.lock().unwrap() = Some(Roll { id, show: s.id.clone(), at, zero, live, by: by.into(), jobs, cuts });
    crate::power::ready(app);
    devices(app, |iso| Order::Record { name: title.clone(), iso });
    app.out.hold(false);
    if live.is_none() {
        app.guide.lock().unwrap().begin();
    }
    // Qui est déjà seul à l'image a son nom aussi.
    let cam = app.air.lock().unwrap().cam.clone();
    let l: Vec<&str> = s.people.iter().filter(|p| p.cam == cam).map(|p| p.id.as_str()).collect();
    if let [p] = l[..] {
        dress::shown(app, p);
    }
    let show = s.id.clone();
    let _ = app.change(|c| {
        c.shows.iter_mut().filter(|s| s.id == show).for_each(|s| s.last = at);
        let l = c.current().map(|s| s.people.clone()).unwrap_or_default();
        c.remember(&l, at);
        Ok(())
    });
    app.dests.wake.ring();
    Ok(())
}

/// Un départ annulé au dernier moment : il s'arrête, et ce qu'il a écrit s'efface.
pub fn scrap(app: &Arc<App>) {
    let id = app.roll.lock().unwrap().as_ref().map(|r| r.id.clone());
    let Some(id) = id.filter(|_| stop(app).is_ok()) else { return };
    app.dests.ahead.store(false, std::sync::atomic::Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        while app.takes.remove(&id).is_err_and(|_| app.takes.get(&id).is_some()) && !app.gone() {
            std::thread::sleep(Duration::from_millis(300));
        }
    });
}

/// Termine : tous les fichiers s'arrêtent au même instant ; ils se ferment ensuite tout seuls.
pub fn stop(app: &App) -> Result<(), String> {
    // Le direct reste ouvert un peu : voir `guide::tail`.
    if app.roll.lock().unwrap().as_ref().is_some_and(|r| r.live == Some(true)) {
        app.dests.ahead.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let r = app.roll.lock().unwrap().take().ok_or("nothing is running")?;
    let at = app.mxl().map_or(1, |m| m.now_ns());
    r.jobs.iter().for_each(|(_, j)| j.stop(at));
    devices(app, |_| Order::Stop);
    app.insert.stop();
    app.walls.clear();
    app.insert.hide();
    let end = now_ms();
    app.out.hold(false);
    {
        let mut g = app.guide.lock().unwrap();
        g.begin();
        g.ended = end;
    }
    app.takes.edit(&r.id, |t| {
        t.end = end;
        t.cuts = r.cuts.clone();
    });
    app.dests.wake.ring();
    tracing::info!("the show is over");
    Ok(())
}

/// Termine, et laisse au direct le temps de finir.
pub fn over(app: &Arc<App>) -> Result<(), String> {
    let id = app.roll.lock().unwrap().as_ref().map(|r| r.id.clone()).unwrap_or_default();
    stop(app)?;
    after(app, &id);
    if app.dests.ahead.load(std::sync::atomic::Ordering::SeqCst) {
        crate::guide::tail(app);
    }
    Ok(())
}

/// Ferme les fichiers sans arrêter l'émission.
pub fn halt(app: &App) {
    let r = app.roll.lock().unwrap();
    let Some(r) = r.as_ref().filter(|r| !r.jobs.is_empty()) else { return };
    let at = app.mxl().map_or(1, |m| m.now_ns());
    r.jobs.iter().for_each(|(_, j)| j.stop(at));
    app.tell("Disque plein : les enregistrements sont arrêtés");
}

/// Attend que les fichiers soient fermés (Studio s'arrête).
pub fn finish(app: &App, most: Duration) {
    let jobs: Vec<Arc<Job>> =
        app.roll.lock().unwrap().iter().flat_map(|r| r.jobs.iter().map(|(_, j)| j.clone())).collect();
    let _ = stop(app);
    let t = std::time::Instant::now();
    while t.elapsed() < most && jobs.iter().any(|j| !j.done.load(std::sync::atomic::Ordering::SeqCst)) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ce que la page montre du tournage.
pub fn view(app: &App) -> Value {
    let r = app.roll.lock().unwrap();
    let Some(r) = r.as_ref() else { return Value::Null };
    let t = app.takes.get(&r.id);
    let files: Vec<Value> = t
        .iter()
        .flat_map(|t| &t.items)
        .map(|i| {
            let job = r.jobs.iter().find(|(k, _)| *k == i.id);
            let lost = job.map_or(0, |(_, j)| j.lost.load(std::sync::atomic::Ordering::Relaxed));
            let wait = job.map_or(0, |(_, j)| j.waiting.load(std::sync::atomic::Ordering::Relaxed));
            json!({ "name": i.name, "kind": i.kind, "ok": i.busy, "error": i.error, "lost": lost, "waiting": wait })
        })
        .collect();
    json!({ "id": r.id, "at": r.at, "zero": r.zero, "live": screen::is_live(app, r.live, app.config().current()), "show": r.show, "by": r.by, "files": files })
}

/// Le nom d'un fichier hors de Studio : téléchargé, ou copié sur un serveur.
pub fn sent_name(t: &Take, i: &Item) -> String {
    file_name(&format!("{} - {}", t.name, i.name), i.file.rsplit('.').next().unwrap_or("mp4"))
}

/// Le nom donné aux appareils qui enregistrent : l'heure le rend unique.
fn clip_name(app: &App, show: &str, at: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default().to_zoned(app.zone.read().unwrap().clone());
    format!("{show} {}", at.strftime("%Y-%m-%d %Hh%M"))
}

/// Un ordre aux appareils qui enregistrent avec Studio ; il reçoit s'ils gardent toutes les entrées.
/// L'ordre d'enregistrer ne va qu'à ceux qui ont un flux de l'émission ; avant, l'ATEM leur donne le bon.
fn devices(app: &App, order: impl Fn(bool) -> Order) {
    let (st, c) = (app.studio(), app.config());
    let l = app.recorders.lock().unwrap();
    let start = matches!(order(false), Order::Record { .. });
    let flows = c.current().filter(|_| start).map(|s| flows(app, s));
    for r in &st.recorders {
        if let (Some(f), Some(s)) = (&flows, c.current()) {
            let mixer = r.kind == "mixer";
            let Some(flow) = f.iter().find(|f| mixer || s.to(&st, f).contains(&r.id)) else { continue };
            if mixer && s.to.get("pgm").is_some_and(|l| !l.contains(&r.id)) {
                continue;
            }
            if let Some(n) = Some(r.aux).filter(|n| *n > 0 && !mixer).and_then(|_| bus(app, flow)) {
                app.desk.order(Order::Aux(r.aux, n));
            }
        }
        if r.kind == "mixer" && app.studio().mixer.on() {
            app.desk.order(order(r.records == "iso"));
        } else if let Some(d) = l.get(&r.id) {
            d.order(order(false));
        }
    }
}

/// Ce que l'émission enregistre : PGM, CLEAN, les caméras gardées.
fn flows(app: &App, s: &Show) -> Vec<String> {
    let on = |k: &str| s.record.iter().any(|r| r == k);
    let mut l = vec!["pgm".to_string()];
    l.extend(on("clean").then(|| "clean".into()));
    if on("cams") {
        l.extend(app.cams(s).into_iter().filter(|c| !s.noiso.contains(c)));
    }
    l
}

/// Le numéro de ce flux sur un ATEM : son programme, son clean feed, l'entrée d'une caméra.
fn bus(app: &App, flow: &str) -> Option<u32> {
    match flow {
        "pgm" => Some(10010),
        "clean" => Some(7001),
        cam => app.studio().mixer.plug(cam).map(|p| app.slot(p)),
    }
}

/// Le plan à l'antenne, pour le projet de montage.
pub fn shot(app: &App, cam: &str, now: i64) {
    let mut r = app.roll.lock().unwrap();
    let Some(r) = r.as_mut() else { return };
    let what = match app.insert.doc() {
        _ if app.insert.busy() || app.out.holds() => String::new(),
        (Doc::Off, _) => cam.into(),
        (Doc::Full, id) => id,
        (Doc::Side, _) => String::new(),
    };
    if r.cuts.last().is_none_or(|c| c.1 != what) {
        r.cuts.push((now - r.zero, what));
    }
}

/// Une fois les fichiers fermés : le MP3 et le projet de montage, puis tout part ensemble, au même endroit ; ce que les
/// HyperDeck ont gardé les rejoint.
fn after(app: &Arc<App>, id: &str) {
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        speech::gentle();
        gather(&app, &id);
        app.takes.edit(&id, |t| t.done = true);
    });
}

fn gather(app: &Arc<App>, id: &str) {
    let ready = || app.takes.get(id).is_some_and(|t| t.items.iter().all(|i| !i.busy));
    // Un encodeur en retard finit ce qui l'attend.
    while !ready() && !app.gone() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let Some(t) = app.takes.get(id) else { return };
    if t.items.is_empty() {
        return;
    }
    let c = app.config();
    let show = c.shows.iter().find(|s| s.id == t.show);
    if show.is_some_and(|s| s.record.iter().any(|r| r == "mp3")) {
        finish::sound(app, id);
    }
    let name = "Projet de montage";
    let mut item = Item { id: new_id(), name: name.into(), kind: "project".into(), ..Item::default() };
    item.file = file_name(name, "xml");
    let file = app.takes.folder(id).join(&item.file);
    if let Some(r) = project::write(app, &t, &file) {
        item.size = file.metadata().map_or(0, |m| m.len());
        item.error = r.err().unwrap_or_default();
        app.takes.edit(id, |t| t.items.push(item));
    }
    crate::brain::chapters(app, id);
    store(app, id, |_| true);
    if app.studio().power.off.recorders == "copy" {
        for r in app.studio().recorders.iter().filter(|r| r.kind == "hyperdeck") {
            fetch(app, &t, r);
        }
    }
}

/// Où vont tous les fichiers d'un tournage : le serveur choisi pour l'émission, sinon ceux du studio (réglés dans le
/// Core) ; un dossier par émission et par jour.
pub fn depots(app: &App, t: &Take) -> Vec<(String, String)> {
    let c = app.config();
    let s = c.shows.iter().find(|s| s.id == t.show);
    let st = app.studio();
    let own = st.store.servers.iter().filter(|d| d.write);
    let l: Vec<(String, String)> = match s.filter(|s| !s.copy.server.is_empty()) {
        Some(s) => vec![(s.copy.server.clone(), s.copy.dir.clone())],
        None => own.map(|d| (d.server.clone(), d.dir.clone())).collect(),
    };
    let part = |n: &str| file_name(n, "").trim_end_matches('.').to_string();
    let at = jiff::Timestamp::from_millisecond(t.at).unwrap_or_default().to_zoned(app.zone.read().unwrap().clone());
    let show = s.map_or(t.name.clone(), |s| s.name.clone());
    let own = [part(&show), at.strftime("%Y-%m-%d %Hh%M").to_string()];
    let full = |base: String| {
        let dir = std::iter::once(base).chain(own.clone()).filter(|d| !d.is_empty());
        dir.collect::<Vec<_>>().join("/")
    };
    l.into_iter().map(|(server, base)| (server, full(base))).collect()
}

/// Ce que ce serveur ne garde plus, après tant de jours (0 : il garde tout) : les rushes, le reste. Rien ne s'efface qui
/// n'ait une copie entière ailleurs.
fn stale(i: &Item, days: i64, rushes: u32, films: u32) -> bool {
    let film = ["pgm", "mp3", "text", "project"].contains(&i.kind.as_str());
    let most = if film { films } else { rushes };
    most > 0 && days >= i64::from(most) && !i.busy && i.size > 0 && i.sent.iter().any(|s| s.state == "ok")
}

/// Le fil qui fait ce ménage, une fois par heure.
pub fn tidy(app: &Arc<App>) {
    let mut n = 0u32;
    while !app.gone() {
        std::thread::sleep(Duration::from_secs(1));
        n += 1;
        let st = app.studio();
        if !n.is_multiple_of(3600) || app.rolling() || (st.store.rushes, st.store.films) == (0, 0) {
            continue;
        }
        for t in app.takes.all().iter().filter(|t| t.done && t.end > 0) {
            let days = (now_ms() - t.end) / 86_400_000;
            for i in t.items.iter().filter(|i| stale(i, days, st.store.rushes, st.store.films)) {
                match std::fs::remove_file(app.takes.folder(&t.id).join(&i.file)) {
                    Ok(()) => {
                        tracing::info!("« {} », {}: removed after {days} days, its copy stays", t.name, i.name);
                        app.takes.edit(&t.id, |t| t.items.retain(|x| x.id != i.id));
                    }
                    Err(e) => tracing::warn!("WARN {} is not removed: {e}", i.file),
                }
            }
        }
    }
}

/// Copie ces fichiers là où vont ceux du tournage.
pub fn store(app: &Arc<App>, id: &str, kinds: impl Fn(&str) -> bool) {
    let Some(t) = app.takes.get(id) else { return };
    let to = depots(app, &t);
    let files = || t.items.iter().filter(|i| kinds(&i.kind) && !i.busy && i.size > 0);
    for (i, (server, dir)) in files().flat_map(|i| to.iter().map(move |d| (i, d))) {
        if let Err(e) = send(app, id, &i.id, server, dir) {
            app.tell(&format!(
                "{} n’est pas copié : {}",
                i.name,
                if e == "this server is not here" { "ce serveur n’est plus dans le Core" } else { &e }
            ));
        }
    }
}

/// Rapatrie ce qu'a enregistré un HyperDeck pendant ce tournage.
fn fetch(app: &Arc<App>, t: &Take, r: &Recorder) {
    let title = app.config().shows.iter().find(|s| s.id == t.show).map_or(t.name.clone(), |s| s.name.clone());
    let start = crate::gear::plain(&clip_name(app, &title, t.at));
    let desk = app.recorders.lock().unwrap().get(&r.id).cloned();
    if desk.is_none_or(|d| !d.online()) {
        app.tell(&format!("{} ne répond pas : son fichier est resté dedans", r.name));
        return;
    }
    // Le temps qu'il ferme son fichier.
    std::thread::sleep(Duration::from_secs(3));
    let clips = crate::gear::hyperdeck::clips(r, &start);
    let l = match clips {
        Ok(l) if !l.is_empty() => l,
        Ok(_) => return app.tell(&format!("{} n’a rien enregistré", r.name)),
        Err(e) => return app.tell(&format!("{} : {e}", r.name)),
    };
    for (n, (path, _)) in l.iter().enumerate() {
        let name = if l.len() > 1 { format!("{} {}", r.name, n + 1) } else { r.name.clone() };
        let ext = path.rsplit('.').next().unwrap_or("mov").to_lowercase();
        let item = Item {
            id: new_id(),
            file: file_name(&name, &ext),
            name,
            kind: "deck".into(),
            busy: true,
            ..Item::default()
        };
        let (key, to) = (item.id.clone(), app.takes.folder(&t.id).join(&item.file));
        app.takes.edit(&t.id, |t| t.items.push(item));
        let got = crate::gear::hyperdeck::bring(r, path, &to, &mut |_| !*app.full.lock().unwrap() && !app.gone());
        if let Err(e) = &got {
            let _ = std::fs::remove_file(&to);
            tracing::warn!("WARN {}: {e}", r.address);
        }
        app.takes.item(&t.id, &key, |i| {
            (i.busy, i.size, i.error) =
                (false, *got.as_ref().unwrap_or(&0), got.as_ref().err().cloned().unwrap_or_default());
        });
        if got.is_ok() {
            store(app, &t.id, |k| k == "deck");
        }
    }
}

/// Copie un fichier sur un serveur du Core, et le suit.
pub fn send(app: &Arc<App>, take: &str, item: &str, server: &str, dir: &str) -> Result<(), String> {
    let (path, t, i) = app.takes.path(take, item).ok_or("this is no longer here")?;
    if i.busy {
        return Err("this is still being recorded".into());
    }
    let list = app.servers.read().unwrap().clone();
    let name =
        list.iter().find(|s| s["id"] == server).and_then(|s| s["name"].as_str()).ok_or("this server is not here")?;
    let dir = clean_dir(dir)?;
    let new = Sent { server: server.into(), name: name.into(), state: "wait".into(), ..Sent::default() };
    app.takes.item(take, item, |i| {
        i.sent.retain(|s| s.server != server);
        i.sent.push(new);
    });
    let ask = json!({ "server": server, "file": path, "dir": dir, "name": sent_name(&t, &i),
        "verify": app.studio().store.verify });
    let (app, take, item, server) = (app.clone(), take.to_string(), item.to_string(), server.to_string());
    std::thread::spawn(move || {
        let r = copy(&app, &ask);
        app.takes.item(&take, &item, |i| {
            for s in i.sent.iter_mut().filter(|s| s.server == server) {
                (s.state, s.error) = match &r {
                    Ok(()) => ("ok".into(), String::new()),
                    Err(e) => ("error".into(), e.clone()),
                };
            }
        });
    });
    Ok(())
}

fn copy(app: &App, ask: &Value) -> Result<(), String> {
    let base = format!("/api/apps/{}/sends", app_id());
    let r = app.core.post(&base, ask)?;
    let job = r["id"].as_str().ok_or("the Core did not take the file")?.to_string();
    let mut lost = 0;
    loop {
        std::thread::sleep(Duration::from_millis(700));
        match app.core.get(&format!("{base}/{job}")) {
            Ok(r) => {
                lost = 0;
                match r["state"].as_str() {
                    Some("done") => return Ok(()),
                    Some("error") => return Err(r["error"].as_str().unwrap_or("the copy failed").to_string()),
                    _ => {}
                }
            }
            Err(e) if lost > 20 => return Err(e),
            Err(_) => lost += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_folders() {
        assert_eq!(file_name("Micro de Ann / 2 ?", "wav"), "Micro de Ann 2.wav");
        assert_eq!(file_name(" ..", "mp4"), "Fichier.mp4");
        assert_eq!(clean_dir("/A//b/ ").unwrap(), "A/b");
        assert!(clean_dir("../x").is_err() && clean_dir("a\\..").is_err());
    }

    #[test]
    fn nothing_leaves_without_a_copy() {
        let sent = |state: &str| vec![Sent { state: state.into(), ..Sent::default() }];
        let i = |kind: &str, state: &str| Item { kind: kind.into(), size: 9, sent: sent(state), ..Item::default() };
        assert!(stale(&i("cams", "ok"), 30, 30, 0) && !stale(&i("cams", "ok"), 29, 30, 0));
        assert!(!stale(&i("cams", "error"), 90, 30, 0) && !stale(&i("pgm", "ok"), 900, 30, 0));
        assert!(stale(&i("pgm", "ok"), 90, 0, 90) && !stale(&i("cams", "ok"), 900, 0, 90));
    }

    #[test]
    fn a_take_cut_short_is_kept() {
        let d = std::env::temp_dir().join(format!("studio-{}", new_id()));
        std::fs::create_dir_all(d.join("t1")).unwrap();
        std::fs::write(d.join("t1/a.mp4"), b"abc").unwrap();
        let item = Item { id: "i".into(), file: "a.mp4".into(), busy: true, ..Item::default() };
        let t = Take { id: "t1".into(), at: 5, items: vec![item], ..Take::default() };
        model::write(&d.join("t1/take.json"), &t).unwrap();
        let l = Takes::open(d.clone());
        let t = l.get("t1").unwrap();
        assert!(t.end > 5 && !t.items[0].busy && t.items[0].size == 3 && !t.items[0].error.is_empty());
        assert!(l.path("t1", "i").is_some() && l.path("t1", "x").is_none());
        l.remove("t1").unwrap();
        assert!(l.all().is_empty() && !d.join("t1").exists());
        assert!(free(&d).unwrap() > 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
