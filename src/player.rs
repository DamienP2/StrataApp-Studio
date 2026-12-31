//! Les vidéos lues par un autre que Studio : un HyperDeck branché sur le mélangeur (Studio lui pose le fichier, au format
//! du programme), un vMix (une de ses vidéos), ou une voie de Strata Air (le clip est dans sa playlist). L'image arrive par
//! le mélangeur, ou par l'entrée de Studio qui porte l'identifiant du player.
use std::{
    collections::BTreeMap,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{json, Value};
use strata_mxl::Video;

use crate::{
    core::{enc, Core, Hand, No},
    gear::{hyperdeck, Order},
    insert::{self, Doc},
    model::{Config, Jingle},
    now_ms, App,
};

/// Le temps qu'un HyperDeck se mette à lire.
const STARTS: i64 = 400;

/// Ce qui passe ailleurs, et montré par Studio.
#[derive(Clone, Debug)]
pub struct Ext {
    pub j: Jingle,
    pub at: i64,
    pub repeat: bool,
    /// Son image arrive dans Studio, pas sur le mélangeur.
    pub line: bool,
}

impl Ext {
    pub fn over(&self) -> bool {
        !self.repeat && now_ms() > self.at + self.j.ms.max(500)
    }

    /// L'entrée du mélangeur qui le porte ; une voie d'Air est une source comme une autre.
    pub fn plug(&self) -> Option<String> {
        (!self.line).then(|| format!("deck:{}", self.j.player))
    }

    pub fn view(&self) -> Value {
        json!({ "id": self.j.id, "name": self.j.name, "at": self.at, "ms": self.j.ms, "mute": self.j.mutes(), "kind": self.j.kind,
            "still": false, "repeat": self.repeat })
    }
}

/// Les fichiers posés sur les HyperDeck : (l'enregistreur, le fichier) → `busy`, `ok`, ou ce qui ne va pas.
#[derive(Default)]
pub struct Loads(Mutex<BTreeMap<(String, String), String>>);

impl Loads {
    /// Où en est ce média.
    pub fn of(&self, j: &Jingle) -> Option<String> {
        self.0.lock().unwrap().get(&(j.player.clone(), j.file.clone())).cloned()
    }

    fn say(&self, j: &Jingle, s: &str) {
        self.0.lock().unwrap().insert((j.player.clone(), j.file.clone()), s.into());
    }
}

/// Son nom sur le disque.
fn clip(j: &Jingle) -> String {
    format!("Strata-{}.mov", j.id)
}

/// Le fichier qu'un HyperDeck lit : ProRes 422, la taille et la cadence du programme.
fn convert(app: &App, j: &Jingle, v: &Video) -> Result<PathBuf, String> {
    let to = app.data_dir.join(format!("lecteur-{}.mov", j.id));
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(insert::folder(&app.data_dir).join(&j.file))
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &insert::shape(j, v, insert::How::default())])
        .args([
            "-c:v",
            "prores_ks",
            "-profile:v",
            "2",
            "-vendor",
            "apl0",
            "-c:a",
            "pcm_s24le",
            "-ar",
            "48000",
            "-ac",
            "2",
        ]);
    if v.interlaced {
        c.args(["-flags", "+ildct+ilme"]);
    }
    if c.arg(&to).status().is_ok_and(|s| s.success()) {
        Ok(to)
    } else {
        let _ = std::fs::remove_file(&to);
        Err("ce fichier ne se convertit pas".into())
    }
}

/// Le fil qui pose sur les HyperDeck les médias que l'émission leur donne.
pub fn follow(app: &Arc<App>) {
    let mut wait: BTreeMap<String, i64> = BTreeMap::new();
    while !app.gone() {
        std::thread::sleep(Duration::from_millis(700));
        let (st, c) = (app.studio(), app.config());
        let Some(v) = *app.out.video.lock().unwrap() else { continue };
        let ours = |j: &&Jingle| {
            st.decks().iter().any(|r| r.id == j.player && r.kind == "hyperdeck")
                && app.loads.of(j).is_none_or(|s| s != "ok" && wait.get(&j.id).is_none_or(|t| *t < now_ms()))
        };
        let Some(j) = c.current().and_then(|s| s.jingles.iter().find(ours)).cloned() else { continue };
        let decks = st.decks();
        let Some(r) = decks.iter().find(|r| r.id == j.player) else { continue };
        let seen = app.recorders.lock().unwrap().get(&r.id).map(|d| d.seen());
        if seen.is_none_or(|s| !s.online || s.recording == Some(true)) {
            continue;
        }
        app.loads.say(&j, "busy");
        let name = clip(&j);
        let put = || -> Result<(), String> {
            if hyperdeck::clips(r, &name).is_ok_and(|l| !l.is_empty()) {
                return Ok(());
            }
            let f = convert(app, &j, &v)?;
            let done = hyperdeck::put(r, &f, &name);
            let _ = std::fs::remove_file(f);
            done
        };
        match put() {
            Ok(()) => app.loads.say(&j, "ok"),
            Err(e) => {
                tracing::warn!("WARN {} on {}: {e}", j.name, r.name);
                app.loads.say(&j, &e);
                wait.insert(j.id.clone(), now_ms() + 30_000);
            }
        }
    }
}

/// L'entrée de Studio où arrive cette voie d'Air.
pub fn input(c: &Config, ch: &str) -> Option<String> {
    let of = |s: &str| s.strip_prefix("plugin/air/").and_then(|r| r.split('/').next()) == Some(ch);
    c.inputs.iter().find(|i| of(&i.source)).map(|i| i.id.clone())
}

fn items(ch: &Value) -> &[Value] {
    ch["playlist"].as_array().map_or(&[], Vec::as_slice)
}

/// La durée d'un élément, entre ses points d'entrée et de sortie.
fn length(i: &Value) -> i64 {
    let n = |k: &str| i[k].as_f64().unwrap_or(0.0) as i64;
    let end = Some(n("outMs")).filter(|b| *b > 0).unwrap_or(n("durMs"));
    (end - n("inMs")).max(0)
}

/// Les vidéos des vMix du studio, sous la même forme que les voies d'Air.
fn films(app: &App) -> Vec<Value> {
    let (st, c) = (app.studio(), app.config());
    let desks = app.recorders.lock().unwrap();
    let one = |p: &crate::rig::Player| {
        let seen = desks.get(&p.id).map(|d| d.seen()).unwrap_or_default();
        let clips = seen.inputs.iter().filter_map(|i| Some(json!({ "id": i.key, "name": i.name, "ms": i.video? })));
        json!({ "id": p.id, "name": p.name, "film": true, "input": shows(&st, &c, &p.id), "clips": clips.collect::<Vec<_>>() })
    };
    st.players.iter().filter(|p| p.kind == "vmix").map(one).collect()
}

/// Par où l'image de ce player arrive : l'entrée du mélangeur, ou celle de Studio qui porte son identifiant.
fn shows(st: &crate::rig::Studio, c: &Config, id: &str) -> Option<String> {
    let line = || c.input(id).filter(|i| !i.source.is_empty()).map(|i| i.id.clone());
    st.mixer.plug(&format!("deck:{id}")).map(|p| p.what.clone()).or_else(line)
}

/// Les HyperDeck à qui Studio peut donner un fichier : ceux dont l'image arrive.
pub fn decks(st: &crate::rig::Studio, c: &Config) -> Vec<Value> {
    let l = st.decks().into_iter().filter(|r| r.kind == "hyperdeck" && shows(st, c, &r.id).is_some());
    l.map(|r| json!({ "id": r.id, "name": r.name })).collect()
}

/// Les voies d'Air et leurs clips, et les vidéos des vMix ; `input` : son image arrive au studio.
pub fn air(app: &App, hand: &Hand) -> Result<Vec<Value>, No> {
    let mut all = films(app);
    let own: Vec<String> = app.studio().players.iter().filter(|p| p.kind == "air").map(|p| p.channel.clone()).collect();
    let v = match app.core.ask("air", "GET", "/api/state", None, Some(hand)) {
        Err(e) if own.is_empty() && !all.is_empty() => {
            tracing::debug!("Air: {}", e.1);
            return Ok(all);
        }
        r => r?,
    };
    let c = app.config();
    let l = v["channels"].as_array().cloned().unwrap_or_default();
    let one = |ch: &Value| {
        let ch_id = ch["id"].as_str().unwrap_or_default();
        json!({ "id": ch_id, "name": ch["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| format!("Player {ch_id}"), str::to_string),
            "input": input(&c, ch_id),
            "clips": items(ch).iter().map(|i| json!({ "id": i["id"], "name": i["name"], "ms": length(i) })).collect::<Vec<_>>() })
    };
    // Un studio qui a ses players ne montre qu'eux.
    let mine = |c: &&Value| own.is_empty() || own.iter().any(|x| c["id"] == x.as_str());
    all.extend(l.iter().filter(|c| c["kind"] == "player").filter(mine).map(one));
    Ok(all)
}

fn command(core: &Core, hand: &Hand, ch: &str, body: Value) -> Result<(), String> {
    let r = core.ask("air", "POST", &format!("/api/channels/{}/cmd", enc(ch)), Some(&body), Some(hand));
    r.map(|_| ()).map_err(|e| format!("Air : {}", if e.0 == 403 { "pas permis" } else { &e.1 }))
}

/// Lance un média chez son lecteur.
pub fn play(app: &Arc<App>, j: &Jingle, repeat: bool) -> Result<(), String> {
    let hand = app.hand.lock().unwrap().clone();
    if let Some(ch) = j.player.strip_prefix("air:") {
        let from = input(&app.config(), ch).ok_or("this channel of Air is not connected to the studio")?;
        let v = app.core.ask("air", "GET", "/api/state", None, Some(&hand)).map_err(|e| format!("Air : {}", e.1))?;
        let l = v["channels"].as_array().and_then(|l| l.iter().find(|c| c["id"] == ch)).cloned().unwrap_or_default();
        let n = items(&l)
            .iter()
            .position(|i| i["id"] == j.clip.as_str())
            .ok_or("this clip is no longer in the playlist")?;
        command(&app.core, &hand, ch, json!({ "cmd": "load", "index": n }))?;
        let (app, j, ch) = (app.clone(), j.clone(), ch.to_string());
        app.insert.outside(Some(Ext { at: now_ms() + 300, j: j.clone(), repeat, line: true }));
        std::thread::spawn(move || {
            // Sa première image d'abord : le plan n'arrive jamais sur du noir.
            std::thread::sleep(Duration::from_millis(300));
            if let Err(e) = command(&app.core, &hand, &ch, json!({ "cmd": "play" })) {
                app.insert.outside(None);
                return app.tell(&e);
            }
            app.insert.show(if j.place == "side" { Doc::Side } else { Doc::Full }, &from);
        });
        return Ok(());
    }
    let st = app.studio();
    let decks = st.decks();
    let r = decks.iter().find(|r| r.id == j.player).ok_or("this player no longer exists")?;
    let on = st.mixer.plug(&format!("deck:{}", r.id));
    let from = shows(&st, &app.config(), &r.id).ok_or("the picture of this player does not reach the studio")?;
    if r.kind == "hyperdeck" && app.loads.of(j).as_deref() != Some("ok") {
        return Err("this video is not on the player yet".into());
    }
    let d = app.recorders.lock().unwrap().get(&r.id).cloned().ok_or("this player does not answer")?;
    if !d.online() {
        return Err("this player does not answer".into());
    }
    if d.seen().recording == Some(true) {
        return Err("this player is recording".into());
    }
    d.order(Order::Play { name: if r.kind == "vmix" { j.clip.clone() } else { clip(j) }, repeat });
    app.insert.outside(Some(Ext { at: now_ms() + STARTS, j: j.clone(), repeat, line: on.is_none() }));
    match on {
        Some(p) => app.desk.order(Order::Sound(app.slot(p), j.gain() > 0.0)),
        // Le temps qu'il lise : le plan n'arrive jamais sur du noir.
        None => {
            let (app, side) = (app.clone(), j.place == "side");
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(STARTS as u64));
                app.insert.show(if side { Doc::Side } else { Doc::Full }, &from);
            });
        }
    }
    Ok(())
}

/// Ce qui passait ailleurs s'arrête : fini, ou retiré.
pub fn stopped(app: &App, e: &Ext) {
    if let Some(ch) = e.j.player.strip_prefix("air:") {
        let from = input(&app.config(), ch).unwrap_or_default();
        if app.insert.doc().1 == from {
            app.insert.hide();
        }
        let hand = app.hand.lock().unwrap().clone();
        if let Err(e) = command(&app.core, &hand, ch, json!({ "cmd": "stop" })) {
            tracing::warn!("WARN {e}");
        }
        return;
    }
    if e.line && app.insert.doc().1 == e.j.player {
        app.insert.hide();
    }
    if let Some(p) = app.studio().mixer.plug(&format!("deck:{}", e.j.player)) {
        app.desk.order(Order::Sound(app.slot(p), false));
    }
    if let Some(d) = app.recorders.lock().unwrap().get(&e.j.player) {
        d.order(Order::Halt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_of_air() {
        assert_eq!(length(&json!({ "durMs": 9000, "inMs": 1000, "outMs": null })), 8000);
        assert_eq!(length(&json!({ "durMs": 9000, "inMs": 1000, "outMs": 5000 })), 4000);
        let c = Config {
            inputs: vec![crate::model::Input { id: "e".into(), source: "plugin/air/B".into(), name: String::new() }],
            ..Config::default()
        };
        assert_eq!((input(&c, "B").as_deref(), input(&c, "A")), (Some("e"), None));
    }

    #[test]
    fn it_ends_alone_unless_it_repeats() {
        let j = Jingle { ms: 1000, player: "h".into(), ..Jingle::default() };
        let e = |at, repeat| Ext { j: j.clone(), at, repeat, line: false };
        assert!(e(now_ms() - 2000, false).over() && !e(now_ms() - 2000, true).over() && !e(now_ms(), false).over());
        assert_eq!(e(0, false).plug().as_deref(), Some("deck:h"));
    }
}
