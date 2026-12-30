//! Après le tournage : la version MP3.
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use crate::{
    new_id,
    takes::{self, Item, Take},
    App,
};

fn ffmpeg() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"]).stdin(Stdio::null()).stderr(Stdio::piped());
    c
}

/// Lance ffmpeg jusqu'au bout.
fn run(c: &mut Command, file: &Path) -> Result<(), String> {
    let o = c.arg(file).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "ffmpeg is not on this server".into()
        } else {
            e.to_string()
        }
    })?;
    if o.status.success() {
        return Ok(());
    }
    let t = String::from_utf8_lossy(&o.stderr);
    let said: String = t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect();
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

/// La version MP3 : le son du programme.
pub fn sound(app: &Arc<App>, id: &str) {
    let Some(t) = app.takes.get(id) else { return };
    let Some(from) = whole(app, &t) else { return };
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
    let r = run(c.args(["-metadata", &format!("title={}", t.name)]), &to);
    app.takes.item(id, &key, |i| {
        (i.busy, i.size) = (false, to.metadata().map_or(0, |m| m.len()));
        i.error = r.err().unwrap_or_default();
    });
}
