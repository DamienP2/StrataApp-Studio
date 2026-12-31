//! Le nom de qui parle, dans l'habillage de Graphics : la première fois qu'une personne est seule à l'image, son bandeau
//! monte puis redescend. Studio agit au nom de qui a lancé le tournage.
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::{json, Value};

use crate::{
    core::{enc, Core, Hand, No},
    App,
};

/// Laissé à l'image.
const HOLD: Duration = Duration::from_secs(6);
/// Moins longtemps, personne ne l'a lu : il reviendra au prochain plan.
const READ: Duration = Duration::from_millis(2500);
/// Le temps que le bandeau redescende.
pub const GONE: Duration = Duration::from_millis(600);

/// Un élément de Graphics qui porte des textes, et ceux qui reçoivent le nom et la fonction.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Item {
    /// « canal/élément ».
    pub id: String,
    pub name: String,
    /// `name` (un nom, une fonction), `title` (un seul texte), `plain` (rien à écrire).
    pub kind: &'static str,
    /// Où il se pose : on le retire par sa zone.
    #[serde(skip)]
    pub zone: String,
    #[serde(skip)]
    pub fields: (String, Option<String>),
}

/// Ce que retient un tournage : l'élément, qui a déjà eu son nom, au nom de qui.
#[derive(Default)]
pub struct Names {
    pub item: Option<Item>,
    pub hand: Hand,
    pub done: HashSet<String>,
    /// Le nom à l'image : un nouveau prend la place de l'ancien.
    pub turn: u64,
    /// Un nom est à l'image ; il lui est demandé de partir.
    pub up: bool,
    pub leave: bool,
}

/// Les champs du nom et de la fonction d'un modèle.
fn fields(t: &Value) -> Option<(String, Option<String>)> {
    let l: Vec<(&str, String)> = t["fields"]
        .as_array()?
        .iter()
        .filter(|f| f["kind"].as_str().is_none_or(|k| k.to_lowercase().contains("text")))
        .filter_map(|f| {
            let k = f["key"].as_str()?;
            Some((k, format!("{k} {}", f["label"].as_str().unwrap_or("")).to_lowercase()))
        })
        .collect();
    let any = |words: &[&str]| l.iter().find(|(_, n)| words.iter().any(|w| n.contains(w))).map(|x| x.0);
    let role = any(&["fonction", "role", "rôle", "title", "titre", "sub", "ligne 2", "line2"]);
    let named = any(&["name", "nom"]).filter(|n| Some(*n) != role);
    // Plusieurs textes sans nom ni fonction (un score, un sondage) : il s'affiche tel quel.
    if named.is_none() && role.is_none() && l.len() > 2 {
        return None;
    }
    let name = named.or_else(|| l.iter().map(|x| x.0).find(|n| Some(*n) != role))?;
    let role = role.or_else(|| l.iter().map(|x| x.0).find(|n| *n != name));
    Some((name.into(), role.map(str::to_string)))
}

/// Les éléments des projets chargés qui peuvent porter un nom.
/// et que le studio peut prendre (Réglages › Strata Studio › Graphics).
pub fn items(app: &App, hand: &Hand) -> Result<Vec<Item>, No> {
    let (core, st, conf) = (&app.core, app.studio(), app.config());
    // Ses canaux, dès qu'il en a de reliés.
    let own: Vec<String> = st
        .lines
        .iter()
        .flatten()
        .filter(|l| l.kind == "graphics")
        .filter_map(|l| {
            conf.input(&l.id)?.source.strip_prefix("plugin/graphics/")?.split('/').next().map(str::to_string)
        })
        .collect();
    let get = |path: &str| core.ask("graphics", "GET", path, None, Some(hand));
    let list = get("/api/channels")?;
    let mut out = vec![];
    for c in list.as_array().into_iter().flatten() {
        let Some(id) = c["id"].as_str().filter(|id| own.is_empty() || own.iter().any(|o| o == id)) else { continue };
        let Some(p) = c["projectId"].as_str().or(c["project"].as_str()).or(c["project"]["id"].as_str()) else {
            continue;
        };
        let Ok(p) = get(&format!("/api/projects/{}", enc(p))) else { continue };
        let on = get(&format!("/api/channels/{}/status", enc(id)))?;
        let zone =
            |k: &str| on["items"].as_array()?.iter().find(|i| i["id"] == k)?["zone"].as_str().map(str::to_string);
        for i in p["rundown"].as_array().into_iter().flatten() {
            let of = |t: &&Value| t["id"] == i["templateId"] || t["id"] == i["template_id"];
            let f = p["templates"].as_array().and_then(|l| l.iter().find(of)).and_then(fields);
            let kind = match &f {
                Some((_, Some(_))) => "name",
                Some(_) => "title",
                None => "plain",
            };
            let f = f.unwrap_or_default();
            if let (Some(k), Some(n)) = (i["id"].as_str(), i["name"].as_str()) {
                let Some(zone) = zone(k) else { continue };
                let template = i["templateId"].as_str().or(i["template_id"].as_str()).unwrap_or_default();
                if !st.dress.allows(template, &zone) {
                    continue;
                }
                out.push(Item { id: format!("{id}/{k}"), name: n.into(), kind, zone, fields: f });
            }
        }
    }
    Ok(out)
}

fn press(core: &Core, hand: &Hand, item: &Item, what: &str, body: Value) -> Result<Value, No> {
    let (channel, id) = item.id.split_once('/').unwrap_or_default();
    let id = if what == "out" { &item.zone } else { id };
    core.ask("graphics", "POST", &format!("/api/v1/{}/{what}/{}", enc(channel), enc(id)), Some(&body), Some(hand))
}

/// Retire le bandeau : aussi au lancement, un nom d'avant peut y être resté.
pub fn out(core: &Core, hand: &Hand, item: &Item) {
    let _ = press(core, hand, item, "out", json!({}));
}

/// L'image va changer : le nom qu'elle porte s'en va d'abord. Vrai : il y en a un.
pub fn leave(app: &App) -> bool {
    let mut n = app.names.lock().unwrap();
    n.leave = n.up;
    n.up
}

/// Quelqu'un vient d'être montré seul : son nom, s'il ne l'a pas encore eu.
pub fn shown(app: &Arc<App>, person: &str) {
    let c = app.config();
    let Some(s) = c.current().filter(|s| s.dress.on && s.dress.names && !s.dress.hand) else { return };
    let Some(p) = s.people.iter().find(|p| p.id == person && !p.name.is_empty()).cloned() else { return };
    let mut n = app.names.lock().unwrap();
    let (Some(item), hand) = (n.item.clone(), n.hand.clone()) else { return };
    if !n.done.insert(p.id.clone()) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // Le temps de voir le visage ; et seulement si on le voit encore.
        std::thread::sleep(Duration::from_millis(900));
        if app.air.lock().unwrap().cam != p.cam || !app.rolling() {
            app.names.lock().unwrap().done.remove(&p.id);
            return;
        }
        let mut data = serde_json::Map::from_iter([(item.fields.0.clone(), json!(p.name))]);
        if let Some(r) = &item.fields.1 {
            data.insert(r.clone(), json!(p.role));
        }
        let turn = {
            let mut n = app.names.lock().unwrap();
            n.turn += 1;
            (n.up, n.leave) = (true, false);
            n.turn
        };
        match press(&app.core, &hand, &item, "take", json!({ "data": data })) {
            Ok(_) => {
                // Il part avec le visage : jamais le nom d'un autre.
                let t = Instant::now();
                // L'un puis l'autre : jamais les deux verrous ensemble.
                let stays = || {
                    let leave = app.names.lock().unwrap().leave;
                    !leave && app.air.lock().unwrap().cam == p.cam
                };
                while t.elapsed() < HOLD && app.rolling() && stays() {
                    std::thread::sleep(Duration::from_millis(40));
                }
                let seen = t.elapsed() >= READ;
                let mine = {
                    let mut n = app.names.lock().unwrap();
                    if !seen {
                        n.done.remove(&p.id);
                    }
                    n.turn == turn
                };
                if mine {
                    out(&app.core, &hand, &item);
                    std::thread::sleep(GONE);
                }
            }
            Err(e) => app.tell(&format!("Nom de {} : {}", p.first(), e.1)),
        }
        let mut n = app.names.lock().unwrap();
        if n.turn == turn {
            (n.up, n.leave) = (false, false);
        }
    });
}

fn find(app: &App, hand: &Hand, id: &str) -> Result<Item, String> {
    let l = items(app, hand).map_err(|e| format!("Graphics : {}", e.1))?;
    l.into_iter().find(|i| i.id == id).ok_or_else(|| "this is no longer in Graphics".into())
}

/// Un élément à l'image, avec ce qu'il dit : un texte, ou le nom et la fonction d'une personne.
pub fn take(app: &App, hand: &Hand, id: &str, text: &str, who: Option<&crate::model::Person>) -> Result<(), String> {
    let i = find(app, hand, id)?;
    let (a, b) = who.map_or((text, ""), |p| (p.name.as_str(), p.role.as_str()));
    let mut data = serde_json::Map::new();
    if i.kind != "plain" {
        data.insert(i.fields.0.clone(), json!(a));
        if let Some(r) = &i.fields.1 {
            data.insert(r.clone(), json!(b));
        }
    }
    press(&app.core, hand, &i, "take", json!({ "data": data })).map_err(|e| format!("Graphics : {}", e.1))?;
    app.elements.lock().unwrap().insert(id.into(), a.into());
    Ok(())
}

pub fn remove(app: &App, hand: &Hand, id: &str) -> Result<(), String> {
    app.elements.lock().unwrap().remove(id);
    let i = find(app, hand, id)?;
    press(&app.core, hand, &i, "out", json!({})).map(|_| ()).map_err(|e| format!("Graphics : {}", e.1))
}

/// Le tournage commence : ce qui reste à l'image tout du long (un logo).
pub fn opening(app: &App) {
    let (c, hand) = (app.config(), app.hand.lock().unwrap().clone());
    let Some(s) = c.current() else { return };
    let Ok(l) = items(app, &hand) else { return };
    for i in l.iter().filter(|i| i.kind == "plain" && s.dress.items.contains(&i.id)) {
        if let Err(e) = take(app, &hand, &i.id, "", None) {
            app.tell(&format!("{} : {e}", i.name));
        }
    }
}

/// Le tournage finit : tout s'en va.
pub fn clear(app: &App) {
    let hand = app.hand.lock().unwrap().clone();
    let l: Vec<String> = app.elements.lock().unwrap().keys().cloned().collect();
    for id in l {
        let _ = remove(app, &hand, &id);
    }
}

/// Un titre, le temps d'être lu.
pub fn title(app: &Arc<App>, text: &str) {
    let c = app.config();
    let Some(id) = c.current().map(|s| s.dress.title.clone()).filter(|i| !i.is_empty()) else { return };
    let (app, text, hand) = (app.clone(), text.to_string(), app.hand.lock().unwrap().clone());
    std::thread::spawn(move || {
        if let Err(e) = take(&app, &hand, &id, &text, None) {
            return app.tell(&format!("Titre : {e}"));
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(8) && app.rolling() {
            std::thread::sleep(Duration::from_millis(100));
        }
        // Un autre a pu prendre sa place.
        let mine = app.elements.lock().unwrap().get(&id) == Some(&text);
        if mine {
            let _ = remove(&app, &hand, &id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_field_is_the_name() {
        let t = |l: &[(&str, &str, &str)]| json!({ "fields": l.iter().map(|f| json!({ "key": f.0, "label": f.1, "kind": f.2 })).collect::<Vec<_>>() });
        let is = |v: Value| fields(&v).map(|(a, b)| (a, b.unwrap_or_default()));
        let two = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(is(t(&[("name", "Nom", "text"), ("role", "Fonction", "text")])), two("name", "role"));
        assert_eq!(is(t(&[("title", "Titre", "text"), ("nom", "Nom", "text")])), two("nom", "title"));
        assert_eq!(is(t(&[("l1", "Ligne 1", "text"), ("l2", "Autre", "text")])), two("l1", "l2"));
        assert_eq!(is(t(&[("logo", "Logo", "image")])), None);
        let score = [("home", "Équipe 1", "text"), ("away", "Équipe 2", "text"), ("goals", "Buts", "text")];
        assert_eq!(is(t(&score)), None);
    }
}
