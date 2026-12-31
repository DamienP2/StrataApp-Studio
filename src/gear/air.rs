//! Une voie de Strata Air, player ou recorder du studio : la même tenue qu'un appareil ([`super::Desk`]). Les ordres
//! partent au nom de la dernière personne qui a appuyé ; où elle en est se lit sans personne.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use super::{Desk, Order};
use crate::{core::enc, core::No, hub::Recorder, App};

const READ: Duration = Duration::from_secs(2);

/// L'état de cette voie.
pub fn channel(app: &App, id: &str) -> Result<Value, String> {
    let v = app.core.read("air", "/api/state").map_err(|e| match e {
        No(404, _) => "Strata Air n’est pas installé".into(),
        _ => "Strata Air ne répond pas".to_string(),
    })?;
    let l = v["channels"].as_array();
    l.and_then(|l| l.iter().find(|c| c["id"] == id)).cloned().ok_or_else(|| format!("Air n’a pas de voie {id}"))
}

/// Ce qu'on en dit : d'un player, ce qu'il a de prêt ; d'un recorder, ce qu'il reçoit. Err : elle ne peut pas servir.
pub fn said(c: &Value, records: bool) -> Result<String, String> {
    let id = c["id"].as_str().unwrap_or_default();
    match (c["kind"].as_str(), records) {
        (Some("player"), true) => return Err(format!("La voie {id} est un player")),
        (Some("recorder"), false) => return Err(format!("La voie {id} est un recorder")),
        _ => {}
    }
    if records {
        if c["source"].as_str().is_none_or(str::is_empty) {
            return Err(format!("La voie {id} ne reçoit rien"));
        }
        return Ok(format!("Voie {id}, source reçue"));
    }
    let n = c["playlist"].as_array().map_or(0, Vec::len);
    Ok(match n {
        0 => format!("Voie {id}, playlist vide"),
        1 => format!("Voie {id}, 1 clip"),
        n => format!("Voie {id}, {n} clips"),
    })
}

fn act(app: &App, ch: &str, body: Value) -> Result<(), String> {
    let hand = app.hand.lock().unwrap().clone();
    if hand.user.is_empty() {
        return Err("Air : personne n’a encore commandé le studio".into());
    }
    let r = app.core.ask("air", "POST", &format!("/api/channels/{}/cmd", enc(ch)), Some(&body), Some(&hand));
    r.map(|_| ()).map_err(|e| format!("Air : {}", if e.0 == 403 { "pas permis" } else { &e.1 }))
}

/// Le nom du clip, et son profil, avant d'enregistrer ; sans le droit de les régler, la voie garde les siens.
fn name(app: &App, r: &Recorder, name: &str) {
    let hand = app.hand.lock().unwrap().clone();
    let path = format!("/api/channels/{}", enc(&r.channel));
    let put = |b: Value| {
        if let Err(e) = app.core.ask("air", "PUT", &path, Some(&b), Some(&hand)) {
            tracing::warn!("WARN {}: {}", r.name, e.1);
        }
    };
    put(json!({ "name": name }));
    if !r.profile.is_empty() {
        put(json!({ "codecs": [r.profile] }));
    }
}

pub fn run(app: &App, r: &Recorder, desk: &Desk, stay: &dyn Fn() -> bool) -> Result<(), String> {
    let records = app.studio().recorders.iter().any(|x| x.id == r.id);
    let mut asked = Instant::now() - READ;
    while stay() {
        if asked.elapsed() >= READ {
            asked = Instant::now();
            let c = channel(app, &r.channel)?;
            let (ok, detail, error) = match said(&c, records) {
                Ok(t) => (true, t, String::new()),
                Err(e) => (false, String::new(), e),
            };
            desk.note(|s| {
                (s.online, s.detail, s.error) = (ok, detail, error);
                s.recording = records.then(|| !c["rec"]["clip"].is_null());
            });
        }
        while let Some(o) = desk.next() {
            let done = match o {
                Order::Record { name: n, .. } => {
                    name(app, r, &n);
                    act(app, &r.channel, json!({ "cmd": "rec" }))
                }
                Order::Stop if records => act(app, &r.channel, json!({ "cmd": "recStop" })),
                Order::Stop | Order::Halt => act(app, &r.channel, json!({ "cmd": "stop" })),
                Order::Cue => act(app, &r.channel, json!({ "cmd": "load", "index": 0 })),
                _ => Ok(()),
            };
            if let Err(e) = done {
                app.tell(&format!("{} : {e}", r.name));
            }
            asked = Instant::now() - READ + Duration::from_millis(200);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

/// La voie d'Air peut-elle servir ? Pour les essais.
pub fn check(app: &Arc<App>, ch: &str, records: bool) -> Result<String, String> {
    if ch.is_empty() {
        return Err("Voie à choisir".into());
    }
    said(&channel(app, ch)?, records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_a_channel() {
        let p = json!({ "id": "B", "kind": "player", "playlist": [1, 2] });
        assert_eq!(said(&p, false).unwrap(), "Voie B, 2 clips");
        assert!(said(&p, true).is_err());
        let r = json!({ "id": "E", "kind": "recorder", "source": "" });
        assert_eq!(said(&r, true).unwrap_err(), "La voie E ne reçoit rien");
        assert_eq!(
            said(&json!({ "id": "E", "kind": "recorder", "source": "sdi/1" }), true).unwrap(),
            "Voie E, source reçue"
        );
    }
}
