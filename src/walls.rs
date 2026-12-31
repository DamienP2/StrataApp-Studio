//! Les écrans du plateau, filmés avec lui : chacun est un canal du Routage (`set-<id>`), au format du programme. Au
//! repos il montre le fond de l'émission ; la tablette ou la régie y envoient un média, une fois ou en boucle, puis le
//! fond revient. Le son d'un média va dans le programme ([`crate::mix`]), comme à l'antenne.
use std::{
    collections::BTreeMap,
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Arc, Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};
use strata_mxl::{Pacer, Video, VideoWriter};

use crate::{
    insert::{self, How, Play, Voice},
    mix,
    model::{Jingle, Show},
    now_ms,
    paint::{rgb, Align, Cache, Canvas, Face, WHITE},
    App,
};

/// Le canal d'un écran.
pub fn channel(id: &str) -> String {
    format!("set-{id}")
}

/// Ce qu'on a envoyé sur un écran ; `n` : quel envoi.
#[derive(Clone, PartialEq, Debug)]
struct Ask {
    media: String,
    repeat: bool,
    n: u64,
}

#[derive(Default)]
pub struct Walls {
    asked: Mutex<(u64, BTreeMap<String, Ask>)>,
    /// Ceux qui s'écrivent, et ce qu'ils montrent.
    shown: Mutex<BTreeMap<String, Value>>,
    voices: Mutex<BTreeMap<String, Voice>>,
    /// Jusqu'à quand chacun dit son nom (ms).
    named: std::sync::atomic::AtomicI64,
}

impl Walls {
    /// Il s'écrit.
    pub fn writes(&self, id: &str) -> bool {
        self.shown.lock().unwrap().contains_key(id)
    }

    pub fn mute(&self) -> bool {
        self.voices.lock().unwrap().values().any(|v| v.mute)
    }

    /// Ce qu'on entend d'eux, ajouté au programme.
    pub fn sound(&self, out: &mut [f32]) {
        self.voices.lock().unwrap().values_mut().for_each(|v| v.add(out));
    }

    /// Chacun dit son nom un moment, pour savoir lequel est lequel.
    pub fn name(&self) {
        self.named.store(now_ms() + 8000, std::sync::atomic::Ordering::Relaxed);
    }

    fn named(&self) -> bool {
        now_ms() < self.named.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Tous reviennent à leur fond.
    pub fn clear(&self) {
        self.asked.lock().unwrap().1.clear();
    }

    fn done(&self, id: &str, n: u64) {
        let mut a = self.asked.lock().unwrap();
        if a.1.get(id).is_some_and(|x| x.n == n) {
            a.1.remove(id);
        }
    }

    fn say(&self, id: &str, what: Value) {
        self.shown.lock().unwrap().insert(id.into(), what);
    }

    fn quiet(&self, id: &str) {
        self.voices.lock().unwrap().remove(id);
    }
}

/// Un média sur un écran ; vide : son fond revient.
pub fn send(app: &App, screen: &str, media: &str, repeat: bool) -> Result<(), String> {
    if !app.studio().set.screens.iter().any(|s| s.id == screen) {
        return Err("this screen does not exist".into());
    }
    if media.is_empty() {
        app.walls.asked.lock().unwrap().1.remove(screen);
        return Ok(());
    }
    let c = app.config();
    let j = c.current().and_then(|s| s.jingles.iter().find(|j| j.id == media)).ok_or("this is no longer here")?;
    if !j.video || j.file.is_empty() {
        return Err("this media has no picture".into());
    }
    let mut a = app.walls.asked.lock().unwrap();
    a.0 += 1;
    let n = a.0;
    a.1.insert(screen.into(), Ask { media: media.into(), repeat, n });
    Ok(())
}

/// Ce que montre un écran au repos : ce que l'émission a choisi, sinon son premier fond.
pub fn rest<'a>(s: &'a Show, screen: &str, back: &str) -> Option<&'a Jingle> {
    let own = s.screens.get(screen).filter(|k| *k == "black" || s.jingles.iter().any(|j| j.video && j.id == **k));
    match own.map(String::as_str) {
        Some("black") => None,
        Some(id) => s.jingles.iter().find(|j| j.id == id),
        None if back == "black" => None,
        None => s.jingles.iter().find(|j| j.kind == "back"),
    }
}

/// Ce qu'il doit montrer maintenant (`n` à 0 : son fond).
#[derive(Clone, PartialEq, Debug)]
struct Want {
    j: Jingle,
    how: How,
    n: u64,
}

fn wanted(app: &App, id: &str) -> Option<Want> {
    let (st, c) = (app.studio(), app.config());
    let screen = st.set.screens.iter().find(|s| s.id == id)?;
    // Studio au repos : une équipe peut se servir du plateau, et de ses écrans.
    let s = c.current().filter(|_| app.lit() || app.rolling())?;
    let ask = app.walls.asked.lock().unwrap().1.get(id).cloned();
    if let Some(a) = ask {
        if let Some(j) = s.jingles.iter().find(|j| j.id == a.media) {
            return Some(Want { j: j.clone(), how: How { repeat: a.repeat, tall: screen.tall }, n: a.n });
        }
        app.walls.done(id, a.n);
    }
    let j = rest(s, id, &screen.back)?;
    Some(Want { j: j.clone(), how: How { repeat: true, tall: screen.tall }, n: 0 })
}

/// Le fil qui donne le sien à chaque écran.
pub fn run(app: &Arc<App>) {
    let mut l: BTreeMap<String, std::thread::JoinHandle<()>> = BTreeMap::new();
    while !app.gone() {
        l.retain(|_, t| !t.is_finished());
        for s in &app.studio().set.screens {
            if !l.contains_key(&s.id) {
                let (a, id) = (app.clone(), s.id.clone());
                if let Ok(t) = std::thread::Builder::new().name("std-ecran".into()).spawn(move || wall(&a, &id)) {
                    l.insert(s.id.clone(), t);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Le fil d'un écran, tant que le studio l'a.
fn wall(app: &Arc<App>, id: &str) {
    write(app, id);
    app.walls.shown.lock().unwrap().remove(id);
    app.walls.quiet(id);
    app.walls.asked.lock().unwrap().1.remove(id);
}

/// Son numéro et son nom, en grand.
fn card(v: &Video, n: usize, name: &str) -> Vec<u8> {
    let (w, h, pitch) = (v.width as usize, v.height as usize, strata_mxl::v210_stride(v.width));
    let mut u = vec![0u8; w * h * 2];
    let mut k = Cache::default();
    let mut c = Canvas::new(&mut u, w, 0..h);
    c.fill(0, 0, w as i32, h as i32, rgb(0x10131f));
    let (mid, z) = (w as f32 / 2.0, h as f32 / 1080.0);
    c.text(&mut k, Face::Semi, 420.0 * z, 0.0, mid, 440.0 * z, Align::Center, WHITE, &n.to_string());
    let name = k.clip(Face::Semi, 110.0 * z, 0.0, name, w as f32 * 0.8);
    c.text(&mut k, Face::Semi, 110.0 * z, 0.0, mid, 780.0 * z, Align::Center, rgb(0xaeb8ff), &name);
    let mut out = vec![0u8; mix::frame(v)];
    for (r, l) in u.chunks(w * 2).zip(out.chunks_mut(pitch)) {
        strata_mxl::uyvy_to_v210(r, l, w);
    }
    out
}

type Coming = (Want, Video, Receiver<Result<Play, String>>);

fn write(app: &Arc<App>, id: &str) {
    let mut w: Option<(Video, VideoWriter, Pacer, Vec<u8>)> = None;
    let mut on: Option<(Want, Play)> = None;
    let mut coming: Option<Coming> = None;
    let mut bad: Vec<String> = vec![];
    let mut out: Vec<u8> = vec![];
    let mut face: Option<Vec<u8>> = None;
    while !app.gone() {
        let st = app.studio();
        let Some(screen) = st.set.screens.iter().find(|s| s.id == id) else { return };
        let video = *app.out.video.lock().unwrap();
        let (Some(mxl), Some(v)) = (app.mxl(), video) else {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        if w.as_ref().is_none_or(|x| x.0 != v) {
            (w, on, coming) = (None, None, None);
            app.walls.quiet(id);
            let flow = strata_mxl::flow_id(&app.flow(&channel(id)));
            match mxl.video_writer(flow, &format!("{} · {}", st.name, screen.name), &v) {
                Ok(x) => w = Some((v, x, Pacer::new(), mix::black(&v))),
                Err(e) => {
                    tracing::warn!("WARN the screen {}: {e}", screen.name);
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            }
            app.walls.say(id, Value::Null);
        }
        let Some((_, o, pacer, black)) = &mut w else { continue };
        let at = pacer.wait(o);
        let want = wanted(app, id).filter(|x| !bad.contains(&x.j.file));
        if want.is_none() && on.take().is_some() {
            app.walls.quiet(id);
            app.walls.say(id, Value::Null);
        }
        if coming.as_ref().is_some_and(|c| Some(&c.0) != want.as_ref()) {
            coming = None;
        }
        if let Some(x) = want.filter(|x| on.as_ref().is_none_or(|(y, _)| y != x) && coming.is_none()) {
            let (tx, rx) = mpsc::channel();
            let (file, y) = (insert::folder(&app.data_dir).join(&x.j.file), x.clone());
            std::thread::spawn(move || {
                let _ = tx.send(insert::open(&file, y.j, &v, y.how));
            });
            coming = Some((x, v, rx));
        }
        // Ce qui est à l'écran y reste jusqu'à ce que la suite soit prête.
        if let Some((x, _, rx)) = &coming {
            match rx.try_recv() {
                Ok(Ok(mut p)) => {
                    p.start(now_ms());
                    let mut l = app.walls.voices.lock().unwrap();
                    match p.voice.take().filter(|_| x.n > 0) {
                        Some(s) => l.insert(id.into(), s),
                        None => l.remove(id),
                    };
                    drop(l);
                    let mut say = p.view();
                    say["rest"] = json!(x.n == 0);
                    app.walls.say(id, say);
                    on = Some((x.clone(), p));
                    coming = None;
                }
                r @ (Ok(Err(_)) | Err(TryRecvError::Disconnected)) => {
                    let why = r.ok().and_then(Result::err).unwrap_or_else(|| "ce fichier ne se lit pas".into());
                    app.tell(&format!("{} : {why}", x.j.name));
                    app.walls.done(id, x.n);
                    bad.push(x.j.file.clone());
                    coming = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        match &mut on {
            Some((x, p)) => {
                p.frame(&mut out);
                if p.over(now_ms() - p.at) {
                    app.walls.quiet(id);
                    app.walls.done(id, x.n);
                }
            }
            None => out.clone_from(black),
        }
        if app.walls.named() {
            let n = st.set.screens.iter().position(|s| s.id == id).map_or(1, |i| i + 1);
            out.clone_from(face.get_or_insert_with(|| card(&v, n, &screen.name)));
        } else {
            face = None;
        }
        if out.len() != mix::frame(&v) {
            out.clone_from(black);
        }
        if let Err(e) = o.write_v210_at(&out, strata_mxl::v210_stride(v.width), at) {
            tracing::warn!("WARN the screen {}: {e}", screen.name);
            w = None;
        }
    }
}

/// Ce que montre chacun, pour les pages.
pub fn view(app: &App) -> Vec<Value> {
    let l = app.walls.shown.lock().unwrap();
    let a = app.walls.asked.lock().unwrap();
    let one = |s: &crate::rig::Screen| json!({ "id": s.id, "name": s.name, "tall": s.tall, "on": l.get(&s.id), "asked": a.1.get(&s.id).map(|x| &x.media) });
    app.studio().set.screens.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_at_rest() {
        let j = |id: &str, kind: &str| Jingle { id: id.into(), kind: kind.into(), video: true, ..Jingle::default() };
        let mut s = Show { jingles: vec![j("a", "in"), j("b", "back"), j("c", "back")], ..Show::default() };
        let id = |s: &Show, back: &str| rest(s, "e", back).map(|j| j.id.clone());
        assert_eq!((id(&s, ""), id(&s, "black")), (Some("b".into()), None));
        s.screens.insert("e".into(), "c".into());
        assert_eq!(id(&s, "black").as_deref(), Some("c"));
        s.screens.insert("e".into(), "black".into());
        assert_eq!(id(&s, ""), None);
        // Un média retiré : le premier fond.
        s.screens.insert("e".into(), "gone".into());
        assert_eq!(id(&s, "").as_deref(), Some("b"));
    }
}
