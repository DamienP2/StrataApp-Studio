//! L'écran de contrôle (`/e/<code>`) : sans session, à une adresse qui ne se devine pas. Il ne montre que ce que le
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

use crate::{blocking, day, dests, guide, hub::Hub, live, model::Show, now_ms, power, ApiResult, App};

pub fn routes() -> Router<Arc<Hub>> {
    Router::new().route("/e/api/{code}/state", get(state)).route("/e/api/{code}/live", get(open))
}

/// Un code au hasard : seize signes.
pub fn code() -> String {
    const L: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz234567890";
    let mut b = [0u8; 16];
    if let Err(e) = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)) {
        tracing::error!("ERROR no random numbers: {e}");
        return String::new();
    }
    b.iter().map(|b| L[usize::from(b % 32)] as char).collect()
}

/// Au premier lancement : son adresse.
pub fn ready(app: &App) {
    if app.config().screen.is_empty() {
        let _ = app.change(|c| {
            c.screen = code();
            Ok(())
        });
    }
}

/// Le studio dont c'est l'écran.
fn known(hub: &Hub, c: &str) -> ApiResult<Arc<App>> {
    let ours = |a: &Arc<App>| !c.is_empty() && a.config().screen == c;
    hub.apps().into_iter().find(ours).ok_or((StatusCode::NOT_FOUND, "nothing here".into()))
}

/// L'heure prévue, la durée (minutes) : celles de Newsroom, sinon celle réglée.
pub fn times(app: &App, s: &Show) -> Value {
    let d = app.day.read().unwrap();
    let slot = d.get(&s.id);
    json!({ "start": slot.map(|x| x.start), "minutes": s.minutes })
}

/// La personne suivante du conducteur.
pub fn next(app: &App, s: &Show) -> Option<String> {
    let d = app.day.read().unwrap();
    day::next(s, &d.get(&s.id)?.order, &app.guide.lock().unwrap().spoke)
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
    let test = p.map(|p| {
        let cam = c.input(&p.cam).map(|i| &i.name);
        json!({ "id": p.id, "name": p.name, "role": p.role, "cam": p.cam, "shot": cam, "light": light(app, &p.cam),
            "state": g["tests"][&p.id]["state"], "other": other })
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
        "zone": app.zone.read().unwrap().iana_name(),
    })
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
        assert!(a.len() == 16 && a != b && a.bytes().all(|c| c.is_ascii_alphanumeric()));
    }
}
