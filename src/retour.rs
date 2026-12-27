//! L'écran de retour branché sur une sortie du serveur (SDI, NDI, 2110) : la même chose que la page `/e/<code>`,
//! dessinée ici, sans navigateur. Pendant les essais, la personne essayée et la consigne ; pendant le tournage, le
//! programme plein écran, le temps écoulé et le temps restant. Écrit seulement quand le Core dit « Sortie du serveur ».
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;

use serde_json::Value;
use strata_mxl::{Follow, Pacer, Video, VideoWriter};

use crate::{
    feeds::flow_uuid,
    mix, now_ms,
    paint::{rgb, Align, Cache, Canvas, Color, Face, Icon, WHITE},
    screen, App,
};

const SOFT: Color = rgb(0xb6bacb);
const RED: Color = rgb(0xe0284b);
const BLUE: Color = rgb(0x8fa3ff);
const GREEN: Color = rgb(0x3ddc84);
const AMBER: Color = rgb(0xffab5c);
const NIGHT: Color = rgb(0x07080e);

/// Le retard de ce qui est lu : le programme vient d'être écrit.
const LATE_NS: u64 = 60_000_000;

pub fn run(app: &Arc<App>) {
    let mut w: Option<(Video, VideoWriter, Pacer)> = None;
    let mut eye: Option<(String, Follow)> = None;
    let mut cache = Cache::default();
    let (mut raw, mut pic, mut u, mut out) = (vec![], vec![], vec![], vec![]);
    let (mut seen, mut looked) = (Value::Null, 0);
    while !app.gone() {
        let on = app.studio().screen == "output";
        let video = *app.out.video.lock().unwrap();
        let (Some(mxl), Some(v), true) = (app.mxl(), video, on) else {
            w = None;
            app.out.screen.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(300));
            continue;
        };
        if w.as_ref().is_none_or(|x| x.0 != v) {
            w = None;
            let id = strata_mxl::flow_id(&app.flow("screen"));
            match mxl.video_writer(id, &format!("{} · Écran de retour", app.studio().name), &v) {
                Ok(x) => w = Some((v, x, Pacer::new())),
                Err(e) => {
                    tracing::warn!("WARN the return screen: {e}");
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            }
            app.out.screen.store(true, Ordering::Relaxed);
        }
        let Some((_, o, pacer)) = &mut w else { continue };
        let at = pacer.wait(o);
        let now = now_ms();
        if now - looked >= 100 {
            (looked, seen) = (now, screen::view(app));
        }
        // La personne essayée, sinon le programme.
        let cam =
            seen["test"]["cam"].as_str().filter(|c| !c.is_empty() && seen["roll"].is_null() && seen["count"].is_null());
        let flow = match cam {
            Some(c) => app.feeds.get(c).and_then(|f| f.source.video.clone()),
            None => Some(app.flow("pgm")),
        };
        if eye.as_ref().map(|e| &e.0) != flow.as_ref() {
            eye = flow.and_then(|f| flow_uuid(&f).map(|i| (f, Follow::new(i))));
        }
        let late = if cam.is_some() { mix::LATE_NS } else { LATE_NS };
        let t = o.time_of(at).saturating_sub(late);
        let has = eye
            .as_mut()
            .and_then(|(_, f)| f.reader(&mxl))
            .is_some_and(|r| mix::grab(r, t, &v, &mut raw, &mut pic) && pic.len() == mix::frame(&v));
        if !has {
            pic = mix::neutral(&v);
        }
        let (width, pitch) = (v.width as usize, strata_mxl::v210_stride(v.width));
        u.resize(width * v.height as usize * 2, 0);
        for (l, r) in pic.chunks(pitch).zip(u.chunks_mut(width * 2)) {
            strata_mxl::v210_to_uyvy(l, r, width);
        }
        draw(&mut cache, &mut u, width, v.height as usize, &seen, now, &app.zone.read().unwrap());
        out.resize(mix::frame(&v), 0);
        for (r, l) in u.chunks(width * 2).zip(out.chunks_mut(pitch)) {
            strata_mxl::uyvy_to_v210(r, l, width);
        }
        if let Err(e) = o.write_v210_at(&out, pitch, at) {
            tracing::warn!("WARN the return screen: {e}");
            w = None;
        }
    }
}

fn clock(ms: i64) -> String {
    let s = ms.abs() / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Le prénom ; « Place 2 » reste entier.
fn first(n: &str) -> &str {
    crate::model::first(n)
}

/// La consigne de l'essai, comme sur la page : ce qui ne va pas, ce qu'il faut dire.
fn asks(n: &str, state: &str, other: &str) -> (String, String) {
    let f = first(n);
    let say = "Dites votre nom et votre fonction".to_string();
    match state {
        "ok" => (String::new(), format!("C’est bon, merci {f}")),
        "low" => (format!("{f}, rapprochez le micro"), say),
        "loud" => (format!("{f}, éloignez un peu le micro"), say),
        "other" => {
            let v = other.to_lowercase().starts_with(|c| "aeiouyhàâéèêëîïôöùûü".contains(c));
            (format!("C’est le micro {}{other} qui réagit", if v { "d’" } else { "de " }), say)
        }
        "mute" => (format!("{f} n’a pas de micro"), "À choisir dans la régie".into()),
        "dark" => (format!("Pas d’image de {f}"), "À vérifier dans la régie".into()),
        _ => (String::new(), say),
    }
}

/// Assombrit tout, ou de plus en plus vers le bas.
fn veil(u: &mut [u8], w: usize, h: usize, from: f32, most: u8) {
    let mut c = Canvas::new(u, w, 0..h);
    let start = (h as f32 * from) as i32;
    for y in start..h as i32 {
        let k = if from > 0.0 { (y - start) as f32 / (h as i32 - start) as f32 } else { 1.0 };
        c.shade(0, y, w as i32, 1, NIGHT, (k * most as f32) as u8);
    }
}

fn draw(k: &mut Cache, u: &mut [u8], w: usize, h: usize, s: &Value, now: i64, zone: &jiff::tz::TimeZone) {
    let z = h as f32 / 1080.0;
    let (cx, wide) = (w as f32 / 2.0, w as f32 - 200.0 * z);
    let hm = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .map(|t| t.to_zoned(zone.clone()).strftime("%H:%M").to_string())
            .unwrap_or_default()
    };
    // Le milieu de l'écran : un petit mot, un grand, un petit.
    let middle = |k: &mut Cache, u: &mut [u8], over: (&str, Color), big: &str, px: f32, under: &str| {
        veil(u, w, h, 0.0, 200);
        let mut c = Canvas::new(u, w, 0..h);
        let l = k.wrap(Face::Semi, px * z, big, wide, 4);
        let step = px * 1.14 * z;
        let top = h as f32 / 2.0 - (l.len() as f32 - 1.0) * step / 2.0;
        c.text(k, Face::Semi, 46.0 * z, 0.0, cx, top - step * 0.5 - 60.0 * z, Align::Center, over.1, over.0);
        for (i, t) in l.iter().enumerate() {
            c.text(k, Face::Semi, px * z, 0.0, cx, top + i as f32 * step, Align::Center, WHITE, t);
        }
        let y = top + l.len() as f32 * step + 20.0 * z;
        c.text(k, Face::Semi, 46.0 * z, 0.0, cx, y, Align::Center, SOFT, under);
    };
    if let Some(at) = s["count"]["at"].as_i64().filter(|at| s["roll"].is_null() || *at > now) {
        let n = ((at - now) as f32 / 1000.0).ceil().max(1.0);
        return middle(k, u, ("", SOFT), &format!("{n:.0}"), 420.0, "On commence");
    }
    if let Some(at) = s["roll"]["at"].as_i64() {
        if s["redo"].is_object() {
            let (q, text) = (s["redo"]["question"] == true, s["redo"]["text"].as_str().filter(|t| !t.is_empty()));
            let over = if q { "On reprend à la question" } else { "On reprend la réponse" };
            let t =
                text.unwrap_or(if q { "Reprenez à la dernière question" } else { "Reprenez la dernière réponse" });
            return middle(k, u, (over, BLUE), t, if t.chars().count() > 90 { 74.0 } else { 104.0 }, "");
        }
        return rolling(k, u, w, h, s, now - at);
    }
    if s["test"].is_object() {
        let t = &s["test"];
        let get = |k: &str| t[k].as_str().unwrap_or_default();
        let (warn, ask) = asks(get("name"), get("state"), get("other"));
        veil(u, w, h, 0.38, 225);
        let mut c = Canvas::new(u, w, 0..h);
        let good = get("state") == "ok";
        let l = k.wrap(Face::Semi, 104.0 * z, &ask, w as f32 - 220.0 * z, 2);
        let base = h as f32 - 130.0 * z;
        for (i, t) in l.iter().enumerate() {
            let y = base - (l.len() - 1 - i) as f32 * 116.0 * z;
            c.text(k, Face::Semi, 104.0 * z, 0.0, 110.0 * z, y, Align::Left, if good { GREEN } else { WHITE }, t);
        }
        let (t, ink) = if warn.is_empty() { (get("name"), SOFT) } else { (warn.as_str(), AMBER) };
        let y = base - l.len() as f32 * 116.0 * z + 10.0 * z;
        c.text(k, Face::Semi, 48.0 * z, 0.0, 110.0 * z, y, Align::Left, ink, t);
        return;
    }
    if s["ended"].as_i64().is_some_and(|t| t > 0 && now - t < 60_000) {
        return middle(k, u, ("", GREEN), "C’est tourné, merci", 120.0, "Vous n’êtes plus enregistrés");
    }
    let start = s["when"]["start"].as_i64().filter(|t| *t > now).map(|t| format!("À {}", hm(t))).unwrap_or_default();
    middle(k, u, (&hm(now), SOFT), s["name"].as_str().unwrap_or("Studio"), 150.0, &start);
}

/// Le programme plein écran, et une ligne en bas : écoulé, où l'on en est, restant.
fn rolling(k: &mut Cache, u: &mut [u8], w: usize, h: usize, s: &Value, since: i64) {
    let z = h as f32 / 1080.0;
    let long = s["when"]["minutes"].as_i64().unwrap_or(30).max(1) * 60_000;
    let left = long - since.max(0);
    let (soon, hold) = (left <= 300_000, s["hold"] == true);
    veil(u, w, h, 0.7, 235);
    let mut c = Canvas::new(u, w, 0..h);
    let px = |v: f32| (v * z).round() as i32;
    // Ce qui se passe, en haut à gauche.
    let (t, back, ink) = match (hold, s["roll"]["live"] == true) {
        (true, _) => ("Image d’attente", AMBER, rgb(0x221303)),
        (_, true) => ("En direct", RED, WHITE),
        _ => ("Tournage", RED, WHITE),
    };
    let tw = k.width(Face::Semi, 36.0 * z, 0.0, t);
    c.round(px(60.0), px(56.0), tw as i32 + px(104.0), px(72.0), [px(36.0); 4], back, 255);
    c.icon(k, Icon::Start, 86.0 * z, 92.0 * z, 26.0 * z, ink);
    c.text(k, Face::Semi, 36.0 * z, 0.0, 128.0 * z, 92.0 * z, Align::Left, ink, t);
    // Les temps.
    let (l, r, y) = (60.0 * z, w as f32 - 60.0 * z, h as f32 - 104.0 * z);
    c.text(k, Face::Semi, 32.0 * z, 0.0, l, y - 84.0 * z, Align::Left, SOFT, "Écoulé");
    c.text(k, Face::Semi, 92.0 * z, 0.0, l, y, Align::Left, WHITE, &clock(since.max(0)));
    c.text(
        k,
        Face::Semi,
        32.0 * z,
        0.0,
        r,
        y - 84.0 * z,
        Align::Right,
        SOFT,
        if left < 0 { "Dépassement" } else { "Restant" },
    );
    c.text(k, Face::Semi, 92.0 * z, 0.0, r, y, Align::Right, if soon { AMBER } else { WHITE }, &clock(left));
    let next = s["next"].as_str().unwrap_or_default();
    let (small, big) = if soon { ("Pensez à", "Conclure") } else { ("Ensuite", next) };
    if !big.is_empty() {
        let big = k.clip(Face::Semi, 60.0 * z, 0.0, big, w as f32 * 0.42);
        c.text(k, Face::Semi, 32.0 * z, 0.0, w as f32 / 2.0, y - 84.0 * z, Align::Center, SOFT, small);
        c.text(k, Face::Semi, 60.0 * z, 0.0, w as f32 / 2.0, y - 4.0 * z, Align::Center, WHITE, &big);
    }
    let (bar, y) = (r - l, h as i32 - px(34.0));
    c.round(l as i32, y, bar as i32, px(8.0), [px(4.0); 4], WHITE, 50);
    let at = (since as f32 / long as f32).clamp(0.0, 1.0) * bar;
    c.round(l as i32, y, (at as i32).max(px(8.0)), px(8.0), [px(4.0); 4], if soon { AMBER } else { BLUE }, 255);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_said() {
        assert_eq!((clock(-61_000).as_str(), clock(3_725_000).as_str()), ("01:01", "1:02:05"));
        assert_eq!(asks("Ann Lee", "other", "Hugo").0, "C’est le micro d’Hugo qui réagit");
        assert_eq!(asks("Place 2", "low", "").0, "Place 2, rapprochez le micro");
    }

    /// Chaque moment se dessine, à toutes les tailles.
    #[test]
    fn every_moment_is_drawn() {
        let zone = jiff::tz::TimeZone::UTC;
        let now = 1_800_000_000_000i64;
        let l = [
            json!({ "name": "Le Club" }),
            json!({ "test": { "name": "Claire", "state": "low" } }),
            json!({ "count": { "at": now + 3000 } }),
            json!({ "roll": { "at": now - 60_000, "live": true }, "when": { "minutes": 30 }, "next": "Yann" }),
            json!({ "roll": { "at": now - 60_000 }, "redo": { "question": true, "text": "Pourquoi ? ".repeat(30) } }),
            json!({ "ended": now - 1000 }),
        ];
        let mut k = Cache::default();
        for (w, h) in [(1920, 1080), (1280, 720)] {
            for (i, s) in l.iter().enumerate() {
                let mut u = [128u8, 90].repeat(w * h);
                let flat = u.clone();
                draw(&mut k, &mut u, w, h, s, now, &zone);
                assert!(u != flat);
                if let Ok(d) = std::env::var("STUDIO_SHOTS") {
                    std::fs::write(format!("{d}/{i}-{h}.uyvy"), &u).unwrap();
                }
            }
        }
    }
}
