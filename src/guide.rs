//! Le parcours du journaliste : l'essai de chacun, le décompte, la fin.
//! L'écran de contrôle montre la même chose. Les règles sont ici, sans horloge : `tick` reçoit les voix.
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::Duration,
};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    core::Hand,
    dests,
    model::{same, Input, Person, Show, Wish},
    now_ms, sony, speech, takes, ApiResult, App,
};

/// Le décompte.
pub const COUNT: i64 = 5000;
/// En direct : le temps que la diffusion s'ouvre.
const COUNT_LIVE: i64 = 10_000;
/// Ce que la diffusion dure encore après la fin (ms), sur l'image d'attente.
const TAIL: u64 = 4000;
/// Un niveau de voix trop bas, trop fort (dBFS).
const LOW: f32 = -36.0;
const HIGH: f32 = -12.0;
/// L'essai d'une personne.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Test {
    /// `wait`, `ok`, `low`, `loud`, `other` (le micro d'un autre réagit), `mute` (pas de micro), `dark` (pas d'image).
    pub state: &'static str,
    #[serde(skip)]
    pub other: String,
    #[serde(skip)]
    level: f32,
    #[serde(skip)]
    said: u32,
    #[serde(skip)]
    good: u32,
    #[serde(skip)]
    wrong: u32,
}

impl Test {
    pub fn fresh() -> Test {
        Test { state: "wait", ..Test::default() }
    }

    /// Un dixième de seconde de plus.
    fn hear(&mut self, speaks: bool, loud: f32, other: Option<&str>) {
        if self.state == "ok" {
            return;
        }
        if speaks {
            self.said += 1;
            self.wrong = 0;
            self.level = if self.said == 1 { loud } else { self.level + (loud - self.level) * 0.1 };
            let fits = (LOW..=HIGH).contains(&self.level);
            self.good = if fits { self.good + 1 } else { 0 };
            if self.said >= 12 {
                self.state = match self.level {
                    l if l < LOW => "low",
                    l if l > HIGH => "loud",
                    _ if self.good >= 15 => "ok",
                    _ => "wait",
                };
            }
        } else if let Some(o) = other {
            self.wrong += 1;
            if self.wrong >= 30 && self.said < 12 {
                (self.state, self.other) = ("other", o.into());
            }
        }
    }
}

#[derive(Default)]
pub struct Guide {
    /// La personne essayée maintenant, et l'essai de chacun.
    pub who: String,
    /// La page du contrôle où l'on s'occupe d'elle : `camera`, `cadre`, `micro`, `distance`, `fonction` (vide : l'essai).
    pub page: String,
    pub tests: HashMap<String, Test>,
    /// La fin du décompte, et si l'on passe en direct.
    pub count: Option<(i64, bool)>,
    /// Qui a parlé pendant ce tournage (ms).
    pub spoke: HashMap<String, i64>,
    /// La fin du dernier tournage.
    pub ended: i64,
}

impl Guide {
    /// Un tournage commence.
    pub fn begin(&mut self) {
        *self = Guide::default();
    }
}

/// Dix fois par seconde, après la réalisation.
pub fn tick(app: &Arc<App>, s: &Show) {
    let (voices, loud, signal) = {
        let a = app.air.lock().unwrap();
        (a.voices.clone(), a.loud.clone(), a.signal.clone())
    };
    heads(app);
    let mut g = app.guide.lock().unwrap();
    let who = g.who.clone();
    if let Some(p) = s.people.iter().find(|p| p.id == who) {
        let other = s.people.iter().find(|x| voices.contains(&x.id) && (&x.mic, x.channel) != (&p.mic, p.channel));
        let t = g.tests.entry(who.clone()).or_insert_with(Test::fresh);
        if p.mic.is_empty() {
            t.state = "mute";
        } else if !p.cam.is_empty() && !signal.contains(&p.cam) {
            t.state = "dark";
        } else {
            if ["mute", "dark"].contains(&t.state) {
                *t = Test::fresh();
            }
            let loud = loud.get(&p.id).copied().unwrap_or(-120.0);
            t.hear(voices.contains(&p.id), loud, other.map(|o| o.id.as_str()));
        }
    }
    if !app.rolling() {
        return;
    }
    for id in &voices {
        *g.spoke.entry(id.clone()).or_default() += 100;
    }
}

/// À l'improviste : un tournage prêt à partir, sans émission préparée.
pub fn improvise(app: &App) -> ApiResult<()> {
    let signal = app.air.lock().unwrap().signal.clone();
    let seen = |i: &&Input| signal.contains(&i.id);
    let has = |i: &Input| app.feeds.get(&i.id).map(|f| (f.source.video.is_some(), !f.source.audio.is_empty()));
    let c = app.config();
    let st = app.studio();
    let faces: Vec<String> =
        c.pictures(&st).filter(seen).filter(|i| has(i) == Some((true, true))).map(|i| i.id.clone()).collect();
    let sound = c.inputs.iter().find(|i| has(i) == Some((false, true))).map(|i| i.id.clone());
    app.change(|c| {
        c.improvise(&faces, sound);
        if let Some(s) = c.current_mut() {
            s.sit(&st);
            s.equip(&st);
        }
        Ok(())
    })?;
    *app.guide.lock().unwrap() = Default::default();
    Ok(())
}

/// Le parcours commence ou corrige une émission. `plan` : une de Newsroom, avec les personnes prévues.
pub fn begin(app: &App, plan: &str, mut w: Wish) -> ApiResult<String> {
    if let Some(p) = app.day.read().unwrap().plans.iter().find(|p| !plan.is_empty() && p.id == plan) {
        w.planned = true;
        w.guests = p.slot.people.iter().map(|g| (g.name.clone(), g.role.clone(), g.host)).collect();
    }
    let known = app.config();
    for g in w.guests.iter_mut().filter(|g| g.1.is_empty()) {
        g.1 = known.known.iter().find(|k| same(&k.name, &g.0)).map(|k| k.role.clone()).unwrap_or_default();
    }
    let st = app.studio();
    let sound = |id: &str| app.feeds.get(id).is_some_and(|f| !f.source.audio.is_empty());
    let mut id = String::new();
    app.change(|c| {
        id = c.begin(&st, w, sound);
        Ok(())
    })?;
    *app.guide.lock().unwrap() = Guide::default();
    Ok(id)
}

/// On ne tournera pas : l'essai, les médias et les écrans s'arrêtent, l'émission se ferme.
pub fn give_up(app: &App) -> ApiResult<()> {
    if app.rolling() || app.guide.lock().unwrap().count.is_some() {
        return Err(crate::api::clash("not while it is running".into()));
    }
    app.insert.stop();
    app.walls.clear();
    app.insert.hide();
    app.change(|c| {
        c.give_up();
        Ok(())
    })?;
    *app.guide.lock().unwrap() = Guide::default();
    Ok(())
}

/// La caméra motorisée de cette personne va sur elle : à son cadre, ou en la suivant seule.
fn aim(app: &Arc<App>, p: &Person) {
    if let Some(c) = app.studio().camera(&p.cam).filter(|c| c.kind == "ptz") {
        sony::aim(
            app,
            c,
            &p.frame,
            if !p.auto {
                ""
            } else if p.size.is_empty() {
                "mid"
            } else {
                &p.size
            },
        );
    }
}

/// Le cadre de quelqu'un, au doigt ou tout seul.
pub fn framing(app: &Arc<App>, who: &str, auto: bool, size: &str) -> ApiResult<()> {
    app.change(|c| {
        let s = c.current_mut().ok_or("no show is open")?;
        let p = s.people.iter_mut().find(|p| p.id == who).ok_or("this is no longer here")?;
        (p.auto, p.size) = (auto, size.into());
        Ok(())
    })?;
    if let Some(p) = app.config().current().and_then(|s| s.people.iter().find(|p| p.id == who)) {
        let mut p = p.clone();
        if !auto {
            // Rendu à la main, le cadre est celui où la caméra l'a laissé.
            p.frame.clear();
            app.heads.drive(&p.cam, &p.id, [0.0; 3]);
        }
        aim(app, &p);
    }
    Ok(())
}

/// Une personne s'essaie (vide : plus personne) ; sa caméra motorisée revient sur elle.
pub fn try_out(app: &Arc<App>, who: &str, page: &str) {
    {
        let mut g = app.guide.lock().unwrap();
        // L'écran de contrôle revient au tournage du jour.
        g.ended = 0;
        if !who.is_empty() && g.tests.get(who).is_none_or(|t| t.state != "ok") {
            g.tests.insert(who.into(), Test::fresh());
        }
        (g.who, g.page) = (who.into(), page.chars().take(20).collect());
    }
    let c = app.config();
    if let Some(p) = c.current().and_then(|s| s.people.iter().find(|p| p.id == who)) {
        aim(app, p);
    }
}

/// Le doigt qui cadre : la caméra de cette personne, ou celle du plan large (`who` vide).
pub fn frame(app: &App, who: &str, cam: &str, v: [f32; 3]) -> Result<(), String> {
    let c = app.config();
    let s = c.current().ok_or("no show is open")?;
    let own = s.people.iter().find(|p| p.id == who).map(|p| p.cam.as_str());
    app.heads.drive(own.unwrap_or(cam), who, v).then_some(()).ok_or("this camera does not answer".into())
}

/// Les caméras motorisées : le cadre que quelqu'un vient de recevoir se garde avec sa place ; celle qui est à
/// l'antenne a son voyant.
fn heads(app: &App) {
    let st = app.studio();
    let (on, rolling) = (app.air.lock().unwrap().cam.clone(), app.rolling());
    for c in st.cameras.iter().filter(|c| c.kind == "ptz") {
        app.heads.tally(&c.id, rolling && on == c.id);
        let Some((who, frame)) = app.heads.framed(&c.id) else { continue };
        let _ = app.change(|k| {
            let l = k.current_mut().into_iter().flat_map(|s| &mut s.people);
            l.filter(|p| p.id == who && p.cam == c.id).for_each(|p| p.frame = frame.clone());
            Ok(())
        });
    }
}

/// Au début du tournage, chaque caméra motorisée est sur son cadre : celui de la seule personne qu'elle montre.
fn place(app: &Arc<App>) {
    let c = app.config();
    let Some(s) = c.current() else { return };
    for p in &s.people {
        if s.people.iter().filter(|x| x.cam == p.cam).count() == 1 {
            aim(app, p);
        }
    }
}

/// Un refus, dit simplement (les pages traduisent les leurs).
pub fn said(e: &str) -> &str {
    match e {
        "no show is open" => "aucune émission ouverte",
        "no camera has a picture" => "aucune caméra n’a d’image",
        "this camera has no picture" => "cette caméra n’a pas d’image",
        "the storage is full" => "le disque est plein",
        "nobody has spoken yet" => "personne n’a encore parlé",
        "it is already running" => "le tournage est déjà lancé",
        "nothing is running" => "aucun tournage en cours",
        "not while it is running" => "impossible pendant le tournage",
        "no network output is linked" => "aucune sortie réseau reliée au programme",
        "no encoding profile of the Core fits" => "aucun profil d’encodage du Core ne convient",
        e => e,
    }
}

/// Le décompte, puis le tournage.
pub fn count(app: &Arc<App>, hand: Hand, by: String, live: bool) -> Result<(), String> {
    takes::check(app, live)?;
    let at = now_ms() + if live { COUNT_LIVE } else { COUNT };
    if live {
        app.out.prepare(app)?;
    }
    crate::power::ready(app);
    // La carte graphique est essayée avant le départ.
    let a = app.clone();
    std::thread::spawn(move || drop(crate::gpu::ask(&a, "Essai")));
    {
        let mut g = app.guide.lock().unwrap();
        if g.count.is_some() {
            return Err("it is already running".into());
        }
        g.begin();
        g.count = Some((at, live));
    }
    place(app);
    if live {
        app.out.hold(true);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if live {
            // Le plateau d'abord caché et muet : le Core commence une diffusion un peu dans le passé.
            std::thread::sleep(Duration::from_millis(1500));
            if app.guide.lock().unwrap().count != Some((at, live)) {
                return;
            }
            dests::ahead(&app, true);
        }
        // Les fichiers s'ouvrent un peu avant leur première image.
        std::thread::sleep(Duration::from_millis((at - takes::LEAD - now_ms()).max(0) as u64));
        if app.guide.lock().unwrap().count != Some((at, live)) {
            return;
        }
        let r = takes::start(&app, &hand, &by, Some(live), at);
        std::thread::sleep(Duration::from_millis((at - now_ms()).max(0) as u64));
        // Annulé au dernier moment : rien n'est gardé.
        if app.guide.lock().unwrap().count.take().is_none() && r.is_ok() {
            takes::scrap(&app);
            return;
        }
        if let Err(e) = r {
            if live {
                dests::ahead(&app, false);
            }
            app.tell(&e);
        }
    });
    Ok(())
}

/// Le décompte est annulé, même si les fichiers sont déjà ouverts : voir `count`. Faux : il n'y en avait pas.
pub fn uncount(app: &App) -> bool {
    let c = app.guide.lock().unwrap().count.take();
    if c.is_some_and(|(_, live)| live) {
        dests::ahead(app, false);
    }
    c.is_some()
}

/// Le direct finit : l'image d'attente, le temps que les derniers mots arrivent au public.
pub fn tail(app: &Arc<App>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let idle = || !app.rolling() && app.guide.lock().unwrap().count.is_none();
        std::thread::sleep(Duration::from_millis(300));
        if idle() {
            dests::ahead(&app, true);
            std::thread::sleep(Duration::from_millis(TAIL));
        }
        if idle() {
            dests::ahead(&app, false);
        }
    });
}

/// Ce que montrent la tablette et l'écran de contrôle.
pub fn view(app: &App) -> Value {
    let g = app.guide.lock().unwrap();
    json!({
        "who": g.who,
        "page": g.page,
        "tests": g.tests.iter().map(|(k, t)| (k.clone(), json!({ "state": t.state, "other": t.other }))).collect::<serde_json::Map<_, _>>(),
        "count": g.count.map(|(at, live)| json!({ "at": at, "live": live })),
        "ended": g.ended,
    })
}

/// Ce qu'a dit chaque micro ces dernières minutes (16 kHz), pour écrire la question.
#[derive(Default)]
pub struct Tape {
    pcm: VecDeque<i16>,
    /// L'instant de son dernier son (ms).
    end: i64,
}

/// Une question a pu être posée il y a deux minutes.
const TAPE: usize = 150 * speech::RATE;

impl Tape {
    /// Un bloc de 48 kHz qui finit à `end` ; vide : du silence de cette longueur.
    pub fn push(&mut self, b: Option<&[f32]>, len: usize, end: i64) {
        match b {
            Some(b) => self.pcm.extend(b.as_chunks::<3>().0.iter().map(|c| ((c[0] + c[1] + c[2]) * 10_922.0) as i16)),
            None => self.pcm.extend(std::iter::repeat_n(0, len / 3)),
        }
        self.pcm.drain(..self.pcm.len().saturating_sub(TAPE));
        self.end = end;
    }

    pub fn cut(&self, from: i64, to: i64) -> Option<Vec<f32>> {
        let n = self.pcm.len();
        let at = |t: i64| n.saturating_sub(((self.end - t).max(0) * 16) as usize);
        let (a, b) = (at(from), at(to));
        // Le modèle lit trente secondes : la fin de la question.
        let a = a.max(b.saturating_sub(29 * speech::RATE));
        (b > a + speech::RATE / 2).then(|| self.pcm.range(a..b).map(|v| *v as f32 / 32768.0).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_is_tried() {
        let run = |n: u32, speaks: bool, loud: f32, other: Option<&str>| {
            let mut t = Test::fresh();
            (0..n).for_each(|_| t.hear(speaks, loud, other));
            t.state
        };
        assert_eq!(run(5, true, -20.0, None), "wait");
        assert_eq!(run(20, true, -20.0, None), "ok");
        assert_eq!((run(20, true, -42.0, None), run(20, true, -5.0, None)), ("low", "loud"));
        assert_eq!((run(35, false, -60.0, Some("b")), run(20, false, -60.0, None)), ("other", "wait"));
        // Il se rapproche : c'est bon.
        let mut t = Test::fresh();
        (0..20).for_each(|_| t.hear(true, -42.0, None));
        (0..40).for_each(|_| t.hear(true, -20.0, None));
        assert_eq!(t.state, "ok");
    }

    #[test]
    fn the_tape_finds_a_moment() {
        let mut t = Tape::default();
        for i in 0..100 {
            let v = if (50..75).contains(&i) { 0.5 } else { 0.0 };
            t.push(Some(&[v; 960]), 960, (i + 1) * 20);
        }
        let l = t.cut(1000, 1600).unwrap();
        assert_eq!(l.len(), 600 * 16);
        assert!(l[100] > 0.49 && l[l.len() - 1] == 0.0);
        assert!(t.cut(1000, 1100).is_none());
        t.push(None, 960, 2020);
        assert_eq!(t.pcm.len(), 101 * 320);
    }
}
