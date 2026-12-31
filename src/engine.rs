//! Ce qui se passe sur le plateau : qui parle, quelles caméras ont une image, le plan à l'antenne et le suivant. Un fil :
//! les micros toutes les 20 ms, la réalisation dix fois par seconde.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::atomic::Ordering,
    sync::Arc,
    time::Duration,
};

use serde::Serialize;
use strata_mxl::{Follow, Mxl};

use crate::{
    director::{Director, Pace, Set, Shot, Who},
    dress,
    feeds::flow_uuid,
    guide, insert,
    lead::Taken,
    model::{Config, Show},
    now_ms,
    rig::Studio,
    takes,
    voice::{mono, rms, Ear, Voices, BLOCK},
    ApiResult, App,
};

/// Ce que gardent les pistes de la page.
const TRACE: i64 = 130_000;
/// Les décisions gardées.
const LOG: usize = 200;
/// Les micros sont écoutés avec ce retard : leur son est écrit par paquets.
const LATE_NS: u64 = 60_000_000;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub at: i64,
    pub cam: String,
    pub why: String,
    pub hand: bool,
}

/// Ce que montre l'antenne, et ce qui s'est passé ces deux dernières minutes.
#[derive(Default)]
pub struct Air {
    pub cam: String,
    pub since: i64,
    pub why: String,
    pub next: Option<(String, String)>,
    /// Ceux qui parlent (leurs id) ; celui qui a la parole.
    pub voices: HashSet<String>,
    pub speaker: Option<String>,
    pub log: VecDeque<Entry>,
    /// Quand chacun a parlé (fin 0 : en ce moment).
    pub talk: HashMap<String, VecDeque<(i64, i64)>>,
    /// Les caméras qui ont une image.
    pub signal: HashSet<String>,
    /// Le niveau efficace de chaque micro, lissé (dBFS) : l'essai s'en sert.
    pub loud: HashMap<String, f32>,
}

/// Une demande de la page.
pub enum Ask {
    Cut(String),
    /// Prendre le plan suivant.
    Next,
}

/// Montre cette caméra (vide : prend le plan suivant).
pub fn cut(app: &App, cam: &str) -> Result<(), String> {
    if !cam.is_empty() && !app.air.lock().unwrap().signal.contains(cam) {
        return Err("this camera has no picture".into());
    }
    if !cam.is_empty() {
        app.insert.hide();
    }
    app.asks.lock().unwrap().push(if cam.is_empty() { Ask::Next } else { Ask::Cut(cam.into()) });
    Ok(())
}

/// La réalisation automatique reprend, que ce soit au mélangeur ou à la page.
pub fn auto(app: &App) -> ApiResult<()> {
    app.resume();
    app.change(|c| {
        c.current_mut().into_iter().for_each(|s| s.manual = false);
        Ok(())
    })
    .map(|_| ())
}

impl Config {
    /// Les caméras de l'émission : ce qui a une image, sauf l'habillage et ce qu'on a écarté.
    pub fn cams<'a>(
        &'a self,
        st: &'a Studio,
        s: &'a Show,
        video: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a str> {
        let ids = self.pictures(st).map(|i| i.id.as_str());
        // Une caméra qui ne cadre qu'une place libre ne montre qu'une chaise.
        let chair = |id: &str| s.free.iter().any(|f| f.cam == id) && !s.people.iter().any(|p| p.cam == id);
        // Un canal de Call où personne n'est entré n'a rien à montrer.
        let empty = |id: &str| {
            self.input(id).is_some_and(|i| crate::calls::canal(i).is_some()) && !s.people.iter().any(|p| p.cam == id)
        };
        ids.filter(move |id| {
            *id != s.dress.input && !s.off.iter().any(|o| o == id) && !chair(id) && !empty(id) && video(id)
        })
    }
}

/// Un micro : l'entrée, le canal, et ceux qui parlent dedans.
struct Mic {
    input: String,
    channel: u8,
    who: Vec<String>,
}

fn mics(s: &Show) -> Vec<Mic> {
    let mut l: Vec<Mic> = Vec::new();
    for p in s.people.iter().filter(|p| !p.mic.is_empty()) {
        match l.iter_mut().find(|m| m.input == p.mic && m.channel == p.channel) {
            Some(m) => m.who.push(p.id.clone()),
            None => l.push(Mic { input: p.mic.clone(), channel: p.channel, who: vec![p.id.clone()] }),
        }
    }
    l
}

/// Les entrées qui répondent : une image de moins de 700 ms ; pour un micro, un son qui s'écrit.
fn signals(app: &App, c: &Config, mxl: &Mxl, eyes: &mut HashMap<String, (String, Follow)>) -> HashSet<String> {
    let mut signal = HashSet::new();
    for i in &c.inputs {
        let Some(feed) = app.feeds.get(&i.id) else { continue };
        if !feed.source.audio.is_empty() && feed.voices.load(Ordering::Relaxed) == 0 {
            let of = |f: &String| flow_uuid(f).filter(|id| mxl.is_active(*id)).and_then(|id| mxl.audio_reader(id).ok());
            feed.voices.store(feed.source.audio.iter().filter_map(of).map(|r| r.channels).sum(), Ordering::Relaxed);
        }
        let ok = match &feed.source.video {
            Some(f) => {
                let Some(id) = flow_uuid(f) else { continue };
                let (_, e) = eyes.entry(i.id.clone()).or_insert_with(|| (f.clone(), Follow::new(id)));
                e.reader(mxl).and_then(|r| {
                    let (rate, head) = (r.grain_rate(), r.head()?);
                    let t = head as u128 * rate.1 as u128 * 1_000_000_000 / rate.0.max(1) as u128;
                    Some((mxl.now_ns() as u128).saturating_sub(t) < 700_000_000)
                }) == Some(true)
            }
            None => feed.source.audio.iter().filter_map(|f| flow_uuid(f)).any(|id| mxl.is_active(id)),
        };
        if ok {
            signal.insert(i.id.clone());
        }
    }
    signal
}

/// Le plateau tel que la réalisation le voit : une voix par micro.
fn set(c: &Config, st: &Studio, s: &Show, mics: &[Mic], signal: &HashSet<String>, video: impl Fn(&str) -> bool) -> Set {
    let of = |id: &String| s.people.iter().find(|p| p.id == *id);
    let people = mics
        .iter()
        .map(|m| {
            let l: Vec<_> = m.who.iter().filter_map(of).collect();
            let names: Vec<&str> = l.iter().map(|p| p.first()).filter(|n| !n.is_empty()).collect();
            Who { name: names.join(" et "), host: l.iter().any(|p| p.host) }
        })
        .collect();
    let shots = c
        .cams(st, s, video)
        .map(|id| {
            let sees = |p: &String| of(p).is_some_and(|p| p.cam == id);
            let assigned = s.people.iter().any(|p| p.cam == id);
            Shot {
                cam: id.into(),
                name: c.input(id).map(|i| i.name.clone()).unwrap_or_default(),
                who: (0..mics.len()).filter(|i| mics[*i].who.iter().any(sees)).collect(),
                wide: !assigned,
                ok: signal.contains(id),
                rare: s.rare.iter().any(|r| r == id),
            }
        })
        .collect();
    Set { people, shots }
}

pub fn run(app: &Arc<App>) {
    let mut d = Director::default();
    let mut held: Held = None;
    let mut v = Voices::default();
    let mut ears: HashMap<String, (Vec<String>, Ear)> = HashMap::new();
    let mut eyes: HashMap<String, (String, Follow)> = HashMap::new();
    let mut speaking: Vec<bool> = vec![];
    let (mut last, mut n) = (0u64, 0u64);
    let mut shape = Vec::new();
    while !app.gone() {
        let (c, Some(mxl)) = (app.config(), app.mxl()) else {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        let Some(s) = c.current() else {
            // Sans émission, on essaie quand même le matériel.
            let signal = signals(app, &c, &mxl, &mut eyes);
            *app.air.lock().unwrap() = Air { signal, ..Air::default() };
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        let tick = mxl.now_ns() / 20_000_000;
        if tick == last {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let from = if last == 0 || tick < last { tick } else { (last + 1).max(tick.saturating_sub(5)) };
        last = tick;
        let mics = mics(s);
        // D'autres micros, une autre émission : les voix repartent.
        let now_shape: Vec<_> = std::iter::once((s.id.clone(), 0, vec![]))
            .chain(mics.iter().map(|m| (m.input.clone(), m.channel, m.who.clone())))
            .collect();
        if now_shape != shape {
            let other = shape.first().map(|x: &(String, u8, Vec<String>)| &x.0) != Some(&s.id);
            (v, shape) = (Voices::default(), now_shape);
            d.reset();
            if other {
                d = Director::default();
                *app.air.lock().unwrap() = Air::default();
            }
        }
        for t in from..=tick {
            let start = (t * BLOCK as u64).saturating_sub(LATE_NS * 48 / 1_000_000 + BLOCK as u64);
            let mut heard: HashMap<&str, Vec<Vec<f32>>> = HashMap::new();
            for m in &mics {
                if heard.contains_key(m.input.as_str()) {
                    continue;
                }
                let Some(flows) = app.feeds.get(&m.input).map(|f| f.source.audio.clone()) else { continue };
                let e = ears.entry(m.input.clone()).or_insert_with(|| (flows.clone(), Ear::new(&flows)));
                if e.0 != flows {
                    *e = (flows.clone(), Ear::new(&flows));
                }
                heard.insert(&m.input, e.1.read(&mxl, start, BLOCK));
            }
            let pcm: Vec<Option<Vec<f32>>> =
                mics.iter().map(|m| mono(heard.get(m.input.as_str())?, m.channel)).collect();
            let l: Vec<Option<f32>> = pcm.iter().map(|b| b.as_deref().map(rms)).collect();
            // De quoi écrire la question à reprendre.
            if app.hears() && app.rolling() {
                let end = now_ms() - (tick - t) as i64 * 20 - LATE_NS as i64 / 1_000_000;
                let mut tapes = app.ears.lock().unwrap();
                for (m, b) in mics.iter().zip(&pcm) {
                    tapes.entry((m.input.clone(), m.channel)).or_default().push(b.as_deref(), BLOCK, end);
                }
            }
            speaking = v.push(&l);
            let mut a = app.air.lock().unwrap();
            for (m, l) in mics.iter().zip(&l) {
                let x = l.unwrap_or(-120.0);
                for p in &m.who {
                    let e = a.loud.entry(p.clone()).or_insert(-120.0);
                    *e = x.max(*e - 0.6);
                }
            }
        }
        n += 1;
        ears.retain(|id, _| mics.iter().any(|m| m.input == *id));
        if !n.is_multiple_of(5) {
            continue;
        }
        // Les caméras qui ont une image, de moins de 700 ms.
        let has = |id: &str| app.feeds.get(id).is_some_and(|f| f.source.video.is_some());
        eyes.retain(|id, (f, _)| app.feeds.get(id).is_some_and(|x| x.source.video.as_ref() == Some(f)));
        let signal = signals(app, &c, &mxl, &mut eyes);
        step(app, (&mut d, &mut held), s, &mics, &set(&c, &app.studio(), s, &mics, &signal, has), &speaking, signal);
    }
}

/// Une coupe décidée (caméra, raison, à la main) ; en attente, l'heure où elle se fait.
type Cut = (String, String, bool);
type Held = Option<(Cut, i64)>;

fn step(
    app: &Arc<App>,
    (d, held): (&mut Director, &mut Held),
    s: &Show,
    mics: &[Mic],
    set: &Set,
    speaking: &[bool],
    signal: HashSet<String>,
) {
    let now = now_ms();
    let pace = Pace::of(&s.pace);
    let mut cut = None;
    for ask in std::mem::take(&mut *app.asks.lock().unwrap()) {
        let cam = match ask {
            Ask::Cut(c) => Some(c),
            Ask::Next => d.next(now, set).map(|c| c.cam),
        };
        if let Some(c) = cam.filter(|c| set.shots.iter().any(|x| x.cam == *c && x.ok)) {
            d.take(&c, now);
            cut = Some((c, "Choisie à la main".to_string(), true));
        }
    }
    // Une coupe faite sur le mélangeur : on la suit.
    let took = app.heed();
    let lead = app.led();
    if let (Some(Taken::Cam(c)), Some(l)) = (&took, &lead) {
        d.take(c, now);
        cut = Some((c.clone(), format!("Coupe sur {}", l.on), true));
    }
    // À la main, la réalisation ne reprend la main que si l'image disparaît.
    let lost = d.on.as_ref().is_none_or(|on| !set.shots.iter().any(|x| x.cam == *on && x.ok));
    if cut.is_none() && lead.is_none() && ((!s.manual && app.studio().may(|a| a.direct)) || lost) {
        cut = d.step(now, set, speaking, pace).map(|c| (c.cam, c.why, false));
    } else {
        d.watch(now, speaking, pace);
    }
    // Comme un réalisateur : le nom redescend, puis l'image change. À la main ou sans image, tout de suite.
    let wait = |c: &Cut| !c.2 && !lost && dress::leave(app);
    match cut.take() {
        Some(c) if wait(&c) => *held = Some((c, held.as_ref().map_or(now + dress::GONE.as_millis() as i64, |h| h.1))),
        Some(c) => (cut, *held) = (Some(c), None),
        None if held.as_ref().is_some_and(|h| now >= h.1) => cut = held.take().map(|h| h.0),
        None => {}
    }
    let mut a = app.air.lock().unwrap();
    a.signal = signal;
    // Revenu entre-temps sur celle qui y est : rien à changer.
    if let Some((cam, why, hand)) = cut.filter(|c| c.2 || c.0 != a.cam) {
        let who: Vec<String> = s.people.iter().filter(|p| p.cam == cam).map(|p| p.id.clone()).collect();
        (a.cam, a.since, a.why) = (cam.clone(), now, why.clone());
        a.log.push_front(Entry { at: now, cam, why, hand });
        a.log.truncate(LOG);
        if let [p] = &who[..] {
            dress::shown(app, p);
        }
    }
    a.next = d.next(now, set).map(|c| (c.cam, c.why));
    a.speaker = d.speaker.and_then(|i| mics.get(i)?.who.first().cloned());
    let on: HashSet<String> =
        mics.iter().zip(speaking).filter(|(_, s)| **s).flat_map(|(m, _)| m.who.iter().cloned()).collect();
    for p in &s.people {
        let l = a.talk.entry(p.id.clone()).or_default();
        let open = l.back().is_some_and(|x| x.1 == 0);
        match (on.contains(&p.id), open) {
            (true, false) => l.push_back((now, 0)),
            (false, true) => l.back_mut().unwrap().1 = now,
            _ => {}
        }
        while l.front().is_some_and(|x| x.1 != 0 && x.1 < now - TRACE) {
            l.pop_front();
        }
    }
    a.talk.retain(|id, _| s.people.iter().any(|p| p.id == *id));
    a.voices = on;
    let cam = a.cam.clone();
    drop(a);
    app.steer(&cam, took.is_some());
    insert::mics(app);
    takes::shot(app, &cam, now);
    guide::tick(app, s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Input, Person};

    #[test]
    fn the_set_as_the_director_sees_it() {
        let p = |id: &str, name: &str, cam: &str, mic: &str| Person {
            id: id.into(),
            name: name.into(),
            cam: cam.into(),
            mic: mic.into(),
            ..Person::default()
        };
        let s = Show {
            people: vec![
                p("a", "Ann Lee", "2", "m1"),
                p("b", "Bob", "3", "m2"),
                p("c", "Cy", "3", "m2"),
                p("d", "Di", "", ""),
            ],
            off: vec!["4".into()],
            ..Show::default()
        };
        let inputs =
            ["1", "2", "3", "4", "m1"].map(|i| Input { id: i.into(), name: format!("Cam {i}"), ..Input::default() });
        let c = Config { inputs: inputs.to_vec(), ..Config::default() };
        let m = mics(&s);
        let cam = |i: &str| crate::hub::Camera { id: i.into(), ..Default::default() };
        let st = Studio { cameras: ["1", "2", "3", "4"].map(cam).into(), ..Studio::home() };
        let x = set(&c, &st, &s, &m, &["1".to_string(), "2".into()].into(), |id| id != "m1");
        // Deux personnes dans le même micro : une seule voix.
        assert_eq!(x.people.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["Ann", "Bob et Cy"]);
        let l: Vec<_> = x.shots.iter().map(|s| (s.cam.as_str(), s.who.clone(), s.wide, s.ok)).collect();
        assert_eq!(l, [("1", vec![], true, true), ("2", vec![0], false, true), ("3", vec![1], false, false)]);
    }
}
