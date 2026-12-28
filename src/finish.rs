//! Après le tournage : la forme du son, les passages retirés, puis « Valider » : l'émission sans eux, et les bons
//! moments en vertical. Tout est refait à partir du fichier de l'émission, qui reste entier.
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use serde_json::{json, Value};

use crate::{
    model, new_id, rec, speech,
    takes::{self, Item, Made, Mark, Take},
    App,
};

type Span = (i64, i64);

/// Plus court, ce n'est pas un passage (ms).
const LEAST: i64 = 200;

/// Ce qui est retiré, sans recouvrement, dans l'ordre.
fn cuts(marks: &[Mark], long: i64) -> Vec<Span> {
    let end = |m: &Mark| if m.to == 0 { long } else { m.to.min(long) };
    let mut l: Vec<Span> = marks
        .iter()
        .filter(|m| m.on && ["redo", "hold"].contains(&m.kind.as_str()))
        .map(|m| (m.from.max(0), end(m)))
        .filter(|(a, b)| b > a)
        .collect();
    l.sort();
    let mut out: Vec<Span> = vec![];
    for (a, b) in l {
        match out.last_mut() {
            Some(x) if a - x.1 < LEAST => x.1 = x.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Ce qui reste de ce passage.
fn kept(cuts: &[Span], (from, to): Span) -> Vec<Span> {
    let (mut at, mut out) = (from, vec![]);
    for (a, b) in cuts.iter().filter(|(a, b)| *b > from && *a < to) {
        out.push((at, *a));
        at = at.max(*b);
    }
    out.push((at, to));
    out.retain(|(a, b)| b - a >= LEAST);
    out
}

/// Le filtre : les passages bout à bout, puis `vf`. Le son s'adoucit à chaque raccord.
fn graph(l: &[Span], vf: &str) -> String {
    let s = |ms: i64| format!("{:.3}", ms as f64 / 1000.0);
    let mut g = String::new();
    for (i, (a, b)) in l.iter().enumerate() {
        let (from, to, out) = (s(*a), s(*b), s(b - a - 15));
        g += &format!(
            "[0:v:0]trim=start={from}:end={to},setpts=PTS-STARTPTS[v{i}];[0:a:0]atrim=start={from}:end={to},\
             asetpts=PTS-STARTPTS,afade=t=in:d=0.015,afade=t=out:st={out}:d=0.015[a{i}];"
        );
    }
    let pads: String = (0..l.len()).map(|i| format!("[v{i}][a{i}]")).collect();
    g + &format!("{pads}concat=n={}:v=1:a=1[v][a];[v]{vf}[out]", l.len())
}

fn ffmpeg() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"]).stdin(Stdio::null()).stderr(Stdio::piped());
    c
}

/// Lance ffmpeg ; `on` reçoit où il en est (ms).
fn run(c: &mut Command, file: &Path, mut on: impl FnMut(i64)) -> Result<(), String> {
    let mut p = c.args(["-progress", "pipe:1"]).arg(file).stdout(Stdio::piped()).spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "ffmpeg is not on this server".into()
        } else {
            e.to_string()
        }
    })?;
    let err = p.stderr.take();
    let said = std::thread::spawn(move || {
        let mut t = String::new();
        if let Some(mut e) = err {
            let _ = e.read_to_string(&mut t);
        }
        t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect::<String>()
    });
    for l in p.stdout.take().map(BufReader::new).into_iter().flat_map(|r| r.lines().map_while(Result::ok)) {
        if let Some(us) = l.strip_prefix("out_time_us=").and_then(|v| v.parse::<i64>().ok()) {
            on(us / 1000);
        }
    }
    let ok = p.wait().is_ok_and(|s| s.success());
    let said = said.join().unwrap_or_default();
    if ok {
        return Ok(());
    }
    let _ = std::fs::remove_file(file);
    Err(match said {
        s if s.contains("No space left") => "the storage is full".into(),
        s if s.is_empty() => "the film could not be made".into(),
        s => s,
    })
}

/// Le fichier de l'émission, d'un seul tenant.
fn whole(app: &App, t: &Take) -> Option<Item> {
    let ok = |k: &str| {
        t.items.iter().find(|i| i.kind == k && !i.busy && i.size > 0 && app.takes.folder(&t.id).join(&i.file).is_file())
    };
    ok("pgm").or_else(|| ok("clean")).cloned()
}

/// La durée exacte et la forme du son (0 à 100), gardées à côté du tournage.
pub fn wave(app: &App, id: &str) -> Result<Value, String> {
    let t = app.takes.get(id).ok_or("this is no longer here")?;
    let kept = app.takes.folder(id).join("wave.json");
    if let Some(v) = std::fs::read(&kept).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(v);
    }
    let i = whole(app, &t).ok_or("the recording is not closed yet")?;
    const RATE: usize = 4000;
    let mut c = ffmpeg();
    c.arg("-i").arg(app.takes.folder(id).join(&i.file));
    c.args(["-map", "0:a:0", "-ac", "1", "-ar", "4000", "-f", "s16le", "pipe:1"]).stdout(Stdio::piped());
    c.stderr(Stdio::null());
    let mut p = c.spawn().map_err(|e| e.to_string())?;
    let mut out = p.stdout.take().ok_or("no pipe")?;
    // Une crête tous les vingtièmes de seconde, puis au plus mille barres.
    let (mut fine, mut b, mut have, mut n) = (Vec::<u16>::new(), vec![0u8; 64 * 1024], 0usize, 0usize);
    loop {
        let got = out.read(&mut b[have..]).map_err(|e| e.to_string())?;
        have += got;
        for s in b[..have / 2 * 2].as_chunks::<2>().0 {
            if n.is_multiple_of(RATE / 20) {
                fine.push(0);
            }
            n += 1;
            let v = i16::from_le_bytes(*s).unsigned_abs();
            if let Some(l) = fine.last_mut() {
                *l = v.max(*l);
            }
        }
        if have % 2 == 1 {
            b[0] = b[have - 1];
        }
        have %= 2;
        if got == 0 {
            break;
        }
    }
    let _ = p.wait();
    if n == 0 {
        return Err("the recording cannot be read".into());
    }
    let step = fine.len().div_ceil(1000);
    let top = fine.iter().copied().max().unwrap_or(1).max(1000) as f32;
    let peaks: Vec<u32> = fine
        .chunks(step)
        .map(|c| (c.iter().map(|v| *v as f32).sum::<f32>() / c.len() as f32 / top * 100.0).round() as u32)
        .collect();
    let v = json!({ "long": n * 1000 / RATE, "peaks": peaks });
    let _ = model::write(&kept, &v);
    Ok(v)
}

/// Un film à faire.
struct Film {
    item: Item,
    from: String,
    parts: Vec<Span>,
    vf: Option<String>,
    profile: Value,
}

fn plan(app: &App, t: &Take, long: i64) -> Result<Vec<Film>, String> {
    let c = app.config();
    let all = app.profiles.read().unwrap().clone();
    let pgm = whole(app, t).ok_or("the recording is not closed yet")?;
    let ext = |p: &Value| p["ext"].as_str().unwrap_or("mp4").to_string();
    let item = |name: &str, kind: &str, ext: &str| Item {
        id: new_id(),
        name: name.into(),
        kind: kind.into(),
        file: takes::file_name(name, ext),
        busy: true,
        ..Item::default()
    };
    let cuts = cuts(&t.marks, long);
    let mut l = vec![];
    if cuts.is_empty() {
        // Rien à retirer : le même, sans rien recompresser.
        let ext = pgm.file.rsplit('.').next().unwrap_or("mp4").to_string();
        let i = item("Émission montée", "edit", &ext);
        l.push(Film { item: i, from: pgm.file.clone(), parts: vec![(0, long)], vf: None, profile: Value::Null });
    } else {
        let p = rec::video(&all, &c.video).ok_or("no encoding profile of the Core fits")?;
        let parts = kept(&cuts, (0, long));
        if parts.is_empty() {
            return Err("nothing is left of the show".into());
        }
        let i = item("Émission montée", "edit", &ext(p));
        l.push(Film { item: i, from: pgm.file.clone(), parts, vf: Some(rec::again(p)), profile: p.clone() });
    }
    // Les extraits : dans la version verticale si elle est là, sinon le milieu de l'image.
    if let Some(p) = rec::upright(&all, &c.video) {
        let dir = app.takes.folder(&t.id);
        let tall = t.items.iter().find(|i| i.kind == "vertical" && i.error.is_empty() && dir.join(&i.file).is_file());
        for (n, m) in t.marks.iter().filter(|m| m.on && m.kind == "good").enumerate() {
            let to = if m.to == 0 { long } else { m.to.min(long) };
            let parts = kept(&cuts, (m.from.max(0), to));
            if parts.is_empty() {
                continue;
            }
            let who = if m.who.is_empty() { String::new() } else { format!(" - {}", m.who) };
            let i = item(&format!("Extrait {}{who}", n + 1), "extract", &ext(p));
            let from = tall.unwrap_or(&pgm).file.clone();
            l.push(Film { item: i, from, parts, vf: Some(rec::again_tall(p, tall.is_none())), profile: p.clone() });
        }
    }
    Ok(l)
}

/// « Valider l'émission » : les films se font à part, puis partent sur le serveur choisi pour l'émission.
pub fn start(app: &Arc<App>, id: &str, by: &str) -> Result<(), String> {
    let long = wave(app, id)?["long"].as_i64().unwrap_or(0);
    let t = app.takes.get(id).ok_or("this is no longer here")?;
    if t.made.state == "busy" {
        return Err("the show is already being made".into());
    }
    if *app.full.lock().unwrap() {
        return Err("the storage is full".into());
    }
    let films = plan(app, &t, long)?;
    let dir = app.takes.folder(id);
    let old: Vec<String> =
        t.items.iter().filter(|i| ["edit", "extract"].contains(&i.kind.as_str())).map(|i| i.file.clone()).collect();
    old.iter().for_each(|f| drop(std::fs::remove_file(dir.join(f))));
    app.takes.edit(id, |t| {
        t.items.retain(|i| !old.contains(&i.file));
        t.items.splice(0..0, films.iter().map(|f| f.item.clone()));
        t.made = Made { state: "busy".into(), ..Made::default() };
    });
    app.making.lock().unwrap().insert(id.into(), 0);
    tracing::info!("{by} validated « {} »: {} film(s)", t.name, films.len());
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        speech::gentle();
        let len = |f: &Film| f.parts.iter().map(|(a, b)| b - a).sum::<i64>();
        let total = films.iter().map(len).sum::<i64>().max(1);
        let (mut done, mut bad) = (0, String::new());
        for f in &films {
            let mut c = ffmpeg();
            c.arg("-i").arg(dir.join(&f.from));
            match &f.vf {
                None => c.args(["-map", "0", "-c", "copy", "-movflags", "+faststart"]),
                Some(vf) => c
                    .args(["-filter_complex", &graph(&f.parts, vf), "-map", "[out]", "-map", "[a]"])
                    .args(rec::output(&f.profile)),
            };
            let to = dir.join(&f.item.file);
            let r = run(&mut c, &to, |ms| {
                let p = ((done + ms.clamp(0, len(f))) * 100 / total).min(99) as u8;
                app.making.lock().unwrap().insert(id.clone(), p);
            });
            if r.is_ok() && f.vf.is_some() {
                if let Err(e) = rec::tidy(&to) {
                    tracing::warn!("WARN {}: {e}", to.display());
                }
            }
            done += len(f);
            let size = to.metadata().map_or(0, |m| m.len());
            app.takes.item(&id, &f.item.id, |i| {
                (i.busy, i.size, i.error) = (false, size, r.as_ref().err().cloned().unwrap_or_default());
            });
            if let Err(e) = r {
                tracing::warn!("WARN {}: {e}", to.display());
                bad = e;
            }
        }
        app.making.lock().unwrap().remove(&id);
        let state = if bad.is_empty() { "ok" } else { "error" };
        app.takes.edit(&id, |t| t.made = Made { state: state.into(), error: bad.clone() });
        if bad.is_empty() {
            let mp3 = app.takes.get(&id).is_some_and(|t| t.items.iter().any(|i| i.kind == "mp3"));
            if mp3 {
                sound(&app, &id);
            }
            send(&app, &id);
            takes::store(&app, &id, |k| ["edit", "extract", "mp3"].contains(&k));
        }
    });
    Ok(())
}

/// La version MP3 : le son de l'émission montée si elle l'est, sinon de l'émission entière.
pub fn sound(app: &Arc<App>, id: &str) {
    let Some(t) = app.takes.get(id) else { return };
    let edit = t.items.iter().find(|i| i.kind == "edit" && !i.busy && i.size > 0).cloned();
    let Some(from) = edit.or_else(|| whole(app, &t)) else { return };
    let name = "Version MP3";
    let mut item = Item { id: new_id(), name: name.into(), kind: "mp3".into(), ..Item::default() };
    item.file = takes::file_name(name, "mp3");
    item.busy = true;
    let (key, dir) = (item.id.clone(), app.takes.folder(id));
    let to = dir.join(&item.file);
    app.takes.edit(id, |t| {
        t.items.retain(|i| i.kind != "mp3");
        t.items.push(item);
    });
    let mut c = ffmpeg();
    c.arg("-i").arg(dir.join(&from.file)).args(["-map", "0:a:0", "-ac", "2", "-c:a", "libmp3lame", "-b:a", "192k"]);
    let r = run(c.args(["-metadata", &format!("title={}", t.name)]), &to, |_| {});
    app.takes.item(id, &key, |i| {
        (i.busy, i.size) = (false, to.metadata().map_or(0, |m| m.len()));
        i.error = r.err().unwrap_or_default();
    });
}

/// Vers le serveur choisi pour l'émission.
fn send(app: &Arc<App>, id: &str) {
    let c = app.config();
    let Some(t) = app.takes.get(id) else { return };
    let Some(s) = c.shows.iter().find(|s| s.id == t.show).filter(|s| !s.copy.server.is_empty()) else { return };
    let dir = format!("{}/{}", s.copy.dir, takes::file_name(&t.name, "").trim_end_matches('.'));
    for i in t.items.iter().filter(|i| i.error.is_empty() && i.size > 0) {
        if s.copy.all || ["edit", "extract"].contains(&i.kind.as_str()) {
            if let Err(e) = takes::send(app, id, &i.id, &s.copy.server, &dir) {
                app.tell(&format!("{} n’est pas copié : {e}", i.name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(kind: &str, from: i64, to: i64) -> Mark {
        Mark { kind: kind.into(), from, to, on: true, ..Mark::default() }
    }

    #[test]
    fn what_is_removed_and_what_is_left() {
        let l = [m("redo", 1000, 3000), m("good", 0, 9000), m("hold", 2500, 4000), m("redo", 8000, 0)];
        assert_eq!(cuts(&l, 10_000), [(1000, 4000), (8000, 10_000)]);
        assert_eq!(kept(&cuts(&l, 10_000), (0, 10_000)), [(0, 1000), (4000, 8000)]);
        assert_eq!(kept(&cuts(&l, 10_000), (3500, 9000)), [(4000, 8000)]);
        assert_eq!(kept(&[], (5, 1000)), [(5, 1000)]);
        assert!(kept(&[(0, 10)], (0, 10)).is_empty());
        let off = Mark { on: false, ..m("redo", 0, 5000) };
        assert!(cuts(&[off], 10_000).is_empty());
    }

    #[test]
    fn the_film_is_made() {
        let dir = std::env::temp_dir().join(format!("studio-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, tall) = (dir.join("a.mp4"), dir.join("b.mp4"), dir.join("c.mp4"));
        let mut c = ffmpeg();
        c.args(["-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=6", "-f", "lavfi", "-i", "sine=d=6"]);
        run(c.args(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]), &a);
        let p = json!({ "id": "w", "kind": "video", "size": "640×360", "fps": "25p", "ext": "mp4", "ffmpeg":
            ["-r", "25", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mp4"] });
        let make = |vf: &str, to: &Path| {
            let mut c = ffmpeg();
            c.arg("-i").arg(&a).args(["-filter_complex", &graph(&[(0, 1000), (3000, 5000)], vf)]);
            c.args(["-map", "[out]", "-map", "[a]"]).args(rec::output(&p));
            run(&mut c, to);
            let o = Command::new("ffprobe")
                .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
                .args(["-show_entries", "stream=width,height,nb_read_frames", "-of", "csv=p=0"])
                .arg(to)
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        fn run(c: &mut Command, to: &Path) {
            let mut last = 0;
            super::run(c, to, |ms| last = ms).unwrap();
            assert!(last > 2000);
        }
        assert_eq!(make(&rec::again(&p), &b), "640,360,75");
        assert_eq!(make(&rec::again_tall(&p, true), &tall), "360,640,75");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
