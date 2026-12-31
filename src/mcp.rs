//! Un assistant de l'extérieur lit le studio, par MCP (HTTP « streamable », `/<studio>/mcp`), avec la clé réglée dans le
//! Core. Il ne fait que lire : rien ici ne commande le plateau.
use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{blocking, hub::Hub, now_ms, power, App};

pub fn routes() -> Router<Arc<Hub>> {
    Router::new().route("/{studio}/mcp", post(serve).get(no_stream)).layer(DefaultBodyLimit::max(256 << 10))
}

/// Pas de flux ouvert : chaque demande a sa réponse.
async fn no_stream() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

/// Deux clés, comparées en temps constant.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn allowed(app: &App, h: &HeaderMap) -> bool {
    let ai = &app.studio().ai;
    let given = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    ai.on && ai.open && ai.key.len() >= 24 && given.is_some_and(|g| same(g.trim(), &ai.key))
}

async fn serve(State(hub): State<Arc<Hub>>, Path(slug): Path<String>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    // Un studio inconnu, fermé, ou une mauvaise clé : la même réponse.
    let Some(app) = hub.of_slug(&slug).filter(|a| allowed(a, &h)) else {
        return (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "Bearer")], "a valid key is needed")
            .into_response();
    };
    let id = b["id"].clone();
    // Une annonce n'attend rien.
    if id.is_null() {
        return StatusCode::ACCEPTED.into_response();
    }
    let r = blocking(move || answer(&app, &b)).await;
    let r = r.unwrap_or_else(|_| Err((-32603, "the studio did not answer".into())));
    Json(match r {
        Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
        Err((code, m)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": m } }),
    })
    .into_response()
}

fn tools() -> Value {
    let none = json!({ "type": "object", "properties": {}, "additionalProperties": false });
    let one = |name: &str, title: &str, about: &str| {
        json!({ "name": name, "title": title, "description": about, "inputSchema": none,
            "annotations": { "readOnlyHint": true, "openWorldHint": false } })
    };
    json!([
        one(
            "etat_du_studio",
            "État du studio",
            "Le studio est-il allumé, un tournage est-il en cours, quels appareils répondent."
        ),
        one(
            "emission",
            "Émission en préparation",
            "L’émission ouverte : son nom, sa durée, qui est autour de la table, ses questions."
        ),
        one(
            "enregistrements",
            "Derniers enregistrements",
            "Les vingt derniers tournages : leur nom, leur date, leur durée, leurs fichiers."
        ),
    ])
}

fn answer(app: &App, b: &Value) -> Result<Value, (i32, String)> {
    match b["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": format!("Strata Studio, {}", app.studio().name), "version": env!("CARGO_PKG_VERSION") },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let v = match b["params"]["name"].as_str().unwrap_or_default() {
                "etat_du_studio" => state(app),
                "emission" => show(app),
                "enregistrements" => takes(app),
                _ => return Err((-32602, "no such tool".into())),
            };
            let text = serde_json::to_string_pretty(&v).unwrap_or_default();
            Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": false }))
        }
        _ => Err((-32601, "this method does not exist here".into())),
    }
}

fn date(app: &App, ms: i64) -> String {
    let t = jiff::Timestamp::from_millisecond(ms).unwrap_or_default();
    t.to_zoned(app.zone.read().unwrap().clone()).strftime("%Y-%m-%d %H:%M").to_string()
}

fn state(app: &App) -> Value {
    let roll = app.roll.lock().unwrap().as_ref().map(|r| (r.at, r.live));
    let devices = power::devices(app);
    json!({
        "studio": app.studio().name,
        "allume": app.lit(),
        "tournage": roll.map(|(at, live)| json!({ "depuis_secondes": (now_ms() - at) / 1000, "en_direct": live == Some(true) })),
        "appareils": devices.iter().map(|r| json!({ "nom": r.name, "etat": r.state, "detail": r.text })).collect::<Vec<_>>(),
    })
}

fn show(app: &App) -> Value {
    let c = app.config();
    let Some(s) = c.current() else { return json!({ "emission": null }) };
    let people = s
        .people
        .iter()
        .map(|p| json!({ "nom": p.name, "fonction": p.role, "presente": p.host, "a_distance": p.remote }));
    json!({ "emission": s.name, "duree_minutes": s.minutes, "personnes": people.collect::<Vec<_>>(), "questions": s.questions })
}

fn takes(app: &App) -> Value {
    let mut l = app.takes.all();
    l.sort_by_key(|t| std::cmp::Reverse(t.at));
    let one = |t: &crate::takes::Take| {
        let files = t.items.iter().map(|i| json!({ "nom": i.name, "octets": i.size, "probleme": i.error }));
        json!({ "nom": t.name, "date": date(app, t.at), "duree_secondes": if t.end > 0 { (t.end - t.at) / 1000 } else { 0 },
            "en_cours": t.end == 0, "fichiers": files.collect::<Vec<_>>() })
    };
    json!({ "tournages": l.iter().take(20).map(one).collect::<Vec<_>>() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_tools() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        let t = tools();
        assert_eq!(t.as_array().unwrap().len(), 3);
        assert!(t.as_array().unwrap().iter().all(|t| t["annotations"]["readOnlyHint"] == true));
    }
}
