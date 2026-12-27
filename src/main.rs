//! Strata Studio : la réalisation automatique d'un plateau. Un plugin derrière le Core (docs/APPLIS.md du Core) : il
//! écoute sur `STRATA_APP_BIND`, le Core le relaie et dit qui est connecté. Il lit les caméras et les micros reliés dans
//! le Routage, choisit le plan d'après qui parle, écrit le programme dans MXL, et enregistre.
mod api;
mod core;
mod day;
mod dests;
mod director;
mod dress;
mod engine;
mod feeds;
mod finish;
mod guide;
mod key;
mod live;
mod mix;
mod model;
mod rec;
mod scale;
mod screen;
mod speech;
mod strata;
mod takes;
mod user;
mod voice;

use axum::{
    http::{header, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use model::Config;
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex, RwLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use strata_mxl::Mxl;

pub type ApiResult<T> = Result<T, (StatusCode, String)>;

/// Une demande qui ne va pas.
pub fn bad(m: &str) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, m.into())
}

/// Du travail bloquant (fichiers, appels au Core) hors des fils d'axum.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// L'heure, en millisecondes.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Un identifiant neuf, court, sûr dans un chemin.
pub fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
    format!("{t:x}{:02x}", N.fetch_add(1, Ordering::Relaxed) & 0xff)
}

/// Une sonnette : ceux qui attendent repartent.
#[derive(Default)]
pub struct Nudge(Mutex<u64>, Condvar);

impl Nudge {
    pub fn ring(&self) {
        *self.0.lock().unwrap() += 1;
        self.1.notify_all();
    }

    pub fn wait(&self, most: Duration) {
        let g = self.0.lock().unwrap();
        let was = *g;
        let _ = self.1.wait_timeout_while(g, most, |n| *n == was);
    }
}

pub struct App {
    pub data_dir: PathBuf,
    pub core: core::Core,
    config: RwLock<Arc<Config>>,
    pub zone: RwLock<jiff::tz::TimeZone>,
    pub feeds: feeds::Feeds,
    pub shots: live::Shots,
    pub air: Mutex<engine::Air>,
    pub asks: Mutex<Vec<engine::Ask>>,
    pub out: mix::Out,
    pub names: Mutex<dress::Names>,
    pub dests: dests::Dests,
    pub takes: takes::Takes,
    pub roll: Mutex<Option<takes::Roll>>,
    /// Les émissions en train d'être fabriquées (%).
    pub making: Mutex<HashMap<String, u8>>,
    pub guide: Mutex<guide::Guide>,
    pub speech: speech::Speech,
    /// Ce qu'a dit chaque micro (l'entrée, le canal).
    pub ears: Mutex<HashMap<(String, u8), guide::Tape>>,
    /// Les émissions du jour dans Newsroom.
    pub day: RwLock<HashMap<String, day::Slot>>,
    /// Ce que le Core donne : les profils, les serveurs de fichiers, le disque plein, le serveur trop chargé.
    pub profiles: RwLock<Vec<Value>>,
    pub servers: RwLock<Vec<Value>>,
    pub full: Mutex<bool>,
    pub busy: Mutex<bool>,
    /// Ce qui n'a pas marché, pour les pages : quand, quoi.
    pub told: Mutex<VecDeque<(i64, String)>>,
    wake: Nudge,
    domain: Mutex<Option<String>>,
    mxl: Mutex<(Option<Arc<Mxl>>, Option<String>)>,
}

impl App {
    pub fn new(data_dir: PathBuf, takes: PathBuf, core: core::Core) -> App {
        App {
            core,
            config: RwLock::new(Arc::new(model::load(&data_dir))),
            zone: RwLock::new(jiff::tz::TimeZone::system()),
            feeds: Default::default(),
            shots: Default::default(),
            air: Default::default(),
            asks: Default::default(),
            out: Default::default(),
            names: Default::default(),
            dests: Default::default(),
            takes: takes::Takes::open(takes),
            roll: Default::default(),
            making: Default::default(),
            guide: Default::default(),
            speech: Default::default(),
            ears: Default::default(),
            day: Default::default(),
            profiles: Default::default(),
            servers: Default::default(),
            full: Default::default(),
            busy: Default::default(),
            told: Default::default(),
            wake: Default::default(),
            domain: Default::default(),
            mxl: Mutex::default(),
            data_dir,
        }
    }

    /// Un tournage est en cours.
    pub fn rolling(&self) -> bool {
        self.roll.lock().unwrap().is_some()
    }

    /// Les caméras de l'émission.
    pub fn cams(&self, s: &model::Show) -> Vec<String> {
        let has = |id: &str| self.feeds.get(id).is_some_and(|f| f.source.video.is_some());
        self.config().cams(s, has).map(str::to_string).collect()
    }

    /// Quelque chose n'a pas marché : les pages le montrent.
    /// Studio vient de repartir alors qu'un tournage était en cours : la régie doit le savoir.
    fn cut_short(&self) {
        let cut = |t: &takes::Take| now_ms() - t.end < 120_000 && t.items.iter().any(|i| i.error == takes::STOPPED);
        if self.takes.all().first().is_some_and(cut) {
            self.tell("Studio a redémarré : le tournage s’est arrêté, ce qui était enregistré est gardé");
        }
    }

    pub fn tell(&self, m: &str) {
        let mut l = self.told.lock().unwrap();
        l.push_back((now_ms(), m.into()));
        while l.len() > 20 {
            l.pop_front();
        }
    }

    pub fn config(&self) -> Arc<Config> {
        self.config.read().unwrap().clone()
    }

    /// L'heure du serveur, dans son fuseau.
    pub fn now(&self) -> jiff::Zoned {
        jiff::Timestamp::now().to_zoned(self.zone.read().unwrap().clone())
    }

    /// Change ce qui est réglé : gardé sur le disque avant d'être pris.
    pub fn change<T>(&self, f: impl FnOnce(&mut Config) -> Result<T, String>) -> ApiResult<T> {
        let mut c = self.config.write().unwrap();
        let mut new = (**c).clone();
        let r = f(&mut new).map_err(|e| bad(&e))?;
        if new != **c {
            model::save(&self.data_dir, &new).map_err(|e| {
                tracing::error!("ERROR the settings are not kept: {e}");
                (StatusCode::INTERNAL_SERVER_ERROR, "the settings cannot be written".to_string())
            })?;
            *c = Arc::new(new);
        }
        Ok(r)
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

/// Suit les sources du Core et son fuseau, toutes les trois secondes.
fn follow(app: &Arc<App>) {
    let mut zone = String::new();
    let mut n = 0u32;
    loop {
        if let Ok((l, domain)) = app.core.sources() {
            *app.domain.lock().unwrap() = domain;
            let c = app.config();
            let of = |i: &model::Input| l.iter().find(|s| s.key == i.source);
            let mut want: Vec<_> = c.inputs.iter().filter_map(|i| Some((i.id.clone(), of(i)?.clone()))).collect();
            // Le programme se regarde et s'écoute comme une source.
            for (k, _) in dests::CHANNELS {
                let flow = mix::flow(k);
                let ours =
                    core::Source { audio: vec![format!("{flow}/audio")], video: Some(flow), ..Default::default() };
                want.push((k.into(), ours));
            }
            app.feeds.follow(app, want);
            if c.inputs.iter().any(|i| of(i).is_some_and(|s| !s.name.is_empty() && s.name != i.name)) {
                let _ = app.change(|c| {
                    for i in &mut c.inputs {
                        if let Some(s) = l.iter().find(|s| s.key == i.source && !s.name.is_empty()) {
                            i.name = s.name.clone();
                        }
                    }
                    Ok(())
                });
            }
        }
        if n.is_multiple_of(20) {
            if let Some(z) = app.core.timezone().filter(|z| *z != zone) {
                if let Ok(t) = jiff::tz::TimeZone::get(&z) {
                    *app.zone.write().unwrap() = t;
                    zone = z;
                }
            }
        }
        if n.is_multiple_of(3) {
            if let Ok(r) = app.core.runtime() {
                let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
                *app.profiles.write().unwrap() = list("profiles");
                *app.servers.write().unwrap() = list("sends");
                app.speech.set(&r["ai"][speech::NEED]);
                if let Some(f) = r["storage"]["recordings"]["full"].as_bool() {
                    *app.full.lock().unwrap() = f;
                }
            }
            *app.busy.lock().unwrap() = app.core.busy();
        }
        if n.is_multiple_of(7) {
            // Une réponse manquée n'efface pas le jour.
            if let Some(d) = day::read(app, &app.config().shows) {
                *app.day.write().unwrap() = d;
            }
        }
        if !app.rolling() {
            app.ears.lock().unwrap().clear();
        }
        n = n.wrapping_add(1);
        app.wake.wait(Duration::from_secs(3));
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct Web;

/// Seulement ce qui vient d'ici.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; font-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// L'interface (React), servie par le binaire ; toute autre adresse rend la page.
async fn web(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "nothing here").into_response();
    }
    let (file, path) = match Web::get(path) {
        Some(f) if !path.is_empty() => (f, path.to_string()),
        _ => match Web::get("index.html") {
            Some(f) => (f, "index.html".to_string()),
            None => return (StatusCode::NOT_FOUND, "the interface is not built (web/dist)").into_response(),
        },
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let head = [(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())];
    let mut res = (head, file.data).into_response();
    if path == "index.html" {
        let h = res.headers_mut();
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    res
}

/// Le dossier des enregistrements : celui que donne le Core, sinon `<données>/recordings`.
fn takes_dir(core: &core::Core, data: &Path) -> PathBuf {
    if let Some(d) = std::env::var_os("STRATA_STORAGE_RECORDINGS").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    let v = core.runtime().ok();
    let dir = v.as_ref().and_then(|v| v["storage"]["recordings"]["dir"].as_str());
    dir.map_or_else(|| data.join("recordings"), PathBuf::from)
}

pub fn router(app: Arc<App>) -> Router {
    Router::new().merge(strata::routes()).merge(api::routes()).merge(screen::routes()).fallback(web).with_state(app)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_ansi(false)
        .init();
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("strata-studio {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let bind = env("STRATA_APP_BIND", "127.0.0.1:8116");
    let core_url = env("STRATA_CORE_URL", "http://127.0.0.1:8080");
    let data_dir = PathBuf::from(env("STRATA_APP_DATA", "data"));
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        tracing::error!("ERROR cannot create {}: {e}", data_dir.display());
    }
    let core = core::Core::new(&core_url);
    let dir = takes_dir(&core, &data_dir);
    let app = Arc::new(App::new(data_dir, dir, core));
    tracing::info!("Strata Studio {} on {bind}, Core {core_url}", env!("CARGO_PKG_VERSION"));
    type Work = Box<dyn FnOnce(&Arc<App>) + Send>;
    let thread = |name: &str, f: Work| {
        let a = app.clone();
        std::thread::Builder::new().name(name.into()).spawn(move || f(&a)).expect("a thread");
    };
    app.cut_short();
    screen::ready(&app);
    thread("std-suivi", Box::new(follow));
    thread("std-programme", Box::new(mix::run));
    thread("std-regie", Box::new(engine::run));
    thread("std-son", Box::new(|a| feeds::listen(a)));
    thread("std-vues", Box::new(|a| live::sources(a)));
    thread("std-sorties", Box::new(|a| dests::run(a)));
    thread("std-parole", Box::new(speech::run));
    let listener = match tokio::net::TcpListener::bind(&bind).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("ERROR cannot listen on {bind}: {e}");
            std::process::exit(1);
        }
    };
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
    // Les pages ouvertes ne retiennent pas l'arrêt.
    tokio::select! {
        r = async { axum::serve(listener, router(app.clone())).await } => {
            if let Err(e) = r {
                tracing::error!("ERROR {e}");
            }
        }
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    // Les fichiers en cours se ferment proprement, les sorties sont rendues.
    let _ = blocking(move || {
        takes::finish(&app, Duration::from_secs(8));
        dests::give_back(&app);
    })
    .await;
    std::process::exit(0);
}
