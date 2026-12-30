//! Les studios du Core (Réglages › Strata Studio), un moteur ([`App`]) par studio : ses émissions, sa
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
use serde_json::{json, Value};
use strata_mxl::Mxl;

pub use crate::rig::{Camera, Mixer, Recorder, Studio, HOME};
use crate::{calls, core::Core, day, deck, dests, load, mam, model, ptz, sony, speech, takes, App, Nudge};

/// Ce que tous les studios partagent.
pub struct Shared {
    pub core: Core,
    pub zone: RwLock<jiff::tz::TimeZone>,
    pub speech: speech::Speech,
    /// Ce que le Core donne : les profils, les serveurs de fichiers, le disque plein, le serveur trop chargé.
    pub profiles: RwLock<Vec<Value>>,
    pub servers: RwLock<Vec<Value>>,
    /// Ceux où il lit des médias ; ceux des autres plugins.
    pub reads: RwLock<Vec<Value>>,
    pub mam: mam::Mam,
    pub full: Mutex<bool>,
    pub busy: Mutex<bool>,
    /// Les caméras motorisées, de tous les studios : elles répondent toutes au même port.
    pub heads: ptz::Heads,
    /// Leurs comptes.
    pub accounts: sony::Accounts,
    /// Les invités de Call.
    pub guests: RwLock<Vec<calls::Guest>>,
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
            reads: Default::default(),
            mam: Default::default(),
            full: Default::default(),
            busy: Default::default(),
            heads: Default::default(),
            accounts: Default::default(),
            guests: Default::default(),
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

    /// Le nom d'un studio dans une adresse : `voltaire` ; un deuxième du même nom a son numéro.
    pub fn slug(&self, a: &App) -> String {
        // « Studio Voltaire » : `/voltaire/regie`.
        let of = |a: &App| {
            let s = slug(&a.studio().name);
            let s = s.strip_prefix("studio-").unwrap_or(&s);
            match s {
                "" => "studio".into(),
                // Des débuts d'adresse déjà pris.
                "api" | "s" | "e" | "assets" | "strata" => format!("studio-{s}"),
                s => s.to_string(),
            }
        };
        let own = of(a);
        let first = self.apps().iter().find(|x| of(x) == own).is_none_or(|x| x.id == a.id);
        if first {
            own
        } else {
            format!("{own}-{}", a.studio().number)
        }
    }

    /// Celui qui a cette adresse.
    pub fn of_slug(&self, s: &str) -> Option<Arc<App>> {
        self.apps().into_iter().find(|a| self.slug(a) == s)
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
        // Il porte les mots de passe des appareils.
        if let Err(e) = model::write_private(&self.cache(), &l) {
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
        let l = self.apps().into_iter().map(|a| {
            let (mut v, slug) = (a.plugged(), self.slug(&a));
            v["page"] = json!({ "online": a.config_open(), "url": format!("/{slug}/control") });
            // Ouvertes sans connexion aux postes déclarés ; l'écran garde aussi son adresse à code (une télévision).
            v["desk"] = json!({ "online": crate::now_ms() - a.ruled.load(Ordering::Relaxed) < 25_000, "url": format!("/{slug}/regie") });
            v["screen"]["url"] = json!(format!("/{slug}/retour"));
            (a.id.clone(), v)
        });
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
            load::watch(hub.apps().iter().any(|a| a.rolling()));
            if let Ok(r) = s.core.runtime() {
                let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
                *s.profiles.write().unwrap() = list("profiles");
                *s.servers.write().unwrap() = list("sends");
                *s.reads.write().unwrap() = list("reads");
                s.speech.set(&r["ai"][speech::NEED]);
                if let Some(f) = r["storage"]["recordings"]["full"].as_bool() {
                    *s.full.lock().unwrap() = f;
                }
            }
            *s.busy.lock().unwrap() = s.core.busy();
        }
        let names: Vec<String> = hub.apps().iter().map(|a| a.studio().name.clone()).collect();
        for a in hub.apps() {
            if n.is_multiple_of(7) {
                // Une réponse manquée n'efface pas le jour.
                if let Some(d) = day::read(&a, &a.config().shows, &names) {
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
            // Ce qui n'est plus dans le Core emporte son entrée. Il n'a pas encore repris les autres (micros, invités) :
            // elles restent.
            c.inputs.retain(|i| s.has(&i.id) || (s.lines.is_none() && !was.has(&i.id)));
            let mut l: Vec<model::Input> = vec![];
            for (id, name) in s.inputs() {
                let mut i = c.input(&id).cloned().unwrap_or_default();
                (i.id, i.name) = (id, name);
                l.push(i);
            }
            l.extend(c.inputs.drain(..).filter(|i| !s.has(&i.id)));
            c.inputs = l;
            for x in &mut c.shows {
                x.sit(&s);
                x.tune(&s);
            }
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

    fn seen(&self, at: &std::sync::atomic::AtomicI64) -> bool {
        crate::now_ms() - at.load(Ordering::Relaxed) < 5000
    }

    /// Une tablette est sur sa page (elle attend un changement au plus vingt secondes).
    fn config_open(&self) -> bool {
        crate::now_ms() - self.held.load(Ordering::Relaxed) < 25_000
    }

    /// L'adresse de son écran de contrôle.
    pub fn door(&self, slug: &str) -> String {
        format!("/{slug}/retour/{}", self.config().door)
    }

    fn plugged(&self) -> Value {
        let s = self.studio();
        let signal = self.air.lock().unwrap().signal.clone();
        let cameras = s.cameras.iter().map(|c| {
            let v = if c.kind == "ptz" {
                self.heads.said(&c.id, &self.accounts)
            } else {
                json!({ "online": signal.contains(&c.id) })
            };
            (c.id.clone(), v)
        });
        let decks = self.decks.lock().unwrap();
        let controls = decks.iter().map(|(id, d)| (id.clone(), d.said()));
        let recorders = self.recorders.lock().unwrap();
        let recorders = recorders.iter().map(|(id, d)| {
            let s = d.seen();
            (id.clone(), json!({ "online": s.online, "detail": s.detail, "error": s.error, "auth": s.auth }))
        });
        json!({
            "mixer": if s.mixer.on() { self.desk.view() } else { Value::Null },
            "lights": self.lamps.lock().unwrap().map(|on| json!({ "online": on })),
            "recorders": recorders.collect::<serde_json::Map<_, _>>(),
            "cameras": cameras.collect::<serde_json::Map<_, _>>(),
            "controls": controls.collect::<serde_json::Map<_, _>>(),
            "screen": { "online": self.seen(&self.watched) },
        })
    }
}

/// Un nom dans une adresse : « Studio Zoé » donne `studio-zoe`.
pub fn slug(name: &str) -> String {
    slug_long(name).chars().take(40).collect()
}

/// Sans accent, ni majuscule, ni signe : les mots séparés par un tiret.
pub fn slug_long(name: &str) -> String {
    let plain = |c: char| match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => "a".into(),
        'é' | 'è' | 'ê' | 'ë' => "e".into(),
        'î' | 'ï' | 'í' => "i".into(),
        'ô' | 'ö' | 'ó' | 'õ' => "o".into(),
        'ù' | 'û' | 'ü' | 'ú' => "u".into(),
        'ç' => "c".into(),
        'ñ' => "n".into(),
        'œ' => "oe".into(),
        'æ' => "ae".into(),
        c if c.is_ascii_alphanumeric() => c.to_string(),
        _ => "-".into(),
    };
    let s: String = name.to_lowercase().chars().map(plain).collect::<Vec<String>>().concat();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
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

/// `/s/<studio>/api/…` devient `/api/…` ; `/s/~<nom>/api/…` : par le nom de son adresse.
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
        let app = if let Some(Pick(id)) = p.extensions.get::<Pick>() {
            id.strip_prefix('~').map_or_else(|| hub.get(id), |s| hub.of_slug(s))
        } else {
            let station = p.headers.get("x-strata-station").and_then(|v| v.to_str().ok()).unwrap_or_default();
            hub.of_station(station).or_else(|| hub.apps().first().cloned())
        };
        let app = app.ok_or((StatusCode::NOT_FOUND, "there is no studio".to_string()))?;
        // Un poste où personne n'est connecté n'ouvre que le studio dont il a l'antenne.
        let alone = crate::user::User::from_headers(&p.headers).filter(|u| u.id.starts_with("station:"));
        if alone.is_some_and(|u| !u.airs(&app)) {
            return Err((StatusCode::FORBIDDEN, "this station does not belong to this studio".into()));
        }
        // Un geste : le studio sert.
        if p.method != axum::http::Method::GET {
            app.touch();
        }
        Ok(Room(app))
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
        assert_eq!(["Studio Zoé", "  L’Œil & co ", "!"].map(slug), ["studio-zoe", "l-oeil-co", ""]);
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
        a.settle(s.clone());
        assert_eq!(said(), ["2 Large ", "m x s/m"]);
        // Le Core reprend le micro sous son id ; ce qu'il ne reprend pas s'en va.
        let table =
            crate::rig::Line { id: "m".into(), kind: "audio".into(), name: "Table".into(), ..Default::default() };
        s.lines = Some(vec![table]);
        a.settle(s.clone());
        assert_eq!(said(), ["2 Large ", "m Table s/m"]);
        s.lines = Some(vec![]);
        a.settle(s);
        assert_eq!(said(), ["2 Large "]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
