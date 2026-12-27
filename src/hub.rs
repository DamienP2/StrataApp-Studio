//! Les studios du Core (Réglages › Exploitation › Studios), un moteur ([`App`]) par studio : ses émissions, sa
//! réalisation, ses enregistrements. Ce qui ne dépend d'aucun (le Core, MXL, les profils, le modèle de parole) est
//! commun ([`Shared`]).
//!
//! Le studio `studio` est celui d'avant les studios : ses données restent à leur place et ses flux gardent leurs noms.
//! Une page dit le sien au début de l'adresse (`/s/<studio>/api/…`) ; sans rien, c'est celui de son poste.
use std::{
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex, RwLock},
    time::Duration,
};

use axum::{
    extract::{FromRequestParts, Request},
    http::{request::Parts, StatusCode, Uri},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use strata_mxl::Mxl;

use crate::{core::Core, day, deck, dests, model, ptz, speech, takes, App, Nudge};

/// Le studio de départ.
pub const HOME: &str = "studio";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Camera {
    /// L'identifiant de son entrée.
    pub id: String,
    /// `ptz` (motorisée) ou `fixed`.
    pub kind: String,
    pub name: String,
    pub address: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Control {
    pub id: String,
    /// `tablet`, `touch` ou `deck`.
    pub kind: String,
    pub name: String,
    pub station: String,
    pub address: String,
}

/// Un studio, tel que le Core le donne.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Studio {
    pub id: String,
    pub number: u32,
    pub name: String,
    pub cameras: Vec<Camera>,
    pub controls: Vec<Control>,
    /// L'écran de retour : `web` ou `output`.
    pub screen: String,
}

impl Studio {
    fn home() -> Studio {
        Studio { id: HOME.into(), number: 1, name: "Studio 1".into(), screen: "web".into(), ..Studio::default() }
    }

    pub fn camera(&self, id: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.id == id)
    }
}

/// Ce que tous les studios partagent.
pub struct Shared {
    pub core: Core,
    pub zone: RwLock<jiff::tz::TimeZone>,
    pub speech: speech::Speech,
    /// Ce que le Core donne : les profils, les serveurs de fichiers, le disque plein, le serveur trop chargé.
    pub profiles: RwLock<Vec<Value>>,
    pub servers: RwLock<Vec<Value>>,
    pub full: Mutex<bool>,
    pub busy: Mutex<bool>,
    /// Les caméras motorisées, de tous les studios : elles répondent toutes au même port.
    pub heads: ptz::Heads,
    wake: Nudge,
    domain: Mutex<Option<String>>,
    mxl: Mutex<(Option<Arc<Mxl>>, Option<String>)>,
}

impl Shared {
    pub fn new(core: Core) -> Shared {
        Shared {
            core,
            zone: RwLock::new(jiff::tz::TimeZone::system()),
            speech: Default::default(),
            profiles: Default::default(),
            servers: Default::default(),
            full: Default::default(),
            busy: Default::default(),
            heads: Default::default(),
            wake: Default::default(),
            domain: Default::default(),
            mxl: Default::default(),
        }
    }

    /// L'heure du serveur, dans son fuseau.
    pub fn now(&self) -> jiff::Zoned {
        jiff::Timestamp::now().to_zoned(self.zone.read().unwrap().clone())
    }

    /// MXL, ouvert au premier besoin sur le domaine que donne le Core (ou `STRATA_MXL_DOMAIN`).
    pub fn mxl(&self) -> Option<Arc<Mxl>> {
        let given = std::env::var("STRATA_MXL_DOMAIN").ok().filter(|d| !d.is_empty());
        let domain = given.or_else(|| self.domain.lock().unwrap().clone())?;
        let mut m = self.mxl.lock().unwrap();
        if m.0.is_none() {
            match Mxl::open_at(Path::new(&domain)) {
                Ok(x) => m.0 = Some(Arc::new(x)),
                Err(e) => {
                    if m.1.as_ref() != Some(&e) {
                        tracing::warn!("WARN MXL: {e}");
                        m.1 = Some(e);
                    }
                }
            }
        }
        m.0.clone()
    }

    /// Revoir les sources maintenant.
    pub fn poke(&self) {
        self.wake.ring();
    }
}

pub struct Hub {
    pub shared: Arc<Shared>,
    apps: RwLock<Vec<Arc<App>>>,
    data: PathBuf,
    takes: PathBuf,
    /// Une seule liste prise à la fois.
    taking: Mutex<()>,
}

impl Hub {
    pub fn new(shared: Arc<Shared>, data: PathBuf, takes: PathBuf) -> Hub {
        Hub { shared, apps: RwLock::default(), data, takes, taking: Mutex::default() }
    }

    /// Les studios, par numéro.
    pub fn apps(&self) -> Vec<Arc<App>> {
        self.apps.read().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Arc<App>> {
        self.apps.read().unwrap().iter().find(|a| a.id == id).cloned()
    }

    /// Le studio dont ce poste est une commande.
    pub fn of_station(&self, station: &str) -> Option<Arc<App>> {
        let has = |a: &&Arc<App>| a.studio().controls.iter().any(|c| c.kind != "deck" && c.station == station);
        self.apps.read().unwrap().iter().find(has).filter(|_| !station.is_empty()).cloned()
    }

    /// Celui qui a cette entrée.
    pub fn of_input(&self, id: &str) -> Option<Arc<App>> {
        self.apps.read().unwrap().iter().find(|a| a.config().input(id).is_some()).cloned()
    }

    fn cache(&self) -> PathBuf {
        self.data.join("studios.json")
    }

    /// La dernière liste connue, sinon le studio de départ : l'antenne n'attend pas le Core.
    pub fn remembered(&self) -> Vec<Studio> {
        std::fs::read(self.cache())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| vec![Studio::home()])
    }

    /// Demande la liste au Core.
    pub fn read(self: &Arc<Self>) {
        let Ok(v) = self.shared.core.get("/api/studios") else { return };
        if let Ok(l) = serde_json::from_value::<Vec<Studio>>(v["studios"].clone()) {
            self.take(l);
        }
    }

    /// Les studios du Core : ceux qui arrivent démarrent, ceux qui partent s'arrêtent proprement.
    pub fn take(self: &Arc<Self>, l: Vec<Studio>) {
        let _one = self.taking.lock().unwrap();
        let had = self.apps();
        if had.len() == l.len() && had.iter().zip(&l).all(|(a, s)| *a.studio() == *s) {
            return;
        }
        let mut now = vec![];
        for s in &l {
            now.push(match had.iter().find(|a| a.id == s.id) {
                Some(a) => {
                    a.settle(s.clone());
                    deck::follow(a);
                    a.clone()
                }
                None => self.start(s.clone()),
            });
        }
        *self.apps.write().unwrap() = now;
        for a in had.into_iter().filter(|a| !l.iter().any(|s| s.id == a.id)) {
            tracing::info!("the studio « {} » is gone", a.studio().name);
            std::thread::spawn(move || a.end());
        }
        self.shared.heads.set(l.iter().flat_map(|s| &s.cameras).filter(|c| c.kind == "ptz"));
        if let Err(e) = model::write(&self.cache(), &l) {
            tracing::error!("ERROR the studios are not kept: {e}");
        }
        self.shared.poke();
    }

    fn start(&self, s: Studio) -> Arc<App> {
        let (data, takes) = if s.id == HOME {
            (self.data.clone(), self.takes.clone())
        } else {
            (self.data.join("studios").join(&s.id), self.takes.join(&s.id))
        };
        if let Err(e) = std::fs::create_dir_all(&data) {
            tracing::error!("ERROR cannot create {}: {e}", data.display());
        }
        tracing::info!("the studio « {} » starts", s.name);
        let a = Arc::new(App::new(self.shared.clone(), s.clone(), data, takes));
        a.settle(s);
        a.start();
        deck::follow(&a);
        a
    }

    /// Ce qui est branché, pour la page du Core.
    pub fn plugged(&self) -> Value {
        let l = self.apps().into_iter().map(|a| (a.id.clone(), a.plugged()));
        json!({ "studios": l.collect::<serde_json::Map<_, _>>() })
    }
}

/// Suit le Core : les sources, toutes les trois secondes ; ses réglages, plus rarement.
pub fn follow(hub: &Arc<Hub>) {
    let s = &hub.shared;
    let mut zone = String::new();
    let mut n = 0u32;
    loop {
        if n.is_multiple_of(5) {
            hub.read();
        }
        if let Ok((l, domain)) = s.core.sources() {
            *s.domain.lock().unwrap() = domain;
            hub.apps().iter().for_each(|a| a.follow(&l));
        }
        if n.is_multiple_of(20) {
            if let Some(z) = s.core.timezone().filter(|z| *z != zone) {
                if let Ok(t) = jiff::tz::TimeZone::get(&z) {
                    *s.zone.write().unwrap() = t;
                    zone = z;
                }
            }
        }
        if n.is_multiple_of(3) {
            if let Ok(r) = s.core.runtime() {
                let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
                *s.profiles.write().unwrap() = list("profiles");
                *s.servers.write().unwrap() = list("sends");
                s.speech.set(&r["ai"][speech::NEED]);
                if let Some(f) = r["storage"]["recordings"]["full"].as_bool() {
                    *s.full.lock().unwrap() = f;
                }
            }
            *s.busy.lock().unwrap() = s.core.busy();
        }
        for a in hub.apps() {
            if n.is_multiple_of(7) {
                // Une réponse manquée n'efface pas le jour.
                if let Some(d) = day::read(&a, &a.config().shows) {
                    *a.day.write().unwrap() = d;
                }
            }
            if !a.rolling() {
                a.ears.lock().unwrap().clear();
            }
        }
        n = n.wrapping_add(1);
        s.wake.wait(Duration::from_secs(3));
    }
}

impl App {
    /// Ce que le Core règle : les caméras ont leur entrée, toujours là, sous leur nom.
    pub fn settle(&self, s: Studio) {
        let was = std::mem::replace(&mut *self.studio.write().unwrap(), Arc::new(s.clone()));
        let _ = self.change(|c| {
            // Une caméra retirée du Core emporte son entrée ; les autres entrées (micros, invités) restent.
            c.inputs.retain(|i| s.camera(&i.id).is_some() || was.camera(&i.id).is_none());
            let mut l: Vec<model::Input> = vec![];
            for k in &s.cameras {
                let mut i = c.input(&k.id).cloned().unwrap_or_default();
                (i.id, i.name) = (k.id.clone(), k.name.clone());
                l.push(i);
            }
            l.extend(c.inputs.drain(..).filter(|i| s.camera(&i.id).is_none()));
            c.inputs = l;
            Ok(())
        });
    }

    /// Le studio n'est plus dans le Core : ses fichiers se ferment, ses sorties sont rendues.
    pub fn end(self: &Arc<Self>) {
        takes::finish(self, Duration::from_secs(8));
        self.gone.store(true, Ordering::SeqCst);
        self.feeds.follow(self, vec![]);
        deck::stop(self);
        std::thread::sleep(Duration::from_millis(500));
        dests::give_back(self);
    }

    pub fn studio(&self) -> Arc<Studio> {
        self.studio.read().unwrap().clone()
    }

    /// Le canal du Core : `pgm`, ou `<studio>.pgm`.
    pub fn channel(&self, c: &str) -> String {
        channel(&self.id, c)
    }

    pub fn flow(&self, c: &str) -> String {
        flow(&self.id, c)
    }

    fn plugged(&self) -> Value {
        let s = self.studio();
        let signal = self.air.lock().unwrap().signal.clone();
        let cameras = s.cameras.iter().map(|c| {
            let v = if c.kind == "ptz" { self.heads.said(&c.id) } else { json!({ "online": signal.contains(&c.id) }) };
            (c.id.clone(), v)
        });
        let decks = self.decks.lock().unwrap();
        let controls = decks.iter().map(|(id, d)| (id.clone(), d.said()));
        json!({
            "cameras": cameras.collect::<serde_json::Map<_, _>>(),
            "controls": controls.collect::<serde_json::Map<_, _>>(),
            "screen": { "online": crate::now_ms() - self.watched.load(Ordering::Relaxed) < 5000, "url": format!("/e/{}", self.config().screen) },
        })
    }
}

pub fn channel(studio: &str, c: &str) -> String {
    if studio == HOME {
        c.into()
    } else {
        format!("{studio}.{c}")
    }
}

pub fn flow(studio: &str, c: &str) -> String {
    format!("{}/{}", crate::core::app_id(), channel(studio, c))
}

/// Le studio demandé, sorti de l'adresse.
#[derive(Clone)]
struct Pick(String);

/// `/s/<studio>/api/…` devient `/api/…`.
pub fn pick<B>(mut r: Request<B>) -> Request<B> {
    let Some((id, rest)) = r.uri().path_and_query().and_then(|p| p.as_str().strip_prefix("/s/")?.split_once('/'))
    else {
        return r;
    };
    if !rest.starts_with("api/") {
        return r;
    }
    if let (id, Ok(u)) = (id.to_string(), format!("/{rest}").parse::<Uri>()) {
        *r.uri_mut() = u;
        r.extensions_mut().insert(Pick(id));
    }
    r
}

/// Le studio d'une requête : celui de l'adresse, sinon celui du poste, sinon le premier.
pub struct Room(pub Arc<App>);

impl FromRequestParts<Arc<Hub>> for Room {
    type Rejection = (StatusCode, String);

    async fn from_request_parts(p: &mut Parts, hub: &Arc<Hub>) -> Result<Room, Self::Rejection> {
        let no = || (StatusCode::NOT_FOUND, "there is no studio".to_string());
        if let Some(Pick(id)) = p.extensions.get::<Pick>() {
            return hub.get(id).map(Room).ok_or_else(no);
        }
        let station = p.headers.get("x-strata-station").and_then(|v| v.to_str().ok()).unwrap_or_default();
        hub.of_station(station).or_else(|| hub.apps().first().cloned()).map(Room).ok_or_else(no)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(id: &str, name: &str) -> Camera {
        Camera { id: id.into(), name: name.into(), kind: "fixed".into(), ..Camera::default() }
    }

    #[test]
    fn each_studio_has_its_names() {
        assert_eq!((channel(HOME, "pgm"), channel("s-1", "pgm")), ("pgm".into(), "s-1.pgm".into()));
        assert_eq!(flow("s-1", "screen"), "studio/s-1.screen");
    }

    #[test]
    fn the_address_says_the_studio() {
        let r = pick(Request::builder().uri("/s/s-1/api/state?v=2").body(()).unwrap());
        assert_eq!(
            (r.uri().to_string().as_str(), r.extensions().get::<Pick>().unwrap().0.as_str()),
            ("/api/state?v=2", "s-1")
        );
        for u in ["/s/s-1/", "/api/state", "/e/abc"] {
            let r = pick(Request::builder().uri(u).body(()).unwrap());
            assert!(r.uri() == u && r.extensions().get::<Pick>().is_none());
        }
    }

    #[test]
    fn cameras_keep_their_input() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let a =
            App::new(Arc::new(Shared::new(Core::new("http://127.0.0.1:9"))), Studio::home(), d.clone(), d.join("t"));
        // Une entrée d'avant, reprise comme caméra ; un micro.
        let _ = a.change(|c| {
            c.inputs =
                ["m", "1"].map(|i| model::Input { id: i.into(), source: format!("s/{i}"), name: "x".into() }).into();
            Ok(())
        });
        let mut s = Studio { cameras: vec![cam("2", "Large"), cam("1", "Claire")], ..Studio::home() };
        a.settle(s.clone());
        let said = || a.config().inputs.iter().map(|i| format!("{} {} {}", i.id, i.name, i.source)).collect::<Vec<_>>();
        assert_eq!(said(), ["2 Large ", "1 Claire s/1", "m x s/m"]);
        s.cameras.remove(1);
        a.settle(s);
        assert_eq!(said(), ["2 Large ", "m x s/m"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
