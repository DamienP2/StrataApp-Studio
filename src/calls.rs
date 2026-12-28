//! Les invités à distance, sans ouvrir Call : qui attend, qui est sur un canal relié à ce studio ; les faire entrer
//! dans l'émission et les en faire sortir, au nom de la personne qui appuie.
use std::{sync::Arc, time::Duration};

use serde_json::{json, Value};

use crate::{
    core::{enc, Hand, No},
    hub::Hub,
    model::{Input, Person},
    new_id, App,
};

/// Un invité de Call ; `ch` : son canal (0 : il attend).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guest {
    pub id: String,
    pub name: String,
    pub show: String,
    pub cam: bool,
    pub mic: bool,
    pub snap: bool,
    pub ch: u8,
}

/// Le canal de Call que porte cette entrée.
pub fn canal(i: &Input) -> Option<u8> {
    i.source.strip_prefix("plugin/call/")?.split('/').next()?.parse().ok()
}

fn guests(v: &Value) -> Vec<Guest> {
    let one = |g: &Value, ch: u8| {
        let s = |k: &str| g[k].as_str().unwrap_or("").to_string();
        let on = |k: &str| g[k] != false;
        let snap = g["snap"] == true;
        (!s("id").is_empty()).then(|| Guest {
            id: s("id"),
            name: s("name"),
            show: s("show"),
            cam: on("cam"),
            mic: on("mic"),
            snap,
            ch,
        })
    };
    let l = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let on = l("channels");
    let on = on.iter().filter_map(|c| one(&c["guest"], c["n"].as_u64().unwrap_or(0) as u8)).filter(|g| g.ch > 0);
    on.chain(l("waiting").iter().filter_map(|g| one(g, 0))).collect()
}

/// Le fil qui suit Call.
pub fn run(hub: &Arc<Hub>) {
    loop {
        // Sans Call, ou sans canal relié : on ne demande presque rien.
        let linked = hub.apps().iter().any(|a| a.config().inputs.iter().any(|i| canal(i).is_some()));
        let l = linked.then(|| hub.shared.core.read("call", "/api/state")).and_then(Result::ok);
        let wait = if l.is_some() { 1200 } else { 5000 };
        *hub.shared.guests.write().unwrap() = l.as_ref().map(guests).unwrap_or_default();
        std::thread::sleep(Duration::from_millis(wait));
    }
}

/// Ce que montrent les pages : ceux qui attendent, et ceux de ce studio.
pub fn view(app: &App) -> Value {
    let c = app.config();
    let people = c.current().map(|s| s.people.as_slice()).unwrap_or_default();
    let ours: Vec<(u8, &str)> = c.inputs.iter().filter_map(|i| Some((canal(i)?, i.id.as_str()))).collect();
    let l = app.guests.read().unwrap();
    let one = |g: &Guest| {
        let input = ours.iter().find(|o| g.ch > 0 && o.0 == g.ch).map(|o| o.1);
        if g.ch > 0 && input.is_none() {
            return None;
        }
        let person = input.and_then(|i| people.iter().find(|p| p.remote && p.cam == i)).map(|p| &p.id);
        Some(
            json!({ "id": g.id, "name": g.name, "show": g.show, "cam": g.cam, "mic": g.mic, "snap": g.snap, "input": input, "person": person }),
        )
    };
    json!({ "linked": ours.len(), "list": l.iter().filter_map(one).collect::<Vec<_>>() })
}

/// Le fait entrer : sur un canal libre relié à ce studio, et dans l'émission ouverte.
pub fn enter(app: &App, guest: &str, by: &Hand) -> Result<(), No> {
    let no = |e: &str| No(409, e.into());
    let l = app.guests.read().unwrap().clone();
    let g = l.iter().find(|g| g.id == guest).ok_or_else(|| no("this is no longer here"))?;
    let c = app.config();
    let s = c.current().ok_or_else(|| no("no show is open"))?;
    let ours = || c.inputs.iter().filter_map(|i| Some((canal(i)?, i.id.clone())));
    // Déjà sur un de nos canaux ; sinon celui de son invitation ; sinon le premier libre.
    let person = |i: &str| s.people.iter().find(|p| p.cam == i);
    let free = |n: u8| !l.iter().any(|g| g.ch == n);
    let same = |i: &str| person(i).is_some_and(|p| p.name.to_lowercase() == g.name.to_lowercase());
    let place = ours()
        .find(|o| g.ch > 0 && o.0 == g.ch)
        .or_else(|| ours().find(|o| free(o.0) && same(&o.1)))
        .or_else(|| ours().find(|o| free(o.0) && person(&o.1).is_none()));
    let (n, input) = place.ok_or_else(|| no("no call channel is free"))?;
    if g.ch != n {
        app.core.ask("call", "POST", "/api/place", Some(&json!({ "guest": g.id, "ch": n })), Some(by))?;
    }
    if person(&input).is_none() {
        let p = Person {
            id: new_id(),
            name: g.name.clone(),
            remote: true,
            cam: input.clone(),
            mic: input,
            ..Person::default()
        };
        let add = app.change(|c| {
            c.current_mut().ok_or("no show is open")?.people.push(p);
            Ok(())
        });
        add.map_err(|e| no(&e.1))?;
    }
    Ok(())
}

/// Le fait sortir : il attend à nouveau. Quelqu'un qui était prévu reste dans l'émission.
pub fn leave(app: &App, guest: &str, by: &Hand) -> Result<(), No> {
    app.core.ask("call", "POST", "/api/place", Some(&json!({ "guest": guest, "ch": 0 })), Some(by))?;
    let ch = app.guests.read().unwrap().iter().find(|g| g.id == guest).map_or(0, |g| g.ch);
    let c = app.config();
    let input = c.inputs.iter().find(|i| ch > 0 && canal(i) == Some(ch)).map(|i| i.id.clone());
    if let Some(input) = input {
        let _ = app.change(|c| {
            if let Some(s) = c.current_mut() {
                s.people.retain(|p| !(p.remote && p.cam == input && p.invite.is_empty()));
            }
            Ok(())
        });
    }
    Ok(())
}

/// Sa vignette (JPEG).
pub fn snap(app: &App, guest: &str) -> Option<Vec<u8>> {
    app.core.bytes("call", &format!("/api/guests/{}/snap", enc(guest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_there() {
        let v = json!({
            "channels": [{ "n": 1, "guest": null }, { "n": 2, "guest": { "id": "b", "name": "Bo", "mic": false } }],
            "waiting": [{ "id": "a", "name": "Ann", "show": "Le Club", "snap": true }],
        });
        let l = guests(&v);
        assert_eq!(
            l.iter().map(|g| (g.id.as_str(), g.ch, g.mic, g.snap)).collect::<Vec<_>>(),
            [("b", 2, false, false), ("a", 0, true, true)]
        );
        let i = |s: &str| Input { source: s.into(), ..Input::default() };
        assert_eq!((canal(&i("plugin/call/3")), canal(&i("plugin/air/1")), canal(&i(""))), (Some(3), None, None));
    }
}
