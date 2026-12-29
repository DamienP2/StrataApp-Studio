//! Les émissions du jour dans Newsroom, pour ce studio : l'heure, la durée, les invités prévus et leur ordre. Sans
//! Newsroom, rien ne manque : l'heure et « Ensuite » ne sont pas montrés.
use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::{
    core::enc,
    hub::Studio,
    model::{same, Show},
    App,
};

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Guest {
    pub name: String,
    pub role: String,
    /// Il présente l'émission.
    pub host: bool,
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

/// Une émission de Newsroom, préparée dans Studio ou pas encore.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    /// L'émission de Studio du même nom ; vide : aucune.
    pub show: String,
    /// Ce qui se lit : le texte des sujets, dans l'ordre.
    #[serde(skip)]
    pub script: String,
    #[serde(flatten)]
    pub slot: Slot,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub plans: Vec<Plan>,
}

impl Day {
    /// Celle d'aujourd'hui pour cette émission de Studio ; deux fois dans la journée : celle qui n'est pas finie.
    pub fn of(&self, show: &str, now: i64) -> Option<&Slot> {
        let l = || self.plans.iter().filter(|p| p.show == show);
        l().find(|p| p.slot.end > now).or(l().next_back()).map(|p| &p.slot)
    }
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
                out.push(Guest { name: name.into(), ..Guest::default() });
            }
        }
    }
    out
}

/// Le studio que Newsroom donne à une émission est-il celui-ci ? Sans studio connu, elle est montrée partout.
fn ours(room: &str, st: &Studio, all: &[String]) -> bool {
    let known = |n: &str| same(n, room);
    known(&st.name) || known(&format!("Studio {}", st.number)) || !all.iter().any(|n| known(n))
}

/// Les textes lus, un paragraphe par morceau.
fn script(doc: &Value) -> String {
    let stories = list(doc, "stories");
    let on = list(&doc["rundown"], "order").iter().filter_map(|id| stories.iter().find(|x| x["id"] == *id));
    let on = on.filter(|x| !["brk", "seq", "float", "prep"].iter().any(|k| x[*k] == true));
    let l = on.flat_map(|x| list(x, "blocks")).map(|b| text(b, "text").trim()).filter(|t| !t.is_empty());
    l.collect::<Vec<_>>().join("\n\n")
}

/// Ce que Newsroom dit d'aujourd'hui ; None : il ne répond pas. `all` : les noms de tous les studios.
pub fn read(app: &App, shows: &[Show], all: &[String]) -> Option<Day> {
    let now = app.now();
    let zero = now.start_of_day().ok()?.timestamp().as_millisecond();
    let secs = (now.timestamp().as_millisecond() - zero) / 1000;
    let v = app.core.read("newsroom", &format!("/strata/day?day={}", now.date())).ok()?;
    let st = app.studio();
    let mut l: Vec<&Value> = list(&v, "shows").iter().filter(|x| ours(text(x, "room"), &st, all)).collect();
    l.sort_by_key(|x| x["start"].as_i64());
    // Les prochaines d'abord ; celle qui vient de finir reste utile un moment.
    l.retain(|x| x["end"].as_i64().unwrap_or(0) > secs - 7200);
    let mut plans = vec![];
    for x in l.into_iter().take(12) {
        let at = |k: &str| zero + (x[k].as_f64().unwrap_or(0.0) * 1000.0) as i64;
        let doc = app.core.read("newsroom", &format!("/api/rundowns/{}", enc(text(x, "id")))).unwrap_or_default();
        let (on, script) = (order(&doc), script(&doc));
        let hosts = list(x, "people").iter().filter_map(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
        let mut people: Vec<Guest> = vec![];
        for n in hosts {
            if !people.iter().any(|g| same(&g.name, n)) {
                people.push(Guest { name: n.into(), role: String::new(), host: people.is_empty() });
            }
        }
        let order = on.iter().map(|g| g.name.clone()).collect();
        let more: Vec<Guest> = on.into_iter().filter(|g| !people.iter().any(|p| same(&p.name, &g.name))).collect();
        people.extend(more);
        let name = text(x, "name").to_string();
        let show = shows.iter().find(|s| !s.quick && same(&s.name, &name)).map(|s| s.id.clone()).unwrap_or_default();
        let slot = Slot { start: at("start"), end: at("end"), people, order };
        plans.push(Plan { id: text(x, "id").into(), name, show, script, slot });
    }
    Some(Day { plans })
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
    fn the_shows_of_this_studio() {
        let st = Studio { name: "Voltaire".into(), number: 2, ..Studio::home() };
        let all = ["Voltaire".to_string(), "Zola".into()];
        assert!(ours("voltaire", &st, &all) && ours("Studio 2", &st, &all) && ours("", &st, &all));
        assert!(ours("Salle 4", &st, &all) && !ours("Zola", &st, &all));
        let p = |id: &str, end| Plan {
            id: id.into(),
            show: "a".into(),
            slot: Slot { start: end - 5, end, ..Slot::default() },
            ..Plan::default()
        };
        let d = Day { plans: vec![p("1", 10), p("2", 20)] };
        assert_eq!([5, 15, 25].map(|t| d.of("a", t).unwrap().end), [10, 20, 20]);
        assert!(d.of("b", 0).is_none());
    }

    #[test]
    fn who_is_next() {
        let doc = json!({ "rundown": { "order": ["b", "a", "c"] }, "stories": [
            { "id": "a", "blocks": [{ "text": " Bonjour. " }, { "kind": "mos" }], "onAir": [{ "name": "Karim", "role": "guest" }] },
            { "id": "b", "blocks": [{ "text": "Bonsoir." }], "onAir": [{ "name": "Claire" }, { "name": "Julie" }] },
            { "id": "c", "float": true, "onAir": [{ "name": "Zoé" }] }] });
        let l: Vec<String> = order(&doc).into_iter().map(|g| g.name).collect();
        assert_eq!(l, ["Claire", "Julie", "Karim"]);
        assert_eq!(script(&doc), "Bonsoir.\n\nBonjour.");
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
