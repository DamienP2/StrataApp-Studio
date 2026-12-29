//! Qui réalise. Avec un mélangeur, chaque plan de Studio est une coupe dessus ; une coupe faite dessus par quelqu'un
//! d'autre lui donne la main, et Studio ne la reprend que quand on le lui demande.
use std::sync::atomic::Ordering;

use serde_json::{json, Value};

use crate::{gear::Order, insert::Doc, now_ms, rig::Plug, App};

/// La main de la réalisation : depuis quand, sur quoi.
#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    pub at: i64,
    /// « l’ATEM », « vMix ».
    pub on: &'static str,
}

/// Le nom du mélangeur dans une phrase.
pub fn called(kind: &str) -> &'static str {
    if kind == "vmix" {
        "vMix"
    } else {
        "l’ATEM"
    }
}

/// L'entrée de Studio que porte `in:<entrée>`.
fn source(what: &str) -> Option<&str> {
    what.strip_prefix("in:")
}

/// Ce que montre le mélangeur, dit par quelqu'un d'autre que Studio.
pub enum Taken {
    /// Cette caméra (ou cet invité).
    Cam(String),
    /// Une autre source, en grand.
    Doc(String),
    /// Ce que fabrique Studio, ou une entrée qu'il ne connaît pas.
    Other,
}

impl App {
    /// Le numéro d'une entrée : vMix les déplace, son identifiant la suit.
    pub fn slot(&self, p: &Plug) -> u32 {
        let own = |s: &crate::gear::Seen| s.inputs.iter().find(|i| !p.key.is_empty() && i.key == p.key).map(|i| i.n);
        self.desk.note(|s| own(s)).unwrap_or(p.n)
    }

    /// Ce que porte cette caméra dans les réglages du mélangeur : elle, ou `call:<n>` pour un invité.
    fn what(&self, cam: &str) -> String {
        let c = self.config();
        let guest = c.input(cam).and_then(|i| i.source.strip_prefix("plugin/call/")?.split('/').next());
        guest.map_or_else(|| cam.into(), |n| format!("call:{n}"))
    }

    fn taken(&self, n: u32) -> Taken {
        let m = self.studio().mixer.clone();
        let Some(p) = m.inputs.iter().find(|p| self.slot(p) == n) else { return Taken::Other };
        match p.what.as_str() {
            "studio" | "mics" => Taken::Other,
            w if w.starts_with("deck:") => Taken::Other,
            w if source(w).is_some() => Taken::Doc(source(w).unwrap_or_default().into()),
            w => {
                let c = self.config();
                let cam = c.inputs.iter().find(|i| i.id == w || self.what(&i.id) == w);
                cam.map_or(Taken::Other, |i| Taken::Cam(i.id.clone()))
            }
        }
    }

    /// L'entrée que le mélangeur doit montrer.
    fn wanted(&self, cam: &str) -> Option<u32> {
        let m = &self.studio().mixer;
        let plug = |w: &str| m.plug(w).map(|p| self.slot(p));
        if self.out.holds() {
            return plug("studio");
        }
        if let Some(p) = self.insert.plug() {
            return plug(&p);
        }
        if self.insert.film() {
            return plug("studio");
        }
        match self.insert.doc() {
            (Doc::Full, id) => plug(&format!("in:{id}")).or_else(|| plug("studio")),
            (Doc::Side, _) => plug("studio"),
            (Doc::Off, _) => plug(&self.what(cam)),
        }
    }

    /// Studio peut-il commander le mélangeur ? Au repos, jamais.
    fn commands(&self) -> bool {
        self.lit() && self.studio().mixer.on() && self.desk.online()
    }

    /// La réalisation a la main.
    pub fn led(&self) -> Option<Lead> {
        self.lead.lock().unwrap().clone()
    }

    /// L'automatique reprend.
    pub fn resume(&self) {
        if self.lead.lock().unwrap().take().is_some() {
            *self.asked.lock().unwrap() = None;
            tracing::info!("the automatic direction is back");
        }
    }

    pub fn lead_view(&self) -> Value {
        let next = || match self.taken(self.desk.note(|s| s.preview)?) {
            Taken::Cam(c) | Taken::Doc(c) => Some(c),
            Taken::Other => None,
        };
        json!(self.led().map(|l| json!({ "at": l.at, "on": l.on, "next": next() })))
    }

    /// Dix fois par seconde : ce que quelqu'un vient de prendre sur le mélangeur.
    pub fn heed(&self) -> Option<Taken> {
        if !self.commands() {
            self.desk.foreign();
            *self.asked.lock().unwrap() = None;
            if !self.lit() {
                self.resume();
            }
            return None;
        }
        let t = self.taken(self.desk.foreign()?);
        let kind = self.studio().mixer.kind.clone();
        let mut l = self.lead.lock().unwrap();
        if l.is_none() {
            tracing::info!("someone directs on the mixer");
            *l = Some(Lead { at: now_ms(), on: called(&kind) });
        }
        drop(l);
        self.active.store(now_ms(), Ordering::Relaxed);
        // Quitter un jingle l'arrête, et rend les micros.
        if !matches!(t, Taken::Other) && self.insert.busy() {
            self.insert.stop();
        }
        match &t {
            Taken::Doc(id) => self.insert.show(Doc::Full, id),
            Taken::Cam(_) => self.insert.hide(),
            Taken::Other => {}
        }
        Some(t)
    }

    /// Après la réalisation : le mélangeur suit. `took` : on vient d'y couper, il est déjà où il faut.
    pub fn steer(&self, cam: &str, took: bool) {
        if !self.commands() {
            return;
        }
        let want = self.wanted(cam);
        let mut was = self.asked.lock().unwrap();
        if want == *was || want.is_none() {
            return;
        }
        // La main est ailleurs et Studio vient d'arriver (ou de revenir) : il regarde d'abord.
        if !took && !(was.is_none() && self.led().is_some()) {
            // Il y est déjà : quelqu'un l'y a mis.
            if let Some(n) = want.filter(|n| !self.desk.on(*n)) {
                self.desk.order(Order::Cut(n));
            }
        }
        *was = want;
    }
}
