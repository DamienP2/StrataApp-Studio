//! Les appareils du studio, réglés dans le Core : le mélangeur (vMix, ATEM), les HyperDeck, les lumières. Chacun a son
//! fil, qui garde la liaison et dit où il en est ; le reste de Studio pose des ordres et lit [`Seen`].
//!
//! Studio commande le mélangeur : la réalisation automatique y fait ses coupes. Une coupe faite dessus par quelqu'un
//! d'autre se voit ([`Desk::foreign`]) : il a pris la main.
pub mod air;
pub mod atem;
pub mod dmx;
pub mod ftp;
pub mod hyperdeck;
pub mod lights;
pub mod panel;
pub mod vmix;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use crate::{hub::Mixer, App};

/// Une entrée du mélangeur, telle qu'il la dit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    pub n: u32,
    /// vMix : son identifiant, qui la suit quand on la déplace.
    pub key: String,
    pub name: String,
    /// Elle n'a que du son.
    pub sound: bool,
    /// C'est une vidéo que le mélangeur lit lui-même (sa durée, ms).
    pub video: Option<i64>,
}

/// Ce qu'on sait d'un appareil.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub online: bool,
    pub error: String,
    pub detail: String,
    pub inputs: Vec<Slot>,
    pub macros: Vec<(u32, String)>,
    /// L'entrée à l'antenne.
    pub program: Option<u32>,
    /// Celle que la réalisation prépare.
    pub preview: Option<u32>,
    /// Il enregistre (None : il ne le dit pas, ou il ne sait pas faire).
    pub recording: Option<bool>,
    /// Ce qu'il peut encore enregistrer (secondes).
    pub left: Option<i64>,
    /// Il demande un compte.
    pub auth: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Cette entrée à l'antenne, sans transition.
    Cut(u32),
    /// Ouvre ou coupe le son d'une entrée.
    Sound(u32, bool),
    /// Enregistre sous ce nom ; toutes les entrées aussi.
    Record {
        name: String,
        iso: bool,
    },
    Stop,
    /// Ce que sort une sortie AUX : l'enregistreur qui est au bout du câble l'enregistre.
    Aux(u8, u32),
    /// Lit un fichier de son disque, une fois ou en boucle.
    Play {
        name: String,
        repeat: bool,
    },
    /// Arrête la lecture.
    Halt,
    /// Prépare le premier clip.
    Cue,
    /// Une macro (ATEM, son numéro) ou un preset (vMix, son fichier).
    Setup(String),
}

/// Combien de temps une coupe demandée reste la nôtre.
const MINE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Desk {
    seen: Mutex<Seen>,
    orders: Mutex<VecDeque<Order>>,
    /// La coupe demandée, et quand ; celle qu'a faite quelqu'un d'autre.
    mine: Mutex<Option<(u32, Instant)>>,
    foreign: Mutex<Option<u32>>,
}

impl Desk {
    pub fn seen(&self) -> Seen {
        self.seen.lock().unwrap().clone()
    }

    pub fn online(&self) -> bool {
        self.seen.lock().unwrap().online
    }

    pub fn note<T>(&self, f: impl FnOnce(&mut Seen) -> T) -> T {
        f(&mut self.seen.lock().unwrap())
    }

    pub fn order(&self, o: Order) {
        let mut l = self.orders.lock().unwrap();
        // Une seule coupe attend : la dernière.
        if matches!(o, Order::Cut(_)) {
            l.retain(|x| !matches!(x, Order::Cut(_)));
        }
        l.push_back(o);
        l.truncate(64);
    }

    /// Le prochain ordre à envoyer.
    fn next(&self) -> Option<Order> {
        let o = self.orders.lock().unwrap().pop_front()?;
        if let Order::Cut(n) = &o {
            *self.mine.lock().unwrap() = Some((*n, Instant::now()));
        }
        Some(o)
    }

    /// Le mélangeur dit ce qui est à l'antenne.
    fn program(&self, n: u32) {
        let was = self.note(|s| s.program.replace(n));
        if was == Some(n) || was.is_none() {
            return;
        }
        let mine = self.mine.lock().unwrap().is_some_and(|(m, t)| m == n && t.elapsed() < MINE);
        if !mine {
            *self.foreign.lock().unwrap() = Some(n);
        }
    }

    /// Il montre cette entrée, et rien de demandé ne va l'en bouger.
    pub fn on(&self, n: u32) -> bool {
        self.note(|s| s.program) == Some(n)
            && !self.orders.lock().unwrap().iter().any(|o| matches!(o, Order::Cut(_)))
            && self.mine.lock().unwrap().is_none_or(|(m, t)| m == n || t.elapsed() >= MINE)
    }

    /// L'entrée que quelqu'un d'autre vient de prendre, une fois.
    pub fn foreign(&self) -> Option<u32> {
        self.foreign.lock().unwrap().take()
    }

    /// La liaison est tombée : rien de vieux ne part à son retour.
    fn lost(&self, why: &str) {
        self.orders.lock().unwrap().clear();
        *self.foreign.lock().unwrap() = None;
        self.note(|s| *s = Seen { error: why.into(), ..Seen::default() });
    }

    pub fn view(&self) -> Value {
        let s = self.seen();
        let slot = |i: &Slot| json!({ "n": i.n, "key": i.key, "name": i.name, "sound": i.sound });
        json!({
            "online": s.online, "error": s.error, "detail": s.detail,
            "inputs": s.inputs.iter().map(slot).collect::<Vec<_>>(),
            "macros": s.macros.iter().map(|(n, name)| json!({ "n": n, "name": name })).collect::<Vec<_>>(),
        })
    }
}

/// Le fil du mélangeur.
pub fn mixer(app: &Arc<App>) {
    let (mut said, mut at) = (String::new(), Mixer::default());
    while !app.gone() {
        let m = app.studio().mixer.clone();
        if m.kind.is_empty() || m.address.is_empty() {
            app.desk.lost("");
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if (&m.kind, &m.address) != (&at.kind, &at.address) {
            (said, at) = (String::new(), m.clone());
            app.desk.lost("");
        }
        let stay = || !app.gone() && (&app.studio().mixer.kind, &app.studio().mixer.address) == (&m.kind, &m.address);
        let r = if m.kind == "atem" {
            atem::run(&m.address, &app.desk, &stay)
        } else {
            vmix::run(&m.address, &app.desk, &stay)
        };
        let why = r.err().unwrap_or_default();
        if why != said && !why.is_empty() {
            tracing::warn!("WARN the mixer {}: {why}", m.address);
        }
        app.desk.lost(&why);
        said = why;
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// `hôte` ou `hôte:port`.
pub fn at(address: &str, port: u16) -> Result<std::net::SocketAddr, String> {
    use std::net::ToSocketAddrs;
    let full = if address.contains(':') { address.to_string() } else { format!("{address}:{port}") };
    let found = full.to_socket_addrs().map_err(|_| "Adresse inconnue".to_string())?;
    found.into_iter().find(|a| a.is_ipv4()).ok_or("Adresse inconnue".into())
}

/// Un nom de fichier que tous acceptent : sans accent ni signe.
pub fn plain(name: &str) -> String {
    let fold = |c: char| match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'À' | 'Â' | 'Ä' => 'A',
        'Ç' => 'C',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Î' | 'Ï' => 'I',
        'Ô' | 'Ö' => 'O',
        'Ù' | 'Û' | 'Ü' => 'U',
        c if c.is_ascii_alphanumeric() || c == '-' => c,
        _ => '_',
    };
    let s: String = name.chars().map(fold).collect();
    let s: Vec<&str> = s.split('_').filter(|p| !p.is_empty()).collect();
    s.join("_").chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_made_the_cut() {
        let d = Desk::default();
        d.program(1);
        assert_eq!(d.foreign(), None);
        d.order(Order::Cut(2));
        d.order(Order::Cut(3));
        assert_eq!((d.next(), d.next()), (Some(Order::Cut(3)), None));
        d.program(1);
        d.program(3);
        assert_eq!(d.foreign(), None);
        // Quelqu'un coupe sur le mélangeur : une fois dite.
        d.program(4);
        assert_eq!((d.foreign(), d.foreign()), (Some(4), None));
        // Une coupe demandée il y a un instant va encore l'emmener ailleurs.
        assert!(!d.on(4));
        *d.mine.lock().unwrap() = None;
        assert!(d.on(4) && !d.on(3));
        d.order(Order::Cut(3));
        assert!(!d.on(4));
    }

    #[test]
    fn names_and_addresses() {
        assert_eq!(plain("Le Débat · 14 h / PGM"), "Le_Debat_14_h_PGM");
        assert_eq!(at("127.0.0.1", 9910).unwrap().port(), 9910);
        assert_eq!(at("127.0.0.1:99", 9910).unwrap().port(), 99);
        assert!(at("", 1).is_err());
    }
}
