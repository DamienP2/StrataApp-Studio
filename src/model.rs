//! Ce qui est réglé : les sources reliées, les émissions (qui est à table, sa caméra, son micro, ce qu'on enregistre et
//! ce qu'on diffuse), les formats. Un seul fichier, `studio.json`.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

use crate::rig::{self, Studio};

/// Une source du Core reliée dans le Routage.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Input {
    pub id: String,
    pub source: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub role: String,
    /// Il mène l'émission.
    pub host: bool,
    /// À distance : son image et son son viennent de la même source.
    pub remote: bool,
    /// La caméra qui le cadre (une entrée ; vide : le plan large).
    pub cam: String,
    /// Son micro (une entrée ; vide : aucun), et son canal (0 : tous).
    pub mic: String,
    pub channel: u8,
    /// Le cadre de sa caméra motorisée ([`crate::ptz`]).
    pub frame: String,
    /// La caméra le suit seule, en gros plan de cette taille (`tight`, `mid`, `loose`).
    pub auto: bool,
    pub size: String,
    /// Sa place à table (à partir de 1 ; 0 : il est à distance).
    pub seat: u8,
    /// Son invitation dans Call.
    pub invite: String,
}

impl Person {
    fn place(&self) -> Place {
        Place {
            cam: self.cam.clone(),
            mic: self.mic.clone(),
            channel: self.channel,
            frame: self.frame.clone(),
            auto: self.auto,
            size: self.size.clone(),
            seat: self.seat,
        }
    }

    /// Il s'assoit là.
    fn sit(&mut self, p: Place) {
        (self.cam, self.mic, self.channel, self.seat) = (p.cam, p.mic, p.channel, p.seat);
        (self.frame, self.auto, self.size) = (p.frame, p.auto, p.size);
    }

    pub fn first(&self) -> &str {
        first(&self.name)
    }
}

/// Le prénom ; « Place 2 » reste entier.
pub fn first(name: &str) -> &str {
    if unnamed(name) {
        return name;
    }
    name.split_whitespace().next().unwrap_or("")
}

/// Le nom d'une place, tant qu'on ne sait pas qui s'y assoit : « Place 2 ».
fn unnamed(name: &str) -> bool {
    name.strip_prefix("Place ").is_some_and(|n| n.parse::<u8>().is_ok())
}

/// Une place libre à table : sa caméra, son micro.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Place {
    pub cam: String,
    pub mic: String,
    pub channel: u8,
    /// Le cadre de sa caméra motorisée ([`crate::ptz`]), et si elle suit seule la personne.
    pub frame: String,
    pub auto: bool,
    pub size: String,
    pub seat: u8,
}

/// Où vont les fichiers d'une émission validée (serveur vide : nulle part).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Copy {
    pub server: String,
    pub dir: String,
}

/// Quelqu'un qui est déjà venu.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Known {
    pub name: String,
    pub role: String,
    pub at: i64,
}

/// L'habillage : l'entrée où arrive l'image de Graphics, et son élément qui porte le nom de qui parle.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Dress {
    pub input: String,
    pub on: bool,
    pub names: bool,
    pub item: String,
    /// Les autres éléments dont elle se sert (un logo, un titre, un QR code), et celui qui porte les titres.
    pub items: Vec<String>,
    pub title: String,
    /// Les titres, dans l'ordre.
    pub titles: Vec<String>,
    /// Rien ne s'affiche tout seul.
    pub hand: bool,
}

/// Ce qu'est un média, et ce que devient le son avec lui : un jingle et un sujet (`in`) coupent les micros ; des images
/// (`off`) les laissent ouverts, leur son baissé ; un fond et une image se taisent.
pub const KINDS: [&str; 5] = ["jingle", "in", "off", "back", "image"];

/// Un média : son fichier est dans `jingles/` ([`crate::insert`]).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Jingle {
    pub id: String,
    pub name: String,
    pub file: String,
    pub ms: i64,
    /// Il a une image ; elle ne bouge pas.
    pub video: bool,
    pub still: bool,
    /// Un de [`KINDS`].
    pub kind: String,
    /// Où il se montre : en grand (vide), `side` (à côté de la personne), `wall:<écran>`.
    pub place: String,
    pub repeat: bool,
    /// La réalisation le lance toute seule.
    pub auto: bool,
    /// Qui le lit : Studio (vide), un HyperDeck (son identifiant), `air:<voie>` ([`crate::player`]).
    pub player: String,
    /// Le clip d'Air : il n'a pas de fichier ici.
    pub clip: String,
    /// Avant les genres : les micros se coupaient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mute: Option<bool>,
}

impl Jingle {
    /// Les micros se coupent pendant.
    pub fn mutes(&self) -> bool {
        self.kind == "jingle" || self.kind == "in"
    }

    /// Ce qu'on entend de son son.
    pub fn gain(&self) -> f32 {
        match self.kind.as_str() {
            "back" | "image" => 0.0,
            // -12 dB : sous les voix.
            "off" => 0.25,
            _ => 1.0,
        }
    }

    /// Un genre qui lui va : une image reste une image, un son n'est ni une image ni un fond.
    pub fn settle(&mut self) {
        let old = self.mute.take();
        if !KINDS.contains(&self.kind.as_str()) {
            self.kind = if old == Some(false) { "off" } else { "jingle" }.into();
        }
        if self.still {
            self.kind = "image".into();
        } else if self.kind == "image" || (!self.video && self.kind == "back") {
            self.kind = "jingle".into();
        }
    }
}

/// Ce qui s'enregistre.
pub const RECORDS: [&str; 6] = ["pgm", "mp3", "clean", "cams", "mics", "vertical"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Show {
    pub id: String,
    pub name: String,
    /// La dernière fois qu'elle a tourné (ms ; 0 : jamais).
    pub last: i64,
    pub people: Vec<Person>,
    pub free: Vec<Place>,
    /// La durée prévue (minutes).
    pub minutes: u32,
    /// Les caméras reliées dont elle ne se sert pas.
    pub off: Vec<String>,
    /// Le son de l'émission : les micros mélangés (vide), ou une entrée (la console).
    pub sound: String,
    /// `calm`, `normal`, `fast`.
    pub pace: String,
    pub manual: bool,
    /// Les caméras que la réalisation ne prend que de temps en temps (`off` : jamais).
    pub rare: Vec<String>,
    /// Les autres sources du studio dont elle se sert (un ordinateur, un lecteur) : `full` (en grand) ou `side` (à côté
    /// de la personne).
    pub sources: BTreeMap<String, String>,
    /// Avant les sources : comment se montrait l'ordinateur.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub computer: String,
    pub jingles: Vec<Jingle>,
    /// Ce que montre chaque écran du plateau au repos : un de ses médias, ou `black` (sans rien : son premier fond).
    pub screens: BTreeMap<String, String>,
    /// Son ambiance lumière (une de celles du studio), et le niveau des projecteurs qu'elle change (0 à 100).
    pub lights: String,
    pub levels: BTreeMap<String, u8>,
    pub record: Vec<String>,
    /// Les caméras qui ne s'enregistrent pas à part.
    pub noiso: Vec<String>,
    /// Où va chaque flux (`pgm`, `clean`, une caméra) : des enregistreurs du studio, et `strata`, ce serveur. Sans
    /// rien : ce serveur, et les enregistreurs câblés dessus.
    pub to: BTreeMap<String, Vec<String>>,
    /// Le 9:16 est privilégié : les cadres et l'habillage tiennent dans sa bande, et il s'enregistre.
    pub tall: bool,
    /// Les sorties réseau du Core lancées avec le tournage.
    pub send: Vec<String>,
    pub copy: Copy,
    pub dress: Dress,
    /// Lancée à l'improviste : refaite à chaque fois.
    pub quick: bool,
    /// Les questions préparées ([`crate::brain`]), à relire.
    pub questions: Vec<String>,
}

impl Default for Show {
    fn default() -> Show {
        Show {
            id: String::new(),
            name: String::new(),
            last: 0,
            people: vec![],
            free: vec![],
            minutes: 30,
            off: vec![],
            sound: String::new(),
            pace: "normal".into(),
            manual: false,
            rare: vec![],
            sources: BTreeMap::new(),
            computer: String::new(),
            jingles: vec![],
            screens: BTreeMap::new(),
            lights: String::new(),
            levels: BTreeMap::new(),
            record: ["pgm", "cams", "mics"].map(String::from).to_vec(),
            noiso: vec![],
            to: BTreeMap::new(),
            tall: false,
            send: vec![],
            copy: Copy::default(),
            dress: Dress::default(),
            quick: false,
            questions: vec![],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub inputs: Vec<Input>,
    pub shows: Vec<Show>,
    /// L'émission ouverte.
    pub show: String,
    /// Les profils du Core : les vidéos, les micros (vide : le premier qui convient).
    pub video: String,
    pub audio: String,
    /// Ceux qui sont déjà venus, les derniers d'abord.
    pub known: Vec<Known>,
    /// Le code de l'écran de contrôle (`/<studio>/retour/<code>`), et celui d'avant (`/e/<code>`), bon jusqu'au suivant.
    pub door: String,
    pub screen: String,
    /// Le studio est allumé depuis (ms ; 0 : au repos).
    pub lit: i64,
    /// L'ambiance lumière en cours, pour la reprendre si Studio repart.
    pub scene: String,
}

impl Show {
    /// Personne n'écoute une voie dont le studio ne se sert pas.
    pub fn tune(&mut self, st: &Studio) {
        self.people.iter_mut().for_each(|p| p.channel = st.voice(&p.mic, p.channel));
        self.free.iter_mut().for_each(|f| f.channel = st.voice(&f.mic, f.channel));
    }

    /// Qui n'a pas de micro a celui de sa place.
    pub fn equip(&mut self, st: &Studio) {
        for p in self.people.iter_mut().filter(|p| !p.remote && (p.mic.is_empty() || p.mic == p.cam)) {
            if let Some(m) = st.mic(p.seat) {
                (p.mic, p.channel) = (m.input.clone(), m.channel);
            }
        }
    }

    /// Chacun a sa place à table. Ce qui n'en a pas : qui mène va à la sienne, les autres suivent l'ordre des caméras.
    pub fn sit(&mut self, st: &Studio) {
        let here = self.people.iter().filter(|p| !p.remote).count() + self.free.len();
        let mut taken = vec![false; here.max(st.seats()) + 1];
        taken[0] = true;
        let mut keep = |seat: &mut u8| match taken.get_mut(usize::from(*seat)) {
            Some(t) if !*t => *t = true,
            _ => *seat = 0,
        };
        for p in &mut self.people {
            if p.remote {
                p.seat = 0;
            } else {
                keep(&mut p.seat);
            }
        }
        self.free.iter_mut().for_each(|f| keep(&mut f.seat));
        let lead = (usize::from(st.set.table.host) + 1).min(st.seats());
        if let Some(p) = self.people.iter_mut().find(|p| p.host && !p.remote && p.seat == 0 && !taken[lead]) {
            p.seat = lead as u8;
            taken[lead] = true;
        }
        let at = |cam: &str| st.cameras.iter().position(|c| c.id == cam).unwrap_or(usize::MAX);
        let people = self.people.iter_mut().filter(|p| !p.remote).map(|p| (at(&p.cam), &mut p.seat));
        let mut l: Vec<_> = people.chain(self.free.iter_mut().map(|f| (at(&f.cam), &mut f.seat))).collect();
        l.retain(|x| *x.1 == 0);
        l.sort_by_key(|x| x.0);
        for ((_, seat), i) in l.into_iter().zip((1..taken.len()).filter(|i| !taken[*i])) {
            *seat = i as u8;
        }
        for p in self.people.iter_mut().filter(|p| !p.remote && unnamed(&p.name)) {
            p.name = format!("Place {}", p.seat);
        }
    }
}

impl Show {
    /// Gardée pour la prochaine fois : ses réglages, sans personne ni vidéo, sauf ce que montrent ses écrans.
    pub fn bare(&self) -> Show {
        let mut s = self.clone();
        for (i, p) in s.people.iter_mut().enumerate() {
            (p.name, p.role, p.invite) = (format!("Place {}", i + 1), String::new(), String::new());
        }
        s.people.retain(|p| !p.remote);
        s.jingles.retain(|j| s.screens.values().any(|x| *x == j.id));
        s.dress.titles.clear();
        s.questions.clear();
        (s.manual, s.quick) = (false, false);
        s
    }

    /// Les enregistreurs de ce flux, `strata` compris ; l'émission montée reste toujours sur ce serveur : c'est elle
    /// qu'on relit.
    pub fn to(&self, st: &Studio, flow: &str) -> Vec<String> {
        let wired = || st.recorders.iter().filter(|r| r.records == flow).map(|r| r.id.clone());
        let mut l = self.to.get(flow).cloned().unwrap_or_else(|| wired().chain(["strata".into()]).collect());
        // Un enregistreur dont le câble ne change pas n'enregistre que ce qu'il reçoit.
        l.retain(|id| id == "strata" || st.recorders.iter().any(|r| r.id == *id && (r.records == flow || r.aux > 0)));
        if flow == "pgm" && !l.iter().any(|x| x == "strata") {
            l.push("strata".into());
        }
        l
    }
}

/// Une émission demandée par le parcours : ce qu'on en sait, d'une liste du jour ou de la personne qui la crée.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// Celle déjà commencée ; vide : une nouvelle.
    pub id: String,
    pub name: String,
    pub people: usize,
    pub minutes: u32,
    /// Elle est au programme du jour : elle se garde sous son nom.
    pub planned: bool,
    /// Qui vient : le nom, la fonction, si c'est qui mène.
    pub guests: Vec<(String, String, bool)>,
    pub sources: BTreeMap<String, String>,
    /// Réglée comme cette émission habituelle.
    pub like: String,
}

impl Config {
    pub fn current(&self) -> Option<&Show> {
        self.shows.iter().find(|s| s.id == self.show)
    }

    pub fn current_mut(&mut self) -> Option<&mut Show> {
        let id = self.show.clone();
        self.shows.iter_mut().find(|s| s.id == id)
    }

    /// À l'improviste : le plateau tel qu'il était la dernière fois, sans savoir qui s'y assoit. Sans rien de réglé,
    /// `faces` : les caméras qui ont leur propre son, puis `sound` : une entrée qui n'a que du son.
    pub fn improvise(&mut self, faces: &[String], sound: Option<String>) {
        let ready = |s: &&Show| !s.quick;
        let open = self.current().filter(ready).or(self.shows.iter().filter(ready).max_by_key(|s| s.last)).cloned();
        let at = open.is_some();
        let mut s = open.unwrap_or_default();
        let mut l: Vec<(bool, Place)> = s.people.iter().filter(|p| !p.remote).map(|p| (p.host, p.place())).collect();
        l.extend(s.free.drain(..).map(|f| (false, f)));
        l.retain(|(_, p)| !p.cam.is_empty() || !p.mic.is_empty());
        if l.is_empty() {
            l = faces.iter().map(|i| (false, Place { cam: i.clone(), mic: i.clone(), ..Place::default() })).collect();
            if !at && l.is_empty() {
                s.sound = sound.unwrap_or_default();
            }
        }
        let who = |(i, (host, p)): (usize, (bool, Place))| Person {
            id: crate::new_id(),
            name: format!("Place {}", i + 1),
            host,
            cam: p.cam,
            mic: p.mic,
            channel: p.channel,
            frame: p.frame,
            auto: p.auto,
            size: p.size,
            seat: p.seat,
            ..Person::default()
        };
        s.people = l.into_iter().enumerate().map(who).collect();
        s.dress.names = false;
        (s.id, s.name, s.last, s.manual, s.quick) = (crate::new_id(), "Tournage improvisé".into(), 0, false, true);
        self.shows.retain(|x| !x.quick);
        self.show = s.id.clone();
        self.shows.push(s);
    }

    /// La caméra de cette place, la dernière fois, et son micro : celui réglé dans le Core, sinon le dernier.
    fn habit(&self, st: &Studio, seat: u8) -> Place {
        let mut l: Vec<&Show> = self.shows.iter().collect();
        l.sort_by_key(|s| (s.id != self.show, -s.last));
        let all = l.iter().flat_map(|s| {
            let sat = s.people.iter().filter(|p| !p.remote && p.seat == seat).map(Person::place);
            sat.chain(s.free.iter().filter(|f| f.seat == seat).cloned())
        });
        let mut p = Place { seat, ..Place::default() };
        if let Some(m) = st.mic(seat) {
            (p.mic, p.channel) = (m.input.clone(), m.channel);
        }
        for h in all {
            if p.cam.is_empty() && st.camera(&h.cam).is_some() {
                (p.cam, p.frame, p.auto, p.size) = (h.cam, h.frame, h.auto, h.size);
            }
            if p.mic.is_empty() && self.input(&h.mic).is_some() {
                (p.mic, p.channel) = (h.mic, h.channel);
            }
        }
        p
    }

    /// La préparation est annulée : plus rien n'est ouvert, et une émission du parcours, pas gardée, disparaît.
    pub fn give_up(&mut self) {
        self.shows.retain(|s| !s.quick || s.id != self.show);
        self.show.clear();
    }

    /// Le parcours commence (ou corrige) une émission : chacun a une place, son micro d'habitude et une caméra à lui ;
    /// il en reste une pour le plan large. `sound` : cette caméra a son propre son.
    pub fn begin(&mut self, st: &Studio, w: Wish, sound: impl Fn(&str) -> bool) -> String {
        let habits: Vec<Place> = (1..=st.seats() as u8).map(|k| self.habit(st, k)).collect();
        let named = |s: &Show| w.planned && !s.quick && same(&s.name, &w.name);
        let had = self.shows.iter().position(|s| !w.id.is_empty() && s.id == w.id);
        let i = had.or_else(|| self.shows.iter().position(named)).unwrap_or_else(|| {
            let ready = |s: &&Show| !s.quick;
            let model = self.shows.iter().find(|s| !w.like.is_empty() && s.id == w.like);
            let like = model
                .or(self.current().filter(ready))
                .or(self.shows.iter().filter(ready).max_by_key(|s| s.last))
                .map(Show::bare);
            let new = Show {
                id: crate::new_id(),
                last: 0,
                manual: false,
                quick: !w.planned,
                people: vec![],
                free: vec![],
                sources: BTreeMap::new(),
                // Une caméra écartée ne l'est que dans son émission : une nouvelle les a toutes.
                off: vec![],
                rare: vec![],
                ..like.unwrap_or_default()
            };
            if new.quick {
                self.shows.retain(|s| !s.quick);
            }
            self.shows.push(new);
            self.shows.len() - 1
        });
        let s = &mut self.shows[i];
        (s.name, s.minutes, s.sources) = (w.name, w.minutes, w.sources);
        let (away, mut l): (Vec<Person>, Vec<Person>) = s.people.drain(..).partition(|p| p.remote);
        if had.is_none() && !w.guests.is_empty() {
            let old = l;
            l = w
                .guests
                .into_iter()
                .filter(|g| !away.iter().any(|a| same(&a.name, &g.0)))
                .map(|(name, role, host)| {
                    let was = old.iter().find(|p| same(&p.name, &name)).cloned();
                    let role = was.as_ref().map(|p| p.role.clone()).filter(|r| !r.is_empty()).unwrap_or(role);
                    Person {
                        name,
                        role,
                        host,
                        ..was.unwrap_or_else(|| Person { id: crate::new_id(), ..Person::default() })
                    }
                })
                .collect();
        }
        while l.len() > w.people {
            let k = l.iter().rposition(|p| unnamed(&p.name)).or(l.iter().rposition(|p| !p.host)).unwrap_or(0);
            l.remove(k);
        }
        l.resize_with(w.people, || Person { id: crate::new_id(), name: "Place 0".into(), ..Person::default() });
        s.people = l;
        s.free.clear();
        let fresh: Vec<String> = s.people.iter().filter(|p| p.seat == 0).map(|p| p.id.clone()).collect();
        if !s.people.iter().chain(&away).any(|p| p.host) {
            // Qui est à la place principale, sinon la première personne sans place : elle s'y assoit.
            let lead = st.set.table.host + 1;
            let k = [lead, 0].iter().find_map(|n| s.people.iter().position(|p| p.seat == *n)).unwrap_or(0);
            s.people.iter_mut().skip(k).take(1).for_each(|p| p.host = true);
        }
        s.sit(st);
        let mut used: Vec<String> = s.people.iter().map(|p| p.cam.clone()).filter(|c| !c.is_empty()).collect();
        for p in s.people.iter_mut().filter(|p| fresh.contains(&p.id)) {
            let Some(h) = habits.get(usize::from(p.seat).wrapping_sub(1)) else { continue };
            let old = p.place();
            p.sit(h.clone());
            if !old.mic.is_empty() {
                (p.mic, p.channel) = (old.mic, old.channel);
            }
            if !old.cam.is_empty() {
                (p.cam, p.frame, p.auto, p.size) = (old.cam, old.frame, old.auto, old.size);
            } else if used.contains(&p.cam) {
                (p.cam, p.frame, p.auto) = (String::new(), String::new(), false);
            } else if !p.cam.is_empty() {
                used.push(p.cam.clone());
            }
        }
        let empty = |h: &&Place| !s.people.iter().any(|p| p.seat == h.seat) && !(h.cam.is_empty() && h.mic.is_empty());
        let mut free: Vec<Place> = habits.iter().filter(empty).cloned().collect();
        free.iter_mut().filter(|f| used.contains(&f.cam)).for_each(|f| f.cam.clear());
        // D'abord celles qui cadrent une chaise vide, puis les autres, sauf la dernière.
        let idle = |c: &&crate::rig::Camera| !used.contains(&c.id) && !s.off.contains(&c.id);
        let (chair, wide): (Vec<_>, Vec<_>) =
            st.cameras.iter().filter(idle).map(|c| c.id.clone()).partition(|c| free.iter().any(|f| f.cam == *c));
        let spare = (chair.len() + wide.len()).saturating_sub(usize::from(st.cameras.len() > 1));
        let mut give = chair.into_iter().chain(wide.into_iter().rev()).take(spare);
        s.people.sort_by_key(|p| (!p.host, p.seat));
        for p in s.people.iter_mut().filter(|p| p.cam.is_empty()) {
            let Some(c) = give.next() else { break };
            free.iter_mut().filter(|f| f.cam == c).for_each(|f| f.cam.clear());
            (p.cam, p.frame, p.auto) = (c, String::new(), false);
        }
        for p in s.people.iter_mut().filter(|p| p.mic.is_empty() && sound(&p.cam)) {
            p.mic = p.cam.clone();
        }
        s.free = free;
        s.people.extend(away);
        self.show = s.id.clone();
        s.id.clone()
    }

    /// Ces personnes viennent de tourner.
    pub fn remember(&mut self, l: &[Person], at: i64) {
        for p in l.iter().rev().filter(|p| !p.name.is_empty() && !unnamed(&p.name)) {
            self.known.retain(|k| !same(&k.name, &p.name));
            self.known.insert(0, Known { name: p.name.clone(), role: p.role.clone(), at });
        }
        self.known.truncate(300);
    }

    /// Ce qu'est une entrée : `camera`, `call` (un invité), `dress` (l'habillage), `return` (un retour du mélangeur), ou
    /// `source` : le reste, que la réalisation ne prend jamais d'elle-même.
    pub fn kind(&self, st: &Studio, i: &Input) -> &'static str {
        if st.camera(&i.id).is_some() {
            "camera"
        } else if crate::calls::canal(i).is_some() {
            "call"
        } else if i.source.starts_with("plugin/graphics/") || st.line(&i.id).is_some_and(|l| l.kind == "graphics") {
            "dress"
        } else if rig::is_extra(&i.id) {
            "return"
        } else {
            "source"
        }
    }

    /// Ce qui peut être un plan : les caméras, les invités, et ce qui cadre déjà quelqu'un.
    pub fn pictures<'a>(&'a self, st: &'a Studio) -> impl Iterator<Item = &'a Input> + Clone {
        let faces = |id: &str| self.current().is_some_and(|s| s.people.iter().any(|p| p.cam == id));
        self.inputs.iter().filter(move |i| ["camera", "call"].contains(&self.kind(st, i)) || faces(&i.id))
    }

    pub fn input(&self, id: &str) -> Option<&Input> {
        self.inputs.iter().find(|i| i.id == id)
    }
}

/// Le même nom, aux majuscules près.
pub fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn path(dir: &Path) -> std::path::PathBuf {
    dir.join("studio.json")
}

pub fn load(dir: &Path) -> Config {
    let p = path(dir);
    let Ok(t) = std::fs::read(&p) else { return Config::default() };
    let mut c: Config = serde_json::from_slice(&t).unwrap_or_else(|e| {
        // Gardé à côté : rien n'est écrasé.
        tracing::error!("ERROR {}: {e}", p.display());
        let _ = std::fs::rename(&p, dir.join("studio.json.bad"));
        Config::default()
    });
    c.shows.iter_mut().flat_map(|s| &mut s.jingles).for_each(Jingle::settle);
    // L'ordinateur d'avant est une source comme une autre ; sans rien de relié, il s'en va.
    let pc = |i: &Input| i.id == "pc" || i.id.ends_with("-pc");
    c.inputs.retain(|i| !pc(i) || !i.source.is_empty());
    let pc = c.inputs.iter().find(|i| pc(i)).map(|i| i.id.clone());
    for s in &mut c.shows {
        let how = std::mem::take(&mut s.computer);
        if let Some(id) = pc.clone().filter(|_| !how.is_empty()) {
            s.sources.insert(id, how);
        }
    }
    c
}

/// Écrit à côté puis renommé : jamais un fichier à moitié.
pub fn write<T: Serialize>(file: &Path, v: &T) -> std::io::Result<()> {
    let tmp = file.with_extension("new");
    let mut f = std::fs::File::create(&tmp)?;
    serde_json::to_writer_pretty(&mut f, v)?;
    f.sync_all()?;
    std::fs::rename(tmp, file)
}

/// Pareil, lisible de Studio seul.
pub fn write_private<T: Serialize>(file: &Path, v: &T) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let tmp = file.with_extension("new");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    serde_json::to_writer_pretty(&mut f, v)?;
    f.sync_all()?;
    std::fs::rename(tmp, file)
}

pub fn save(dir: &Path, c: &Config) -> std::io::Result<()> {
    write(&path(dir), c)
}

/// Un nom tel qu'il est gardé.
pub fn clean(s: &str, most: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_a_moment_s_notice() {
        let p = |n: &str, cam: &str, remote| Person {
            name: n.into(),
            cam: cam.into(),
            mic: "m".into(),
            host: n == "Claire",
            remote,
            ..Person::default()
        };
        let mut c = Config::default();
        c.shows.push(Show {
            id: "a".into(),
            people: vec![p("Claire", "1", false), p("Nadia", "9", true)],
            free: vec![Place { cam: "2".into(), ..Place::default() }],
            ..Show::default()
        });
        c.show = "a".into();
        for _ in 0..2 {
            c.improvise(&["x".into()], None);
            let s = c.current().unwrap();
            let l: Vec<_> = s.people.iter().map(|p| (p.name.as_str(), p.first(), p.cam.as_str(), p.host)).collect();
            assert_eq!(l, [("Place 1", "Place 1", "1", true), ("Place 2", "Place 2", "2", false)]);
            assert!(s.quick && s.free.is_empty() && c.shows.len() == 2 && c.shows[0].people.len() == 2);
        }
        let l = c.current().unwrap().people.clone();
        c.remember(&l, 5);
        assert!(c.known.is_empty());
        // Rien n'a jamais été réglé.
        let mut c = Config::default();
        c.improvise(&["x".into(), "y".into()], Some("z".into()));
        assert_eq!((c.current().unwrap().people.len(), c.current().unwrap().sound.as_str()), (2, ""));
        c.improvise(&[], Some("z".into()));
        assert_eq!((c.current().unwrap().people.len(), c.current().unwrap().sound.as_str()), (0, "z"));
    }

    fn studio() -> Studio {
        let mut s = Studio::home();
        s.set.table.places = vec![200, 230, 260, 290];
        s.set.table.host = 1;
        let cam = |n: &str| crate::rig::Camera { id: n.into(), name: n.into(), ..Default::default() };
        s.cameras = ["c1", "c2", "c3", "c4"].map(cam).into();
        s
    }

    fn seen(s: &Show) -> Vec<String> {
        s.people.iter().map(|p| format!("{} {} {}{}", p.name, p.seat, p.cam, if p.host { " *" } else { "" })).collect()
    }

    #[test]
    fn a_show_starts_from_nothing() {
        let (st, mut c) = (studio(), Config::default());
        c.inputs = ["c1", "c2", "c3", "c4", "m"].map(|i| Input { id: i.into(), ..Input::default() }).into();
        let w = |id: &str, n| Wish { id: id.into(), name: "Essai".into(), people: n, minutes: 0, ..Wish::default() };
        let id = c.begin(&st, w("", 2), |c| c == "c3");
        let s = c.current().unwrap();
        // Celle qui mène à sa place ; une caméra chacun, et le plan large.
        assert_eq!(seen(s), ["Place 2 2 c4 *", "Place 1 1 c3"]);
        assert!(s.quick && s.id == id && s.minutes == 0 && s.people[1].mic == "c3");
        // Elle se corrige : les mêmes personnes restent où elles sont.
        c.current_mut().unwrap().people[1].name = "Karim".into();
        assert_eq!(c.begin(&st, w(&id, 4), |_| false), id);
        let mut gone = c.clone();
        gone.give_up();
        assert!(gone.current().is_none() && gone.shows.len() + 1 == c.shows.len());
        let s = c.current().unwrap();
        assert_eq!(seen(s), ["Place 2 2 c4 *", "Karim 1 c3", "Place 3 3 c2", "Place 4 4 "]);
        c.begin(&st, w(&id, 2), |_| false);
        assert_eq!(seen(c.current().unwrap()), ["Place 2 2 c4 *", "Karim 1 c3"]);
        // La suivante retrouve les places ; elle remplace celle d'avant.
        c.begin(&st, w("", 1), |_| false);
        assert_eq!((seen(c.current().unwrap()), c.shows.len()), (vec!["Place 2 2 c4 *".to_string()], 1));
        assert_eq!(c.current().unwrap().free[0].cam, "c3");
    }

    #[test]
    fn a_planned_show_brings_its_people() {
        let (st, mut c) = (studio(), Config::default());
        let g = |n: &str, host| (n.to_string(), String::new(), host);
        let w = Wish {
            name: "Le Débrief".into(),
            people: 3,
            minutes: 26,
            planned: true,
            guests: vec![g("Claire", true), g("Karim", false)],
            ..Wish::default()
        };
        let id = c.begin(&st, w.clone(), |_| false);
        assert_eq!(seen(c.current().unwrap()), ["Claire 2 c4 *", "Karim 1 c3", "Place 3 3 c2"]);
        // Le lendemain, sous le même nom : la même émission, avec les personnes du jour.
        c.current_mut().unwrap().people[1].role = "Économiste".into();
        assert_eq!(
            c.begin(&st, Wish { people: 2, guests: vec![g("Zoé", true), g("karim", false)], ..w }, |_| false),
            id
        );
        let s = c.current().unwrap();
        assert_eq!(
            (seen(s), s.people[1].role.as_str()),
            (vec!["Zoé 2 c4 *".into(), "karim 1 c3".into()], "Économiste")
        );
        assert!(c.shows.len() == 1 && !s.quick);
    }

    #[test]
    fn each_place_has_its_microphone() {
        let line = |id: &str, kind: &str, first, last| rig::Line {
            id: id.into(),
            kind: kind.into(),
            first,
            last,
            ..rig::Line::default()
        };
        let mic = |channel| rig::Mic { input: "son".into(), channel };
        let mut st = studio();
        st.lines = Some(vec![line("son", "audio", 3, 6), line("titres", "graphics", 0, 0)]);
        st.mics = vec![mic(3), rig::Mic::default(), mic(5)];
        let who = |seat, mic: &str, channel| Person { seat, mic: mic.into(), channel, ..Person::default() };
        let mut s = Show { people: vec![who(1, "", 0), who(2, "", 0), who(3, "son", 6)], ..Show::default() };
        s.equip(&st);
        let l: Vec<_> = s.people.iter().map(|p| (p.mic.as_str(), p.channel)).collect();
        assert_eq!(l, [("son", 3), ("", 0), ("son", 6)]);
        // Le studio ne se sert plus que d'une voie.
        st.lines = Some(vec![line("son", "audio", 4, 4)]);
        s.tune(&st);
        assert_eq!(s.people.iter().map(|p| p.channel).collect::<Vec<_>>(), [4, 0, 4]);
        st.lines = Some(vec![line("titres", "graphics", 0, 0), line("pc", "other", 0, 0)]);
        let c = Config::default();
        let kind = |id: &str| c.kind(&st, &Input { id: id.into(), ..Input::default() });
        assert_eq!([kind("titres"), kind("pc")], ["dress", "source"]);
    }

    #[test]
    fn the_computer_of_before_is_a_source() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let of = |source: &str| {
            format!(r#"{{"inputs":[{{"id":"s-1-pc","source":"{source}"}}],"shows":[{{"id":"a","computer":"side"}}]}}"#)
        };
        std::fs::write(path(&d), of("ndi/x")).unwrap();
        let c = load(&d);
        assert_eq!(c.shows[0].sources.get("s-1-pc").map(String::as_str), Some("side"));
        assert_eq!(c.kind(&studio(), &c.inputs[0]), "source");
        std::fs::write(path(&d), of("")).unwrap();
        let c = load(&d);
        assert!(c.inputs.is_empty() && c.shows[0].sources.is_empty() && c.shows[0].computer.is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn it_is_kept_and_read_back() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(load(&d), Config::default());
        let c =
            Config { show: "a".into(), shows: vec![Show { id: "a".into(), ..Show::default() }], ..Config::default() };
        save(&d, &c).unwrap();
        assert_eq!(load(&d), c);
        assert_eq!(load(&d).current().unwrap().pace, "normal");
        std::fs::write(path(&d), b"{").unwrap();
        assert_eq!(load(&d), Config::default());
        assert!(d.join("studio.json.bad").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn names() {
        assert_eq!(clean("  Claire \n Martin ", 40), "Claire Martin");
        let p = |n: &str| Person { name: n.into(), ..Person::default() };
        let mut c = Config::default();
        c.remember(&[p("Ann"), p("Bob")], 1);
        c.remember(&[p("bob"), p("")], 2);
        assert_eq!(c.known.iter().map(|k| (k.name.as_str(), k.at)).collect::<Vec<_>>(), [("bob", 2), ("Ann", 1)]);
        assert_eq!(Person { name: "Claire Martin".into(), ..Person::default() }.first(), "Claire");
    }
}
