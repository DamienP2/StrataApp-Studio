//! Allumer et éteindre un studio : chaque appareil fait ce que dit le Core (Réglages › Strata Studio › Allumage et
//! fin), et une liste dit où il en est. Au repos, Studio ne commande rien : une équipe peut se servir du plateau.
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    gear::{panel, Order},
    insert,
    model::Show,
    now_ms,
    rig::Camera,
    sony, takes, App,
};

/// Le temps laissé à un appareil avant de le signaler ; une caméra en veille est plus longue.
const WAIT: i64 = 10_000;
const WAIT_CAMERAS: i64 = 75_000;
/// Ce que l'extinction reste affichée.
const FAREWELL: i64 = 9000;
/// L'extinction automatique s'annonce.
const NOTICE: i64 = 120_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Off,
    Starting,
    On,
    Ending,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// `wait`, `ok`, `warn`.
    pub state: &'static str,
    pub text: String,
}

#[derive(Default)]
struct State {
    mode: Mode,
    at: i64,
    rows: Vec<Row>,
}

#[derive(Default)]
pub struct Power(Mutex<State>);

type Said = Result<String, String>;

/// 3 h 12, 48 min.
pub fn long(s: i64) -> String {
    if s >= 3600 {
        format!("{} h {:02}", s / 3600, s / 60 % 60)
    } else {
        format!("{} min", s / 60)
    }
}

fn many(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n > 1 { "s" } else { "" })
}

impl App {
    pub fn lit(&self) -> bool {
        self.config().lit > 0
    }

    fn set_lit(&self, on: bool) {
        let at = if on { now_ms() } else { 0 };
        let _ = self.change(|c| {
            c.lit = at;
            Ok(())
        });
    }

    /// Un geste de quelqu'un : le studio sert.
    pub fn touch(&self) {
        self.active.store(now_ms(), Ordering::Relaxed);
    }
}

/// Les caméras qui n'ont pas d'image, ou pas de réponse.
fn cameras(app: &App) -> Said {
    let st = app.studio();
    let c = app.config();
    let signal = app.air.lock().unwrap().signal.clone();
    let linked = |x: &Camera| c.input(&x.id).is_some_and(|i| !i.source.is_empty());
    for x in &st.cameras {
        if x.kind == "ptz" && !x.address.is_empty() {
            if app.accounts.refused(&x.id) {
                return Err(format!("{} : mot de passe refusé", x.name));
            }
            if !app.heads.online(&x.id) {
                return Err(format!("{} ne répond pas", x.name));
            }
            if app.heads.awake(&x.id) == Some(false) {
                return Err(format!("{} s’allume", x.name));
            }
        }
        if linked(x) && !signal.contains(&x.id) {
            return Err(format!("{} n’a pas d’image", x.name));
        }
    }
    Ok(format!("{} en place, image reçue", st.cameras.len()))
}

fn mics(app: &App, s: &Show) -> Said {
    let l = s.people.iter().filter(|p| !p.mic.is_empty() && !p.remote);
    let mut n = 0;
    for p in l {
        if app.feeds.get(&p.mic).is_none_or(|f| f.source.audio.is_empty()) {
            return Err(format!("Rien dans le micro de {}", p.first()));
        }
        n += 1;
    }
    Ok(many(n, "ouvert"))
}

fn space(app: &App, s: Option<&Show>) -> Said {
    if *app.full.lock().unwrap() {
        return Err("Le disque est plein".into());
    }
    let bits = s.map_or(0.0, |s| takes::rate(app, s));
    let Some(b) = takes::free(&app.takes.dir).filter(|_| bits > 0.0) else { return Ok("Prêt".into()) };
    let left = (b as f64 * 8.0 / bits) as i64;
    if left < 3600 {
        return Err(format!("Plus que {}", long(left)));
    }
    Ok(format!("{} h de place", left / 3600))
}

/// Un écran commandé par le réseau qui ne s'est pas allumé.
fn panel_fault(app: &App, which: impl Fn(&str) -> bool) -> Option<String> {
    let l = panel::list(app);
    let said = app.panels.lock().unwrap();
    l.iter().filter(|x| which(&x.0)).find_map(|(id, name, _)| match said.get(id)? {
        Err(e) => Some(format!("{name} : {e}")),
        Ok(s) if s.on == Some(false) => Some(format!("{name} s’allume")),
        _ => None,
    })
}

/// Où en est cet appareil à l'allumage ; None : il n'y est pas.
fn check(app: &App, id: &str) -> Option<Said> {
    let (st, c) = (app.studio(), app.config());
    let show = c.current();
    let on = &st.power.on;
    Some(match id {
        "lights" => {
            (!st.lights.kind.is_empty() && !on.lights.is_empty()).then_some(())?;
            let scene = app.scene.lock().unwrap().clone();
            let name = st.lights.scenes.iter().find(|s| s.id == scene).map(|s| format!("Ambiance {}", s.name));
            if *app.lamps.lock().unwrap() == Some(false) {
                return Some(Err("Ne répondent pas".into()));
            }
            app.dark.lock().unwrap().clone().map_or(Ok(name.unwrap_or("Prêtes".into())), Err)
        }
        "cameras" => {
            (!st.cameras.is_empty()).then_some(())?;
            cameras(app)
        }
        "mixer" => {
            st.mixer.on().then_some(())?;
            let s = app.desk.seen();
            if s.online {
                Ok(if on.mixer.is_empty() { s.detail } else { "Configuration chargée".into() })
            } else {
                Err(if s.error.is_empty() { "Ne répond pas".into() } else { s.error })
            }
        }
        "mics" => mics(app, show.filter(|s| s.people.iter().any(|p| !p.mic.is_empty() && !p.remote))?),
        "walls" => {
            let l = &st.set.screens;
            (!l.is_empty()).then_some(())?;
            if !on.walls.is_empty() {
                if let Some(e) = panel_fault(app, |id| id != "back") {
                    return Some(Err(e));
                }
            }
            match l.iter().find(|s| !app.walls.writes(&s.id)) {
                Some(s) => Err(format!("{} attend une image", s.name)),
                None => Ok(l.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")),
            }
        }
        "store" => space(app, show),
        "screen" => {
            let web = now_ms() - app.watched.load(Ordering::Relaxed) < 5000;
            if !on.screen.is_empty() {
                if let Some(e) = panel_fault(app, |id| id == "back") {
                    return Some(Err(e));
                }
            }
            let ever = st.screen == "output" || app.watched.load(Ordering::Relaxed) > 0;
            (!on.screen.is_empty() && ever).then_some(())?;
            if web || st.screen == "output" {
                Ok("Allumé".into())
            } else {
                Err("Sa page n’est plus ouverte".into())
            }
        }
        r => {
            let records = st.recorders.iter().any(|x| x.id == r);
            let wanted = if records { &on.recorders } else { &on.players };
            let decks = st.decks();
            let r = decks.iter().find(|x| x.id == r && !wanted.is_empty())?;
            let s = app.recorders.lock().unwrap().get(&r.id).map(|d| d.seen()).unwrap_or_default();
            if r.kind != "hyperdeck" || !records {
                return Some(match (s.online, s.error.is_empty()) {
                    (true, true) => Ok(s.detail),
                    (_, true) => Err("Ne répond pas".into()),
                    _ => Err(s.error),
                });
            }
            match (s.online, s.left) {
                (true, Some(l)) if l > 60 => Ok(format!("{} de place", long(l))),
                (true, Some(_)) => Err("Plus de place".into()),
                (true, None) if s.error.is_empty() => Err("Pas de disque".into()),
                _ if s.error.is_empty() => Err("Ne répond pas".into()),
                _ => Err(s.error),
            }
        }
    })
}

/// Les appareils du studio, dans l'ordre de la liste.
fn list(app: &App) -> Vec<(String, String)> {
    let st = app.studio();
    let mixer = if st.mixer.kind == "vmix" { "Mélangeur vMix" } else { "Mélangeur ATEM" };
    let mut l: Vec<(String, String)> = [
        ("lights", "Lumières"),
        ("cameras", "Caméras"),
        ("mixer", mixer),
        ("mics", "Micros"),
        ("walls", "Écrans du plateau"),
        ("store", "Espace disque"),
    ]
    .map(|(a, b): (&str, &str)| (a.into(), b.into()))
    .to_vec();
    l.extend(st.recorders.iter().map(|r| (r.id.clone(), r.name.clone())));
    l.extend(st.players.iter().map(|p| (p.id.clone(), p.name.clone())));
    l.push(("screen".into(), "Écran de contrôle".into()));
    l
}

/// Allume (ou met en veille) une caméra motorisée : par VISCA, et par sa page si elle a un compte.
fn wake_camera(app: &App, c: &Camera, on: bool) {
    app.heads.power(&c.id, on);
    if !c.user.is_empty() {
        let c = c.clone();
        std::thread::spawn(move || sony::power(&c, on));
    }
}

/// L'ambiance choisie : celle de l'émission, ou une autre ; ce qui ne va pas se lit dans la liste.
pub fn ambiance(app: &App, how: &str) {
    let st = app.studio();
    let c = app.config();
    let own = c.current().map(|s| s.lights.clone()).unwrap_or_default();
    let first = || st.lights.scenes.first().map(|s| s.id.clone()).unwrap_or_default();
    let id = match how {
        "show" if !own.is_empty() => own,
        "show" => first(),
        "off" => String::new(),
        id => id.into(),
    };
    *app.dark.lock().unwrap() = app.light(&id).err();
}

/// Ce qu'il fait à l'allumage.
fn start(app: &Arc<App>, id: &str) {
    let st = app.studio();
    let on = &st.power.on;
    match id {
        "lights" if !st.lights.kind.is_empty() && !on.lights.is_empty() => ambiance(app, &on.lights),
        "cameras" if on.cameras == "on" => {
            st.cameras.iter().filter(|c| c.kind == "ptz").for_each(|c| wake_camera(app, c, true));
        }
        "mixer" if !on.mixer.is_empty() => app.desk.order(Order::Setup(on.mixer.clone())),
        "mics" if on.mics == "open" => insert::sound(app, true),
        "walls" if on.walls == "on" => panel::power(app, true, |id| id != "back"),
        "screen" if on.screen == "on" => panel::power(app, true, |id| id == "back"),
        id if on.players == "cue" && st.players.iter().any(|p| p.id == id) => {
            if let Some(d) = app.recorders.lock().unwrap().get(id) {
                d.order(Order::Cue);
            }
        }
        _ => {}
    }
}

/// Allume le studio.
pub fn on(app: &Arc<App>) -> Result<(), String> {
    let mut s = app.power.0.lock().unwrap();
    if app.lit() || s.mode == Mode::Starting {
        return Ok(());
    }
    app.touch();
    let l = list(app);
    *s = State { mode: Mode::Starting, at: now_ms(), rows: vec![] };
    drop(s);
    l.iter().for_each(|(id, _)| start(app, id));
    tracing::info!("the studio is being turned on");
    Ok(())
}

/// Réessaie ce qui n'a pas marché.
pub fn again(app: &Arc<App>) {
    let l: Vec<String> = {
        let mut s = app.power.0.lock().unwrap();
        s.at = now_ms();
        s.rows.iter_mut().filter(|r| r.state == "warn").for_each(|r| r.state = "wait");
        s.rows.iter().filter(|r| r.state == "wait").map(|r| r.id.clone()).collect()
    };
    l.iter().for_each(|id| start(app, id));
}

/// Allumé : tel qu'il est, avec ou sans tous ses appareils.
pub fn ready(app: &App) {
    if !app.lit() {
        app.touch();
        app.set_lit(true);
    }
    app.power.0.lock().unwrap().mode = Mode::On;
}

/// Éteint le studio : tout revient à son état de base.
pub fn off(app: &Arc<App>) -> Result<(), String> {
    if app.rolling() || app.guide.lock().unwrap().count.is_some() {
        return Err("not while it is running".into());
    }
    app.insert.stop();
    app.walls.clear();
    app.insert.hide();
    app.guide.lock().unwrap().who.clear();
    app.set_lit(false);
    let st = app.studio();
    let off = &st.power.off;
    let mut rows = vec![];
    let mut row = |id: &str, name: &str, text: &str| {
        rows.push(Row { id: id.into(), name: name.into(), state: "ok", text: text.into() })
    };
    if off.mics == "cut" && st.mixer.on() {
        insert::sound(app, false);
        row("mics", "Micros", "Coupés");
    }
    let ptz = || st.cameras.iter().filter(|c| c.kind == "ptz" && !c.address.is_empty());
    if ptz().next().is_some() && !off.cameras.is_empty() {
        for c in ptz() {
            if off.cameras == "standby" {
                wake_camera(app, c, false);
            } else {
                app.heads.home(&c.id);
            }
        }
        row("cameras", "Caméras", if off.cameras == "standby" { "En veille" } else { "Revenues à leur place" });
    }
    if st.mixer.on() && !off.mixer.is_empty() {
        app.desk.order(Order::Setup(off.mixer.clone()));
        row("mixer", "Mélangeur", "Configuration de base");
    }
    if off.recorders == "stop" || off.recorders == "copy" {
        let l = app.recorders.lock().unwrap();
        st.recorders.iter().filter_map(|r| l.get(&r.id)).for_each(|d| d.order(Order::Stop));
    }
    if off.players == "stop" && !st.players.is_empty() {
        let l = app.recorders.lock().unwrap();
        st.players.iter().filter_map(|p| l.get(&p.id)).for_each(|d| d.order(Order::Halt));
        row("players", "Players", "Arrêtés");
    }
    if off.walls == "off" && panel::list(app).iter().any(|x| x.0 != "back") {
        panel::power(app, false, |id| id != "back");
        row("walls", "Écrans du plateau", "Éteints");
    }
    if off.screen == "off" {
        panel::power(app, false, |id| id == "back");
    }
    if !st.lights.kind.is_empty() && !off.lights.is_empty() {
        ambiance(app, &off.lights);
        let said = app.dark.lock().unwrap().clone();
        row("lights", "Lumières", said.as_deref().unwrap_or(if off.lights == "off" { "Éteintes" } else { "Au repos" }));
    }
    if off.screen == "off" && (st.screen == "output" || app.watched.load(Ordering::Relaxed) > 0) {
        row("screen", "Écran de contrôle", "Éteint");
    }
    *app.power.0.lock().unwrap() = State { mode: Mode::Ending, at: now_ms(), rows };
    tracing::info!("the studio is turned off");
    Ok(())
}

/// Un geste d'une page ou d'un Stream Deck.
pub fn act(app: &Arc<App>, what: &str) -> Result<(), String> {
    app.touch();
    match what {
        "on" => on(app)?,
        "again" => again(app),
        "skip" => ready(app),
        "off" => off(app)?,
        // Rester allumé : le geste suffit.
        _ => {}
    }
    Ok(())
}

/// L'instant où il s'éteint seul ; None : pas maintenant.
fn alone(app: &App) -> Option<i64> {
    let p = app.studio().power.clone();
    let c = app.config();
    if !p.auto || p.minutes == 0 || c.lit == 0 || app.rolling() {
        return None;
    }
    let (who, count, ended) = {
        let g = app.guide.lock().unwrap();
        (!g.who.is_empty(), g.count.is_some(), g.ended)
    };
    // Quelqu'un s'essaie et parle : on prépare.
    if count || app.dests.ahead.load(Ordering::SeqCst) || (who && !app.air.lock().unwrap().voices.is_empty()) {
        app.touch();
        return None;
    }
    let last = app.active.load(Ordering::Relaxed).max(ended).max(c.lit);
    Some(last + p.minutes as i64 * 60_000)
}

/// Le fil qui tient la liste à jour, et qui éteint.
pub fn watch(app: &Arc<App>) {
    if app.lit() {
        app.power.0.lock().unwrap().mode = Mode::On;
    }
    while !app.gone() {
        std::thread::sleep(Duration::from_millis(300));
        let (mode, at) = {
            let s = app.power.0.lock().unwrap();
            (s.mode, s.at)
        };
        let now = now_ms();
        match mode {
            Mode::Starting => {
                let one = |(id, name): (String, String)| {
                    // Le disque ne changera pas d'avis en attendant.
                    let most = match id.as_str() {
                        "cameras" => WAIT_CAMERAS,
                        "store" => 0,
                        _ => WAIT,
                    };
                    let (state, text) = match check(app, &id)? {
                        Ok(t) => ("ok", t),
                        Err(t) => (if now - at > most { "warn" } else { "wait" }, t),
                    };
                    Some(Row { id, name, state, text })
                };
                let rows: Vec<Row> = list(app).into_iter().filter_map(one).collect();
                // Le temps de lire la liste, même quand tout répond aussitôt.
                let done = rows.iter().all(|r| r.state == "ok") && now - at > 2500;
                app.power.0.lock().unwrap().rows = rows;
                let p = &app.studio().power;
                if done {
                    ready(app);
                } else if p.auto
                    && p.minutes > 0
                    && now - at.max(app.active.load(Ordering::Relaxed)) > p.minutes as i64 * 60_000
                {
                    // Resté devant un appareil qui manque : personne n'est venu.
                    let _ = off(app);
                }
            }
            Mode::Ending if now - at > FAREWELL => app.power.0.lock().unwrap().mode = Mode::Off,
            Mode::On if alone(app).is_some_and(|t| now >= t) => {
                tracing::info!("nobody uses the studio any more");
                let _ = off(app);
            }
            _ => {}
        }
    }
}

/// Où en est chacun de ses appareils, maintenant.
pub fn devices(app: &App) -> Vec<Row> {
    let one = |(id, name): (String, String)| {
        let (state, text) = match check(app, &id)? {
            Ok(t) => ("ok", t),
            Err(t) => ("warn", t),
        };
        Some(Row { id, name, state, text })
    };
    list(app).into_iter().filter_map(one).collect()
}

pub fn view(app: &App) -> Value {
    let (mode, rows) = {
        let s = app.power.0.lock().unwrap();
        (s.mode, s.rows.clone())
    };
    let at = (mode == Mode::On).then(|| alone(app)).flatten().filter(|t| t - now_ms() < NOTICE);
    json!({ "mode": mode, "rows": rows, "offAt": at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_the_room_left() {
        assert_eq!((long(11_520).as_str(), long(2900).as_str()), ("3 h 12", "48 min"));
        assert_eq!((many(1, "ouvert").as_str(), many(4, "ouvert").as_str()), ("1 ouvert", "4 ouverts"));
    }
}
