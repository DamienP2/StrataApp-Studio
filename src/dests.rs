//! Les sorties du Core reliées au programme dans le Routage : l'image y part en permanence ; une sortie réseau (YouTube…)
//! seulement pendant un tournage, si l'émission la diffuse. Revu toutes les trois secondes.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};

use crate::{hub, model::Show, App, Nudge};

/// Ses canaux. `screen` : l'écran de retour, quand il est branché sur une sortie du serveur.
pub const CHANNELS: [(&str, &str); 3] =
    [("pgm", "Programme"), ("clean", "Sans habillage"), ("screen", "Écran de retour")];

/// Le canal de ce studio que prend cette sortie.
fn channel(studio: &str, d: &Value) -> Option<&'static str> {
    CHANNELS.iter().map(|c| c.0).find(|c| d["channel"] == hub::channel(studio, c))
}

#[derive(Default)]
pub struct Dests {
    started: Mutex<BTreeSet<String>>,
    pub listed: Mutex<Vec<Value>>,
    /// Le direct est ouvert sans tournage, sur l'image d'attente : pendant le décompte, et un peu après la fin.
    pub ahead: AtomicBool,
    pub wake: Nudge,
}

/// Ouvre ou ferme le direct autour du tournage. Le Core met quelques secondes à lancer une diffusion, et ce qui part a
/// un peu de retard : sans cela, le public perdrait le début et la fin.
pub fn ahead(app: &App, on: bool) {
    app.out.hold(on);
    app.dests.ahead.store(on, Ordering::SeqCst);
    app.dests.wake.ring();
}

/// Une sortie qui part sur internet ou le réseau : elle attend le tournage.
pub fn cast(d: &Value) -> bool {
    d["kind"] == "stream"
}

/// Où part le direct du journaliste : les sorties réseau choisies pour l'émission, sinon toutes celles qui sont reliées
/// au programme (leur id, leur nom).
pub fn casts(app: &App, s: &Show) -> Vec<(String, String)> {
    let l = app.dests.listed.lock().unwrap();
    // Le Core l'allume quand Studio la lance et l'éteint quand il la rend : éteinte, elle est prête.
    let ours = |d: &&Value| cast(d) && channel(&app.id, d).is_some();
    let all: Vec<(String, String)> = l
        .iter()
        .filter(ours)
        .filter_map(|d| Some((d["id"].as_str()?.to_string(), d["name"].as_str().unwrap_or("").to_string())))
        .collect();
    let some: Vec<_> = all.iter().filter(|d| s.send.contains(&d.0)).cloned().collect();
    if some.is_empty() {
        all
    } else {
        some
    }
}

/// Les sorties voulues : leur id dans le Core, le flux à leur donner.
fn wanted(studio: &str, listed: &[Value], send: Option<&[String]>) -> BTreeMap<String, String> {
    let of = |d: &Value| {
        let id = d["id"].as_str()?;
        let c = channel(studio, d)?;
        let on = !cast(d) || send.is_some_and(|l| l.iter().any(|x| x == id));
        on.then(|| (id.to_string(), hub::flow(studio, c)))
    };
    listed.iter().filter_map(of).collect()
}

/// Ce que la page montre de chacune.
pub fn view(app: &App) -> Vec<Value> {
    let l = app.dests.listed.lock().unwrap();
    l.iter()
        .filter_map(|d| Some((channel(&app.id, d)?, d)))
        .map(|(c, d)| {
            json!({ "id": d["id"], "name": d["name"], "channel": c, "kind": d["kind"], "cast": cast(d),
                "enabled": d["enabled"], "on": d["source"].as_str().is_some_and(|s| !s.is_empty()), "status": d["status"] })
        })
        .collect()
}

fn review(app: &App) {
    let listed = match app.core.destinations() {
        Ok(l) => l,
        Err(e) => return tracing::debug!("destinations of the Core: {e}"),
    };
    *app.dests.listed.lock().unwrap() = listed.clone();
    let c = app.config();
    let live = app.roll.lock().unwrap().as_ref().map(|r| r.live);
    let send: Option<Vec<String>> = match (c.current(), live) {
        (Some(s), Some(None)) => Some(s.send.clone()),
        (Some(s), l) if l == Some(Some(true)) || (l.is_none() && app.dests.ahead.load(Ordering::SeqCst)) => {
            Some(casts(app, s).into_iter().map(|d| d.0).collect())
        }
        _ => None,
    };
    let want = wanted(&app.id, &listed, send.as_deref());
    let ours = CHANNELS.map(|c| app.flow(c.0));
    for d in &listed {
        let (Some(id), src) = (d["id"].as_str(), d["source"].as_str().unwrap_or("")) else { continue };
        let mut started = app.dests.started.lock().unwrap();
        let r = match want.get(id) {
            Some(flow) if flow == src && started.contains(id) => continue,
            Some(flow) => app.core.start(id, flow).map(|()| {
                tracing::info!("{flow} sent to the output {id} of the Core");
                started.insert(id.to_string());
            }),
            None if !src.is_empty() && (started.contains(id) || ours.iter().any(|f| f == src)) => {
                app.core.stop(id).map(|()| {
                    tracing::info!("the output {id} of the Core given back");
                    started.remove(id);
                })
            }
            None => continue,
        };
        if let Err(e) = r {
            tracing::warn!("WARN output {id}: {e}");
        }
    }
}

pub fn run(app: &App) {
    while !app.gone() {
        review(app);
        app.dests.wake.wait(Duration::from_secs(3));
    }
}

/// Toutes rendues (Studio s'arrête).
pub fn give_back(app: &App) {
    for id in std::mem::take(&mut *app.dests.started.lock().unwrap()) {
        let _ = app.core.stop(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_output_waits_for_the_show() {
        let l = [
            json!({ "id": "sdi:1", "channel": "pgm", "kind": "sdi" }),
            json!({ "id": "yt", "channel": "clean", "kind": "stream" }),
            json!({ "id": "z", "channel": "gone", "kind": "sdi" }),
        ];
        let sdi = ("sdi:1".to_string(), "studio/pgm".to_string());
        assert_eq!(wanted(hub::HOME, &l, None), [sdi.clone()].into());
        assert_eq!(wanted(hub::HOME, &l, Some(&[])), [sdi.clone()].into());
        assert_eq!(wanted(hub::HOME, &l, Some(&["yt".into()])), [sdi, ("yt".into(), "studio/clean".into())].into());
        // Un autre studio ne prend que les siennes.
        let l = [l[0].clone(), json!({ "id": "ndi:1", "channel": "s-1.screen", "kind": "ndi" })];
        assert_eq!(wanted("s-1", &l, None), [("ndi:1".to_string(), "studio/s-1.screen".to_string())].into());
    }
}
