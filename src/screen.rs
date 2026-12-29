//! L'écran de contrôle (`/ecran/<studio>-<code>`) : sans session, à une adresse qui ne se devine pas. Il ne montre que ce que le
//! plateau voit déjà : le retour, l'essai, le décompte, la question à reprendre, le temps restant.
use std::sync::{atomic::Ordering, Arc};

use axum::{
    extract::{Path, State, WebSocketUpgrade},
    http::StatusCode,
    response::Response,
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};

use crate::{blocking, day, dests, guide, hub::Hub, live, model::Show, now_ms, power, prompt, walls, ApiResult, App};

pub fn routes() -> Router<Arc<Hub>> {
    Router::new()
        .route("/e/api/{code}/state", get(state))
        .route("/e/api/{code}/live", get(open))
        .route("/e/api/{code}/decor/{file}", get(decor))
}

/// Un code au hasard : huit signes, assez courts pour être tapés une fois au clavier d'une télévision.
pub fn code() -> String {
    const L: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz234567890";
    let mut b = [0u8; 8];
    if let Err(e) = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)) {
        tracing::error!("ERROR no random numbers: {e}");
        return String::new();
    }
    b.iter().map(|b| L[usize::from(b % 32)] as char).collect()
}

/// Au premier lancement : son adresse.
pub fn ready(app: &App) {
    if app.config().door.is_empty() {
        let _ = app.change(|c| {
            c.door = code();
            Ok(())
        });
    }
}

/// Une nouvelle adresse : celles d'avant ne marchent plus.
pub fn renew(app: &App) -> ApiResult<()> {
    app.change(|c| {
        (c.door, c.screen) = (code(), String::new());
        Ok(())
    })
    .map(|_| ())
}

/// Le studio dont c'est l'écran.
fn known(hub: &Hub, c: &str) -> ApiResult<Arc<App>> {
    let ours = |a: &Arc<App>| !c.is_empty() && (a.config().door == c || a.config().screen == c);
    hub.apps().into_iter().find(ours).ok_or((StatusCode::NOT_FOUND, "nothing here".into()))
}

/// L'heure prévue, la durée (minutes) : celles de Newsroom, sinon celle réglée.
pub fn times(app: &App, s: &Show) -> Value {
    let d = app.day.read().unwrap();
    let slot = d.of(&s.id, now_ms());
    json!({ "start": slot.map(|x| x.start), "minutes": s.minutes })
}

/// La personne suivante du conducteur.
pub fn next(app: &App, s: &Show) -> Option<String> {
    let d = app.day.read().unwrap();
    day::next(s, &d.of(&s.id, now_ms())?.order, &app.guide.lock().unwrap().spoke)
}

/// La lumière sur la personne, au milieu de son image : `dark`, `bright`, ou bonne (vide) ; None : pas d'image.
fn light(app: &App, cam: &str) -> Option<&'static str> {
    let f = app.feeds.get(cam)?;
    f.show();
    let p = f.latest()?;
    app.air.lock().unwrap().signal.contains(cam).then_some(())?;
    // Le niveau quart : quatre fois moins de points dans les deux sens (deux fois de moins en hauteur pour une trame).
    let (w, l) = (p.w / 4, &p.levels[2]);
    let h = l.len() / (w * 2).max(1);
    let (mut n, mut sum) = (0u64, 0u64);
    for y in h / 6..h * 2 / 3 {
        for x in w * 3 / 8..w * 5 / 8 {
            sum += *l.get((y * w + x) * 2 + 1)? as u64;
            n += 1;
        }
    }
    Some(judge(sum / n.max(1)))
}

/// Une luminance moyenne (16 à 235) : un visage bien éclairé, clair ou foncé, reste loin des deux bouts.
fn judge(y: u64) -> &'static str {
    match y {
        0..=34 => "dark",
        206.. => "bright",
        _ => "",
    }
}

/// Ce que montre l'écran : la page, et l'image de la sortie du serveur ([`crate::retour`]).
pub fn view(app: &App) -> Value {
    let c = app.config();
    let s = c.current();
    let roll = app.roll.lock().unwrap().as_ref().map(|r| json!({ "at": r.zero, "live": is_live(app, r.live, s) }));
    let g = guide::view(app);
    let p = s.and_then(|s| s.people.iter().find(|p| g["who"] == p.id));
    let other = p.and_then(|p| g["tests"][&p.id]["other"].as_str());
    let other = other.and_then(|o| s?.people.iter().find(|p| p.id == o)).map(|p| p.first());
    let test = p.zip(s).map(|(p, s)| {
        let id = app.shows(s, p);
        let cam = c.input(&id).map(|i| &i.name);
        json!({ "id": p.id, "name": p.name, "role": p.role, "cam": id, "shot": cam, "light": light(app, &id),
            "state": g["tests"][&p.id]["state"], "other": other,
            "page": g["page"], "remote": p.remote, "tall": s.tall })
    });
    json!({
        "power": power::view(app),
        "studio": app.studio().name,
        "off": app.studio().power.off.screen == "off",
        "name": s.map(|s| &s.name),
        "when": s.map(|s| times(app, s)),
        "roll": roll,
        "test": test,
        "count": g["count"], "redo": g["redo"], "hold": g["hold"], "ended": g["ended"],
        "next": s.and_then(|s| next(app, s)),
        "prompt": prompt::view(app),
        "script": s.map(|s| &s.script),
        "zone": app.zone.read().unwrap().iana_name(),
        "set": set(app),
        "look": look(app),
        "walls": walls::view(app),
        // Qui est assis où, sans leurs noms.
        "seats": s.map(|s| s.people.iter().map(|p| json!({ "id": p.id, "host": p.host, "remote": p.remote, "cam": p.cam, "seat": p.seat })).collect::<Vec<_>>()),
    })
}

/// Son plateau, à l'échelle, pour le modèle en trois dimensions.
pub fn set(app: &App) -> Value {
    let s = app.studio();
    let cams = s.cameras.iter().map(|c| json!({ "id": c.id, "x": c.x, "z": c.z, "h": c.h }));
    let lamp = |f: &crate::rig::Fixture| json!({ "id": f.id, "model": f.model, "channels": f.channels, "shape": f.shape, "x": f.x, "y": f.y, "z": f.z, "aim": f.aim });
    json!({ "set": s.set, "cameras": cams.collect::<Vec<_>>(),
        "lights": { "kind": s.lights.kind, "fixtures": s.lights.fixtures.iter().map(lamp).collect::<Vec<_>>() } })
}

/// Ce que donne chaque projecteur dans l'ambiance en cours.
fn look(app: &App) -> Value {
    let on = app.scene.lock().unwrap().clone();
    let (st, c) = (app.studio(), app.config());
    let mut l = st.lights.scenes.iter().find(|s| s.id == on).map(|s| s.looks.clone());
    if let (Some(l), Some(s)) = (&mut l, c.current().filter(|_| st.lights.kind == "node")) {
        for x in l.iter_mut() {
            x.level = s.levels.get(&x.fixture).copied().unwrap_or(x.level);
        }
        // Un projecteur que l'ambiance laisse éteint peut avoir été allumé à la main.
        for (id, n) in s.levels.iter().filter(|(_, n)| **n > 0) {
            if !l.iter().any(|x| x.fixture == *id) {
                l.push(crate::rig::Look { fixture: id.clone(), level: *n, white: 4300, ..Default::default() });
            }
        }
    }
    json!(l)
}

/// La régie diffuse aussi : une sortie réseau choisie, c'est en direct.
pub fn is_live(app: &App, live: Option<bool>, s: Option<&Show>) -> bool {
    live.unwrap_or_else(|| {
        s.is_some_and(|s| !s.send.is_empty() && dests::casts(app, s).iter().any(|d| s.send.contains(&d.0)))
    })
}

async fn state(State(h): State<Arc<Hub>>, Path(c): Path<String>) -> ApiResult<Json<Value>> {
    let s = known(&h, &c)?;
    s.watched.store(now_ms(), Ordering::Relaxed);
    let v = blocking(move || view(&s)).await?;
    Ok(Json(json!({ "now": now_ms(), "state": v })))
}

async fn decor(State(h): State<Arc<Hub>>, Path((c, f)): Path<(String, String)>) -> ApiResult<Response> {
    crate::media::set(known(&h, &c)?, f).await
}

/// Ses images : le programme, et la caméra de la personne qui s'essaie.
async fn open(State(h): State<Arc<Hub>>, Path(c): Path<String>, ws: WebSocketUpgrade) -> ApiResult<Response> {
    Ok(live::screen(known(&h, &c)?, ws))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_cannot_be_guessed() {
        let (a, b) = (code(), code());
        assert!(a.len() == 8 && a != b && a.bytes().all(|c| c.is_ascii_alphanumeric()));
    }
}
