//! Le compte des caméras Sony : leur page (HTTP, Digest) l'allume, la met en veille et dit son modèle. Le reste passe
//! par VISCA ([`crate::ptz`]), qui n'a pas de mot de passe.
//!
//! Huit refus de suite bloquent la caméra une minute : un mot de passe refusé n'est pas redonné tant qu'il n'a pas
//! changé.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{hub::Hub, rig::Camera, App};

const EVERY: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Door {
    Open,
    Refused,
    /// Elle ne répond pas.
    Closed,
}

struct Seen {
    who: (String, String, String),
    door: Door,
    model: String,
    at: Instant,
}

#[derive(Default)]
pub struct Accounts(Mutex<HashMap<String, Seen>>, Mutex<HashMap<String, Follow>>);

/// Le cadrage automatique demandé à une caméra (vide : arrêté), et ce qu'elle a répondu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    pub size: String,
    pub said: Option<bool>,
    /// La demande : une plus récente la remplace.
    n: u64,
}

impl Accounts {
    pub fn refused(&self, id: &str) -> bool {
        self.0.lock().unwrap().get(id).is_some_and(|s| s.door == Door::Refused)
    }

    /// Elle sait suivre quelqu'un seule (« PTZ Auto Framing »).
    pub fn follows(&self, id: &str) -> bool {
        self.model(id).is_some_and(|m| ["AM7", "FR7", "A40", "A12"].iter().any(|k| m.ends_with(k)))
    }

    pub fn following(&self, id: &str) -> Follow {
        self.1.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    pub fn model(&self, id: &str) -> Option<String> {
        let l = self.0.lock().unwrap();
        l.get(id).filter(|s| s.door == Door::Open && !s.model.is_empty()).map(|s| s.model.clone())
    }
}

fn md5(s: &str) -> String {
    format!("{:x}", md5::compute(s.as_bytes()))
}

/// Une valeur de l'en-tête `WWW-Authenticate: Digest …`.
fn field(h: &str, k: &str) -> Option<String> {
    let i = h.match_indices(k).map(|m| m.0).find(|i| {
        let before = h[..*i].chars().last();
        h[i + k.len()..].starts_with('=') && before.is_none_or(|c| c == ' ' || c == ',')
    })?;
    let v = &h[i + k.len() + 1..];
    Some(match v.strip_prefix('"') {
        Some(q) => q[..q.find('"')?].into(),
        None => v[..v.find([',', ' ']).unwrap_or(v.len())].into(),
    })
}

fn digest(asked: &str, uri: &str, user: &str, password: &str, own: &str) -> Option<String> {
    let (realm, nonce) = (field(asked, "realm")?, field(asked, "nonce")?);
    let (a, b) = (md5(&format!("{user}:{realm}:{password}")), md5(&format!("GET:{uri}")));
    let user = user.replace(['"', '\\'], "");
    let mut h = format!("Digest username=\"{user}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\"");
    if field(asked, "qop").is_some_and(|q| q.split(',').any(|x| x.trim() == "auth")) {
        let r = md5(&format!("{a}:{nonce}:00000001:{own}:auth:{b}"));
        h += &format!(", qop=auth, nc=00000001, cnonce=\"{own}\", response=\"{r}\"");
    } else {
        h += &format!(", response=\"{}\"", md5(&format!("{a}:{nonce}:{b}")));
    }
    if let Some(o) = field(asked, "opaque") {
        h += &format!(", opaque=\"{o}\"");
    }
    Some(h)
}

/// Une demande à sa page.
fn ask(host: &str, uri: &str, user: &str, password: &str) -> Result<String, Door> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(4)))
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into();
    let home = format!("http://{host}/");
    let get = |auth: Option<&str>| {
        // Sans sa propre adresse en `Referer`, elle refuse les commandes.
        let mut r = agent.get(format!("http://{host}{uri}")).header("Referer", &home);
        if let Some(a) = auth {
            r = r.header("Authorization", a);
        }
        r.call().map_err(|_| Door::Closed)
    };
    let mut r = get(None)?;
    if r.status() == 401 {
        let asked = r.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if user.is_empty() {
            return Err(Door::Refused);
        }
        let h = digest(&asked, uri, user, password, &crate::new_id()).ok_or(Door::Closed)?;
        r = get(Some(&h))?;
    }
    match r.status().as_u16() {
        200..=299 => r.body_mut().read_to_string().map_err(|_| Door::Closed),
        401 | 403 => Err(Door::Refused),
        _ => Err(Door::Closed),
    }
}

/// Sa page répond à ce compte ; sans compte, elle répond.
pub fn hello(c: &Camera) -> Result<(), String> {
    match ask(c.host(), "/command/inquiry.cgi?inq=system", &c.user, &c.password) {
        Ok(_) => Ok(()),
        Err(Door::Refused) if c.user.is_empty() => Err("Compte demandé".into()),
        Err(Door::Refused) => Err("Mot de passe refusé".into()),
        Err(_) => Err("Ne répond pas".into()),
    }
}

/// L'allume, ou la met en veille, par sa page.
pub fn power(c: &Camera, on: bool) -> bool {
    let uri = format!("/command/main.cgi?System={}", if on { "on" } else { "standby" });
    !c.user.is_empty() && ask(c.host(), &uri, &c.user, &c.password).is_ok()
}

/// La place que prend la personne dans l'image, dans l'échelle de la caméra : serré, poitrine, taille.
fn framing(size: &str) -> u32 {
    match size {
        "tight" => 200,
        "loose" => 510,
        _ => 310,
    }
}

/// Cadre quelqu'un : la caméra va à son cadre gardé, puis le suit seule si `size` n'est pas vide.
pub fn aim(app: &Arc<App>, c: &Camera, frame: &str, size: &str) {
    let l = &app.accounts;
    let had = l.following(&c.id);
    if size.is_empty() && (had.size.is_empty() || !l.follows(&c.id)) {
        // Rien à arrêter.
        app.heads.recall(&c.id, frame);
        return;
    }
    if had.size == size && had.said != Some(false) {
        return;
    }
    let n = had.n + 1;
    l.1.lock().unwrap().insert(c.id.clone(), Follow { size: size.into(), said: None, n });
    let (app, c, frame, size) = (app.clone(), c.clone(), frame.to_string(), size.to_string());
    std::thread::spawn(move || {
        let go = |q: &str| {
            let r = ask(c.host(), &format!("/analytics/ptzautoframing.cgi?{q}"), &c.user, &c.password);
            r.inspect_err(|e| tracing::warn!("WARN {}: PtzAutoFraming {e:?}", c.name)).is_ok()
        };
        let mut ok = had.size.is_empty() || go("PtzAutoFraming=off");
        if had.size.is_empty() || size.is_empty() {
            app.heads.recall(&c.id, &frame);
        }
        if !size.is_empty() {
            if !frame.is_empty() && had.size.is_empty() {
                // Le temps d'y aller : elle suit qui est devant elle.
                std::thread::sleep(Duration::from_millis(1500));
            }
            if app.accounts.following(&c.id).n != n {
                return;
            }
            ok = go("PtzAutoFraming=on") && go(&format!("PtzAutoFramingAdjustSetting=0,0,{}", framing(&size)));
        }
        if let Some(f) = app.accounts.1.lock().unwrap().get_mut(&c.id).filter(|f| f.n == n) {
            f.said = Some(ok);
        }
    });
}

/// Vérifie les comptes, un à la fois.
pub fn run(hub: &Arc<Hub>) {
    let seen = &hub.shared.accounts;
    loop {
        let all: Vec<Camera> = hub.apps().iter().flat_map(|a| a.studio().cameras.clone()).collect();
        let l: Vec<&Camera> =
            all.iter().filter(|c| c.kind == "ptz" && !c.address.is_empty() && !c.user.is_empty()).collect();
        seen.0.lock().unwrap().retain(|id, _| l.iter().any(|c| c.id == *id));
        for c in l {
            let who = (c.host().to_string(), c.user.clone(), c.password.clone());
            let wait = seen
                .0
                .lock()
                .unwrap()
                .get(&c.id)
                .is_some_and(|s| s.who == who && (s.door == Door::Refused || s.at.elapsed() < EVERY));
            if wait {
                continue;
            }
            let r = ask(c.host(), "/command/inquiry.cgi?inq=system", &c.user, &c.password);
            let model = r.as_deref().ok().and_then(|t| t.split('&').find_map(|p| p.trim().strip_prefix("ModelName=")));
            let s = Seen {
                who,
                model: model.unwrap_or("").into(),
                door: r.as_ref().err().copied().unwrap_or(Door::Open),
                at: Instant::now(),
            };
            seen.0.lock().unwrap().insert(c.id.clone(), s);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    #[test]
    fn the_answer_of_the_standard() {
        // L'exemple de la RFC 2617.
        let asked = "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"";
        let h = digest(asked, "/dir/index.html", "Mufasa", "Circle Of Life", "0a4f113b").unwrap();
        assert!(h.contains("response=\"6629fae49393a05397450978507c4ef1\"") && h.contains("opaque=\"5ccc"), "{h}");
        assert_eq!(field("Digest cnonce=\"x\", nonce=abc, realm=\"r\"", "nonce").unwrap(), "abc");
    }

    #[test]
    fn a_camera_and_its_password() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for s in l.incoming().map_while(Result::ok) {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut path, mut auth) = (String::new(), String::new());
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) < 3 {
                        break;
                    }
                    if path.is_empty() {
                        path = h.split(' ').nth(1).unwrap().into();
                    }
                    if let Some(a) = h.to_lowercase().strip_prefix("authorization:") {
                        auth = a.into();
                    }
                }
                let own = field(&auth, "cnonce").unwrap_or_default();
                let good =
                    digest("Digest realm=\"FR7\", nonce=\"n1\", qop=\"auth\"", &path, "admin", "bon", &own).unwrap();
                let ok = field(&auth, "response").is_some_and(|x| Some(x) == field(&good, "response"));
                let (code, more, body) = if ok {
                    ("200 OK", "", "Power=on&ModelName=ILME-FR7&Serial=1")
                } else {
                    ("401 Unauthorized", "WWW-Authenticate: Digest realm=\"FR7\", nonce=\"n1\", qop=\"auth\"\r\n", "")
                };
                let mut s = s;
                write!(s, "HTTP/1.1 {code}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    .unwrap();
            }
        });
        let uri = "/command/inquiry.cgi?inq=system";
        assert!(ask(&host, uri, "admin", "bon").unwrap().contains("ILME-FR7"));
        assert_eq!(ask(&host, uri, "admin", "faux"), Err(Door::Refused));
        assert_eq!(ask("127.0.0.1:9", uri, "admin", "bon"), Err(Door::Closed));
    }
}
