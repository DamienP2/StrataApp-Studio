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
    dests, dress, engine, live, mix,
    model::{clean, Config, Show, RECORDS},
    new_id, now_ms, rec, takes,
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
        .route("/api/takes/{id}", delete(remove))
        .route("/api/takes/{id}/send", post(send))
        .route("/api/takes/{id}/{item}/{what}", get(file))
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
        "shows": c.shows.iter().map(|s| json!({ "id": s.id, "name": s.name, "last": s.last })).collect::<Vec<_>>(),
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
            return takes::stop(&s);
        }
        if !b.force && s.core.busy() {
            return Err("the server is busy".into());
        }
        takes::start(&s, &hand(&me), &me.display)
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
        "people" | "off" | "sound" => user::PEOPLE,
        "pace" | "manual" => user::PACE,
        "record" => user::RECORD,
        "send" => user::SEND,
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
    if s.people.len() > 16 || s.send.len() > 50 || s.off.len() > 64 {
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
        for k in v.as_object().unwrap().keys().filter(|k| !["id", "last"].contains(&k.as_str())) {
            assert!(right(k).is_some(), "{k}");
        }
        assert!(right("id").is_none() && right("last").is_none());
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
