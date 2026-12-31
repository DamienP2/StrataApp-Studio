//! Les boutons « Tester » et « Essayer » des réglages d'un studio, dans le Core (`POST /strata/studios/test`). Les réglages
//! viennent de la page, même pas encore enregistrés ; les mots de passe y sont remis par le Core.
use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    brain,
    gear::{self, panel, Desk, Order},
    hub::Recorder,
    now_ms, power,
    rig::{Ai, Camera, Net, Player},
    sony, App,
};

#[derive(Deserialize)]
pub struct Ask {
    pub studio: String,
    pub what: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub with: Value,
}

type Said = Result<String, String>;

fn read<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|_| "these settings are not readable".into())
}

/// Attend qu'une liaison neuve réponde, six secondes au plus : ce qu'il est, sinon pourquoi pas.
fn join(run: impl FnOnce(&Desk, &dyn Fn() -> bool) -> Result<(), String> + Send) -> Result<gear::Seen, String> {
    let desk = Desk::default();
    let from = Instant::now();
    let stay = || {
        let s = desk.seen();
        from.elapsed() < Duration::from_secs(6)
            && !(s.online && (s.left.is_some() || !s.error.is_empty() || from.elapsed() > Duration::from_millis(1500)))
    };
    let r = run(&desk, &stay);
    let s = desk.seen();
    match (s.online, r) {
        (true, _) => Ok(s),
        (_, Err(e)) => Err(e),
        _ => Err("Ne répond pas".into()),
    }
}

fn ms(t: Instant) -> u128 {
    t.elapsed().as_millis()
}

/// Un appareil déjà réglé ainsi a sa liaison : elle dit où il en est, sans en ouvrir une autre.
fn known(app: &App, r: &Recorder) -> Option<Said> {
    let own = app.studio().decks();
    own.iter().find(|x| {
        x.id == r.id && (&x.kind, &x.address, &x.user, &x.password) == (&r.kind, &r.address, &r.user, &r.password)
    })?;
    let s = app.recorders.lock().unwrap().get(&r.id)?.seen();
    Some(deck_said(&s))
}

fn deck_said(s: &gear::Seen) -> Said {
    if !s.online || !s.error.is_empty() {
        return Err(if s.error.is_empty() { "Ne répond pas".into() } else { s.error.clone() });
    }
    let left = s.left.map(|l| format!(", {} de place", power::long(l))).unwrap_or_default();
    Ok(format!("{}{left}", s.detail))
}

fn deck(app: &Arc<App>, r: &Recorder, records: bool) -> Said {
    if r.kind == "air" {
        return gear::air::check(app, &r.channel, records);
    }
    if r.kind == "mixer" {
        let s = app.desk.seen();
        return if s.online { Ok(s.detail) } else { Err("Le mélangeur ne répond pas".into()) };
    }
    if r.address.is_empty() {
        return Err("Adresse à donner".into());
    }
    if let Some(s) = known(app, r) {
        return s;
    }
    let s =
        join(
            |d, stay| {
                if r.kind == "vmix" {
                    gear::vmix::run(&r.address, d, stay)
                } else {
                    gear::hyperdeck::run(r, d, stay)
                }
            },
        )?;
    deck_said(&s)
}

fn camera(app: &App, c: &Camera) -> Said {
    if c.address.is_empty() {
        return Err("Adresse à donner".into());
    }
    // Celle qui est enregistrée : son VISCA répond, ou non.
    let same = |x: &&Camera| x.id == c.id && x.visca() == c.visca() && (&x.user, &x.password) == (&c.user, &c.password);
    if app.studio().cameras.iter().any(|x| same(&x)) {
        let v = app.heads.said(&c.id, &app.accounts);
        return if v["online"] == true {
            Ok(v["detail"].as_str().unwrap_or("Sony").into())
        } else {
            Err(v["error"].as_str().unwrap_or("Ne répond pas").into())
        };
    }
    // VISCA n'a qu'un port sur ce serveur : avant d'enregistrer, sa page répond pour elle.
    let t = Instant::now();
    sony::hello(c)?;
    Ok(format!("Sa page répond en {} ms ; enregistrez pour essayer VISCA", ms(t)))
}

fn mixer(app: &App, v: &Value) -> Said {
    let m: crate::hub::Mixer = read(v)?;
    if m.kind.is_empty() || m.address.is_empty() {
        return Err("Adresse à donner".into());
    }
    let own = app.studio().mixer.clone();
    if (&own.kind, &own.address) == (&m.kind, &m.address) {
        let s = app.desk.seen();
        return if s.online {
            Ok(s.detail)
        } else {
            Err(if s.error.is_empty() { "Ne répond pas".into() } else { s.error })
        };
    }
    let t = Instant::now();
    let s = join(|d, stay| {
        if m.kind == "atem" {
            gear::atem::run(&m.address, d, stay)
        } else {
            gear::vmix::run(&m.address, d, stay)
        }
    })?;
    Ok(format!("{}, {} ms", s.detail, ms(t).min(1500)))
}

/// Un geste sur le plateau : jamais pendant un tournage.
fn calm(app: &App) -> Result<(), String> {
    if app.rolling() || app.starting.load(Ordering::SeqCst) || app.guide.lock().unwrap().count.is_some() {
        return Err("not while it is running".into());
    }
    Ok(())
}

fn desk_of(app: &App, id: &str) -> Result<Arc<Desk>, String> {
    let d = app.recorders.lock().unwrap().get(id).cloned();
    d.filter(|d| d.online()).ok_or_else(|| "this player does not answer".into())
}

pub fn run(app: &Arc<App>, b: &Ask) -> Said {
    match b.what.as_str() {
        "camera" => camera(app, &Camera { id: b.id.clone(), ..read(&b.with)? }),
        "recorder" => deck(app, &Recorder { id: b.id.clone(), ..read(&b.with)? }, true),
        "player" => deck(app, &Player { id: b.id.clone(), ..read(&b.with)? }.deck(), false),
        "mixer" => mixer(app, &b.with),
        "deck" => {
            let d = app.decks.lock().unwrap().get(&b.id).map(|d| d.said());
            let v = d.ok_or("Enregistrez d’abord ce Stream Deck")?;
            if v["online"] == true {
                Ok(v["detail"].as_str().unwrap_or("Il répond").into())
            } else {
                Err(v["error"].as_str().unwrap_or("Ne répond pas").into())
            }
        }
        "screen" | "screen-on" | "screen-off" | "screen-input" => {
            let n: Net = read(&b.with)?;
            let what = match b.what.as_str() {
                "screen" => panel::Do::Ask,
                "screen-input" => panel::Do::Input,
                w => panel::Do::Power(w == "screen-on"),
            };
            if what != panel::Do::Ask {
                calm(app)?;
            }
            panel::tell(&n, what).map(|s| s.said())
        }
        "graphics" => graphics(app, &b.id),
        "ai" => brain::test(app, &read::<Ai>(&b.with)?),
        "mcp" => brain::connector(app, &b.id),
        "walls" => {
            calm(app)?;
            if app.studio().set.screens.is_empty() {
                return Err("Ce studio n’a pas d’écran de plateau".into());
            }
            app.walls.name();
            Ok("Chaque écran dit son nom pendant 8 s".into())
        }
        "beep" => {
            if app.out.video.lock().unwrap().is_none() {
                return Err("Aucune caméra n’a d’image : le studio ne fait pas encore de son".into());
            }
            app.beep.store(now_ms(), Ordering::Relaxed);
            Ok("Une note est partie dans l’oreillette".into())
        }
        "cut" => cut(app, &b.id),
        "back" => {
            if let Some(n) = app.tried.lock().unwrap().take() {
                calm(app)?;
                app.desk.order(Order::Cut(n));
            }
            Ok(String::new())
        }
        "play" => {
            calm(app)?;
            desk_of(app, &b.id)?.order(Order::Cue);
            Ok("Premier clip prêt".into())
        }
        "stop" => {
            calm(app)?;
            desk_of(app, &b.id)?.order(Order::Halt);
            Ok("Arrêté".into())
        }
        "on" => power::on(app).map(|_| "Le studio s’allume".into()),
        "off" => power::off(app).map(|_| "Le studio s’éteint".into()),
        _ => Err("this trial does not exist".into()),
    }
}

/// Le mélangeur montre cette entrée, pour savoir ce qui y est branché ; ce qu'il montrait avant reviendra.
fn cut(app: &App, id: &str) -> Said {
    calm(app)?;
    let n: u32 = id.parse().map_err(|_| "no such input".to_string())?;
    let s = app.desk.seen();
    if !s.online {
        return Err("Le mélangeur ne répond pas".into());
    }
    if let Some(p) = s.program {
        app.tried.lock().unwrap().get_or_insert(p);
    }
    app.desk.order(Order::Cut(n));
    Ok(String::new())
}

/// Ce que Graphics a de prêt sur ce canal.
fn graphics(app: &App, id: &str) -> Said {
    let l = app.core.read("graphics", "/api/channels").map_err(|_| "Strata Graphics ne répond pas".to_string())?;
    let c = l.as_array().and_then(|l| l.iter().find(|c| c["id"] == id)).cloned().ok_or("Graphics n’a pas ce canal")?;
    let p = c["projectId"].as_str().or(c["project_id"].as_str()).ok_or("Aucun projet chargé sur ce canal")?;
    let p = app.core.read("graphics", &format!("/api/projects/{}", crate::core::enc(p)));
    let p = p.map_err(|_| "Ce projet ne s’ouvre pas".to_string())?;
    Ok(format!("Projet « {} » chargé", p["name"].as_str().unwrap_or_default()))
}

/// La réponse, pour la page : ce qui ne va pas est aussi une réponse.
pub fn view(r: Said) -> Value {
    match r {
        Ok(t) => json!({ "ok": true, "text": t }),
        Err(t) => {
            let said = match t.as_str() {
                "not while it is running" => "Impossible pendant un tournage",
                "this player does not answer" => "Ne répond pas",
                "the server does not answer" => "Le Core ne répond pas",
                "these settings are not readable" | "this trial does not exist" => "Studio ne connaît pas cet essai",
                t => t,
            };
            json!({ "ok": false, "text": said })
        }
    }
}
