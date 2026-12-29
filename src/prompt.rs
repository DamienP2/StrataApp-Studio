//! Le prompteur : le texte de l'émission défile sur l'écran de retour, ou seul sur un écran devant la caméra
//! (`/retour/<studio>#prompteur`). Le serveur tient où l'on en est ; chaque écran calcule la suite.
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{now_ms, App};

/// Mots par minute.
const USUAL: u32 = 150;
const SPEEDS: std::ops::RangeInclusive<u32> = 60..=260;

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    /// Sur l'écran de retour, à la place du programme.
    pub show: bool,
    /// Il défile.
    pub on: bool,
    pub wpm: u32,
    /// Le mot où l'on en était à `at`.
    pos: f64,
    at: i64,
}

impl Default for Prompt {
    fn default() -> Self {
        Prompt { show: false, on: false, wpm: USUAL, pos: 0.0, at: 0 }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Ask {
    show: Option<bool>,
    on: Option<bool>,
    wpm: Option<u32>,
    /// Aller à ce mot.
    pos: Option<f64>,
    /// Avancer ou reculer de tant de mots.
    by: Option<f64>,
}

impl Prompt {
    /// Le mot où l'on en est.
    pub fn now(&self, now: i64, words: usize) -> f64 {
        let ran = if self.on { (now - self.at).max(0) as f64 / 60_000.0 * self.wpm as f64 } else { 0.0 };
        (self.pos + ran).clamp(0.0, words as f64)
    }

    pub fn ask(&mut self, a: &Ask, now: i64, words: usize) {
        let mut pos = self.now(now, words);
        if let Some(p) = a.pos.filter(|p| p.is_finite()) {
            pos = p;
        }
        pos += a.by.filter(|p| p.is_finite()).unwrap_or(0.0);
        if a.on == Some(true) && pos >= words as f64 {
            pos = 0.0;
        }
        (self.pos, self.at) = (pos.clamp(0.0, words as f64), now);
        self.on = a.on.unwrap_or(self.on);
        self.wpm = a.wpm.unwrap_or(self.wpm).clamp(*SPEEDS.start(), *SPEEDS.end());
        self.show = a.show.unwrap_or(self.show);
    }
}

pub fn words(script: &str) -> usize {
    script.split_whitespace().count()
}

pub fn ask(app: &App, a: &Ask) {
    let n = app.config().current().map_or(0, |s| words(&s.script));
    app.prompt.lock().unwrap().ask(a, now_ms(), n);
}

/// `at` : l'heure du serveur à laquelle on en est à `pos`. Il ne change que quand quelqu'un y touche.
pub fn view(app: &App) -> Value {
    let p = app.prompt.lock().unwrap();
    json!({ "show": p.show, "on": p.on, "wpm": p.wpm, "pos": p.pos, "at": p.at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_runs() {
        let mut p = Prompt::default();
        let ask = |v: Value| serde_json::from_value::<Ask>(v).unwrap();
        p.ask(&ask(json!({ "on": true, "show": true })), 0, 300);
        assert_eq!((p.now(60_000, 300), p.now(600_000, 300)), (150.0, 300.0));
        // Une autre vitesse, sans saut.
        p.ask(&ask(json!({ "wpm": 100 })), 60_000, 300);
        assert_eq!((p.now(60_000, 300), p.now(120_000, 300), p.show), (150.0, 250.0, true));
        p.ask(&ask(json!({ "on": false, "by": -500 })), 120_000, 300);
        assert_eq!(p.now(900_000, 300), 0.0);
        // Au bout : il repart du début.
        p.ask(&ask(json!({ "pos": 300 })), 0, 300);
        p.ask(&ask(json!({ "on": true })), 0, 300);
        assert_eq!(p.now(0, 300), 0.0);
    }
}
