//! Le MAM : les vidéos que les plugins de ce serveur (LiveCut, Air…) donnent au MOS du Core. La liste se demande comme le
//! fait une rédaction (`mosReqAll` sur son port bas) ; un média choisi est copié tel quel dans l'émission.
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;

use crate::{
    core::{app_id, enc, Core},
    user::User,
};

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Obj {
    pub id: String,
    pub name: String,
    pub group: String,
    pub ms: u64,
    /// Il a une vignette.
    pub picture: bool,
    #[serde(skip)]
    ready: bool,
    /// Le plugin qui le donne, puis où il se lit chez lui.
    #[serde(skip)]
    app: String,
    #[serde(skip)]
    path: String,
    #[serde(skip)]
    proxy: String,
    #[serde(skip)]
    thumb: String,
}

#[derive(Default)]
pub struct Mam(Mutex<Option<(Instant, Vec<Obj>)>>);

/// Les vidéos d'un `<mosListAll>`.
fn parse(xml: &str) -> Vec<Obj> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return vec![] };
    let text = |n: roxmltree::Node, tag: &str| {
        let c = n.children().find(|c| c.has_tag_name(tag));
        c.and_then(|c| c.text()).unwrap_or("").trim().to_string()
    };
    let one = |n: roxmltree::Node| {
        let base = text(n, "objTB").parse::<u64>().unwrap_or(25).max(1);
        let id = text(n, "objID");
        let mut o = Obj {
            app: id.split_once(':').map(|x| x.0.to_string()).unwrap_or_default(),
            name: text(n, "objSlug"),
            group: text(n, "objGroup"),
            ms: text(n, "objDur").parse::<u64>().unwrap_or(0).saturating_mul(1000) / base,
            ready: text(n, "objAir") != "NOT READY",
            id,
            ..Obj::default()
        };
        let paths = n.children().find(|c| c.has_tag_name("objPaths"));
        for c in paths.iter().flat_map(|p| p.children()).filter(|c| c.is_element()) {
            let v = c.text().unwrap_or("").trim().to_string();
            let tech = c.attribute("techDescription").unwrap_or("").to_uppercase();
            match c.tag_name().name() {
                "objPath" if o.path.is_empty() => o.path = v,
                "objProxyPath" if tech == "JPEG" || tech == "JPG" => o.thumb = v,
                "objProxyPath" if o.proxy.is_empty() => o.proxy = v,
                _ => {}
            }
        }
        o.picture = !o.thumb.is_empty();
        o
    };
    let video = |n: &roxmltree::Node| n.has_tag_name("mosObj") && text(*n, "objType").eq_ignore_ascii_case("VIDEO");
    doc.descendants().filter(video).map(one).filter(|o| !o.id.is_empty() && o.ready).collect()
}

/// Le port d'un plugin sur la machine : celui de son adresse que donne le Core, moins 10 000.
fn port(device: &Value, app: &str) -> Option<u16> {
    let l = device["connectors"].as_array()?;
    let base = l.iter().find(|c| c["id"] == app)?["base"].as_str()?;
    base.trim_end_matches('/').rsplit(':').next()?.parse::<u16>().ok()?.checked_sub(10_000)
}

/// L'extension d'un chemin ou d'une adresse.
pub fn ext(p: &str) -> String {
    let name = p.split(['?', '#']).next().and_then(|p| p.rsplit('/').next()).unwrap_or("");
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| (1..=5).contains(&e.len()) && e.bytes().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "mp4".into())
}

fn device(core: &Core) -> Result<Value, String> {
    core.get("/api/mos/device?at=127.0.0.1")
}

fn fetch(core: &Core) -> Result<Vec<Obj>, String> {
    let dev = device(core)?;
    if dev["enabled"] != true {
        return Err("the MOS of the Core is off".into());
    }
    let said = |e: std::io::Error| format!("MOS: {e}");
    let at = ([127, 0, 0, 1], dev["lowerPort"].as_u64().unwrap_or(10540) as u16);
    let mut s = TcpStream::connect_timeout(&at.into(), Duration::from_secs(3)).map_err(said)?;
    s.set_read_timeout(Some(Duration::from_secs(5))).map_err(said)?;
    // Pas de `ncsID` : le Core ne prend pas Studio pour la rédaction.
    let id = dev["mosId"].as_str().unwrap_or("strata.mos");
    let ask = format!(
        "<mos><mosID>{id}</mosID><ncsID></ncsID><messageID>1</messageID><mosReqAll><pause>0</pause></mosReqAll></mos>"
    );
    s.write_all(ask.as_bytes()).map_err(said)?;
    let (mut all, mut b) = (vec![], [0u8; 65536]);
    loop {
        let n = s.read(&mut b).map_err(said)?;
        all.extend_from_slice(&b[..n]);
        let tail = String::from_utf8_lossy(&all[all.len().saturating_sub(n + 32)..]);
        if n == 0 || tail.contains("</mosListAll>") || tail.contains("<mosListAll/>") {
            break;
        }
        if all.len() > 32 << 20 {
            return Err("MOS: the answer is too long".into());
        }
    }
    let t = String::from_utf8_lossy(&all);
    let from = t.find("<mos>").unwrap_or(0);
    let to = t.rfind("</mos>").map_or(t.len(), |i| i + 6);
    Ok(parse(t.get(from..to).unwrap_or("")))
}

impl Mam {
    /// Ses vidéos, gardées cinq secondes.
    pub fn list(&self, core: &Core) -> Result<Vec<Obj>, String> {
        if let Some((at, l)) = &*self.0.lock().unwrap() {
            if at.elapsed() < Duration::from_secs(5) {
                return Ok(l.clone());
            }
        }
        let l = fetch(core)?;
        *self.0.lock().unwrap() = Some((Instant::now(), l.clone()));
        Ok(l)
    }

    pub fn get(&self, core: &Core, id: &str) -> Result<Obj, String> {
        self.list(core)?.into_iter().find(|o| o.id == id).ok_or_else(|| "this is no longer here".into())
    }

    pub fn thumb(&self, core: &Core, me: &User, id: &str) -> Result<Vec<u8>, String> {
        let o = self.get(core, id)?;
        let mut b = open(core, me, &o, &o.thumb)?;
        b.with_config().limit(4 << 20).read_to_vec().map_err(|e| e.to_string())
    }

    /// Le fichier d'un média, dans `<to>.<ext>` : l'original, sinon sa version légère. Rend l'extension.
    pub fn download(&self, core: &Core, me: &User, o: &Obj, to: &Path, most: u64) -> Result<String, String> {
        let here = o.path.strip_prefix("file://").unwrap_or(&o.path);
        let local = Path::new(here).is_absolute() && Path::new(here).is_file();
        let mut last = "this media has no file".to_string();
        for p in [o.path.as_str(), o.proxy.as_str()].into_iter().filter(|p| !p.is_empty()) {
            let e = ext(p);
            let file = to.with_extension(&e);
            let r = (|| {
                let said = |e: std::io::Error| e.to_string();
                let mut out = std::fs::File::create(&file).map_err(said)?;
                let mut from: Box<dyn Read> = if p == o.path && local {
                    Box::new(std::fs::File::open(here).map_err(said)?)
                } else {
                    Box::new(open(core, me, o, p)?.into_with_config().limit(u64::MAX).reader())
                };
                match std::io::copy(&mut (&mut from).take(most + 1), &mut out).map_err(said)? {
                    0 => Err("the file is empty".to_string()),
                    n if n > most => Err("this file is too big".to_string()),
                    _ => Ok(()),
                }
            })();
            match r {
                Ok(()) => return Ok(e),
                Err(e) => last = e,
            }
            let _ = std::fs::remove_file(&file);
        }
        Err(last)
    }
}

/// Un fichier du plugin qui donne ce média, au nom de la personne.
fn open(core: &Core, me: &User, o: &Obj, path: &str) -> Result<ureq::Body, String> {
    if !path.starts_with('/') {
        return Err("this media has no file".into());
    }
    let port = port(&device(core)?, &o.app).ok_or("the plugin of this media does not answer")?;
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(5))).proxy(None).build().into();
    let r = agent
        .get(format!("http://127.0.0.1:{port}{path}"))
        .header("X-Strata-User-Id", &me.id)
        .header("X-Strata-User", enc(&me.name))
        .header("X-Strata-User-Name", enc(&me.display))
        .header("X-Strata-Admin", if me.admin { "1" } else { "0" })
        .header("X-Strata-App", app_id())
        .call()
        .map_err(|e| e.to_string())?;
    Ok(r.into_body())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_the_core() {
        let l = parse(
            r#"<mos><mosListAll>
<mosObj><objID>livecut:c1</objID><objSlug>Grève</objSlug><objGroup>REC 1</objGroup><objType>VIDEO</objType><objTB>50</objTB><objDur>500</objDur><objAir>READY</objAir><objPaths><objProxyPath techDescription="MP4">/api/clips/c1/download?inline=1</objProxyPath><objProxyPath techDescription="JPEG">/api/clips/c1/thumb.jpg</objProxyPath></objPaths></mosObj>
<mosObj><objID>graphics:x</objID><objSlug>Synthé</objSlug><objType>STILL</objType></mosObj>
</mosListAll></mos>"#,
        );
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].name.as_str(), l[0].ms, l[0].app.as_str(), l[0].picture), ("Grève", 10_000, "livecut", true));
        assert_eq!((ext("/api/clips/c1/download?inline=1"), ext("/media/Sujet.MXF")), ("mp4".into(), "mxf".into()));
        let dev = serde_json::json!({ "connectors": [{ "id": "livecut", "base": "http://127.0.0.1:18101" }] });
        assert_eq!((port(&dev, "livecut"), port(&dev, "x")), (Some(8101), None));
    }
}
