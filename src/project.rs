//! Le projet de montage : un fichier FCP 7 XML, que Premiere et DaVinci Resolve ouvrent. Les coupes de l'émission sur
//! les fichiers des caméras, le programme en entier dessous (éteint), son son, et chaque micro sur sa piste.
use std::{collections::HashMap, fmt::Write, path::Path, process::Command};

use serde_json::Value;

use crate::{
    takes::{sent_name, Item, Take},
    App,
};

/// Ce que ffprobe dit d'un fichier.
#[derive(Clone, Debug, Default, PartialEq)]
struct Media {
    w: u32,
    h: u32,
    /// Images par seconde ; 0 : que du son.
    rate: (u64, u64),
    interlaced: bool,
    channels: u32,
    ms: i64,
}

fn probe(f: &Path) -> Option<Media> {
    let o =
        Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(f).output();
    let v: Value = serde_json::from_slice(&o.ok()?.stdout).ok()?;
    let l = v["streams"].as_array()?;
    let of = |k: &str| l.iter().find(|s| s["codec_type"] == k);
    let n = |v: &Value| v.as_u64().unwrap_or(0) as u32;
    let rate = of("video").and_then(|s| s["r_frame_rate"].as_str()?.split_once('/'));
    let rate = rate.and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).filter(|r: &(u64, u64)| r.1 > 0);
    let order = of("video").and_then(|s| s["field_order"].as_str()).unwrap_or("progressive");
    let mut m = Media {
        w: of("video").map_or(0, |s| n(&s["width"])),
        h: of("video").map_or(0, |s| n(&s["height"])),
        rate: rate.unwrap_or((0, 1)),
        interlaced: !["progressive", "unknown"].contains(&order),
        channels: of("audio").map_or(0, |s| n(&s["channels"])),
        ms: v["format"]["duration"].as_str()?.parse::<f64>().ok().map(|d| (d * 1000.0) as i64)?,
    };
    // Entrelacé, certains fichiers annoncent les trames.
    if m.interlaced && m.rate.0 >= 40 * m.rate.1 {
        m.rate.1 *= 2;
    }
    Some(m)
}

fn text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn frames(ms: i64, r: (u64, u64)) -> i64 {
    ((ms as i128 * r.0 as i128 + r.1 as i128 * 500) / (r.1 as i128 * 1000).max(1)) as i64
}

/// La cadence telle que l'écrit ce format : une base entière, et si elle est « NTSC ».
fn rate(r: (u64, u64)) -> String {
    let base = (r.0 as f64 / r.1.max(1) as f64).round() as u64;
    format!("<rate><timebase>{base}</timebase><ntsc>{}</ntsc></rate>", if r.1 == 1001 { "TRUE" } else { "FALSE" })
}

struct Clip<'a> {
    item: &'a Item,
    m: &'a Media,
}

/// Les fichiers : décrits la première fois, rappelés ensuite.
#[derive(Default)]
struct Book(HashMap<String, ()>);

impl Book {
    fn file(&mut self, t: &Take, c: &Clip, seq: (u64, u64)) -> String {
        let id = format!("file-{}", c.item.id);
        if self.0.insert(id.clone(), ()).is_some() {
            return format!("<file id=\"{id}\"/>");
        }
        let (name, r) = (sent_name(t, c.item), if c.m.rate.0 == 0 { seq } else { c.m.rate });
        let mut s = format!(
            "<file id=\"{id}\"><name>{}</name><pathurl>{}</pathurl>{}<duration>{}</duration><media>",
            text(&name),
            crate::core::enc(&name),
            rate(r),
            frames(c.m.ms, r)
        );
        if c.m.rate.0 > 0 {
            s += &format!("<video><samplecharacteristics>{}</samplecharacteristics></video>", shape(c.m, r));
        }
        if c.m.channels > 0 {
            s += &format!("<audio><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics><channelcount>{}</channelcount></audio>", c.m.channels);
        }
        s + "</media></file>"
    }
}

fn shape(m: &Media, r: (u64, u64)) -> String {
    format!(
        "{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio><fielddominance>{}</fielddominance>",
        rate(r),
        m.w,
        m.h,
        if m.interlaced { "upper" } else { "none" }
    )
}

/// Un morceau d'un fichier dans la séquence ; `channel` : une piste de son.
#[allow(clippy::too_many_arguments)]
fn clip(
    book: &mut Book,
    t: &Take,
    c: &Clip,
    seq: (u64, u64),
    (a, b): (i64, i64),
    on: bool,
    channel: u32,
    n: &mut u32,
) -> String {
    *n += 1;
    let r = if c.m.rate.0 == 0 { seq } else { c.m.rate };
    let source = if channel > 0 {
        format!("<sourcetrack><mediatype>audio</mediatype><trackindex>{channel}</trackindex></sourcetrack>")
    } else {
        String::new()
    };
    format!(
        "<clipitem id=\"clip-{n}\"><name>{}</name><enabled>{}</enabled><duration>{}</duration>{}<start>{}</start><end>{}</end><in>{}</in><out>{}</out>{}{source}</clipitem>\n",
        text(&c.item.name),
        if on { "TRUE" } else { "FALSE" },
        frames(c.m.ms, r),
        rate(r),
        frames(a, seq),
        frames(b, seq),
        frames(a, r),
        frames(b, r),
        book.file(t, c, seq),
    )
}

/// Les plans à la suite : la caméra (vide : ce qu'aucune caméra n'a filmé) et ses instants.
fn spans(cuts: &[(i64, String)], known: impl Fn(&str) -> bool, long: i64) -> Vec<(String, i64, i64)> {
    let mut l: Vec<(String, i64, i64)> = vec![];
    for (i, (at, cam)) in cuts.iter().enumerate() {
        let from = if i == 0 { 0 } else { (*at).clamp(0, long) };
        let to = cuts.get(i + 1).map_or(long, |c| c.0.clamp(0, long));
        let cam = if known(cam) { cam.clone() } else { String::new() };
        if to <= from {
            continue;
        }
        match l.last_mut() {
            Some(x) if x.0 == cam => x.2 = to,
            _ => l.push((cam, from, to)),
        }
    }
    if l.is_empty() && long > 0 {
        l.push((String::new(), 0, long));
    }
    l
}

fn build(t: &Take, l: &[(Item, Media)]) -> Option<String> {
    let of = |k: &str| l.iter().find(|(i, m)| i.kind == k && m.rate.0 > 0).map(|(item, m)| Clip { item, m });
    let whole = of("pgm").or_else(|| of("clean"))?;
    let (seq, long) = (whole.m.rate, whole.m.ms);
    let cam = |id: &str| l.iter().find(|(i, m)| !id.is_empty() && i.cam == id && m.rate.0 > 0);
    let (mut book, mut n) = (Book::default(), 0);
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\">\n");
    let _ = write!(
        x,
        "<sequence id=\"sequence\"><name>{}</name><duration>{}</duration>{}<timecode>{}<string>00:00:00:00</string><frame>0</frame><displayformat>NDF</displayformat></timecode>\n<media><video><format><samplecharacteristics>{}</samplecharacteristics></format>\n<track>\n",
        text(&t.name),
        frames(long, seq),
        rate(seq),
        rate(seq),
        shape(whole.m, seq)
    );
    // Un extrait de film que personne n'a filmé (jingle, document à côté) vient de la version sans habillage.
    let clean = of("clean").unwrap_or(Clip { ..whole });
    for (id, a, b) in spans(&t.cuts, |c| cam(c).is_some_and(|c| c.1.ms > 0), long) {
        let own = cam(&id).map(|(item, m)| Clip { item, m });
        let b = own.as_ref().map_or(b, |c| b.min(c.m.ms));
        if b > a {
            x += &clip(&mut book, t, own.as_ref().unwrap_or(&clean), seq, (a, b), true, 0, &mut n);
        }
    }
    x += "</track>\n<track><enabled>TRUE</enabled>\n";
    x += &clip(&mut book, t, &whole, seq, (0, long), false, 0, &mut n);
    x += "</track></video>\n<audio><numOutputChannels>2</numOutputChannels><format><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics></format>\n";
    for c in 1..=whole.m.channels.min(2) {
        let _ = write!(
            x,
            "<track><outputchannelindex>{c}</outputchannelindex>\n{}</track>\n",
            clip(&mut book, t, &whole, seq, (0, long), true, c, &mut n)
        );
    }
    // Les micros, prêts à remplacer le mélange.
    for (item, m) in l.iter().filter(|(i, m)| i.kind == "mics" && m.channels > 0) {
        let c = Clip { item, m };
        for k in 1..=m.channels.min(2) {
            let _ =
                write!(x, "<track>\n{}</track>\n", clip(&mut book, t, &c, seq, (0, long.min(m.ms)), false, k, &mut n));
        }
    }
    x += "</audio></media>\n";
    for m in &t.marks {
        let name = match m.kind.as_str() {
            "redo" => "À refaire",
            "good" => "Bon moment",
            _ => "Image d’attente",
        };
        let to = if m.to == 0 { long } else { m.to.min(long) };
        let _ = writeln!(
            x,
            "<marker><name>{name}</name><comment>{}</comment><in>{}</in><out>{}</out></marker>",
            text(&m.text),
            frames(m.from.max(0), seq),
            frames(to, seq)
        );
    }
    x += "</sequence>\n</xmeml>\n";
    Some(x)
}

/// Écrit le projet du tournage ; None : rien à monter.
pub fn write(app: &App, t: &Take, file: &Path) -> Option<Result<(), String>> {
    let dir = app.takes.folder(&t.id);
    if !t.items.iter().any(|i| i.kind == "cams" && i.size > 0) {
        return None;
    }
    let ready = |i: &&Item| i.size > 0 && ["pgm", "clean", "cams", "mics"].contains(&i.kind.as_str());
    let l: Vec<(Item, Media)> =
        t.items.iter().filter(ready).filter_map(|i| Some((i.clone(), probe(&dir.join(&i.file))?))).collect();
    Some(std::fs::write(file, build(t, &l)?).map_err(|e| e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takes::Mark;

    fn cut(at: i64, cam: &str) -> (i64, String) {
        (at, cam.into())
    }

    #[test]
    fn the_shots_follow_each_other() {
        let known = |c: &str| ["a", "b"].contains(&c);
        let l =
            spans(&[cut(-300, "a"), cut(4000, "b"), cut(4000, "a"), cut(9000, "x"), cut(12_000, "")], known, 10_000);
        assert_eq!(l, [("a".into(), 0, 9000), (String::new(), 9000, 10_000)]);
        assert_eq!(spans(&[], known, 500), [(String::new(), 0, 500)]);
    }

    #[test]
    fn a_project_the_editors_open() {
        let item = |id: &str, kind: &str, name: &str, cam: &str| Item {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            file: format!("{name}.mp4"),
            cam: cam.into(),
            size: 1,
            ..Item::default()
        };
        let film = Media { w: 1920, h: 1080, rate: (25, 1), interlaced: false, channels: 2, ms: 10_000 };
        let mic = Media { rate: (0, 1), channels: 1, ms: 10_000, ..Media::default() };
        let l = vec![
            (item("1", "pgm", "PGM", ""), film.clone()),
            (item("2", "cams", "Cam 1", "a"), film.clone()),
            (item("3", "cams", "Cam 2 & 3", "b"), Media { rate: (50, 1), ..film }),
            (item("4", "mics", "Micro de Ann", ""), mic),
        ];
        let t = Take {
            name: "Le <Club>".into(),
            cuts: vec![cut(0, "a"), cut(4000, "b"), cut(6000, "")],
            marks: vec![Mark { kind: "good".into(), from: 1000, to: 2000, ..Mark::default() }],
            ..Take::default()
        };
        let x = build(&t, &l).unwrap();
        // Cam 2 est à 50 images : ses points sont comptés dans sa cadence.
        assert!(x.contains("<start>100</start><end>150</end><in>200</in><out>300</out>"));
        assert!(x.contains("<start>150</start><end>250</end><in>150</in><out>250</out><file id=\"file-1\">"));
        assert!(x.contains("Cam 2 &amp; 3") && x.contains("Le &lt;Club&gt;"));
        assert_eq!(x.matches("<pathurl>").count(), 4);
        assert_eq!((x.matches("<file ").count(), x.matches("<clipitem ").count()), (7, 7));
        assert!(x.contains("<in>25</in><out>50</out></marker>"));
        for k in ["track", "clipitem", "media", "sequence", "video", "audio"] {
            assert_eq!(
                x.matches(&format!("<{k}>")).count() + x.matches(&format!("<{k} ")).count(),
                x.matches(&format!("</{k}>")).count(),
                "{k}"
            );
        }
    }
}
