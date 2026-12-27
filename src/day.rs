//! Les émissions du jour dans Newsroom : l'heure, la durée, les invités prévus et leur ordre. Sans Newsroom, rien ne
//! manque : l'heure et « Ensuite » ne sont pas montrés.
use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::{
    core::enc,
    model::{same, Show},
    App,
};

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Guest {
    pub name: String,
    pub role: String,
}

/// Une émission, aujourd'hui (ms).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub start: i64,
    pub end: i64,
    pub people: Vec<Guest>,
    /// Les noms du conducteur, dans l'ordre des sujets.
    #[serde(skip)]
    pub order: Vec<String>,
}

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

/// Le conducteur : qui passe, dans l'ordre.
fn order(doc: &Value) -> Vec<Guest> {
    let stories = list(doc, "stories");
    let mut out: Vec<Guest> = vec![];
    for id in list(&doc["rundown"], "order") {
        let Some(x) = stories.iter().find(|x| x["id"] == *id) else { continue };
        if ["brk", "seq", "float", "prep"].iter().any(|k| x[*k] == true) {
            continue;
        }
        for p in list(x, "onAir") {
            let name = text(p, "name").trim();
            if !name.is_empty() && !out.iter().any(|g| same(&g.name, name)) {
                // La fonction de Newsroom est un code (« guest ») : elle ne se montre pas.
                out.push(Guest { name: name.into(), role: String::new() });
            }
        }
    }
    out
}

/// Ce que Newsroom dit d'aujourd'hui, pour chaque émission de Studio du même nom ; None : il ne répond pas.
pub fn read(app: &App, shows: &[Show]) -> Option<HashMap<String, Slot>> {
    let now = app.now();
    let zero = now.start_of_day().ok()?.timestamp().as_millisecond();
    let secs = (now.timestamp().as_millisecond() - zero) / 1000;
    let v = app.core.read("newsroom", &format!("/strata/day?day={}", now.date())).ok()?;
    let mut out = HashMap::new();
    for s in shows {
        // Deux fois aujourd'hui : celle qui n'est pas finie.
        let mut l: Vec<&Value> = list(&v, "shows").iter().filter(|x| same(text(x, "name"), &s.name)).collect();
        l.sort_by_key(|x| x["start"].as_i64());
        let Some(x) = l.iter().find(|x| x["end"].as_i64().unwrap_or(0) > secs).or(l.last()) else { continue };
        let at = |k: &str| zero + (x[k].as_f64().unwrap_or(0.0) * 1000.0) as i64;
        let doc = app.core.read("newsroom", &format!("/api/rundowns/{}", enc(text(x, "id")))).unwrap_or_default();
        let people = order(&doc);
        let order = people.iter().map(|g| g.name.clone()).collect();
        out.insert(s.id.clone(), Slot { start: at("start"), end: at("end"), people, order });
    }
    Some(out)
}

/// La prochaine personne qui n'a pas encore parlé (3 s) : celle du conducteur, présente et qui ne mène pas l'émission.
pub fn next(s: &Show, order: &[String], spoke: &HashMap<String, i64>) -> Option<String> {
    let mut l = order.iter().filter_map(|n| s.people.iter().find(|p| same(&p.name, n) && !p.host));
    l.find(|p| spoke.get(&p.id).copied().unwrap_or(0) < 3000).map(|p| p.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Person;
    use serde_json::json;

    #[test]
    fn who_is_next() {
        let doc = json!({ "rundown": { "order": ["b", "a", "c"] }, "stories": [
            { "id": "a", "onAir": [{ "name": "Karim", "role": "guest" }] },
            { "id": "b", "onAir": [{ "name": "Claire" }, { "name": "Julie" }] },
            { "id": "c", "float": true, "onAir": [{ "name": "Zoé" }] }] });
        let l: Vec<String> = order(&doc).into_iter().map(|g| g.name).collect();
        assert_eq!(l, ["Claire", "Julie", "Karim"]);
        let p = |n: &str, host| Person { id: n.into(), name: n.into(), host, ..Person::default() };
        let s = Show { people: vec![p("Claire", true), p("karim", false), p("Julie", false)], ..Show::default() };
        let mut spoke = HashMap::new();
        assert_eq!(next(&s, &l, &spoke).as_deref(), Some("Julie"));
        spoke.insert("Julie".into(), 5000);
        assert_eq!(next(&s, &l, &spoke).as_deref(), Some("karim"));
        spoke.insert("karim".into(), 5000);
        assert_eq!(next(&s, &l, &spoke), None);
    }
}
