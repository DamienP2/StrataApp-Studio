//! Les médias d'une émission : ce qu'on envoie d'une page, ce qu'on prend dans le MAM ([`crate::mam`]) ou sur un serveur de
//! fichiers permis à la lecture (`[reads]`). Chacun devient un fichier de l'émission : l'antenne ne dépend plus d'où il
//! vient.
use std::{
    path::{Path as File, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{Path, Query, Request},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    api::{clash, gone, serve},
    bad, blocking,
    core::{app_id, enc},
    hub::{Hub, Room},
    insert, mam,
    model::{clean, Jingle, KINDS},
    new_id, takes,
    user::{self, User},
    walls, ApiResult, App,
};

/// Le plus gros média, et combien une émission en garde.
const MOST: u64 = 4 << 30;
pub const MANY: usize = 60;

const VIDEOS: &str = "mxf mov mp4 m4v ts mts m2ts mpg mpeg m2v mkv avi webm wmv flv dv gxf";
const SOUNDS: &str = "wav mp3 m4a aac flac ogg opus aif aiff";
const PICTURES: &str = "jpg jpeg png tif tiff bmp webp";

pub fn routes() -> Router<Arc<Hub>> {
    Router::new()
        .route("/api/shows/{id}/jingles", post(upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/shows/{id}/media", post(take))
        .route("/api/media/{id}/thumb", get(thumb))
        .route("/api/mam", get(list))
        .route("/api/mam/{id}/thumb", get(poster))
        .route("/api/files", get(servers))
        .route("/api/files/{server}", get(entries))
        .route("/api/walls/{screen}", post(wall))
        .route("/api/decor/{file}", get(decor))
}

/// Ce que son nom dit de lui.
fn guess(name: &str, from: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| n.contains(w));
    if has(&["fond", "boucle", "loop", "background"]) {
        "back"
    } else if has(&["générique", "generique", "jingle", "virgule"]) || from.is_empty() {
        "jingle"
    } else {
        "in"
    }
}

/// Un fichier arrivé dans `jingles/` devient un média de l'émission ; refusé, il s'en va.
fn keep(s: &App, show: &str, mut j: Jingle, r: Result<(), String>) -> Result<String, String> {
    let file = insert::folder(&s.data_dir).join(&j.file);
    let r = r.and_then(|()| insert::read(&mut j, &file)).and_then(|()| {
        j.settle();
        let id = j.id.clone();
        insert::thumb(&s.data_dir, &j);
        s.change(|c| {
            c.shows.iter_mut().find(|x| x.id == show).ok_or("this is no longer here")?.jingles.push(j);
            Ok(id)
        })
        .map_err(|e| e.1)
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&file);
    }
    r
}

fn room(s: &App, show: &str) -> ApiResult<()> {
    let c = s.config();
    let x = c.shows.iter().find(|x| x.id == show).ok_or_else(gone)?;
    if x.jingles.len() >= MANY {
        return Err(bad("this is too many"));
    }
    Ok(())
}

fn fresh(name: &str, ext: &str, kind: &str) -> Jingle {
    let id = new_id();
    Jingle { file: format!("{id}.{ext}"), id, name: clean(name, 60), kind: kind.into(), ..Jingle::default() }
}

#[derive(Deserialize)]
struct Sent {
    name: String,
}

/// Envoyé par une page, au fil de l'eau.
async fn upload(
    Room(s): Room,
    me: User,
    Path(id): Path<String>,
    Query(q): Query<Sent>,
    b: Body,
) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    room(&s, &id)?;
    let (stem, ext) = q.name.rsplit_once('.').unwrap_or((&q.name, ""));
    let ext: String = ext.chars().filter(char::is_ascii_alphanumeric).take(5).collect::<String>().to_lowercase();
    let sound = ["wav", "mp3", "m4a", "aac", "flac", "ogg", "opus", "aif", "aiff"].contains(&ext.as_str());
    let kind = guess(stem, if sound { "" } else { "video" });
    let j = fresh(stem, if ext.is_empty() { "bin" } else { &ext }, kind);
    let r = receive(&insert::folder(&s.data_dir).join(&j.file), b).await;
    let id = blocking(move || keep(&s, &id, j, r)).await?.map_err(|e| bad(&e))?;
    Ok(Json(json!({ "id": id })))
}

async fn receive(to: &File, b: Body) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
    let mut f = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let (mut b, mut n) = (b.into_data_stream(), 0);
    while let Some(c) = b.next().await {
        let c = c.map_err(|_| "the file did not arrive whole".to_string())?;
        n += c.len() as u64;
        if n > MOST {
            return Err("this file is too big".into());
        }
        f.write_all(&c).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Un média du MAM (`mam`), ou un fichier d'un serveur.
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct From {
    mam: String,
    server: String,
    dir: String,
    name: String,
    kind: String,
}

async fn take(Room(s): Room, me: User, Path(id): Path<String>, Json(b): Json<From>) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    room(&s, &id)?;
    if *s.full.lock().unwrap() {
        return Err(clash("the disk is full".into()));
    }
    let id = blocking(move || copy(&s, &me, &id, &b)).await?.map_err(|e| bad(&e))?;
    Ok(Json(json!({ "id": id })))
}

fn copy(s: &App, me: &User, show: &str, b: &From) -> Result<String, String> {
    let folder = insert::folder(&s.data_dir);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let kind = |name: &str| if KINDS.contains(&b.kind.as_str()) { b.kind.clone() } else { guess(name, "x").into() };
    if !b.mam.is_empty() {
        let o = s.mam.get(&s.core, &b.mam)?;
        let mut j = fresh(&o.name, "", &kind(&o.name));
        let ext = s.mam.download(&s.core, me, &o, &folder.join(&j.id), MOST)?;
        j.file = format!("{}.{ext}", j.id);
        return keep(s, show, j, Ok(()));
    }
    let dir = takes::clean_dir(&b.dir)?;
    let kept = known(&b.name) && !b.name.contains(['/', '\\']) && !b.name.starts_with('.');
    if !kept {
        return Err("this is not a video, a sound or a picture".into());
    }
    let (stem, _) = b.name.rsplit_once('.').unwrap_or((&b.name, ""));
    let j = fresh(stem, &mam::ext(&b.name), &kind(stem));
    let r = fetch(s, &b.server, &dir, &b.name, &folder.join(&j.file));
    keep(s, show, j, r)
}

/// Le Core copie le fichier ici ; attendu une heure au plus.
fn fetch(s: &App, server: &str, dir: &str, name: &str, to: &File) -> Result<(), String> {
    let base = format!("/api/apps/{}", app_id());
    let ask = json!({ "dir": dir, "name": name, "to": to.to_string_lossy() });
    let r = s.core.post(&format!("{base}/reads/{}/get", enc(server)), &ask)?;
    let job = r["id"].as_str().ok_or("the server does not answer")?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3600) {
        let v = s.core.get(&format!("{base}/sends/{}", enc(job)))?;
        match v["state"].as_str() {
            Some("done") => return Ok(()),
            Some("error") => return Err(v["error"].as_str().unwrap_or("the copy failed").into()),
            _ => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    Err("the copy takes too long".into())
}

fn known(name: &str) -> bool {
    let e = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    [VIDEOS, SOUNDS, PICTURES].iter().any(|l| l.split(' ').any(|x| x == e))
}

async fn thumb(Room(s): Room, _me: User, Path(id): Path<String>, r: Request) -> ApiResult<Response> {
    let f = blocking(move || -> Option<PathBuf> {
        let c = s.config();
        let j = c.shows.iter().flat_map(|x| &x.jingles).find(|j| j.id == id)?;
        insert::thumb(&s.data_dir, j)
    });
    Ok(serve(f.await?.ok_or_else(gone)?, r).await)
}

#[derive(Deserialize)]
struct Find {
    #[serde(default)]
    q: String,
}

async fn list(Room(s): Room, me: User, Query(q): Query<Find>) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    let l = blocking(move || s.mam.list(&s.core)).await?.map_err(clash)?;
    let q = q.q.trim().to_lowercase();
    let has = |o: &&mam::Obj| o.name.to_lowercase().contains(&q) || o.group.to_lowercase().contains(&q);
    Ok(Json(json!({ "list": l.iter().filter(has).take(200).collect::<Vec<_>>() })))
}

fn image(b: Vec<u8>) -> Response {
    let mut r = Response::new(Body::from(b));
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    r.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    r
}

async fn poster(Room(s): Room, me: User, Path(id): Path<String>) -> ApiResult<Response> {
    me.need(user::JINGLES)?;
    let b = blocking(move || s.mam.thumb(&s.core, &me, &id)).await?.map_err(|_| gone())?;
    Ok(image(b))
}

async fn servers(Room(s): Room, me: User) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    let l = s.reads.read().unwrap();
    let st = s.studio();
    let l: Vec<_> = l
        .iter()
        .filter(|x| reads(&st.store, x["id"].as_str().unwrap_or_default()))
        .map(|x| json!({ "id": x["id"], "name": x["name"] }))
        .collect();
    Ok(Json(json!({ "servers": l })))
}

/// Le studio prend-il des médias sur ce serveur ? Oui, sauf si ses réglages disent non.
fn reads(s: &crate::rig::Store, id: &str) -> bool {
    s.servers.iter().find(|d| d.server == id).is_none_or(|d| d.read)
}

#[derive(Deserialize)]
struct Dir {
    #[serde(default)]
    dir: String,
}

async fn entries(Room(s): Room, me: User, Path(id): Path<String>, Query(q): Query<Dir>) -> ApiResult<Json<Value>> {
    me.need(user::JINGLES)?;
    if !reads(&s.studio().store, &id) {
        return Err(gone());
    }
    let dir = takes::clean_dir(&q.dir).map_err(|e| bad(&e))?;
    let path = format!("/api/apps/{}/reads/{}?dir={}", app_id(), enc(&id), enc(&dir));
    let mut v = blocking(move || s.core.slow(&path)).await?.map_err(clash)?;
    if let Some(l) = v["entries"].as_array_mut() {
        l.retain(|e| e["dir"] == true || e["name"].as_str().is_some_and(|n| !n.starts_with('.') && known(n)));
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
struct On {
    /// Vide : son fond revient.
    #[serde(default)]
    id: String,
    #[serde(default)]
    repeat: bool,
}

async fn wall(Room(s): Room, me: User, Path(screen): Path<String>, Json(b): Json<On>) -> ApiResult<StatusCode> {
    me.need_air(&s, user::SCREENS)?;
    walls::send(&s, &screen, &b.id, b.repeat).map_err(clash)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Le décor du studio, tel que le Core le garde.
async fn decor(Room(s): Room, _me: User, Path(f): Path<String>) -> ApiResult<Response> {
    set(s, f).await
}

pub async fn set(s: Arc<App>, file: String) -> ApiResult<Response> {
    if file.is_empty() || s.studio().set.decor.file != file {
        return Err(gone());
    }
    let b = blocking(move || s.core.raw(&format!("/api/studios/decor/{}", enc(&file)), 64 << 20)).await?;
    let mut r = Response::new(Body::from(b.map_err(clash)?));
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("model/gltf-binary"));
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    r.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_name_says() {
        assert_eq!(
            (guess("Fond du Débat", "x"), guess("Générique", "x"), guess("Reportage", "x")),
            ("back", "jingle", "in")
        );
        assert_eq!(guess("Reportage", ""), "jingle");
        assert!(known("A.MXF") && known("a.png") && known("b.wav") && !known("a.txt") && !known("mp4"));
    }
}
