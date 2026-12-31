//! Strata Studio : la réalisation automatique d'un plateau. Un plugin derrière le Core (docs/APPLIS.md du Core) : il
//! écoute sur `STRATA_APP_BIND`, le Core le relaie et dit qui est connecté. Il lit les caméras et les micros reliés dans
//! le Routage, choisit le plan d'après qui parle, écrit le programme dans MXL, et enregistre.
mod api;
mod brain;
mod calls;
mod core;
mod cue;
mod day;
mod deck;
mod dests;
mod director;
mod dress;
mod engine;
mod feeds;
mod finish;
mod gear;
mod gpu;
mod guide;
mod hub;
mod insert;
mod key;
mod lead;
mod live;
mod load;
mod mam;
mod mcp;
mod media;
mod mix;
mod model;
mod paint;
mod player;
mod power;
mod project;
mod ptz;
mod rec;
mod retour;
mod rig;
mod scale;
mod screen;
mod sony;
mod speech;
mod spool;
mod strata;
mod takes;
mod trial;
mod user;
mod voice;
mod walls;

use axum::{
    http::{header, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use model::Config;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        Arc, Condvar, Mutex, RwLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tower::Layer;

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

/// Un studio : ses réglages, sa réalisation, ses enregistrements. Ce qui est commun à tous se lit à travers lui.
pub struct App {
    pub id: String,
    shared: Arc<hub::Shared>,
    /// Ce que le Core règle.
    studio: RwLock<Arc<hub::Studio>>,
    pub data_dir: PathBuf,
    config: RwLock<Arc<Config>>,
    pub feeds: feeds::Feeds,
    pub shots: live::Shots,
    pub air: Mutex<engine::Air>,
    pub asks: Mutex<Vec<engine::Ask>>,
    pub out: mix::Out,
    pub names: Mutex<dress::Names>,
    /// Les éléments de Graphics mis à l'image par une main ou par la réalisation, et ce qu'ils disent.
    pub elements: Mutex<BTreeMap<String, String>>,
    /// Au nom de qui Studio agit dans Graphics et Air : la dernière personne qui a appuyé.
    pub hand: Mutex<core::Hand>,
    /// Les médias posés sur les HyperDeck.
    pub loads: player::Loads,
    /// Une page de régie a demandé l'état.
    pub ruled: std::sync::atomic::AtomicI64,
    pub dests: dests::Dests,
    pub takes: takes::Takes,
    pub roll: Mutex<Option<takes::Roll>>,
    /// Un tournage se prépare : ses fichiers s'ouvrent.
    pub starting: AtomicBool,
    pub guide: Mutex<guide::Guide>,
    /// Ce qu'a dit chaque micro (l'entrée, le canal).
    pub ears: Mutex<HashMap<(String, u8), guide::Tape>>,
    /// Les émissions du jour dans Newsroom.
    pub day: RwLock<day::Day>,
    /// Ce qui n'a pas marché, pour les pages : quand, quoi.
    pub told: Mutex<VecDeque<(i64, String)>>,
    /// Ses Stream Deck, par commande.
    pub decks: Mutex<HashMap<String, Arc<deck::Deck>>>,
    /// Son mélangeur, ses enregistreurs.
    pub desk: gear::Desk,
    pub recorders: Mutex<HashMap<String, Arc<gear::Desk>>>,
    /// Ses écrans commandés par le réseau : ce que chacun a répondu.
    pub panels: Mutex<BTreeMap<String, Result<gear::panel::State, String>>>,
    /// Ce que le mélangeur montrait avant qu'on y cherche une entrée.
    pub tried: Mutex<Option<u32>>,
    pub brain: brain::Brain,
    /// Un essai de l'oreillette : quand il part (ms).
    pub beep: AtomicI64,
    /// Une autre source, un média : ce qui remplace le plateau un moment.
    pub insert: insert::Insert,
    /// Ses écrans de plateau.
    pub walls: walls::Walls,
    /// La réalisation a pris la main sur le mélangeur ; l'entrée que Studio y a demandée.
    pub lead: Mutex<Option<lead::Lead>>,
    asked: Mutex<Option<u32>>,
    /// L'ambiance lumière en cours ; ce qui n'a pas marché.
    pub scene: Mutex<String>,
    pub dark: Mutex<Option<String>>,
    /// Le node DMX, quand Studio le pilote ; ce qui répond (None : on ne peut pas le savoir).
    pub dmx: gear::dmx::Dmx,
    pub lamps: Mutex<Option<bool>>,
    /// L'allumage et l'extinction ; le dernier geste sur ce studio (ms).
    pub power: power::Power,
    pub active: AtomicI64,
    /// La dernière fois que l'écran de contrôle a demandé quelque chose (ms).
    pub watched: AtomicI64,
    /// La dernière fois qu'une page a demandé son état (ms).
    pub held: AtomicI64,
    /// Le studio n'est plus dans le Core : ses fils s'arrêtent.
    gone: AtomicBool,
}

impl std::ops::Deref for App {
    type Target = hub::Shared;
    fn deref(&self) -> &hub::Shared {
        &self.shared
    }
}

impl App {
    pub fn new(shared: Arc<hub::Shared>, studio: hub::Studio, data_dir: PathBuf, takes: PathBuf) -> App {
        App {
            id: studio.id.clone(),
            shared,
            studio: RwLock::new(Arc::new(studio)),
            config: RwLock::new(Arc::new(model::load(&data_dir))),
            feeds: Default::default(),
            shots: Default::default(),
            air: Default::default(),
            asks: Default::default(),
            out: Default::default(),
            names: Default::default(),
            elements: Default::default(),
            hand: Default::default(),
            loads: Default::default(),
            ruled: Default::default(),
            dests: Default::default(),
            takes: takes::Takes::open(takes),
            roll: Default::default(),
            starting: Default::default(),
            guide: Default::default(),
            ears: Default::default(),
            day: Default::default(),
            told: Default::default(),
            decks: Default::default(),
            desk: Default::default(),
            recorders: Default::default(),
            panels: Default::default(),
            beep: Default::default(),
            tried: Default::default(),
            brain: Default::default(),
            insert: Default::default(),
            walls: Default::default(),
            lead: Default::default(),
            asked: Default::default(),
            scene: Default::default(),
            dark: Default::default(),
            dmx: Default::default(),
            lamps: Default::default(),
            power: Default::default(),
            active: AtomicI64::new(now_ms()),
            watched: Default::default(),
            held: Default::default(),
            gone: Default::default(),
            data_dir,
        }
    }

    pub fn gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    /// Ses fils.
    fn start(self: &Arc<Self>) {
        self.cut_short();
        if self.lit() {
            *self.scene.lock().unwrap() = self.config().scene.clone();
        }
        screen::ready(self);
        let thread = |name: &str, f: fn(&Arc<App>)| {
            let a = self.clone();
            std::thread::Builder::new().name(name.into()).spawn(move || f(&a)).expect("a thread");
        };
        thread("std-programme", mix::run);
        thread("std-regie", engine::run);
        thread("std-son", |a| feeds::listen(a));
        thread("std-vues", |a| live::sources(a));
        thread("std-sorties", |a| dests::run(a));
        thread("std-retour", retour::run);
        thread("std-melangeur", gear::mixer);
        thread("std-enregistreurs", gear::hyperdeck::follow);
        thread("std-menage", takes::tidy);
        thread("std-panneaux", gear::panel::watch);
        thread("std-lumieres", gear::dmx::run);
        thread("std-node", gear::lights::watch);
        thread("std-allumage", power::watch);
        thread("std-medias", insert::follow);
        thread("std-lecteurs", player::follow);
        thread("std-ecoute", cue::run);
        thread("std-ecrans", walls::run);
    }

    /// Il peut écrire ce qui se dit : un modèle est là, et le studio s'en sert.
    pub fn hears(&self) -> bool {
        self.speech.ready() && self.studio().may(|a| a.speech)
    }

    /// Un tournage est en cours.
    pub fn rolling(&self) -> bool {
        self.roll.lock().unwrap().is_some()
    }

    /// Les caméras de l'émission.
    pub fn cams(&self, s: &model::Show) -> Vec<String> {
        let has = |id: &str| self.feeds.get(id).is_some_and(|f| f.source.video.is_some());
        self.config().cams(&self.studio(), s, has).map(str::to_string).collect()
    }

    /// La caméra qui montre cette personne : la sienne, sinon le plan large.
    pub fn shows(&self, s: &model::Show, p: &model::Person) -> String {
        let wide = || self.cams(s).into_iter().find(|c| !s.people.iter().any(|x| x.cam == *c));
        Some(p.cam.clone()).filter(|c| !c.is_empty()).or_else(wide).unwrap_or_default()
    }

    /// Studio vient de repartir alors qu'un tournage était en cours : la régie doit le savoir.
    fn cut_short(&self) {
        let cut = |t: &takes::Take| now_ms() - t.end < 120_000 && t.items.iter().any(|i| i.error == takes::STOPPED);
        if self.takes.all().first().is_some_and(cut) {
            self.tell("Studio a redémarré : le tournage s’est arrêté, ce qui était enregistré est gardé");
        }
    }

    /// Quelque chose n'a pas marché : les pages le montrent.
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

    /// Ses entrées reliées, et ses programmes, qui se regardent et s'écoutent comme une source.
    fn follow(self: &Arc<Self>, l: &[core::Source]) {
        let c = self.config();
        let of = |i: &model::Input| l.iter().find(|s| s.key == i.source);
        let mut want: Vec<_> = c.inputs.iter().filter_map(|i| Some((i.id.clone(), of(i)?.clone()))).collect();
        for (k, _) in dests::channels(&self.studio()) {
            let flow = self.flow(&k);
            let audio = if k == "pgm" || k == "clean" { vec![format!("{flow}/audio")] } else { vec![] };
            want.push((k, core::Source { audio, video: Some(flow), ..Default::default() }));
        }
        self.feeds.follow(self, want);
        // Une caméra porte le nom donné dans le Core, les autres celui de leur source.
        let st = self.studio();
        let name = |i: &model::Input| {
            let s = of(i).filter(|s| !s.name.is_empty() && s.name != i.name && !st.has(&i.id))?;
            Some(s.name.clone())
        };
        if c.inputs.iter().any(|i| name(i).is_some()) {
            let _ = self.change(|c| {
                for i in &mut c.inputs {
                    i.name = name(i).unwrap_or_else(|| i.name.clone());
                }
                Ok(())
            });
        }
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

pub fn router(hub: Arc<hub::Hub>) -> Router {
    let all = Router::new().merge(strata::routes()).merge(api::routes()).merge(screen::routes()).merge(mcp::routes());
    // Avant de choisir la route : le studio sort de l'adresse.
    let all = tower::util::MapRequestLayer::new(hub::pick).layer(all.fallback(web).with_state(hub));
    Router::new().fallback_service(all)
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
    let hub = Arc::new(hub::Hub::new(Arc::new(hub::Shared::new(core)), data_dir, dir));
    tracing::info!("Strata Studio {} on {bind}, Core {core_url}", env!("CARGO_PKG_VERSION"));
    let thread = |name: &str, f: fn(&Arc<hub::Hub>)| {
        let h = hub.clone();
        std::thread::Builder::new().name(name.into()).spawn(move || f(&h)).expect("a thread");
    };
    hub.take(hub.remembered());
    thread("std-suivi", hub::follow);
    thread("std-parole", speech::run);
    thread("std-cadreur", ptz::run);
    thread("std-comptes", sony::run);
    thread("std-invites", calls::run);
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
        r = async { axum::serve(listener, router(hub.clone())).await } => {
            if let Err(e) = r {
                tracing::error!("ERROR {e}");
            }
        }
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    // Les fichiers en cours se ferment proprement, les sorties sont rendues.
    let _ = blocking(move || {
        std::thread::scope(|sc| {
            for a in hub.apps() {
                sc.spawn(move || {
                    takes::finish(&a, Duration::from_secs(8));
                    dests::give_back(&a);
                    deck::stop(&a);
                });
            }
        });
    })
    .await;
    std::process::exit(0);
}
