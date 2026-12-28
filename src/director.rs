//! La réalisation automatique : d'après qui parle, le plan à prendre et pourquoi. Rien que des règles, sans horloge
//! ni image : `step` reçoit l'instant et les voix.
use std::collections::HashMap;

/// Le rythme (ms) : la durée la plus courte d'un plan ; la plus longue sur la même voix ; le temps qu'une voix doit
/// tenir pour être prise ; la durée d'un plan d'écoute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub min: i64,
    pub max: i64,
    pub confirm: i64,
    pub listen: i64,
}

impl Pace {
    pub fn of(name: &str) -> Pace {
        match name {
            "calm" => Pace { min: 4000, max: 20_000, confirm: 1100, listen: 3500 },
            "fast" => Pace { min: 1500, max: 9000, confirm: 400, listen: 2000 },
            _ => Pace { min: 2500, max: 14_000, confirm: 700, listen: 2800 },
        }
    }
}

/// Deux voix ensemble depuis ce temps : un échange, le plan large.
const TOGETHER: i64 = 1200;
/// Plus personne ne parle depuis ce temps : une respiration.
const QUIET: i64 = 1800;
/// Une caméra « parfois » ne revient pas avant.
const RARE: i64 = 60_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Who {
    /// Son prénom, tel qu'il est dit.
    pub name: String,
    pub host: bool,
}

/// Le plan d'une caméra.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shot {
    pub cam: String,
    pub name: String,
    /// Ceux qu'elle cadre (leur rang).
    pub who: Vec<usize>,
    pub wide: bool,
    /// Elle a une image.
    pub ok: bool,
    /// Prise de temps en temps seulement.
    pub rare: bool,
}

/// Le plateau : ceux qui parlent, ce que voient les caméras.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Set {
    pub people: Vec<Who>,
    pub shots: Vec<Shot>,
}

impl Set {
    fn first(&self, f: impl Fn(&Shot) -> bool) -> Option<usize> {
        self.shots.iter().position(|s| s.ok && f(s))
    }

    /// Son plan : le plus serré, jamais le large.
    fn of(&self, p: usize) -> Option<usize> {
        let l = self.shots.iter().enumerate().filter(|(_, s)| s.ok && !s.wide && s.who.contains(&p));
        l.min_by_key(|(_, s)| s.who.len()).map(|(i, _)| i)
    }

    fn wide(&self) -> Option<usize> {
        self.first(|s| s.wide)
    }

    /// Le plan qui les a tous, sinon le large.
    fn all(&self, l: &[usize]) -> Option<usize> {
        self.first(|s| !s.wide && l.iter().all(|p| s.who.contains(p))).or_else(|| self.wide())
    }

    fn name(&self, p: usize) -> &str {
        self.people.get(p).map_or("", |w| w.name.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub cam: String,
    pub why: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Voice {
    on: bool,
    since: i64,
}

#[derive(Debug, Default)]
pub struct Director {
    /// Le plan à l'antenne, et depuis quand.
    pub on: Option<String>,
    pub since: i64,
    voices: Vec<Voice>,
    /// Celui qui a la parole, celui d'avant.
    pub speaker: Option<usize>,
    before: Option<usize>,
    /// La dernière fois qu'on a entendu quelqu'un.
    heard: i64,
    /// Un plan d'écoute, jusqu'à cet instant.
    aside: Option<i64>,
    /// Depuis quand on est sur la même voix, plans d'écoute compris.
    turn: i64,
    /// Le dernier dont on a montré la prise de parole.
    shown: Option<usize>,
    /// Quand chaque caméra a quitté l'antenne.
    left: HashMap<String, i64>,
}

impl Director {
    /// Le plateau sans les caméras « parfois » vues il y a peu ; s'il n'en reste aucune, tel quel.
    fn fresh(&self, now: i64, set: &Set) -> Set {
        let mut s = set.clone();
        for x in s.shots.iter_mut().filter(|x| x.rare && self.on.as_ref() != Some(&x.cam)) {
            x.ok &= self.left.get(&x.cam).is_none_or(|t| now - t >= RARE);
        }
        if s.shots.iter().any(|x| x.ok) {
            s
        } else {
            set.clone()
        }
    }

    /// Le plan pris, par la réalisation ou à la main.
    pub fn take(&mut self, cam: &str, now: i64) {
        if let Some(was) = self.on.take().filter(|w| w != cam) {
            self.left.insert(was, now);
        }
        self.on = Some(cam.into());
        self.since = now;
        self.turn = now;
        self.aside = None;
    }

    /// Le plateau a changé : les voix repartent.
    pub fn reset(&mut self) {
        self.voices.clear();
        (self.speaker, self.before, self.aside, self.shown) = (None, None, None, None);
    }

    fn cur(&self, set: &Set) -> Option<usize> {
        let on = self.on.as_deref()?;
        set.shots.iter().position(|s| s.ok && s.cam == on)
    }

    fn hear(&mut self, now: i64, speaking: &[bool]) {
        self.voices.resize(speaking.len(), Voice::default());
        for (v, s) in self.voices.iter_mut().zip(speaking) {
            if v.on != *s {
                *v = Voice { on: *s, since: now };
            }
            if *s {
                self.heard = now;
            }
        }
    }

    /// Ceux qui parlent depuis au moins `ms`.
    fn talking(&self, now: i64, ms: i64) -> Vec<usize> {
        let l = self.voices.iter().enumerate();
        l.filter(|(_, v)| v.on && now - v.since >= ms).map(|(i, _)| i).collect()
    }

    fn phrase(&self, set: &Set, s: usize) -> String {
        let n = set.name(s);
        if self.shown == Some(s) {
            return format!("Retour sur {n}");
        }
        let host = |p: usize| set.people.get(p).is_some_and(|w| w.host);
        match self.before {
            Some(b) if b != s && host(s) => format!("{n} relance"),
            Some(b) if b != s && host(b) => format!("{n} répond"),
            _ => format!("{n} prend la parole"),
        }
    }

    /// Un autre visage pendant que `s` parle : celui à qui il répond, l'animateur, sinon le large.
    fn aside(&self, set: &Set, s: usize) -> Option<(usize, String)> {
        let from = set.of(s);
        let face = |p: usize| set.of(p).filter(|i| p != s && Some(*i) != from).map(|i| (i, p));
        let host = set.people.iter().position(|w| w.host);
        let seen = self.before.and_then(face).or_else(|| host.and_then(face));
        let any = || (0..set.people.len()).find_map(face);
        seen.map(|(i, p)| (i, format!("{} écoute", set.name(p))))
            .or_else(|| set.wide().filter(|i| Some(*i) != from).map(|i| (i, "Plan large".to_string())))
            .or_else(|| any().map(|(i, p)| (i, format!("{} écoute", set.name(p)))))
    }

    /// Qui a la parole : la dernière voix arrivée qui a tenu.
    fn turn(&mut self, now: i64, pace: Pace) {
        let l = self.talking(now, pace.confirm);
        let new = l.iter().copied().max_by_key(|p| self.voices[*p].since);
        // Celui qui parlait parle encore : ils se coupent, on attend de voir qui garde la parole.
        let still = self.speaker.is_some_and(|s| self.voices.get(s).is_some_and(|v| v.on));
        if let Some(s) = new.filter(|s| Some(*s) != self.speaker && !still) {
            (self.before, self.speaker) = (self.speaker, Some(s));
            self.aside = None;
            self.turn = now;
        }
    }

    /// À la main : rien n'est coupé, mais on suit qui parle.
    pub fn watch(&mut self, now: i64, speaking: &[bool], pace: Pace) {
        self.hear(now, speaking);
        self.turn(now, pace);
    }

    /// Le plan voulu maintenant, et pourquoi ; None : rester.
    fn want(&mut self, now: i64, set: &Set, pace: Pace, cur: usize) -> Option<(usize, String)> {
        let both = self.talking(now, TOGETHER);
        if let [a, b, ..] = both[..] {
            self.aside = None;
            return set.all(&both).map(|i| (i, format!("Échange entre {} et {}", set.name(a), set.name(b))));
        }
        self.turn(now, pace);
        if now - self.heard > QUIET {
            self.aside = None;
            return set.wide().map(|i| (i, "Plan large".into()));
        }
        let s = self.speaker?;
        let base = set.of(s).or_else(|| set.wide())?;
        if let Some(until) = self.aside {
            if now < until {
                return None;
            }
            self.aside = None;
            self.turn = now;
            return Some((base, format!("Retour sur {}", set.name(s))));
        }
        if cur != base {
            return Some((base, self.phrase(set, s)));
        }
        if now - self.turn.max(self.since) >= pace.max {
            if let Some(x) = self.aside(set, s) {
                self.aside = Some(now + pace.listen);
                return Some(x);
            }
        }
        None
    }

    /// Un pas : les voix de l'instant. Rend le plan à prendre.
    pub fn step(&mut self, now: i64, set: &Set, speaking: &[bool], pace: Pace) -> Option<Cut> {
        self.hear(now, speaking);
        let set = &self.fresh(now, set);
        let cut = |i: usize, why: String| Cut { cam: set.shots[i].cam.clone(), why };
        let Some(cur) = self.cur(set) else {
            // Rien à l'antenne, ou plus d'image : tout de suite un plan qui en a une.
            let i = self.speaker.and_then(|s| set.of(s)).or_else(|| set.wide()).or_else(|| set.first(|_| true))?;
            let lost = self.on.as_ref().and_then(|c| set.shots.iter().find(|s| s.cam == *c));
            let why = lost.map_or("Premier plan".to_string(), |s| format!("{} n’a plus d’image", s.name));
            self.take(&set.shots[i].cam, now);
            return Some(cut(i, why));
        };
        let aside = self.aside;
        let (i, why) = self.want(now, set, pace, cur)?;
        if i == cur {
            return None;
        }
        if now - self.since < pace.min {
            self.aside = aside;
            return None;
        }
        let (aside, turn) = (self.aside, self.turn);
        if self.speaker.is_some_and(|s| set.of(s) == Some(i)) {
            self.shown = self.speaker;
        }
        self.take(&set.shots[i].cam, now);
        (self.aside, self.turn) = (aside, turn.max(if aside.is_some() { turn } else { now }));
        Some(cut(i, why))
    }

    /// Le plan qui viendra sans doute.
    pub fn next(&self, now: i64, set: &Set) -> Option<Cut> {
        let set = &self.fresh(now, set);
        let cur = self.cur(set);
        let ok = |i: usize| Some(i) != cur;
        let cut = |(i, why): (usize, String)| Cut { cam: set.shots[i].cam.clone(), why };
        let last = |p: &usize| self.voices[*p].since;
        let voices = (0..self.voices.len()).filter(|p| self.voices[*p].on && Some(*p) != self.speaker);
        if let Some(x) = voices.max_by_key(last).and_then(|p| Some((set.of(p)?, p))).filter(|x| ok(x.0)) {
            return Some(cut((x.0, format!("{} s’apprête à parler", set.name(x.1)))));
        }
        let host = set.people.iter().position(|w| w.host);
        if let Some(s) = self.speaker {
            if let Some(i) = set.of(s).filter(|i| ok(*i)) {
                return Some(cut((i, format!("Retour sur {}", set.name(s)))));
            }
            if let Some(x) = self.aside(set, s).filter(|x| ok(x.0)) {
                return Some(cut(x));
            }
        }
        let h = host.and_then(|h| Some((set.of(h)?, format!("{} ouvre", set.name(h)))));
        h.filter(|x| ok(x.0))
            .or_else(|| set.wide().filter(|i| ok(*i)).map(|i| (i, "Plan large".into())))
            .or_else(|| set.shots.iter().enumerate().find(|(i, s)| s.ok && ok(*i)).map(|(i, _)| (i, String::new())))
            .map(cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claire (animatrice), Karim, Sofia ; cam 1 large, 2, 3, 4 sur chacun.
    fn set() -> Set {
        let who = |n: &str, h| Who { name: n.into(), host: h };
        let shot = |c: &str, w: &[usize], wide| Shot {
            cam: c.into(),
            name: format!("Cam {c}"),
            who: w.to_vec(),
            wide,
            ok: true,
            rare: false,
        };
        Set {
            people: vec![who("Claire", true), who("Karim", false), who("Sofia", false)],
            shots: vec![
                shot("1", &[0, 1, 2], true),
                shot("2", &[0], false),
                shot("3", &[1], false),
                shot("4", &[2], false),
            ],
        }
    }

    /// Joue des voix (qui, combien de ms) et rend les plans pris.
    fn play(d: &mut Director, s: &Set, now: &mut i64, l: &[(&[usize], i64)]) -> Vec<(i64, String, String)> {
        let mut out = vec![];
        for (who, ms) in l {
            let v: Vec<bool> = (0..s.people.len()).map(|i| who.contains(&i)).collect();
            for _ in 0..ms / 100 {
                if let Some(c) = d.step(*now, s, &v, Pace::of("normal")) {
                    out.push((*now, c.cam, c.why));
                }
                *now += 100;
            }
        }
        out
    }

    #[test]
    fn it_follows_who_speaks() {
        let (mut d, s, mut t) = (Director::default(), set(), 0);
        let l = play(&mut d, &s, &mut t, &[(&[0], 6000), (&[1], 8000), (&[2], 5000), (&[0], 4000)]);
        let l: Vec<(&str, &str)> = l.iter().map(|x| (x.1.as_str(), x.2.as_str())).collect();
        assert_eq!(
            l,
            [
                ("1", "Premier plan"),
                ("2", "Claire prend la parole"),
                ("3", "Karim répond"),
                ("4", "Sofia prend la parole"),
                ("2", "Claire relance")
            ]
        );
    }

    #[test]
    fn a_short_word_does_not_cut() {
        let (mut d, s, mut t) = (Director::default(), set(), 0);
        play(&mut d, &s, &mut t, &[(&[0], 6000)]);
        // « Oui », pendant qu'elle parle.
        assert!(play(&mut d, &s, &mut t, &[(&[0, 1], 500), (&[0], 3000)]).is_empty());
        assert_eq!(d.next(0, &s).unwrap().why, "Plan large");
    }

    #[test]
    fn a_shot_never_blinks() {
        let (mut d, s, mut t) = (Director::default(), set(), 0);
        let turns: Vec<(&[usize], i64)> =
            (0..30).map(|i| (if i % 2 == 0 { &[0][..] } else { &[1][..] }, 900)).collect();
        let l = play(&mut d, &s, &mut t, &turns);
        assert!(l.windows(2).all(|w| w[1].0 - w[0].0 >= 2500), "{l:?}");
    }

    #[test]
    fn a_long_answer_gets_a_listening_shot_and_comes_back() {
        let (mut d, s, mut t) = (Director::default(), set(), 0);
        let l = play(&mut d, &s, &mut t, &[(&[0], 5000), (&[1], 40_000)]);
        let l: Vec<&str> = l.iter().map(|x| x.2.as_str()).collect();
        assert_eq!(&l[2..6], ["Karim répond", "Claire écoute", "Retour sur Karim", "Claire écoute"]);
    }

    #[test]
    fn together_or_quiet_it_goes_wide() {
        let (mut d, s, mut t) = (Director::default(), set(), 0);
        let l = play(&mut d, &s, &mut t, &[(&[0], 5000), (&[0, 1], 4000), (&[0], 5000), (&[], 5000)]);
        let l: Vec<(&str, &str)> = l.iter().skip(2).map(|x| (x.1.as_str(), x.2.as_str())).collect();
        assert_eq!(l[0], ("1", "Échange entre Claire et Karim"));
        assert_eq!(*l.last().unwrap(), ("1", "Plan large"));
    }

    #[test]
    fn a_camera_without_picture_is_left_at_once() {
        let (mut d, mut s, mut t) = (Director::default(), set(), 0);
        play(&mut d, &s, &mut t, &[(&[1], 5000)]);
        s.shots[2].ok = false;
        let l = play(&mut d, &s, &mut t, &[(&[1], 5000)]);
        assert_eq!((l.len(), l[0].1.as_str(), l[0].2.as_str()), (1, "1", "Cam 3 n’a plus d’image"));
        s.shots.iter_mut().for_each(|x| x.ok = false);
        assert!(play(&mut d, &s, &mut t, &[(&[1], 1000)]).is_empty());
    }

    #[test]
    fn someone_without_a_camera_is_seen_wide() {
        let (mut d, mut s, mut t) = (Director::default(), set(), 0);
        s.shots.remove(3);
        play(&mut d, &s, &mut t, &[(&[0], 5000)]);
        let l = play(&mut d, &s, &mut t, &[(&[2], 5000)]);
        assert_eq!((l[0].1.as_str(), l[0].2.as_str()), ("1", "Sofia répond"));
    }

    #[test]
    fn a_rare_camera_waits_before_it_comes_back() {
        let mut s = set();
        s.shots[1].rare = true;
        let mut d = Director::default();
        d.take("2", 0);
        d.take("3", 5000);
        let has = |d: &Director, now| d.fresh(now, &s).shots.iter().find(|x| x.cam == "2").is_some_and(|x| x.ok);
        assert!(!has(&d, 6000) && has(&d, 5000 + RARE));
    }
}
