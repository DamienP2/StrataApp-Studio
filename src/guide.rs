//! Le parcours du journaliste : l'essai de chacun, le décompte, « On la refait », « Bon moment », l'image d'attente.
//! L'écran de contrôle montre la même chose. Les règles sont ici, sans horloge : `tick` reçoit l'instant et les voix.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    core::Hand,
    dests,
    model::{same, Input, Person, Show, Wish},
    new_id, now_ms, sony, speech,
    takes::{self, Mark},
    ApiResult, App,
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
/// Un silence plus court ne coupe pas une phrase ; une prise de parole plus courte n'en est pas une.
const BREATH: i64 = 1500;
const WORD: i64 = 1200;
/// Une voix est reconnue un peu après son début.
const EARLY: i64 = 400;
/// Un extrait : au moins, au plus.
const SHORT: i64 = 8000;
const LONG: i64 = 90_000;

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

/// Une prise de parole.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub who: String,
    pub from: i64,
    /// `now` si elle dure encore.
    pub to: i64,
}

type Talk = HashMap<String, VecDeque<(i64, i64)>>;

/// Les prises de parole depuis `since`, dans l'ordre.
fn turns(talk: &Talk, since: i64, now: i64) -> Vec<Turn> {
    let mut l: Vec<Turn> = vec![];
    for (who, t) in talk {
        let mut mine: Vec<Turn> = vec![];
        for (a, b) in t.iter().map(|(a, b)| ((*a).max(since), if *b == 0 { now } else { *b })).filter(|(a, b)| b > a) {
            match mine.last_mut() {
                Some(x) if a - x.to < BREATH => x.to = b,
                _ => mine.push(Turn { who: who.clone(), from: a, to: b }),
            }
        }
        l.extend(mine.into_iter().filter(|x| x.to - x.from >= WORD));
    }
    l.sort_by_key(|t| (t.from, t.who.clone()));
    l
}

/// Ce que l'on attend la phrase à reprendre (ms).
const PATIENCE: i64 = 5000;

/// D'où l'on reprend : la dernière question de qui mène l'émission, sinon la dernière prise de parole. Vrai : une
/// question.
fn back(l: &[Turn], hosts: &HashSet<&str>) -> Option<(Turn, bool)> {
    let q = l.iter().rev().find(|t| hosts.contains(t.who.as_str()));
    q.map(|t| (t.clone(), true)).or_else(|| l.last().map(|t| (t.clone(), false)))
}

/// Une reprise en cours : ce qui est coupé va jusqu'à ce que la même personne reprenne.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Redo {
    pub mark: String,
    pub at: i64,
    pub who: String,
    pub question: bool,
    /// La question, mot pour mot, si elle a été comprise ; None : pas encore lue.
    pub text: Option<String>,
    /// Depuis quand plus personne ne parle ; depuis quand la personne a repris.
    quiet: Option<i64>,
    armed: bool,
    again: Option<i64>,
    last: i64,
    others: i64,
}

impl Redo {
    /// `mine` : la personne parle ; `other` : quelqu'un d'autre. Rend l'instant de la reprise, une fois sûr.
    fn tick(&mut self, now: i64, mine: bool, other: bool) -> Option<i64> {
        if mine || other {
            self.quiet = None;
        } else {
            self.quiet.get_or_insert(now);
        }
        // Ce qui se dit en appuyant n'est pas encore la reprise.
        self.armed |= self.quiet.is_some_and(|q| now - q >= 700);
        if !self.armed {
            return None;
        }
        if mine {
            // « Allez, on reprend », un silence, puis la question : c'est la question qui compte.
            if self.again.is_none() || (now - self.last > WORD && self.others < 1000) {
                self.again = Some(now);
                self.others = 0;
            }
            self.last = now;
        }
        if other {
            self.others += 100;
        }
        let from = self.again?;
        let sure = self.others >= 1000 || (mine && now - from > 8000) || now - self.last > 15_000;
        sure.then_some(from)
    }
}

/// Un bon moment pas encore fini : il va jusqu'au bout de la phrase.
#[derive(Clone, Debug, PartialEq)]
struct Good {
    mark: String,
    who: String,
    at: i64,
    last: i64,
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
    pub redo: Option<Redo>,
    good: Vec<Good>,
    /// L'image d'attente : sa marque.
    pub hold: Option<String>,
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
pub fn tick(app: &Arc<App>, s: &Show, now: i64) {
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
    let Some(zero) = app.roll.lock().unwrap().as_ref().map(|r| (r.id.clone(), r.zero)) else { return };
    let (take, zero) = zero;
    for id in &voices {
        *g.spoke.entry(id.clone()).or_default() += 100;
    }
    let mut ends = vec![];
    if let Some(r) = &mut g.redo {
        let mine = voices.contains(&r.who);
        let other = voices.iter().any(|v| *v != r.who);
        if let Some(at) = r.tick(now, mine, other) {
            ends.push((r.mark.clone(), at - EARLY));
            g.redo = None;
        }
    }
    g.good.retain_mut(|x| {
        if voices.contains(&x.who) {
            x.last = now;
        }
        let over = now - x.last >= BREATH || now - x.at > 60_000;
        if over {
            ends.push((x.mark.clone(), (x.last + 300).max(x.at)));
        }
        !over
    });
    drop(g);
    for (m, at) in ends {
        app.takes.mark(&take, &m, |m| m.to = at - zero);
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
        c.current_mut().into_iter().for_each(|s| s.sit(&st));
        Ok(())
    })?;
    *app.guide.lock().unwrap() = Default::default();
    Ok(())
}

/// Le parcours commence ou corrige une émission. `plan` : une de Newsroom, avec les personnes prévues.
pub fn begin(app: &App, plan: &str, mut w: Wish) -> ApiResult<String> {
    let mut script = String::new();
    if let Some(p) = app.day.read().unwrap().plans.iter().find(|p| !plan.is_empty() && p.id == plan) {
        w.planned = true;
        script = p.script.chars().take(crate::model::SCRIPT).collect();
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
        if let Some(s) = c.current_mut().filter(|_| !script.is_empty()) {
            s.script = script;
        }
        Ok(())
    })?;
    *app.prompt.lock().unwrap() = Default::default();
    *app.guide.lock().unwrap() = Guide::default();
    Ok(id)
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

/// « On la refait » ou « Bon moment ».
pub fn mark(app: &Arc<App>, kind: &str) -> Result<(), String> {
    let c = app.config();
    let s = c.current().ok_or("no show is open")?;
    let (take, start, zero) = {
        let r = app.roll.lock().unwrap();
        let r = r.as_ref().ok_or("nothing is running")?;
        (r.id.clone(), r.at, r.zero)
    };
    if app.takes.get(&take).is_none() {
        return Err("nothing is being recorded".into());
    }
    let now = now_ms();
    let l = turns(&app.air.lock().unwrap().talk, start, now);
    let first = |id: &str| s.people.iter().find(|p| p.id == id).map(|p| p.first().to_string()).unwrap_or_default();
    let mut m = Mark { id: new_id(), kind: kind.into(), on: true, ..Mark::default() };
    let mut g = app.guide.lock().unwrap();
    if kind == "good" {
        let t = l.last().cloned().unwrap_or(Turn { who: String::new(), from: now - SHORT, to: now });
        (m.from, m.to) = (t.from.min(now - SHORT).max(now - LONG).max(start) - EARLY - zero, now - zero);
        m.who = first(&t.who);
        g.good.push(Good { mark: m.id.clone(), who: t.who, at: now, last: now });
        drop(g);
        app.takes.add_mark(&take, m);
        return Ok(());
    }
    if g.redo.is_some() {
        return Err("it is already being done again".into());
    }
    let hosts = s.people.iter().filter(|p| p.host).map(|p| p.id.as_str()).collect();
    let (t, question) = back(&l, &hosts).ok_or("nobody has spoken yet")?;
    (m.from, m.to, m.who, m.question) = ((t.from - EARLY - zero).max(0), 0, first(&t.who), question);
    let r = Redo { mark: m.id.clone(), at: now, who: t.who.clone(), question, ..Redo::default() };
    g.redo = Some(r);
    drop(g);
    let id = m.id.clone();
    app.takes.add_mark(&take, m);
    // La phrase à reprendre, lue à part : le début de l'écran n'attend pas.
    let app = app.clone();
    let p = s.people.iter().find(|p| p.id == t.who).map(|p| (p.mic.clone(), p.channel));
    std::thread::spawn(move || {
        speech::gentle();
        let text = p
            .filter(|_| question && app.speech.ready())
            .and_then(|p| app.ears.lock().unwrap().get(&p)?.cut(t.from - 700, t.to.min(t.from + 120_000) + 400))
            .and_then(|pcm| app.speech.write(&app.core, &pcm))
            .map(|t| speech::short(&t))
            .unwrap_or_default();
        if let Some(r) = app.guide.lock().unwrap().redo.as_mut().filter(|r| r.mark == id) {
            r.text = Some(text.clone());
        }
        app.takes.mark(&take, &id, |m| m.text = text);
    });
    Ok(())
}

/// Finalement non.
pub fn undo(app: &App) -> Result<(), String> {
    let r = app.guide.lock().unwrap().redo.take().ok_or("this is no longer here")?;
    let take = app.roll.lock().unwrap().as_ref().map(|r| r.id.clone()).ok_or("nothing is running")?;
    app.takes.edit(&take, |t| t.marks.retain(|m| m.id != r.mark));
    Ok(())
}

/// L'image d'attente : le plateau est caché, les micros sont coupés.
pub fn hold(app: &App, on: bool) -> Result<(), String> {
    if on {
        app.out.prepare(app)?;
    }
    let r = app.roll.lock().unwrap().as_ref().map(|r| (r.id.clone(), r.zero)).ok_or("nothing is running")?;
    let at = now_ms() - r.1;
    let mut g = app.guide.lock().unwrap();
    app.out.hold(on);
    match (on, g.hold.take()) {
        (true, None) => {
            let m = Mark { id: new_id(), kind: "hold".into(), from: at, on: true, ..Mark::default() };
            g.hold = Some(m.id.clone());
            drop(g);
            app.takes.add_mark(&r.0, m);
        }
        (true, had) => g.hold = had,
        (false, Some(m)) => {
            drop(g);
            app.takes.mark(&r.0, &m, |m| m.to = at);
        }
        (false, None) => {}
    }
    Ok(())
}

/// Le décompte, puis le tournage.
pub fn count(app: &Arc<App>, hand: Hand, by: String, live: bool) -> Result<(), String> {
    takes::check(app, live)?;
    let at = now_ms() + if live { COUNT_LIVE } else { COUNT };
    if live {
        app.out.prepare(app)?;
    }
    crate::power::ready(app);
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
        // Les fichiers partent 400 ms après l'ordre.
        std::thread::sleep(Duration::from_millis((at - 400 - now_ms()).max(0) as u64));
        if app.guide.lock().unwrap().count != Some((at, live)) {
            return;
        }
        let r = takes::start(&app, &hand, &by, Some(live));
        std::thread::sleep(Duration::from_millis((at - now_ms()).max(0) as u64));
        app.guide.lock().unwrap().count = None;
        if let Err(e) = r {
            if live {
                dests::ahead(&app, false);
            }
            app.tell(&e);
        }
    });
    Ok(())
}

/// Le décompte est annulé.
pub fn uncount(app: &App) {
    let c = app.guide.lock().unwrap().count.take();
    if c.is_some_and(|(_, live)| live) {
        dests::ahead(app, false);
    }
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
        "redo": g.redo.as_ref().map(|r| {
            // Pas encore lue après quelques secondes : l'écran dit « Reprenez à la dernière question », sans attendre.
            let slow = (now_ms() - r.at > PATIENCE).then(String::new);
            json!({ "who": r.who, "question": r.question, "text": r.text.clone().or(slow) })
        }),
        "hold": g.hold.is_some(),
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

    fn talk(l: &[(&str, &[(i64, i64)])]) -> Talk {
        l.iter().map(|(k, v)| (k.to_string(), v.iter().copied().collect())).collect()
    }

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
    fn back_to_the_last_question() {
        let t = talk(&[
            ("host", &[(1000, 5000), (5800, 8000), (20_000, 20_500)]),
            ("guest", &[(9000, 19_000), (19_500, 0)]),
        ]);
        let l = turns(&t, 0, 30_000);
        assert_eq!(
            l.iter().map(|t| (t.who.as_str(), t.from, t.to)).collect::<Vec<_>>(),
            [("host", 1000, 8000), ("guest", 9000, 30_000)]
        );
        // « Hm » n'est pas une question.
        let (q, question) = back(&l, &["host"].into()).unwrap();
        assert!((q.who.as_str(), q.from, question) == ("host", 1000, true));
        let (q, question) = back(&l, &HashSet::new()).unwrap();
        assert!((q.who.as_str(), question) == ("guest", false));
        assert!(back(&[], &HashSet::new()).is_none());
        assert_eq!(turns(&t, 6000, 30_000)[0].from, 6000);
    }

    /// Rend quand la reprise est sûre, et d'où elle part.
    fn redo(host: &[(i64, i64)], guest: &[(i64, i64)]) -> Option<(i64, i64)> {
        let mut r = Redo::default();
        let on = |l: &[(i64, i64)], t: i64| l.iter().any(|(a, b)| (*a..*b).contains(&t));
        (0..600).map(|i| i * 100).find_map(|t| r.tick(t, on(host, t), on(guest, t)).map(|f| (t, f)))
    }

    #[test]
    fn it_starts_again_with_the_question() {
        // Il finit sa phrase, un silence, la question, la réponse.
        assert_eq!(redo(&[(0, 500), (3000, 7000)], &[(7500, 20_000)]).unwrap().1, 3000);
        // « Allez, on reprend », puis la question.
        assert_eq!(redo(&[(2000, 3500), (6000, 10_000)], &[(10_500, 20_000)]).unwrap().1, 6000);
        // L'invité bavarde d'abord : ce n'est pas une réponse.
        assert_eq!(redo(&[(6000, 9000)], &[(0, 1500), (2500, 5000), (9500, 12_000)]).unwrap().1, 6000);
        // Une longue question se suffit.
        assert!(redo(&[(2000, 40_000)], &[]).unwrap().0 < 11_000);
        assert_eq!(redo(&[], &[(2000, 9000)]), None);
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
