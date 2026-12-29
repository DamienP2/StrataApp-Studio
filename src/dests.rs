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

use crate::{hub, model::Show, walls, App, Nudge};

/// Ses canaux et leurs noms. `screen` : l'écran de contrôle, quand il est branché sur une sortie du serveur ;
/// `set-<id>` : un écran du plateau.
pub fn channels(s: &hub::Studio) -> Vec<(String, String)> {
    let l = [("pgm", "PGM"), ("clean", "CLEAN"), ("screen", "Écran de contrôle")];
    let mut l: Vec<_> = l.map(|(a, b)| (a.to_string(), b.to_string())).to_vec();
    l.extend(s.set.screens.iter().map(|x| (walls::channel(&x.id), format!("Écran · {}", x.name))));
    l
}

/// Ses retours, du son seul : l'oreillette du plateau (le programme, les vidéos, les invités, sans les micros du
/// plateau) et, par invité à distance, tout sauf lui.
pub fn returns(app: &App) -> Vec<(String, String, Option<u8>)> {
    let c = app.config();
    let mut n: Vec<u8> = c.inputs.iter().filter_map(crate::calls::canal).collect();
    n.sort_unstable();
    n.dedup();
    let mut l = vec![("oreillette".to_string(), "Oreillette".to_string(), None)];
    l.extend(n.into_iter().map(|n| (format!("retour-{n}"), format!("Call {n} N-1"), Some(n))));
    l
}

/// Le canal de ce studio que prend cette sortie.
fn channel(l: &[String], s: &hub::Studio, d: &Value) -> Option<String> {
    l.iter().find(|c| d["channel"] == hub::channel(&s.id, c)).cloned()
}

fn all(app: &App) -> Vec<String> {
    channels(&app.studio()).into_iter().map(|c| c.0).chain(returns(app).into_iter().map(|c| c.0)).collect()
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
    let (l, own) = (app.dests.listed.lock().unwrap(), all(app));
    // Le Core l'allume quand Studio la lance et l'éteint quand il la rend : éteinte, elle est prête.
    let st = app.studio();
    let ours = |d: &&Value| cast(d) && channel(&own, &st, d).is_some();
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
fn wanted(own: &[String], studio: &hub::Studio, listed: &[Value], send: Option<&[String]>) -> BTreeMap<String, String> {
    let of = |d: &Value| {
        let id = d["id"].as_str()?;
        let c = channel(own, studio, d)?;
        let on = !cast(d) || send.is_some_and(|l| l.iter().any(|x| x == id));
        on.then(|| (id.to_string(), hub::flow(&studio.id, &c)))
    };
    listed.iter().filter_map(of).collect()
}

/// Ce que la page montre de chacune.
pub fn view(app: &App) -> Vec<Value> {
    let l = app.dests.listed.lock().unwrap();
    let (st, own) = (app.studio(), all(app));
    l.iter()
        .filter_map(|d| Some((channel(&own, &st, d)?, d)))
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
    let st = app.studio();
    let own = all(app);
    let want = wanted(&own, &st, &listed, send.as_deref());
    let ours: Vec<String> = own.iter().map(|c| app.flow(c)).collect();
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
        let home = hub::Studio::home();
        let own = |s: &hub::Studio| channels(s).into_iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(wanted(&own(&home), &home, &l, None), [sdi.clone()].into());
        assert_eq!(wanted(&own(&home), &home, &l, Some(&[])), [sdi.clone()].into());
        assert_eq!(
            wanted(&own(&home), &home, &l, Some(&["yt".into()])),
            [sdi, ("yt".into(), "studio/clean".into())].into()
        );
        // Un autre studio ne prend que les siennes.
        let mut s = hub::Studio { id: "s-1".into(), ..home };
        s.set.screens.push(crate::rig::Screen { id: "e1".into(), ..Default::default() });
        let l = [
            l[0].clone(),
            json!({ "id": "ndi:1", "channel": "s-1.screen", "kind": "ndi" }),
            json!({ "id": "ndi:2", "channel": "s-1.set-e1", "kind": "ndi" }),
        ];
        let of = |a: &str, b: &str| (a.to_string(), format!("studio/s-1.{b}"));
        assert_eq!(wanted(&own(&s), &s, &l, None), [of("ndi:1", "screen"), of("ndi:2", "set-e1")].into());
    }
}
