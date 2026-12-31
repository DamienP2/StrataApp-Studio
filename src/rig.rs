//! Ce que le Core règle d'un studio (`docs/APPLIS.md` du Core, « Studios ») : ses caméras, ses commandes, son mélangeur,
//! ses enregistreurs, ses lumières, et ce que chacun fait quand on l'allume et quand on l'éteint.
//!
//! Ce miroir porte les mots de passe des appareils : ils ne partent jamais vers une page.
use serde::{Deserialize, Serialize};

/// Le studio de départ.
pub const HOME: &str = "studio";

/// Les entrées qu'un studio a en plus de ses caméras : les retours du mélangeur.
pub const EXTRAS: [&str; 2] = ["mpgm", "mclean"];

/// L'entrée `mpgm` d'un studio : `mpgm`, ou `<studio>-mpgm`.
pub fn extra(studio: &str, k: &str) -> String {
    if studio == HOME {
        k.into()
    } else {
        format!("{studio}-{k}")
    }
}

/// Une de ces entrées, de n'importe quel studio : jamais une caméra pour la réalisation.
pub fn is_extra(id: &str) -> bool {
    EXTRAS.iter().any(|e| id.strip_suffix(e).is_some_and(|x| x.is_empty() || x.ends_with('-')))
}

macro_rules! doc {
    ($($(#[$m:meta])* $n:ident { $($(#[$f:meta])* $k:ident: $t:ty,)* })*) => { $(
        $(#[$m])*
        #[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
        #[serde(default)]
        pub struct $n { $($(#[$f])* pub $k: $t,)* }
    )* };
}

doc! {
    Camera {
        /// L'identifiant de son entrée.
        id: String,
        /// `ptz` (motorisée) ou `fixed`.
        kind: String,
        name: String,
        address: String,
        /// Le port de VISCA (0 : 52381).
        port: u16,
        /// Le compte de sa page.
        user: String,
        password: String,
        /// Sa place sur le plateau (mètres ; hauteur 0 : celle d'usage).
        x: f64,
        z: f64,
        h: f64,
        /// Orientée à la main ; vide : vers qui elle montre.
        turn: Option<i16>,
    }
    /// Une entrée prévue en plus des caméras : `audio`, `call`, `graphics` ou `other`.
    Line {
        id: String,
        kind: String,
        name: String,
        /// Du son : les voies dont le studio se sert (0 : toutes).
        first: u8,
        last: u8,
    }
    /// Le micro d'une place (vide : aucun ; voie 0 : toutes).
    Mic {
        input: String,
        channel: u8,
    }
    Control {
        id: String,
        /// `tablet`, `touch` ou `deck`.
        kind: String,
        name: String,
        station: String,
        address: String,
    }
    /// Une entrée du mélangeur, et ce qu'elle porte : une caméra, `in:<entrée>` (une autre source), `studio`, `mics`,
    /// `call:<n>`.
    Plug {
        n: u32,
        key: String,
        what: String,
    }
    Mixer {
        /// `vmix`, `atem` ; vide : aucun.
        kind: String,
        address: String,
        inputs: Vec<Plug>,
    }
    Recorder {
        id: String,
        /// `hyperdeck`, `air` (une voie de Strata Air), ou `mixer` : l'enregistrement du mélangeur.
        kind: String,
        name: String,
        /// La voie d'Air, et le profil qu'elle enregistre (vide : le sien).
        channel: String,
        profile: String,
        address: String,
        user: String,
        password: String,
        /// Ce qu'il reçoit : `pgm`, `clean`, une caméra ; `iso` : le mélangeur et toutes ses entrées.
        records: String,
        /// La sortie AUX de l'ATEM qui l'alimente (0 : son câble ne change pas).
        aux: u8,
    }
    /// Un player : une voie d'Air, un HyperDeck, un vMix. Son image arrive par l'entrée qui porte son identifiant.
    Player {
        id: String,
        /// `air`, `hyperdeck` ou `vmix`.
        kind: String,
        name: String,
        channel: String,
        address: String,
        user: String,
        password: String,
    }
    /// Un écran commandé par le réseau ([`crate::gear::panel`]).
    Net {
        on: bool,
        /// `samsung`, `lg`, `sony`, `pjlink`.
        brand: String,
        address: String,
        key: String,
        /// L'entrée où est branché le studio (vide : ne pas y toucher).
        input: String,
    }
    /// Un serveur de fichiers : on y prend des médias, on y copie les tournages.
    Depot {
        server: String,
        read: bool,
        write: bool,
        dir: String,
    }
    Store {
        /// Le premier de `servers` où l'on copie.
        server: String,
        dir: String,
        records: Vec<String>,
        servers: Vec<Depot>,
        /// La taille de chaque copie est relue.
        verify: bool,
        /// Ce qui est gardé ici, en jours (0 : toujours) : les rushes, le reste.
        rushes: u32,
        films: u32,
    }
    /// Un projecteur du plan d'adressage : ce que commande chacun de ses canaux, dans l'ordre.
    Fixture {
        id: String,
        name: String,
        model: String,
        universe: u16,
        address: u16,
        channels: Vec<String>,
        /// Les kelvins de son canal `cct`, à 0 et à 255.
        white: [u16; 2],
        /// Sa forme, sa place sur le plateau, ce qu'il éclaire.
        shape: String,
        x: f64,
        y: f64,
        z: f64,
        aim: String,
    }
    Decor {
        /// `GET /api/studios/decor/{file}` ; vide : le décor d'usage.
        file: String,
        name: String,
        size: u64,
        x: f64,
        z: f64,
        turn: i16,
    }
    Table {
        shape: String,
        size: f64,
        depth: f64,
        turn: i16,
        /// L'angle de chaque place.
        places: Vec<i16>,
        host: u8,
    }
    /// Un écran du plateau : le canal `set-<id>` ([`crate::walls`]).
    Screen {
        id: String,
        name: String,
        /// Debout (9:16).
        tall: bool,
        width: f64,
        x: f64,
        y: f64,
        z: f64,
        turn: i16,
        stand: bool,
        /// Au repos : le fond de l'émission (vide), ou `black`.
        back: String,
        net: Net,
    }
    /// Le plateau, à l'échelle : les pages en font le modèle en trois dimensions.
    Set {
        decor: Decor,
        table: Table,
        screens: Vec<Screen>,
    }
    /// Un projecteur dans une ambiance (0 à 100, en kelvins ou d'une couleur).
    Look {
        fixture: String,
        level: u8,
        white: u16,
        color: String,
    }
    /// Une ambiance : une cue d'une séquence (grandMA3) ou d'un playback (CueCore), ou ce que donne chaque projecteur.
    Scene {
        id: String,
        name: String,
        sequence: u32,
        cue: String,
        /// En millisecondes.
        fade: u32,
        looks: Vec<Look>,
    }
    Lights {
        /// `ma3`, `node`, `cuecore` ; vide : aucune.
        kind: String,
        address: String,
        port: u16,
        /// `sacn` ou `artnet`.
        protocol: String,
        multicast: bool,
        priority: u8,
        fixtures: Vec<Fixture>,
        /// Pour éteindre : une commande de grandMA3 ; `all` : tous les playbacks de CueCore.
        off: String,
        scenes: Vec<Scene>,
    }
    /// Ce que fait chaque appareil (vide : rien).
    Moment {
        lights: String,
        cameras: String,
        mixer: String,
        mics: String,
        recorders: String,
        players: String,
        screen: String,
        /// Les écrans du plateau commandés par le réseau.
        walls: String,
    }
    Power {
        on: Moment,
        off: Moment,
        /// S'éteint seul après `minutes`.
        auto: bool,
        minutes: u32,
    }
    /// Un studio, tel que le Core le donne.
    Studio {
        id: String,
        number: u32,
        name: String,
        cameras: Vec<Camera>,
        /// Ses autres entrées ; `None` : le Core n'a pas encore repris celles d'ici.
        lines: Option<Vec<Line>>,
        /// Le micro de chaque place, dans l'ordre.
        mics: Vec<Mic>,
        controls: Vec<Control>,
        /// L'écran de contrôle : `web` ou `output`.
        screen: String,
        mixer: Mixer,
        store: Store,
        recorders: Vec<Recorder>,
        players: Vec<Player>,
        /// La commande de l'écran de contrôle.
        back: Net,
        dress: Dress,
        ai: Ai,
        lights: Lights,
        power: Power,
        set: Set,
    }
}

/// Les habillages de Graphics que le studio peut prendre : tous, ou ces modèles, posés dans ces zones.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Dress {
    pub all: bool,
    pub templates: Vec<String>,
    pub every: bool,
    pub layers: Vec<String>,
}

impl Default for Dress {
    fn default() -> Dress {
        Dress { all: true, templates: vec![], every: true, layers: vec![] }
    }
}

impl Dress {
    pub fn allows(&self, template: &str, zone: &str) -> bool {
        (self.all || self.templates.iter().any(|t| t == template))
            && (self.every || self.layers.iter().any(|z| z == zone))
    }
}

/// L'IA du studio ([`crate::brain`]).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Ai {
    pub on: bool,
    pub direct: bool,
    pub speech: bool,
    pub chapters: bool,
    pub questions: bool,
    pub provider: String,
    pub model: String,
    pub mcp: Vec<String>,
    /// Un assistant de l'extérieur lit le studio, avec cette clé ([`crate::mcp`]).
    pub open: bool,
    pub key: String,
}

impl Default for Ai {
    fn default() -> Ai {
        Ai {
            on: true,
            direct: true,
            speech: true,
            chapters: false,
            questions: false,
            provider: String::new(),
            model: String::new(),
            mcp: vec![],
            open: false,
            key: String::new(),
        }
    }
}

impl Player {
    /// L'appareil qui le joue, comme un enregistreur : la même liaison, les mêmes fichiers.
    pub fn deck(&self) -> Recorder {
        Recorder {
            id: self.id.clone(),
            kind: self.kind.clone(),
            name: self.name.clone(),
            channel: self.channel.clone(),
            address: self.address.clone(),
            user: self.user.clone(),
            password: self.password.clone(),
            ..Recorder::default()
        }
    }
}

impl Camera {
    /// `hôte:port` de VISCA.
    pub fn visca(&self) -> String {
        if self.port == 0 || self.address.is_empty() || self.address.contains(':') {
            self.address.clone()
        } else {
            format!("{}:{}", self.address, self.port)
        }
    }

    /// L'adresse seule, celle de sa page.
    pub fn host(&self) -> &str {
        self.address.split(':').next().unwrap_or("")
    }
}

impl Mixer {
    pub fn on(&self) -> bool {
        !self.kind.is_empty() && !self.address.is_empty()
    }

    /// L'entrée qui porte ceci.
    pub fn plug(&self, what: &str) -> Option<&Plug> {
        self.inputs.iter().find(|p| p.what == what)
    }
}

impl Studio {
    pub fn home() -> Studio {
        Studio { id: HOME.into(), number: 1, name: "Studio 1".into(), screen: "web".into(), ..Studio::default() }
    }

    pub fn camera(&self, id: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.id == id)
    }

    pub fn line(&self, id: &str) -> Option<&Line> {
        self.lines.iter().flatten().find(|l| l.id == id)
    }

    /// Le micro de cette place (la première : 1), s'il y en a un.
    pub fn mic(&self, seat: u8) -> Option<&Mic> {
        self.mics.get(usize::from(seat).checked_sub(1)?).filter(|m| self.has(&m.input))
    }

    /// Une voie de cette entrée : la même si le studio s'en sert, sinon la première dont il se sert.
    pub fn voice(&self, input: &str, channel: u8) -> u8 {
        match self.line(input) {
            Some(l) if l.first > 0 && !(l.first..=l.last).contains(&channel) => l.first,
            _ => channel,
        }
    }

    /// Tous ses appareils qui lisent ou enregistrent, sauf l'enregistrement du mélangeur.
    pub fn decks(&self) -> Vec<Recorder> {
        let own = self.recorders.iter().filter(|r| r.kind != "mixer").cloned();
        own.chain(self.players.iter().map(Player::deck)).collect()
    }

    /// L'IA peut faire ceci.
    pub fn may(&self, f: impl Fn(&Ai) -> bool) -> bool {
        self.ai.on && f(&self.ai)
    }

    /// Les places à table.
    pub fn seats(&self) -> usize {
        self.set.table.places.len().clamp(1, 16)
    }

    /// Ses entrées toujours là, et leurs noms : une par caméra, les autres qui sont prévues, les
    /// retours du mélangeur.
    pub fn inputs(&self) -> Vec<(String, String)> {
        let mut l: Vec<_> = self.cameras.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
        l.extend(self.lines.iter().flatten().map(|x| (x.id.clone(), x.name.clone())));
        let mut more = |on: bool, k: &str, name: &str| {
            if on {
                l.push((extra(&self.id, k), name.into()));
            }
        };
        more(!self.mixer.kind.is_empty(), "mpgm", "PGM du mélangeur");
        more(!self.mixer.kind.is_empty(), "mclean", "CLEAN du mélangeur");
        l
    }

    pub fn has(&self, id: &str) -> bool {
        self.inputs().iter().any(|i| i.0 == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_studio_from_an_older_core() {
        let s: Studio = serde_json::from_str(r#"{ "id": "a", "store": { "server": "nas" } }"#).unwrap();
        assert!(s.may(|a| a.direct && a.speech) && !s.may(|a| a.chapters) && s.dress.allows("t", "z"));
        let d = Dress { all: false, templates: vec!["t".into()], every: false, layers: vec!["bas".into()] };
        assert!(d.allows("t", "bas") && !d.allows("t", "haut") && !d.allows("u", "bas"));
    }

    #[test]
    fn what_comes_with_a_studio() {
        let mut s = Studio { id: "s-1".into(), ..Studio::home() };
        s.cameras = vec![Camera { id: "c".into(), name: "Large".into(), ..Camera::default() }];
        s.mixer.kind = "atem".into();
        let ids: Vec<_> = s.inputs().into_iter().map(|i| i.0).collect();
        assert_eq!(ids, ["c", "s-1-mpgm", "s-1-mclean"]);
        assert!(s.has("s-1-mpgm") && !s.has("mpgm") && is_extra("mpgm") && is_extra("s-1-mpgm"));
        assert!(!is_extra("c") && !is_extra("pc") && !is_extra("xmpgm"));
        let line = Line { id: "son".into(), kind: "audio".into(), first: 3, last: 4, ..Line::default() };
        s.lines = Some(vec![line]);
        s.mics = vec![Mic { input: "son".into(), channel: 3 }, Mic { input: "parti".into(), channel: 1 }];
        assert_eq!(s.inputs()[1].0, "son");
        assert_eq!((s.voice("son", 4), s.voice("son", 0), s.voice("c", 7)), (4, 3, 7));
        assert!(s.mic(1).is_some_and(|m| m.channel == 3) && [0, 2, 3].iter().all(|n| s.mic(*n).is_none()));
        let c = Camera { address: "10.1.2.3".into(), port: 5000, ..Camera::default() };
        assert_eq!((c.visca().as_str(), c.host()), ("10.1.2.3:5000", "10.1.2.3"));
    }
}
