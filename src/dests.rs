//! Les sorties du Core reliées au programme dans le Routage : l'image y part en permanence ; une sortie réseau (YouTube…)
//! seulement pendant un tournage, si l'émission la diffuse. Revu toutes les trois secondes.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::Duration,
};

use serde_json::{json, Value};

use crate::{mix, App, Nudge};

pub const CHANNELS: [(&str, &str); 2] = [("pgm", "Programme"), ("clean", "Sans habillage")];

#[derive(Default)]
pub struct Dests {
    started: Mutex<BTreeSet<String>>,
    pub listed: Mutex<Vec<Value>>,
    pub wake: Nudge,
}

/// Une sortie qui part sur internet ou le réseau : elle attend le tournage.
pub fn cast(d: &Value) -> bool {
    d["kind"] == "stream"
}

/// Les sorties voulues : leur id dans le Core, le flux à leur donner.
fn wanted(listed: &[Value], send: Option<&[String]>) -> BTreeMap<String, String> {
    let of = |d: &Value| {
        let id = d["id"].as_str()?;
        let (c, _) = CHANNELS.iter().find(|c| d["channel"] == c.0)?;
        let on = !cast(d) || send.is_some_and(|l| l.iter().any(|x| x == id));
        on.then(|| (id.to_string(), mix::flow(c)))
    };
    listed.iter().filter_map(of).collect()
}

/// Ce que la page montre de chacune.
pub fn view(app: &App) -> Vec<Value> {
    let l = app.dests.listed.lock().unwrap();
    l.iter()
        .filter(|d| CHANNELS.iter().any(|c| d["channel"] == c.0))
        .map(|d| {
            json!({ "id": d["id"], "name": d["name"], "channel": d["channel"], "kind": d["kind"], "cast": cast(d),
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
    let send = c.current().filter(|_| app.rolling()).map(|s| s.send.as_slice());
    let want = wanted(&listed, send);
    let ours = format!("{}/", crate::core::app_id());
    for d in &listed {
        let (Some(id), src) = (d["id"].as_str(), d["source"].as_str().unwrap_or("")) else { continue };
        let mut started = app.dests.started.lock().unwrap();
        let r = match want.get(id) {
            Some(flow) if flow == src && started.contains(id) => continue,
            Some(flow) => app.core.start(id, flow).map(|()| {
                tracing::info!("{flow} sent to the output {id} of the Core");
                started.insert(id.to_string());
            }),
            None if !src.is_empty() && (started.contains(id) || src.starts_with(&ours)) => {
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
    loop {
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
        assert_eq!(wanted(&l, None), [sdi.clone()].into());
        assert_eq!(wanted(&l, Some(&[])), [sdi.clone()].into());
        assert_eq!(wanted(&l, Some(&["yt".into()])), [sdi, ("yt".into(), "studio/clean".into())].into());
    }
}
