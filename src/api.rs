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
    bad, blocking,
    core::Hand,
    dests, dress, engine, finish, guide, live, mix,
    model::{clean, Config, Input, Person, Show, RECORDS},
    new_id, now_ms, rec, screen, takes,
    user::{self, User},
    ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/me", get(me))
        .route("/api/state", get(state))
        .route("/api/live", get(live::open))
        .route("/api/run", post(run))
        .route("/api/cut", post(cut))
        .route("/api/shows", post(add))
        .route("/api/shows/{id}", patch(edit).delete(drop_show))
        .route("/api/shows/{id}/open", post(open))
        .route("/api/setup", patch(setup))
        .route("/api/dress", get(items))
        .route("/api/takes", get(list))
        .route("/api/guide/now", post(improvise))
        .route("/api/guide/test", post(try_out))
        .route("/api/guide/count", post(count).delete(uncount))
        .route("/api/guide/mark", post(note))
        .route("/api/guide/redo", delete(undo))
        .route("/api/guide/hold", post(hold))
        .route("/api/shows/{id}/invites", post(invite))
        .route("/api/shows/{id}/invites/{person}", get(link).delete(uninvite))
        .route("/api/screen", get(address).post(readdress))
        .route("/api/still", get(still).put(set_still).delete(drop_still))
        .route("/api/takes/{id}", get(one).delete(remove))
        .route("/api/takes/{id}/wave", get(wave))
        .route("/api/takes/{id}/marks/{mark}", patch(remark))
        .route("/api/takes/{id}/finish", post(finish))
        .route("/api/takes/{id}/send", post(send))
        .route("/api/takes/{id}/{item}/{what}", get(file))
        // L'image d'attente est une photo.
        .layer(axum::extract::DefaultBodyLimit::max(24 << 20))
}

fn gone() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "this is no longer here".into())
}

fn hand(me: &User) -> Hand {
    Hand { user: me.id.clone(), station: me.station.clone() }
}

async fn me(headers: HeaderMap, me: User) -> Json<Value> {
    Json(json!({
        "user": me,
        "rights": user::RIGHTS.iter().filter(|r| me.can(r)).collect::<Vec<_>>(),
        "airs": me.airs(),
        "version": env!("CARGO_PKG_VERSION"),
        "cockpit": headers.get("x-strata-cockpit").and_then(|v| v.to_str().ok()),
    }))
}

/// Tout ce que montrent les pages, sauf les niveaux et les images.
fn view(app: &App) -> Value {
    let c = app.config();
    let a = app.air.lock().unwrap();
    let inputs: Vec<Value> = c
        .inputs
        .iter()
        .map(|i| {
            let f = app.feeds.get(&i.id);
            let (video, audio) = f.as_ref().map_or((false, false), |f| (f.source.video.is_some(), !f.source.audio.is_empty()));
            json!({ "id": i.id, "name": i.name, "video": video, "audio": audio, "ok": a.signal.contains(&i.id),
                "channels": f.map_or(0, |f| f.levels.read().unwrap().len()), "app": i.source.split('/').nth(1).filter(|_| i.source.starts_with("plugin/")) })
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
    json!({
        "inputs": inputs,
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
        "day": *app.day.read().unwrap(),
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
    #[serde(default)]
    v: String,
}

/// L'état, dès qu'il n'est plus celui que la page a (au plus 20 s).
async fn state(State(s): State<Arc<App>>, _me: User, Query(q): Query<Since>) -> ApiResult<Json<Value>> {
    let t = Instant::now();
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

async fn run(State(s): State<Arc<App>>, me: User, Json(b): Json<Run>) -> ApiResult<StatusCode> {
    me.need_air(user::RUN)?;
    blocking(move || {
        if !b.on {
            takes::stop(&s)?;
            if s.dests.ahead.load(Ordering::SeqCst) {
                guide::tail(&s);
            }
            return Ok(());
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

async fn cut(State(s): State<Arc<App>>, me: User, Json(b): Json<Cut>) -> ApiResult<StatusCode> {
    me.need_air(user::CUT)?;
    if !b.cam.is_empty() && !s.air.lock().unwrap().signal.contains(&b.cam) {
        return Err((StatusCode::CONFLICT, "this camera has no picture".into()));
    }
    let ask = if b.cam.is_empty() { engine::Ask::Next } else { engine::Ask::Cut(b.cam) };
    s.asks.lock().unwrap().push(ask);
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

async fn add(State(s): State<Arc<App>>, me: User, Json(b): Json<New>) -> ApiResult<Json<Value>> {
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

async fn open(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::SHOWS)?;
    free(&s)?;
    s.change(|c| {
        c.shows.iter().any(|x| x.id == id).then_some(()).ok_or("this is no longer here")?;
        c.show = id.clone();
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_show(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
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
        "people" | "free" | "minutes" | "off" | "sound" => user::PEOPLE,
        "pace" | "manual" => user::PACE,
        "record" => user::RECORD,
        "send" => user::SEND,
        "copy" => user::EXPORT,
        "dress" => user::DRESS,
        _ => return None,
    })
}

/// Une émission telle qu'elle peut être gardée.
fn fix(s: &mut Show) -> Result<(), String> {
    s.name = clean(&s.name, 60);
    if s.name.is_empty() {
        return Err("a name is needed".into());
    }
    if s.people.len() > 16 || s.free.len() > 16 || s.send.len() > 50 || s.off.len() > 64 {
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
    }
    s.minutes = s.minutes.clamp(1, 600);
    s.copy.dir = takes::clean_dir(&s.copy.dir)?;
    if !["calm", "normal", "fast"].contains(&s.pace.as_str()) {
        s.pace = "normal".into();
    }
    s.record.retain(|r| RECORDS.contains(&r.as_str()));
    Ok(())
}

async fn edit(
    State(s): State<Arc<App>>,
    me: User,
    Path(id): Path<String>,
    Json(b): Json<Map<String, Value>>,
) -> ApiResult<StatusCode> {
    for k in b.keys() {
        let r = right(k).ok_or_else(|| bad("this setting does not exist"))?;
        if r == user::PACE {
            me.need_air(r)?;
        } else {
            me.need(r)?;
        }
    }
    if b.contains_key("record") {
        free(&s)?;
    }
    s.change(|c| {
        let x = c.shows.iter_mut().find(|x| x.id == id).ok_or("this is no longer here")?;
        let mut v = serde_json::to_value(&*x).map_err(|e| e.to_string())?;
        for (k, n) in b {
            v[k] = n;
        }
        let mut new: Show = serde_json::from_value(v).map_err(|_| "this setting is not valid".to_string())?;
        fix(&mut new)?;
        *x = new;
        Ok(())
    })?;
    s.dests.wake.ring();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Setup {
    video: Option<String>,
    audio: Option<String>,
}

async fn setup(State(s): State<Arc<App>>, me: User, Json(b): Json<Setup>) -> ApiResult<StatusCode> {
    me.need(user::SETUP)?;
    free(&s)?;
    s.change(|c: &mut Config| {
        c.video = b.video.unwrap_or_else(|| c.video.clone());
        c.audio = b.audio.unwrap_or_else(|| c.audio.clone());
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Les éléments de Graphics qui peuvent porter un nom.
async fn items(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    me.need(user::DRESS)?;
    let l = blocking(move || dress::items(&s.core, &hand(&me))).await?;
    Ok(Json(match l {
        Ok(l) => json!({ "items": l }),
        Err(e) => json!({ "items": [], "error": e.1 }),
    }))
}

async fn list(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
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
async fn improvise(State(s): State<Arc<App>>, me: User) -> ApiResult<StatusCode> {
    me.need(user::RUN)?;
    free(&s)?;
    let signal = s.air.lock().unwrap().signal.clone();
    let seen = |i: &&Input| signal.contains(&i.id);
    let has = |i: &Input| s.feeds.get(&i.id).map(|f| (f.source.video.is_some(), !f.source.audio.is_empty()));
    let c = s.config();
    let cams = c.inputs.iter().filter(|i| !i.source.starts_with("plugin/graphics/"));
    let faces: Vec<String> =
        cams.clone().filter(seen).filter(|i| has(i) == Some((true, true))).map(|i| i.id.clone()).collect();
    let sound = cams.clone().find(|i| has(i) == Some((false, true))).map(|i| i.id.clone());
    s.change(|c| {
        c.improvise(&faces, sound);
        Ok(())
    })?;
    *s.guide.lock().unwrap() = Default::default();
    Ok(StatusCode::NO_CONTENT)
}

/// Une personne s'essaie (vide : plus personne).
#[derive(Deserialize)]
struct Who {
    #[serde(default)]
    who: String,
}

async fn try_out(State(s): State<Arc<App>>, me: User, Json(b): Json<Who>) -> ApiResult<StatusCode> {
    me.need(user::PEOPLE)?;
    let mut g = s.guide.lock().unwrap();
    // L'écran du plateau revient au tournage du jour.
    g.ended = 0;
    if !b.who.is_empty() && g.tests.get(&b.who).is_none_or(|t| t.state != "ok") {
        g.tests.insert(b.who.clone(), guide::Test::fresh());
    }
    g.who = b.who;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Go {
    #[serde(default)]
    live: bool,
    #[serde(default)]
    force: bool,
}

fn clash(e: String) -> (StatusCode, String) {
    (StatusCode::CONFLICT, e)
}

async fn count(State(s): State<Arc<App>>, me: User, Json(b): Json<Go>) -> ApiResult<StatusCode> {
    me.need_air(user::RUN)?;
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

async fn uncount(State(s): State<Arc<App>>, me: User) -> ApiResult<StatusCode> {
    me.need_air(user::RUN)?;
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

async fn note(State(s): State<Arc<App>>, me: User, Json(b): Json<Note>) -> ApiResult<StatusCode> {
    me.need(user::REDO)?;
    if !["redo", "good"].contains(&b.kind.as_str()) {
        return Err(bad("this setting is not valid"));
    }
    blocking(move || guide::mark(&s, &b.kind)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn undo(State(s): State<Arc<App>>, me: User) -> ApiResult<StatusCode> {
    me.need(user::REDO)?;
    guide::undo(&s).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn hold(State(s): State<Arc<App>>, me: User, Json(b): Json<Run>) -> ApiResult<StatusCode> {
    me.need_air(user::HOLD)?;
    blocking(move || guide::hold(&s, b.on)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Guest {
    name: String,
    #[serde(default)]
    role: String,
}

fn call(e: crate::core::No) -> (StatusCode, String) {
    let code = if e.0 == 403 { StatusCode::FORBIDDEN } else { StatusCode::BAD_GATEWAY };
    (code, format!("Call : {}", if e.0 == 403 { "pas permis" } else { &e.1 }))
}

/// Un invité à distance : une invitation de Call, sur un de ses canaux reliés à Studio et encore libre.
async fn invite(
    State(s): State<Arc<App>>,
    me: User,
    Path(id): Path<String>,
    Json(b): Json<Guest>,
) -> ApiResult<Json<Value>> {
    me.need(user::INVITE)?;
    let (name, role) = (clean(&b.name, 60), clean(&b.role, 80));
    if name.is_empty() {
        return Err(bad("a name is needed"));
    }
    blocking(move || {
        let c = s.config();
        let x = c.shows.iter().find(|x| x.id == id).ok_or_else(gone)?;
        let used = |i: &str| x.people.iter().any(|p| p.cam == i);
        let canal = |i: &Input| i.source.strip_prefix("plugin/call/")?.split('/').next()?.parse::<u8>().ok();
        let place = c.inputs.iter().filter(|i| !used(&i.id)).find_map(|i| Some((i.id.clone(), canal(i)?)));
        let (input, n) = place.ok_or_else(|| bad("no call channel is free"))?;
        let ask = json!({ "name": name, "role": role, "target": n, "show": x.name });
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
async fn link(State(s): State<Arc<App>>, me: User, Path((id, p)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    me.need(user::INVITE)?;
    let p = invited(&s, &id, &p)?;
    let path = format!("/api/invites/{}/link", crate::core::enc(&p.invite));
    blocking(move || s.core.ask("call", "GET", &path, None, Some(&hand(&me))).map(Json).map_err(call)).await?
}

/// Il ne vient plus : son lien ne marche plus.
async fn uninvite(State(s): State<Arc<App>>, me: User, Path((id, p)): Path<(String, String)>) -> ApiResult<StatusCode> {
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

async fn address(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    me.need(user::SETUP)?;
    Ok(Json(json!({ "path": format!("/e/{}", s.config().screen), "still": mix::still(&s.data_dir).is_file() })))
}

/// Une nouvelle adresse : l'ancienne ne marche plus.
async fn readdress(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    me.need(user::SETUP)?;
    s.change(|c| {
        c.screen = screen::code();
        Ok(())
    })?;
    address(State(s), me).await
}

async fn still(State(s): State<Arc<App>>, _me: User, r: Request) -> Response {
    serve(mix::still(&s.data_dir), r).await
}

/// L'image d'attente : un PNG ou un JPEG, gardé en 1920 × 1080.
async fn set_still(State(s): State<Arc<App>>, me: User, b: axum::body::Bytes) -> ApiResult<StatusCode> {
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

async fn drop_still(State(s): State<Arc<App>>, me: User) -> ApiResult<StatusCode> {
    me.need(user::SETUP)?;
    let _ = std::fs::remove_file(mix::still(&s.data_dir));
    Ok(StatusCode::NO_CONTENT)
}

async fn one(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    me.need(user::FILES)?;
    Ok(Json(json!(s.takes.get(&id).ok_or_else(gone)?)))
}

async fn wave(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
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
    State(s): State<Arc<App>>,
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

async fn finish(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    me.need(user::FINISH)?;
    blocking(move || finish::start(&s, &id, &me.display)).await?.map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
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

async fn send(State(s): State<Arc<App>>, me: User, Path(id): Path<String>, Json(b): Json<To>) -> ApiResult<StatusCode> {
    me.need(user::EXPORT)?;
    blocking(move || b.items.iter().try_for_each(|i| takes::send(&s, &id, i, &b.server, &b.dir)))
        .await?
        .map_err(|e| bad(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn serve(p: PathBuf, r: Request) -> Response {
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
    State(s): State<Arc<App>>,
    me: User,
    Path((id, item, what)): Path<(String, String, String)>,
    r: Request,
) -> ApiResult<Response> {
    me.need(if what == "file" { user::DOWNLOAD } else { user::FILES })?;
    let (p, t, i) = s.takes.path(&id, &item).ok_or_else(gone)?;
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let mut a = serve(p, r).await;
    if what == "file" {
        let name = takes::file_name(&format!("{} - {}", t.name, i.name), &ext);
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
        fix(&mut s).unwrap();
        assert_eq!((s.people[0].name.as_str(), s.people[0].mic.as_str(), s.pace.as_str()), ("Ann Lee", "c", "normal"));
        assert_eq!(s.record, ["pgm"]);
        assert!(!s.people[0].id.is_empty() && fix(&mut Show::default()).is_err());
    }
}
