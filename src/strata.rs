//! Ce que Studio dit au Core (`docs/APPLIS.md` du Core) : qui l'ouvre, ses entrées (une par caméra, et une par source
//! ajoutée), ses sorties, l'occupation du disque ; et ce que le Core lui dit : les studios, le disque plein.
//!
//! Chaque studio est un bloc du Routage (`block`).
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, Arc};

use crate::{
    bad, blocking, dests,
    hub::{Hub, Studio},
    model::{Config, Input},
    speech, takes,
    user::User,
    ApiResult,
};

pub fn routes() -> Router<Arc<Hub>> {
    Router::new()
        .route("/strata/access", get(access))
        .route("/strata/studios", get(plugged).post(studios))
        .route("/strata/studios/lights", post(lights))
        .route("/strata/studios/screen", post(renew))
        .route("/strata/changed", post(changed))
        .route("/strata/inputs", get(inputs).post(link))
        .route("/strata/inputs/{id}", put(relink).delete(unlink))
        .route("/strata/outputs", get(outputs))
        .route("/strata/live", get(live))
        .route("/strata/storage/recordings", get(usage))
        .route("/strata/storage/full", post(full))
        .route("/strata/ai", post(ai))
        .route("/strata/ai/test", post(ai_test))
}

async fn access() -> Json<Value> {
    Json(json!({ "access": true }))
}

fn admin(me: &User) -> ApiResult<()> {
    me.admin.then_some(()).ok_or((StatusCode::FORBIDDEN, "only the server administrators".into()))
}

async fn plugged(State(h): State<Arc<Hub>>) -> Json<Value> {
    Json(h.plugged())
}

#[derive(Deserialize)]
struct List {
    studios: Vec<Studio>,
}

/// Les studios réglés dans le Core ; leurs entrées sont là dès la réponse.
async fn studios(State(h): State<Arc<Hub>>, Json(b): Json<List>) -> ApiResult<StatusCode> {
    blocking(move || h.take(b.studios)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Un essai de lumières depuis les réglages.
async fn lights(State(h): State<Arc<Hub>>, Json(b): Json<crate::gear::lights::Try>) -> ApiResult<StatusCode> {
    let a = h.get(&b.studio).ok_or_else(|| bad("save the studio first"))?;
    blocking(move || a.try_lights(b)).await?.map_err(|e| bad(&e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct One {
    studio: String,
}

/// Une nouvelle adresse pour son écran de contrôle : celles d'avant ne marchent plus.
async fn renew(State(h): State<Arc<Hub>>, Json(b): Json<One>) -> ApiResult<StatusCode> {
    let a = h.get(&b.studio).ok_or_else(|| bad("save the studio first"))?;
    crate::screen::renew(&a)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn changed(State(h): State<Arc<Hub>>) -> ApiResult<StatusCode> {
    blocking(move || {
        h.read();
        h.shared.poke();
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn inputs(State(h): State<Arc<Hub>>, me: User) -> ApiResult<Json<Value>> {
    admin(&me)?;
    let mut l = vec![];
    for a in h.apps() {
        l.extend(a.config().inputs.iter().map(|i| {
            json!({ "id": i.id, "name": if i.name.is_empty() { "Source" } else { &i.name }, "source": i.source,
                "kinds": ["video", "audio"], "block": a.id })
        }));
    }
    Ok(Json(json!({ "inputs": l })))
}

#[derive(Deserialize)]
struct Pick {
    #[serde(default)]
    source: String,
    /// Le studio de la nouvelle entrée ; vide : le premier.
    #[serde(default)]
    block: String,
}

fn taken(c: &Config, source: &str, id: &str) -> Result<(), String> {
    let twice = c.inputs.iter().any(|i| i.source == source && i.id != id);
    if twice {
        Err("this source is already connected".into())
    } else {
        Ok(())
    }
}

async fn link(State(h): State<Arc<Hub>>, me: User, Json(b): Json<Pick>) -> ApiResult<Json<Value>> {
    admin(&me)?;
    if b.source.is_empty() || b.source.len() > 300 {
        return Err(bad("this source does not exist"));
    }
    let a = if b.block.is_empty() { h.apps().first().cloned() } else { h.get(&b.block) };
    let a = a.ok_or_else(|| bad("there is no studio"))?;
    let id = crate::new_id();
    a.change(|c| {
        taken(c, &b.source, "")?;
        c.inputs.push(Input { id: id.clone(), source: b.source.clone(), name: String::new() });
        Ok(())
    })?;
    a.poke();
    Ok(Json(json!({ "id": id })))
}

/// La source d'une entrée : les émissions qui s'en servent la suivent. Vide : une caméra attend la suivante, une autre entrée
/// s'en va.
fn point(h: &Hub, id: &str, source: String) -> ApiResult<StatusCode> {
    let Some(a) = h.of_input(id) else {
        return if source.is_empty() { Ok(StatusCode::NO_CONTENT) } else { Err(bad("this input no longer exists")) };
    };
    let camera = a.studio().has(id);
    a.change(|c| {
        if source.is_empty() && !camera {
            c.inputs.retain(|i| i.id != id);
            return Ok(());
        }
        if !source.is_empty() {
            taken(c, &source, id)?;
        }
        let i = c.inputs.iter_mut().find(|i| i.id == id).ok_or("this input no longer exists")?;
        if !camera {
            i.name = String::new();
        }
        i.source = source;
        Ok(())
    })?;
    a.poke();
    Ok(StatusCode::NO_CONTENT)
}

async fn relink(
    State(h): State<Arc<Hub>>,
    me: User,
    Path(id): Path<String>,
    Json(b): Json<Pick>,
) -> ApiResult<StatusCode> {
    admin(&me)?;
    point(&h, &id, b.source)
}

async fn unlink(State(h): State<Arc<Hub>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    admin(&me)?;
    point(&h, &id, String::new())
}

async fn outputs(State(h): State<Arc<Hub>>) -> Json<Value> {
    let mut l = vec![];
    for a in h.apps() {
        let on = a.out.video.lock().unwrap().is_some();
        l.extend(dests::channels(&a.studio()).into_iter().map(|(c, name)| {
            let on = match c.strip_prefix("set-") {
                Some(id) => a.walls.writes(id),
                None => on && (c != "screen" || a.out.screen.load(Ordering::Relaxed)),
            };
            json!({ "id": a.channel(&c), "name": name, "many": true, "outputs": [], "block": a.id,
                "flow": on.then(|| a.flow(&c)), "active": on })
        }));
        // Du son seul ; un retour d'invité porte le nom de l'entrée de Call en face.
        let on = a.out.video.lock().unwrap().is_some();
        l.extend(dests::returns(&a).into_iter().map(|(c, name, _)| {
            json!({ "id": a.channel(&c), "name": name, "many": true, "outputs": [], "block": a.id, "audio": true,
                "flow": on.then(|| a.flow(&c)), "active": on })
        }));
    }
    Json(json!({ "channels": l }))
}

async fn live(State(h): State<Arc<Hub>>) -> Json<Value> {
    let mut l = vec![];
    for a in h.apps() {
        let c = a.config();
        let title = c.current().filter(|_| a.rolling()).map(|x| x.name.clone());
        let tally = if title.is_some() { "pgm" } else { "" };
        l.extend(["pgm", "clean"].map(|c| json!({ "id": a.channel(c), "tally": tally, "title": title })));
    }
    Json(json!({ "channels": l }))
}

/// Le disque est plein : les enregistrements s'arrêtent proprement, l'émission continue.
async fn full(State(h): State<Arc<Hub>>, Json(b): Json<Value>) -> StatusCode {
    if let Some(f) = b["full"].as_bool().filter(|_| b["space"].as_str().is_none_or(|x| x == "recordings")) {
        *h.shared.full.lock().unwrap() = f;
        if f {
            h.apps().iter().for_each(|a| takes::halt(a));
        }
    }
    StatusCode::NO_CONTENT
}

/// Le modèle de parole choisi dans le Core a changé.
async fn ai(State(h): State<Arc<Hub>>, Json(b): Json<Value>) -> StatusCode {
    if b["need"].as_str().is_none_or(|n| n == speech::NEED) {
        h.shared.speech.set(&b);
    }
    StatusCode::OK
}

async fn ai_test(Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    Ok(Json(blocking(move || speech::test(&b)).await?))
}

async fn usage(State(h): State<Arc<Hub>>) -> Json<Value> {
    let of = |a: &Arc<crate::App>| a.takes.all().iter().flat_map(|t| &t.items).map(|i| i.size).sum::<u64>();
    let l = h.apps();
    let name = |a: &crate::App| if l.len() > 1 { a.studio().name.clone() } else { "Enregistrements".into() };
    Json(json!({ "parts": l.iter().map(|a| json!({ "name": name(a), "bytes": of(a) })).collect::<Vec<_>>() }))
}
