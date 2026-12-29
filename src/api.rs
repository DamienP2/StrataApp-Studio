//! L'API des pages. Chaque geste a son droit ; ce qui touche l'antenne demande aussi un poste qui l'a.
use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    routing::{delete, get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    bad, blocking, calls,
    core::Hand,
    dests, dress, engine, finish, guide,
    hub::{self, Hub, Room},
    insert, live, mix,
    model::{clean, Config, Jingle, Person, Show, Wish, RECORDS},
    new_id, now_ms, player, power, prompt, rec, screen, takes,
    user::{self, User},
    walls, ApiResult, App,
};

pub fn routes() -> Router<Arc<Hub>> {
    Router::new()
        .route("/api/me", get(me))
        .route("/api/state", get(state))
        .route("/api/live", get(live::open))
        .route("/api/run", post(run))
        .route("/api/cut", post(cut))
        .route("/api/shows", post(add))
        .route("/api/shows/{id}", patch(edit).delete(drop_show))
        .route("/api/shows/{id}/open", post(open))
        .route("/api/shows/{id}/keep", post(keep))
        .route("/api/setup", patch(setup))
        .route("/api/prompt", post(prompter))
        .route("/api/dress", get(items).post(element))
        .route("/api/air", get(air))
        .route("/api/shows/{id}/air", post(air_clip))
        .route("/api/takes", get(list))
        .route("/api/guide/now", post(improvise))
        .route("/api/guide/test", post(try_out))
        .route("/api/guide/frame", post(frame))
        .route("/api/guide/show", post(begin))
        .route("/api/guide/framing", post(framing))
        .route("/api/guide/count", post(count).delete(uncount))
        .route("/api/guide/mark", post(note))
        .route("/api/guide/redo", delete(undo))
        .route("/api/guide/hold", post(hold))
        .route("/api/shows/{id}/invites", post(invite))
        .route("/api/shows/{id}/invites/{person}", get(link).delete(uninvite))
        .route("/api/shows/{id}/invites/{person}/mail", post(mail))
        .route("/api/power", post(power))
        .route("/api/auto", post(auto))
        .route("/api/source", post(source))
        .route("/api/jingle", post(jingle))
        .route("/api/lights", post(lights))
        .route("/api/guests/{guest}", post(guest))
        .route("/api/guests/{guest}/snap", get(guest_snap))
        .route("/api/screen", get(address).post(readdress))
        .route("/api/still", get(still).put(set_still).delete(drop_still))
        .route("/api/takes/{id}", get(one).delete(remove))
        .route("/api/takes/{id}/wave", get(wave))
        .route("/api/takes/{id}/marks/{mark}", patch(remark))
        .route("/api/takes/{id}/finish", post(finish))
        .route("/api/takes/{id}/send", post(send))
        .route("/api/takes/{id}/{item}/{what}", get(file))
        .merge(crate::media::routes())
        // L'image d'attente est une photo.
        .layer(axum::extract::DefaultBodyLimit::max(24 << 20))
}

pub fn gone() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "this is no longer here".into())
}

fn hand(me: &User) -> Hand {
    Hand { user: me.id.clone(), station: me.station.clone() }
}

/// La page qui demande l'état : le Core montre qu'une tablette, ou une régie, est là.
fn seen(s: &App, desk: bool) {
    let at = if desk { &s.ruled } else { &s.held };
    at.store(now_ms(), Ordering::Relaxed);
}

async fn me(State(h): State<Arc<Hub>>, Room(s): Room, headers: HeaderMap, me: User) -> Json<Value> {
    let l = h.apps().into_iter().map(|a| a.studio()).map(|x| json!({ "id": x.id, "number": x.number, "name": x.name }));
    Json(json!({
        "studio": s.id,
        // Ce poste est une commande de ce studio.
        "own": h.of_station(&me.station).is_some_and(|a| a.id == s.id),
        "studios": l.collect::<Vec<_>>(),
        "user": me,
        "rights": user::RIGHTS.iter().filter(|r| me.can(r)).collect::<Vec<_>>(),
        "airs": me.airs(&s),
        "version": env!("CARGO_PKG_VERSION"),
        // L'écran de retour s'ouvre avec ce code, sans rien demander d'autre.
        "door": s.config().door,
        "cockpit": headers.get("x-strata-cockpit").and_then(|v| v.to_str().ok()),
    }))
}

/// Tout ce que montrent les pages, sauf les niveaux et les images.
fn view(app: &App) -> Value {
    let (c, st) = (app.config(), app.studio());
    let a = app.air.lock().unwrap();
    let inputs: Vec<Value> = c
        .inputs
        .iter()
        .map(|i| {
            let f = app.feeds.get(&i.id);
            let (video, audio) = f.as_ref().map_or((false, false), |f| (f.source.video.is_some(), !f.source.audio.is_empty()));
            json!({ "id": i.id, "name": i.name, "video": video, "audio": audio, "ok": a.signal.contains(&i.id), "moves": app.heads.online(&i.id), "kind": c.kind(&st, i),
                "follows": app.accounts.follows(&i.id), "follow": app.accounts.following(&i.id).said,
                "channels": f.map_or(0, |f| f.levels.read().unwrap().len().max(f.voices.load(Ordering::Relaxed))), "app": i.source.split('/').nth(1).filter(|_| i.source.starts_with("plugin/")) })
        })
        .collect();
    let show = c.current();
    let air = json!({ "cam": a.cam, "since": a.since, "why": a.why, "voices": show.map(|s| s.people.iter().filter(|p| a.voices.contains(&p.id)).map(|p| &p.id).collect::<Vec<_>>()),
        "next": a.next.as_ref().map(|n| json!({ "cam": n.0, "why": n.1 })), "speaker": a.speaker,
        "log": a.log.iter().take(80).collect::<Vec<_>>(),
        "talk": show.map(|s| s.people.iter().map(|p| (p.id.clone(), json!(a.talk.get(&p.id)))).collect::<Map<_, _>>()) });
    drop(a);
    let bits = show.map_or(0.0, |s| takes::rate(app, s));
    // À la demi-heure : la page ne bouge pas à chaque octet écrit.
    let hours =
        takes::free(&app.takes.dir).filter(|_| bits > 0.0).map(|b| (b as f64 * 8.0 / bits / 1800.0).floor() / 2.0);
    let named = |k: &str| -> Vec<Value> {
        let l = app.profiles.read().unwrap();
        let l = l.iter().filter(|p| p["kind"] == k);
        l.map(|p| json!({ "id": p["id"], "name": p["name"], "summary": p["summary"] })).collect()
    };
    let all = app.profiles.read().unwrap().clone();
    let v = *app.out.video.lock().unwrap();
    // Le mélangeur, sans son adresse ; ses entrées, par ce qu'elles portent.
    let desk = st.mixer.on().then(|| {
        let s = app.desk.seen();
        json!({ "kind": st.mixer.kind, "name": s.detail, "online": s.online, "error": s.error })
    });
    let recorders = app.recorders.lock().unwrap().clone();
    let decks = st.recorders.iter().map(|r| {
        let s = recorders.get(&r.id).map(|d| d.seen());
        json!({ "id": r.id, "name": r.name, "online": s.as_ref().is_some_and(|s| s.online), "recording": s.as_ref().and_then(|s| s.recording),
            "kind": r.kind, "records": r.records, "aux": r.aux, "left": s.as_ref().and_then(|s| s.left),
            "error": s.map(|s| s.error).unwrap_or_default() })
    });
    json!({
        "power": power::view(app),
        "mixer": desk,
        "lead": app.lead_view(),
        "insert": app.insert.view(),
        "prompt": prompt::view(app),
        "elements": *app.elements.lock().unwrap(),
        "loads": show.map(|s| s.jingles.iter().filter_map(|j| Some((j.id.clone(), json!(app.loads.of(j)?)))).collect::<Map<_, _>>()),
        "ears": app.speech.ready(),
        "players": st.recorders.iter().filter(|r| st.mixer.plug(&format!("deck:{}", r.id)).is_some()).map(|r| json!({ "id": r.id, "name": r.name })).collect::<Vec<_>>(),
        "walls": walls::view(app),
        "set": screen::set(app),
        "looks": st.lights.scenes.iter().map(|s| (s.id.clone(), json!(s.looks))).collect::<Map<_, _>>(),
        "lights": (!st.lights.kind.is_empty()).then(|| json!({ "on": *app.scene.lock().unwrap(), "error": *app.dark.lock().unwrap(),
            "each": st.lights.kind == "node", "scenes": st.lights.scenes.iter().map(|s| json!({ "id": s.id, "name": s.name })).collect::<Vec<_>>() })),
        "guests": calls::view(app),
        "decks": decks.collect::<Vec<_>>(),
        "store": app.servers.read().unwrap().iter().find(|s| s["id"] == st.store.server.as_str()).map(|s| json!({ "name": s["name"], "dir": st.store.dir })),
        "inputs": inputs,
        "seats": st.seats(),
        "shows": c.shows.iter().map(|s| json!({ "id": s.id, "name": s.name, "last": s.last, "minutes": s.minutes, "quick": s.quick,
            "people": s.people.iter().map(|p| &p.name).collect::<Vec<_>>(), "cam": s.people.first().map(|p| &p.cam) })).collect::<Vec<_>>(),
        "show": show,
        "cams": show.map(|s| app.cams(s)),
        "air": air,
        "roll": takes::view(app),
        "outputs": dests::view(app),
        "programme": { "format": v.map(|v| mix::said(&v)), "alive": app.out.alive.load(Ordering::Relaxed) },
        "disk": { "full": *app.full.lock().unwrap(), "hours": hours, "busy": *app.busy.lock().unwrap() },
        "setup": { "video": rec::video(&all, &c.video).map(|p| &p["id"]), "audio": rec::audio(&all, &c.audio).map(|p| &p["id"]),
            "videos": named("video"), "audios": named("audio"), "vertical": rec::upright(&all, &c.video).is_some() },
        "servers": app.servers.read().unwrap().iter().map(|s| json!({ "id": s["id"], "name": s["name"] })).collect::<Vec<_>>(),
        "told": *app.told.lock().unwrap(),
        "guide": guide::view(app),
        "next": show.and_then(|s| screen::next(app, s)),
        "day": app.day.read().unwrap().plans,
        "known": c.known.iter().take(120).collect::<Vec<_>>(),
        "casts": show.map(|s| dests::casts(app, s).into_iter().map(|d| d.1).collect::<Vec<_>>()),
        "review": takes::review(app),
        "zone": app.zone.read().unwrap().iana_name(),
    })
}

fn mark(v: &Value) -> String {
    let mut h = DefaultHasher::new();
    v.to_string().hash(&mut h);
    format!("{:x}", h.finish())
}

#[derive(Deserialize)]
struct Since {
    /// Une page de régie.
    #[serde(default)]
    desk: bool,
    #[serde(default)]
    v: String,
}

/// L'état, dès qu'il n'est plus celui que la page a (au plus 20 s).
async fn state(Room(s): Room, _me: User, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    let t = Instant::now();
    seen(&s, q.desk);
    loop {
        let a = s.clone();
        let state = blocking(move || view(&a)).await?;
        let v = mark(&state);
        if v != q.v || t.elapsed() > Duration::from_secs(20) {
            let state = if v == q.v { Value::Null } else { state };
            return Ok(Json(json!({ "v": v, "now": now_ms(), "state": state })));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[derive(Deserialize)]
struct Run {
    on: bool,
    /// Le serveur est chargé, on lance quand même.
    #[serde(default)]
    force: bool,
}

async fn run(Room(s): Room, me: User, Json(b): Json<Run>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::RUN)?;
    blocking(move || {
        if !b.on {
            return takes::over(&s);
        }
        if !b.force && s.core.busy() {
            return Err("the server is busy".into());
        }
        takes::start(&s, &hand(&me), &me.display, None)
    })
    .await?
    .map_err(|e| (StatusCode::CONFLICT, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Cut {
    /// Vide : le plan suivant.
    #[serde(default)]
    cam: String,
}

async fn cut(Room(s): Room, me: User, Json(b): Json<Cut>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::CUT)?;
    engine::cut(&s, &b.cam).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

fn free(s: &App) -> ApiResult<()> {
    (!s.rolling()).then_some(()).ok_or((StatusCode::CONFLICT, "not while it is running".into()))
}

#[derive(Deserialize)]
struct New {
    name: String,
    /// Réglée comme celle-ci.
    #[serde(default)]
    like: String,
}

async fn add(Room(s): Room, me: User, Json(b): Json<New>) -> ApiResult<Json<Value>> {
    me.need(user::SHOWS)?;
    free(&s)?;
    let name = clean(&b.name, 60);
    if name.is_empty() {
        return Err(bad("a name is needed"));
    }
    let id = new_id();
    s.change(|c| {
        if c.shows.len() >= 200 {
            return Err("this is too many".into());
        }
        let like = c.shows.iter().find(|x| x.id == b.like).cloned().unwrap_or_default();
        c.shows.push(Show { id: id.clone(), name, last: 0, ..like });
        c.show = id.clone();
        Ok(())
    })?;
    Ok(Json(json!({ "id": id })))
}

async fn open(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::SHOWS)?;
    free(&s)?;
    s.change(|c| {
        c.shows.iter().any(|x| x.id == id).then_some(()).ok_or("this is no longer here")?;
        c.show = id.clone();
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_show(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::DROP)?;
    free(&s)?;
    s.change(|c| {
        c.shows.retain(|x| x.id != id);
        if c.show == id {
            c.show = c.shows.iter().max_by_key(|x| x.last).map(|x| x.id.clone()).unwrap_or_default();
        }
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Le droit de chaque réglage d'une émission.
fn right(k: &str) -> Option<&'static str> {
    Some(match k {
        "name" => user::SHOWS,
        "people" | "free" | "minutes" | "off" | "rare" | "sound" | "script" => user::PEOPLE,
        "sources" => user::SOURCES,
        "jingles" | "screens" => user::JINGLES,
        "lights" | "levels" => user::LIGHTS,
        "pace" | "manual" => user::PACE,
        "record" | "noiso" | "to" | "tall" => user::RECORD,
        "send" => user::SEND,
        "copy" => user::EXPORT,
        "dress" => user::DRESS,
        _ => return None,
    })
}

/// Un cadre qui n'en est pas un ne se garde pas.
fn framed(f: &mut String) {
    if f.len() != 14 || !f.bytes().all(|b| b.is_ascii_hexdigit()) {
        f.clear();
    }
}

/// La taille d'un gros plan.
fn sized(s: &mut String) {
    if !["tight", "mid", "loose"].contains(&s.as_str()) {
        s.clear();
    }
}

/// Une émission telle qu'elle peut être gardée.
fn fix(s: &mut Show, st: &hub::Studio) -> Result<(), String> {
    s.name = clean(&s.name, 60);
    if s.name.is_empty() {
        return Err("a name is needed".into());
    }
    if s.people.len() > 16
        || s.free.len() > 16
        || s.send.len() > 50
        || s.off.len() > 64
        || s.rare.len() > 64
        || s.jingles.len() > crate::media::MANY
        || s.screens.len() > 40
        || s.levels.len() > 256
        || s.noiso.len() > 64
        || s.to.len() > 64
        || s.to.values().any(|l| l.len() > 32)
        || s.dress.items.len() > 40
        || s.dress.titles.len() > 40
        || s.script.chars().count() > crate::model::SCRIPT
    {
        return Err("this is too many".into());
    }
    for p in &mut s.people {
        (p.name, p.role) = (clean(&p.name, 60), clean(&p.role, 80));
        if p.id.is_empty() || p.id.len() > 40 {
            p.id = new_id();
        }
        if p.remote {
            p.mic = p.cam.clone();
        }
        framed(&mut p.frame);
        sized(&mut p.size);
    }
    for f in &mut s.free {
        framed(&mut f.frame);
        sized(&mut f.size);
    }
    s.sit(st);
    // Sans durée prévue : 0.
    s.minutes = s.minutes.min(600);
    s.sources.retain(|id, how| id.len() <= 80 && insert::Doc::of(how) != insert::Doc::Off);
    s.copy.dir = takes::clean_dir(&s.copy.dir)?;
    if !["calm", "normal", "fast"].contains(&s.pace.as_str()) {
        s.pace = "normal".into();
    }
    for j in &mut s.jingles {
        j.name = clean(&j.name, 60);
        if !["", "side"].contains(&j.place.as_str()) && !j.place.starts_with("wall:") {
            j.place.clear();
        }
        j.settle();
    }
    s.levels.values_mut().for_each(|v| *v = (*v).min(100));
    s.dress.titles.iter_mut().for_each(|t| *t = clean(t, 120));
    s.dress.titles.retain(|t| !t.is_empty());
    // Jamais l'emporte sur parfois.
    let off = std::mem::take(&mut s.rare);
    s.rare = off.into_iter().filter(|c| !s.off.contains(c)).collect();
    s.record.retain(|r| RECORDS.contains(&r.as_str()));
    Ok(())
}

async fn edit(
    Room(s): Room,
    me: User,
    Path(id): Path<String>,
    Json(b): Json<Map<String, Value>>,
) -> ApiResult<StatusCode> {
    for k in b.keys() {
        let r = right(k).ok_or_else(|| bad("this setting does not exist"))?;
        if r == user::PACE {
            me.need_air(&s, r)?;
        } else {
            me.need(r)?;
        }
    }
    if ["record", "noiso", "to", "tall"].iter().any(|k| b.contains_key(*k)) {
        free(&s)?;
    }
    let levels = b.contains_key("levels") || b.contains_key("lights");
    let scene = b.get("lights").and_then(|v| v.as_str()).map(str::to_string);
    let jingles = b.contains_key("jingles");
    let st = s.studio();
    s.change(|c| {
        let x = c.shows.iter_mut().find(|x| x.id == id).ok_or("this is no longer here")?;
        let mut v = serde_json::to_value(&*x).map_err(|e| e.to_string())?;
        for (k, n) in b {
            v[k] = n;
        }
        let mut new: Show = serde_json::from_value(v).map_err(|_| "this setting is not valid".to_string())?;
        // Un média se garde, se renomme, se range ; son fichier ne vient que d'un envoi.
        new.jingles.retain_mut(|j| {
            let was = x.jingles.iter().find(|w| w.id == j.id);
            was.is_some_and(|w| {
                let j2 = std::mem::take(j);
                *j = Jingle {
                    name: j2.name,
                    kind: j2.kind,
                    place: j2.place,
                    repeat: j2.repeat,
                    auto: j2.auto,
                    // Un clip d'Air n'a pas de fichier ici : lui seul le lit.
                    player: if w.clip.is_empty() { j2.player } else { w.player.clone() },
                    ..w.clone()
                };
                true
            })
        });
        fix(&mut new, &st)?;
        *x = new;
        Ok(())
    })?;
    s.dests.wake.ring();
    if levels && me.airs(&s) {
        s.dim();
    }
    if jingles {
        insert::sweep(&s.data_dir, &s.config().shows);
    }
    // Le studio est allumé : l'ambiance choisie se voit tout de suite.
    if let Some(l) = scene.filter(|l| !l.is_empty() && s.lit() && me.airs(&s)) {
        blocking(move || s.light(&l)).await?.map_err(clash)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Do {
    /// `on`, `again`, `skip`, `off`, `stay`.
    what: String,
}

async fn power(Room(s): Room, me: User, Json(b): Json<Do>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::POWER)?;
    blocking(move || power::act(&s, &b.what)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

/// L'automatique reprend la main.
async fn auto(Room(s): Room, me: User) -> ApiResult<StatusCode> {
    me.need_air(&s, user::PACE)?;
    engine::auto(&s)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Show1 {
    #[serde(default)]
    id: String,
    /// `full`, `side` ; vide : retiré.
    #[serde(default)]
    how: String,
}

/// Une autre source, en grand ou à côté.
async fn source(Room(s): Room, me: User, Json(b): Json<Show1>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::SOURCES)?;
    insert::show(&s, &b.id, insert::Doc::of(&b.how)).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une chose par son identifiant (vide : aucune).
#[derive(Deserialize)]
struct Pick {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
struct Launch {
    #[serde(default)]
    id: String,
    #[serde(default)]
    repeat: bool,
}

async fn jingle(Room(s): Room, me: User, Json(b): Json<Launch>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::JINGLE)?;
    *s.hand.lock().unwrap() = hand(&me);
    blocking(move || insert::play(&s, &b.id, b.repeat)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn lights(Room(s): Room, me: User, Json(b): Json<Pick>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::LIGHTS)?;
    blocking(move || s.light(&b.id)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct In {
    #[serde(rename = "in")]
    enter: bool,
}

async fn guest(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<In>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::GUESTS)?;
    let go = if b.enter { calls::enter } else { calls::leave };
    blocking(move || go(&s, &id, &hand(&me))).await?.map_err(|e| if e.0 == 409 { clash(e.1) } else { call(e) })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn guest_snap(Room(s): Room, _me: User, Path(id): Path<String>) -> ApiResult<Response> {
    let b = blocking(move || calls::snap(&s, &id)).await?.ok_or_else(gone)?;
    let mut r = Response::new(Body::from(b));
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}

#[derive(Deserialize)]
struct Setup {
    video: Option<String>,
    audio: Option<String>,
}

async fn setup(Room(s): Room, me: User, Json(b): Json<Setup>) -> ApiResult<StatusCode> {
    me.need(user::SETUP)?;
    free(&s)?;
    s.change(|c: &mut Config| {
        c.video = b.video.unwrap_or_else(|| c.video.clone());
        c.audio = b.audio.unwrap_or_else(|| c.audio.clone());
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Le prompteur : le montrer, le lancer, l'arrêter, sa vitesse, où il en est.
async fn prompter(Room(s): Room, me: User, Json(b): Json<prompt::Ask>) -> ApiResult<StatusCode> {
    me.need(user::RUN)?;
    prompt::ask(&s, &b);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Element {
    id: String,
    on: bool,
    #[serde(default)]
    text: String,
    /// La personne dont c'est le nom.
    #[serde(default)]
    who: String,
}

/// Un élément de l'habillage à l'image, ou retiré.
async fn element(Room(s): Room, me: User, Json(b): Json<Element>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::DRESS)?;
    let h = hand(&me);
    *s.hand.lock().unwrap() = h.clone();
    blocking(move || {
        if !b.on {
            return dress::remove(&s, &h, &b.id);
        }
        let c = s.config();
        let p = c.current().and_then(|x| x.people.iter().find(|p| p.id == b.who));
        dress::take(&s, &h, &b.id, &clean(&b.text, 120), p)
    })
    .await?
    .map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Les voies d'Air et leurs clips.
async fn air(Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    let l = blocking(move || player::air(&s, &hand(&me))).await?;
    Ok(Json(match l {
        Ok(l) => json!({ "channels": l }),
        Err(e) => json!({ "channels": [], "error": e.1 }),
    }))
}

#[derive(Deserialize)]
struct Clip {
    channel: String,
    clip: String,
}

/// Un clip de la playlist d'Air devient un média de l'émission ; Air le lira.
async fn air_clip(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<Clip>) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    let h = hand(&me);
    let l = blocking({
        let s = s.clone();
        move || player::air(&s, &h)
    })
    .await?
    .map_err(|e| clash(format!("Air : {}", e.1)))?;
    let ch = l.iter().find(|c| c["id"] == b.channel).ok_or_else(gone)?;
    if ch["input"].is_null() {
        return Err(bad("this channel of Air is not connected to the studio"));
    }
    let i = ch["clips"].as_array().and_then(|l| l.iter().find(|i| i["id"] == b.clip)).ok_or_else(gone)?;
    let j = Jingle {
        id: new_id(),
        name: clean(i["name"].as_str().unwrap_or("Clip"), 60),
        kind: "in".into(),
        video: true,
        ms: i["ms"].as_i64().unwrap_or(0),
        player: format!("air:{}", b.channel),
        clip: b.clip,
        ..Jingle::default()
    };
    let new = j.id.clone();
    s.change(|c| {
        let x = c.shows.iter_mut().find(|x| x.id == id).ok_or("this is no longer here")?;
        if x.jingles.len() >= crate::media::MANY {
            return Err("this is too many".into());
        }
        x.jingles.push(j);
        Ok(())
    })?;
    Ok(Json(json!({ "id": new })))
}

/// Les éléments de Graphics.
async fn items(Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::DRESS)?;
    let l = blocking(move || dress::items(&s.core, &hand(&me))).await?;
    Ok(Json(match l {
        Ok(l) => json!({ "items": l }),
        Err(e) => json!({ "items": [], "error": e.1 }),
    }))
}

async fn list(Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::FILES)?;
    let mut l = s.takes.all();
    // La taille de ce qui s'écrit encore.
    for t in &mut l {
        let d = s.takes.folder(&t.id);
        for i in t.items.iter_mut().filter(|i| i.busy) {
            i.size = d.join(&i.file).metadata().map_or(0, |m| m.len());
        }
    }
    Ok(Json(json!({ "takes": l })))
}

/// À l'improviste : un tournage prêt à partir, sans émission préparée.
async fn improvise(Room(s): Room, me: User) -> ApiResult<StatusCode> {
    me.need(user::RUN)?;
    free(&s)?;
    guide::improvise(&s)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une personne s'essaie (vide : plus personne).
#[derive(Deserialize)]
struct Who {
    #[serde(default)]
    who: String,
    #[serde(default)]
    page: String,
}

async fn try_out(Room(s): Room, me: User, Json(b): Json<Who>) -> ApiResult<StatusCode> {
    me.need(user::PEOPLE)?;
    guide::try_out(&s, &b.who, &b.page);
    Ok(StatusCode::NO_CONTENT)
}

/// Le doigt qui cadre : de gauche à droite, de bas en haut, plus large ou plus serré (-1 à 1) ; redit tant qu'il
/// reste posé.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Move {
    who: String,
    cam: String,
    x: f32,
    y: f32,
    zoom: f32,
}

async fn frame(Room(s): Room, me: User, Json(b): Json<Move>) -> ApiResult<StatusCode> {
    me.need(user::PEOPLE)?;
    guide::frame(&s, &b.who, &b.cam, [b.x, b.y, b.zoom]).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Une émission du parcours. Vide : `id`, une nouvelle ; `plan`, elle n'est pas dans Newsroom.
#[derive(Deserialize)]
struct Begin {
    #[serde(default)]
    id: String,
    #[serde(default)]
    plan: String,
    name: String,
    people: usize,
    #[serde(default)]
    minutes: u32,
    #[serde(default)]
    sources: std::collections::BTreeMap<String, String>,
    /// Réglée comme cette émission habituelle.
    #[serde(default)]
    like: String,
}

#[derive(Deserialize)]
struct Keep {
    name: String,
}

/// L'émission se garde pour la prochaine fois : ses réglages, sans personne ni vidéo. Le même nom la remplace.
async fn keep(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<Keep>) -> ApiResult<StatusCode> {
    me.need(user::SHOWS)?;
    let name = clean(&b.name, 60);
    if name.is_empty() {
        return Err(bad("a name is needed"));
    }
    s.change(|c| {
        let mut new = c.shows.iter().find(|x| x.id == id).ok_or("this is no longer here")?.bare();
        let had = c.shows.iter().find(|x| !x.quick && x.id != id && crate::model::same(&x.name, &name));
        (new.id, new.last) = had.map_or_else(|| (new_id(), now_ms()), |x| (x.id.clone(), x.last.max(1)));
        c.shows.retain(|x| x.id != new.id);
        new.name = name;
        c.shows.push(new);
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn begin(Room(s): Room, me: User, Json(b): Json<Begin>) -> ApiResult<Json<Value>> {
    me.need(user::RUN)?;
    free(&s)?;
    let name = clean(&b.name, 60);
    if name.is_empty() {
        return Err(bad("a name is needed"));
    }
    let mut sources = b.sources;
    sources.retain(|id, how| id.len() <= 80 && insert::Doc::of(how) != insert::Doc::Off);
    let (people, minutes) = (b.people.clamp(1, 16), b.minutes.min(600));
    let w = Wish { id: b.id, name, people, minutes, sources, like: b.like, ..Wish::default() };
    let id = guide::begin(&s, &b.plan, w)?;
    s.dests.wake.ring();
    Ok(Json(json!({ "id": id })))
}

/// Le cadre d'une personne : au doigt, ou la caméra la suit.
#[derive(Deserialize)]
struct Framing {
    who: String,
    auto: bool,
    #[serde(default)]
    size: String,
}

async fn framing(Room(s): Room, me: User, Json(mut b): Json<Framing>) -> ApiResult<StatusCode> {
    me.need(user::PEOPLE)?;
    sized(&mut b.size);
    guide::framing(&s, &b.who, b.auto, &b.size)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Go {
    #[serde(default)]
    live: bool,
    #[serde(default)]
    force: bool,
}

pub fn clash(e: String) -> (StatusCode, String) {
    (StatusCode::CONFLICT, e)
}

async fn count(Room(s): Room, me: User, Json(b): Json<Go>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::RUN)?;
    blocking(move || {
        if !b.force && s.core.busy() {
            return Err("the server is busy".into());
        }
        guide::count(&s, hand(&me), me.display.clone(), b.live)
    })
    .await?
    .map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn uncount(Room(s): Room, me: User) -> ApiResult<StatusCode> {
    me.need_air(&s, user::RUN)?;
    if s.rolling() {
        return Err(clash("it is already running".into()));
    }
    guide::uncount(&s);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Note {
    /// `redo` ou `good`.
    kind: String,
}

async fn note(Room(s): Room, me: User, Json(b): Json<Note>) -> ApiResult<StatusCode> {
    me.need(user::REDO)?;
    if !["redo", "good"].contains(&b.kind.as_str()) {
        return Err(bad("this setting is not valid"));
    }
    blocking(move || guide::mark(&s, &b.kind)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn undo(Room(s): Room, me: User) -> ApiResult<StatusCode> {
    me.need(user::REDO)?;
    guide::undo(&s).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn hold(Room(s): Room, me: User, Json(b): Json<Run>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::HOLD)?;
    blocking(move || guide::hold(&s, b.on)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Guest {
    name: String,
    #[serde(default)]
    role: String,
    /// Call lui écrit ; vide : on lui donne le lien.
    #[serde(default)]
    email: String,
}

fn call(e: crate::core::No) -> (StatusCode, String) {
    let code = if e.0 == 403 { StatusCode::FORBIDDEN } else { StatusCode::BAD_GATEWAY };
    (code, format!("Call : {}", if e.0 == 403 { "pas permis" } else { &e.1 }))
}

/// Un invité à distance : une invitation de Call, sur un de ses canaux reliés à Studio et encore libre.
async fn invite(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<Guest>) -> ApiResult<Json<Value>> {
    me.need(user::INVITE)?;
    let (name, role) = (clean(&b.name, 60), clean(&b.role, 80));
    if name.is_empty() {
        return Err(bad("a name is needed"));
    }
    blocking(move || {
        let c = s.config();
        let x = c.shows.iter().find(|x| x.id == id).ok_or_else(gone)?;
        let used = |i: &str| x.people.iter().any(|p| p.cam == i);
        let place = c.inputs.iter().filter(|i| !used(&i.id)).find_map(|i| Some((i.id.clone(), calls::canal(i)?)));
        let (input, n) = place.ok_or_else(|| bad("no call channel is free"))?;
        let mut ask = json!({ "name": name, "role": role, "target": n, "show": x.name });
        if !b.email.trim().is_empty() {
            ask["email"] = json!(b.email.trim());
        }
        let v = s.core.ask("call", "POST", "/api/invites", Some(&ask), Some(&hand(&me))).map_err(call)?;
        let p = Person {
            id: new_id(),
            name,
            role,
            remote: true,
            cam: input.clone(),
            mic: input,
            invite: v["id"].as_str().unwrap_or("").into(),
            ..Person::default()
        };
        let person = p.id.clone();
        s.change(|c| {
            let x = c.shows.iter_mut().find(|x| x.id == id).ok_or("this is no longer here")?;
            x.people.push(p);
            Ok(())
        })?;
        Ok(Json(json!({ "person": person, "link": v["link"] })))
    })
    .await?
}

fn invited(s: &App, show: &str, person: &str) -> ApiResult<Person> {
    let c = s.config();
    let p = c.shows.iter().find(|x| x.id == show).and_then(|x| x.people.iter().find(|p| p.id == person));
    p.cloned().ok_or_else(gone)
}

/// Le lien d'un invité, pour le lui redonner.
async fn link(Room(s): Room, me: User, Path((id, p)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    me.need(user::INVITE)?;
    let p = invited(&s, &id, &p)?;
    let path = format!("/api/invites/{}/link", crate::core::enc(&p.invite));
    blocking(move || s.core.ask("call", "GET", &path, None, Some(&hand(&me))).map(Json).map_err(call)).await?
}

#[derive(Deserialize)]
struct Mail {
    email: String,
}

/// Son lien lui part par e-mail, tout de suite ; renvoyé, c'est le même.
async fn mail(
    Room(s): Room,
    me: User,
    Path((id, p)): Path<(String, String)>,
    Json(b): Json<Mail>,
) -> ApiResult<StatusCode> {
    me.need(user::INVITE)?;
    let p = invited(&s, &id, &p)?;
    let path = format!("/api/invites/{}", crate::core::enc(&p.invite));
    let ask = json!({ "email": b.email.trim(), "send": "now" });
    blocking(move || s.core.ask("call", "PATCH", &path, Some(&ask), Some(&hand(&me))).map_err(call)).await??;
    Ok(StatusCode::NO_CONTENT)
}

/// Il ne vient plus : son lien ne marche plus.
async fn uninvite(Room(s): Room, me: User, Path((id, p)): Path<(String, String)>) -> ApiResult<StatusCode> {
    me.need(user::INVITE)?;
    let who = invited(&s, &id, &p)?;
    blocking(move || {
        if !who.invite.is_empty() {
            let path = format!("/api/invites/{}/revoke", crate::core::enc(&who.invite));
            match s.core.ask("call", "POST", &path, Some(&json!({})), Some(&hand(&me))) {
                Err(e) if e.0 != 404 => return Err(call(e)),
                _ => {}
            }
        }
        s.change(|c| {
            c.shows.iter_mut().filter(|x| x.id == id).for_each(|x| x.people.retain(|x| x.id != p));
            Ok(())
        })?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await?
}

async fn address(State(h): State<Arc<Hub>>, Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::SETUP)?;
    Ok(Json(json!({ "path": s.door(&h.slug(&s)), "still": mix::still(&s.data_dir).is_file() })))
}

/// Une nouvelle adresse : l'ancienne ne marche plus.
async fn readdress(h: State<Arc<Hub>>, Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::SETUP)?;
    screen::renew(&s)?;
    address(h, Room(s), me).await
}

async fn still(Room(s): Room, _me: User, r: Request) -> Response {
    serve(mix::still(&s.data_dir), r).await
}

/// L'image d'attente : un PNG ou un JPEG, gardé en 1920 × 1080.
async fn set_still(Room(s): Room, me: User, b: axum::body::Bytes) -> ApiResult<StatusCode> {
    me.need(user::SETUP)?;
    let codec = match &b[..] {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, ..] => "mjpeg",
        _ => return Err(bad("this is not a PNG or a JPEG picture")),
    };
    blocking(move || {
        let (to, tmp) = (mix::still(&s.data_dir), s.data_dir.join("attente.new.png"));
        let vf = "scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080,setsar=1";
        let mut p = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "image2pipe", "-c:v", codec, "-i", "pipe:0"])
            .args(["-vf", vf, "-frames:v", "1", "-pix_fmt", "rgb24"])
            .arg(&tmp)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut i) = p.stdin.take() {
            let _ = std::io::Write::write_all(&mut i, &b);
        }
        if !p.wait().is_ok_and(|s| s.success()) {
            let _ = std::fs::remove_file(&tmp);
            return Err("this is not a PNG or a JPEG picture".to_string());
        }
        std::fs::rename(&tmp, &to).map_err(|e| e.to_string())
    })
    .await?
    .map_err(|e| bad(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_still(Room(s): Room, me: User) -> ApiResult<StatusCode> {
    me.need(user::SETUP)?;
    let _ = std::fs::remove_file(mix::still(&s.data_dir));
    Ok(StatusCode::NO_CONTENT)
}

async fn one(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    me.need(user::FILES)?;
    Ok(Json(json!(s.takes.get(&id).ok_or_else(gone)?)))
}

async fn wave(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    me.need(user::FILES)?;
    Ok(Json(blocking(move || finish::wave(&s, &id)).await?.map_err(clash)?))
}

#[derive(Deserialize)]
struct Remark {
    on: Option<bool>,
    from: Option<i64>,
    to: Option<i64>,
}

/// Un passage remis ou retiré, une coupe déplacée.
async fn remark(
    Room(s): Room,
    me: User,
    Path((id, m)): Path<(String, String)>,
    Json(b): Json<Remark>,
) -> ApiResult<StatusCode> {
    me.need(user::FINISH)?;
    let t = s.takes.get(&id).ok_or_else(gone)?;
    if t.end == 0 || t.made.state == "busy" {
        return Err(clash("the show is already being made".into()));
    }
    s.takes.mark(&id, &m, |m| {
        let (from, to) = (b.from.unwrap_or(m.from).max(0), b.to.unwrap_or(m.to));
        if to - from >= 200 {
            (m.from, m.to) = (from, to);
        }
        m.on = b.on.unwrap_or(m.on);
    });
    Ok(StatusCode::NO_CONTENT)
}

async fn finish(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::FINISH)?;
    blocking(move || finish::start(&s, &id, &me.display)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::REMOVE)?;
    let by = me.display.clone();
    blocking(move || s.takes.remove(&id).inspect(|()| tracing::info!("{by} removed the take {id}")))
        .await?
        .map_err(|e| bad(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct To {
    items: Vec<String>,
    server: String,
    #[serde(default)]
    dir: String,
}

async fn send(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<To>) -> ApiResult<StatusCode> {
    me.need(user::EXPORT)?;
    blocking(move || b.items.iter().try_for_each(|i| takes::send(&s, &id, i, &b.server, &b.dir)))
        .await?
        .map_err(|e| bad(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn serve(p: PathBuf, r: Request) -> Response {
    let mut a = ServeFile::new(p).oneshot(r).await.map_or_else(|e| match e {}, |a| a.map(Body::new));
    a.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    a.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    a
}

/// Un nom dans un en-tête HTTP (RFC 5987).
fn percent(s: &str) -> String {
    crate::core::enc(s)
}

/// `play` (dans la page) ou `file` (à télécharger).
async fn file(
    Room(s): Room,
    me: User,
    Path((id, item, what)): Path<(String, String, String)>,
    r: Request,
) -> ApiResult<Response> {
    me.need(if what == "file" { user::DOWNLOAD } else { user::FILES })?;
    let (p, t, i) = s.takes.path(&id, &item).ok_or_else(gone)?;
    let mut a = serve(p, r).await;
    if what == "file" {
        let name = takes::sent_name(&t, &i);
        if let Ok(h) = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{}", percent(&name))) {
            a.headers_mut().insert(header::CONTENT_DISPOSITION, h);
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_its_right() {
        let v = serde_json::to_value(Show::default()).unwrap();
        for k in v.as_object().unwrap().keys().filter(|k| !["id", "last", "quick"].contains(&k.as_str())) {
            assert!(right(k).is_some(), "{k}");
        }
        assert!(right("id").is_none() && right("last").is_none() && right("quick").is_none());
    }

    #[test]
    fn a_show_is_kept_clean() {
        let p = crate::model::Person { name: " Ann  Lee ".into(), remote: true, cam: "c".into(), ..Default::default() };
        let mut s = Show {
            name: "Le Club".into(),
            people: vec![p],
            pace: "x".into(),
            record: vec!["pgm".into(), "?".into()],
            ..Show::default()
        };
        let st = hub::Studio::home();
        fix(&mut s, &st).unwrap();
        assert_eq!((s.people[0].name.as_str(), s.people[0].mic.as_str(), s.pace.as_str()), ("Ann Lee", "c", "normal"));
        assert_eq!(s.record, ["pgm"]);
        assert!(!s.people[0].id.is_empty() && fix(&mut Show::default(), &st).is_err());
    }
}
