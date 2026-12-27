//! Ce que Studio dit au Core (`docs/APPLIS.md` du Core) : qui l'ouvre, ses entrées (une par source reliée), ses deux
//! sorties, l'occupation du disque ; et ce que le Core lui dit : le disque est plein.
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::{
    bad, blocking, dests, mix,
    model::{Config, Input},
    speech, takes,
    user::User,
    ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/strata/access", get(access))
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

async fn inputs(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    admin(&me)?;
    let l: Vec<Value> = s
        .config()
        .inputs
        .iter()
        .map(|i| json!({ "id": i.id, "name": if i.name.is_empty() { "Source" } else { &i.name }, "source": i.source, "kinds": ["video", "audio"] }))
        .collect();
    Ok(Json(json!({ "inputs": l })))
}

#[derive(Deserialize)]
struct Pick {
    #[serde(default)]
    source: String,
}

fn taken(c: &Config, source: &str, id: &str) -> Result<(), String> {
    let twice = c.inputs.iter().any(|i| i.source == source && i.id != id);
    if twice {
        Err("this source is already connected".into())
    } else {
        Ok(())
    }
}

async fn link(State(s): State<Arc<App>>, me: User, Json(b): Json<Pick>) -> ApiResult<Json<Value>> {
    admin(&me)?;
    if b.source.is_empty() || b.source.len() > 300 {
        return Err(bad("this source does not exist"));
    }
    let id = crate::new_id();
    s.change(|c| {
        taken(c, &b.source, "")?;
        c.inputs.push(Input { id: id.clone(), source: b.source.clone(), name: String::new() });
        Ok(())
    })?;
    s.poke();
    Ok(Json(json!({ "id": id })))
}

/// La source d'une entrée : les émissions qui s'en servent la suivent.
async fn relink(
    State(s): State<Arc<App>>,
    me: User,
    Path(id): Path<String>,
    Json(b): Json<Pick>,
) -> ApiResult<StatusCode> {
    admin(&me)?;
    s.change(|c| {
        if b.source.is_empty() {
            c.inputs.retain(|i| i.id != id);
            return Ok(());
        }
        taken(c, &b.source, &id)?;
        let i = c.inputs.iter_mut().find(|i| i.id == id).ok_or("this input no longer exists")?;
        (i.source, i.name) = (b.source.clone(), String::new());
        Ok(())
    })?;
    s.poke();
    Ok(StatusCode::NO_CONTENT)
}

async fn unlink(State(s): State<Arc<App>>, me: User, Path(id): Path<String>) -> ApiResult<StatusCode> {
    admin(&me)?;
    s.change(|c| {
        c.inputs.retain(|i| i.id != id);
        Ok(())
    })?;
    s.poke();
    Ok(StatusCode::NO_CONTENT)
}

async fn outputs(State(s): State<Arc<App>>) -> Json<Value> {
    let on = s.out.video.lock().unwrap().is_some();
    let l = dests::CHANNELS.map(|(id, name)| {
        json!({ "id": id, "name": name, "many": true, "outputs": [], "flow": on.then(|| mix::flow(id)), "active": on })
    });
    Json(json!({ "channels": l }))
}

async fn live(State(s): State<Arc<App>>) -> Json<Value> {
    let c = s.config();
    let title = c.current().filter(|_| s.rolling()).map(|x| x.name.clone());
    let tally = if title.is_some() { "pgm" } else { "" };
    Json(json!({ "channels": dests::CHANNELS.map(|(id, _)| json!({ "id": id, "tally": tally, "title": title })) }))
}

/// Le disque est plein : les enregistrements s'arrêtent proprement, l'émission continue.
async fn full(State(s): State<Arc<App>>, Json(b): Json<Value>) -> StatusCode {
    if let Some(f) = b["full"].as_bool().filter(|_| b["space"].as_str().is_none_or(|x| x == "recordings")) {
        *s.full.lock().unwrap() = f;
        if f {
            takes::halt(&s);
        }
    }
    StatusCode::NO_CONTENT
}

/// Le modèle de parole choisi dans le Core a changé.
async fn ai(State(s): State<Arc<App>>, Json(b): Json<Value>) -> StatusCode {
    if b["need"].as_str().is_none_or(|n| n == speech::NEED) {
        s.speech.set(&b);
    }
    StatusCode::OK
}

async fn ai_test(Json(b): Json<Value>) -> ApiResult<Json<Value>> {
    Ok(Json(blocking(move || speech::test(&b)).await?))
}

async fn usage(State(s): State<Arc<App>>) -> Json<Value> {
    let bytes: u64 = s.takes.all().iter().flat_map(|t| &t.items).map(|i| i.size).sum();
    Json(json!({ "parts": [{ "name": "Enregistrements", "bytes": bytes }] }))
}
