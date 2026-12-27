//! Les micros : qui parle en ce moment, et leur mélange pour le son de l'émission.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use strata_mxl::{AudioReader, Mxl};

use crate::feeds::flow_uuid;

/// Un bloc d'écoute : 20 ms.
pub const BLOCK: usize = 960;

/// Le son d'une source, ses flux ouverts et rouverts tout seuls.
pub struct Ear {
    flows: Vec<String>,
    readers: Vec<Option<AudioReader>>,
    tried: Option<Instant>,
    missed: u32,
}

impl Ear {
    pub fn new(flows: &[String]) -> Ear {
        Ear { flows: flows.to_vec(), readers: flows.iter().map(|_| None).collect(), tried: None, missed: 0 }
    }

    /// Ses canaux à partir de `start` ; aucun : rien n'est écrit là.
    pub fn read(&mut self, mxl: &Mxl, start: u64, len: usize) -> Vec<Vec<f32>> {
        if self.readers.iter().any(Option::is_none)
            && self.tried.is_none_or(|t| t.elapsed() > Duration::from_millis(700))
        {
            self.tried = Some(Instant::now());
            for (r, name) in self.readers.iter_mut().zip(&self.flows).filter(|(r, _)| r.is_none()) {
                *r = flow_uuid(name).filter(|id| mxl.is_active(*id)).and_then(|id| mxl.audio_reader(id).ok());
            }
        }
        let mut all = Vec::new();
        let mut one = Vec::new();
        for r in self.readers.iter().flatten() {
            if r.read_at(start, len, &mut one) {
                for c in 0..r.channels {
                    all.push(one.iter().skip(c).step_by(r.channels).copied().collect());
                }
            }
        }
        self.missed = if all.is_empty() { self.missed + 1 } else { 0 };
        if self.missed > 50 {
            // L'écrivain est parti, ou a recréé son flux : rouvert.
            self.missed = 0;
            self.readers.iter_mut().for_each(|r| *r = None);
        }
        all
    }
}

/// Un micro : un canal, ou la moyenne des deux premiers.
pub fn mono(all: &[Vec<f32>], channel: u8) -> Option<Vec<f32>> {
    match (channel, all) {
        (0, [a, b, ..]) => Some(a.iter().zip(b).map(|(a, b)| (a + b) / 2.0).collect()),
        (0, [a]) => Some(a.clone()),
        (0, []) => None,
        (n, l) => l.get(n as usize - 1).cloned(),
    }
}

/// Le niveau efficace d'un bloc (dBFS).
pub fn rms(b: &[f32]) -> f32 {
    let p = b.iter().map(|v| v * v).sum::<f32>() / b.len().max(1) as f32;
    if p > 1e-12 {
        10.0 * p.log10()
    } else {
        -120.0
    }
}

/// Un micro écouté : son bruit de fond, et s'il parle.
#[derive(Clone, Debug)]
struct Mic {
    floor: f32,
    env: f32,
    /// Les huit derniers blocs, un bit chacun.
    recent: u8,
    /// Des blocs de silence d'affilée.
    quiet: u32,
    on: bool,
}

impl Default for Mic {
    fn default() -> Mic {
        Mic { floor: -60.0, env: -120.0, recent: 0, quiet: 0, on: false }
    }
}

/// Une voix baisse moins que ça sous la plus forte ; en dessous, c'est la voix d'un autre dans ce micro.
const BLEED: f32 = 9.0;
/// Au-dessus du bruit de fond.
const ABOVE: f32 = 10.0;
/// Jamais en dessous : personne ne parle si bas.
const LEAST: f32 = -52.0;

#[derive(Default)]
pub struct Voices(Vec<Mic>);

impl Voices {
    /// Un bloc de plus par micro (None : pas de son). Rend ceux qui parlent.
    pub fn push(&mut self, levels: &[Option<f32>]) -> Vec<bool> {
        self.0.resize(levels.len(), Mic::default());
        for (m, l) in self.0.iter_mut().zip(levels) {
            let x = l.unwrap_or(-120.0);
            // Monte aussitôt, redescend de 50 dB par seconde.
            m.env = x.max(m.env - 1.0);
            if l.is_some() {
                // Le bruit de fond : vite vers le bas, très lentement vers le haut.
                m.floor += (x - m.floor) * if x < m.floor { 0.1 } else { 0.0015 };
                m.floor = m.floor.clamp(-90.0, -45.0);
            }
        }
        let top = self.0.iter().map(|m| m.env).fold(-120.0, f32::max);
        for (m, l) in self.0.iter_mut().zip(levels) {
            let x = l.unwrap_or(-120.0);
            let open = x > (m.floor + ABOVE).max(LEAST) && x > top - BLEED;
            m.recent = m.recent << 1 | open as u8;
            m.quiet = if open { 0 } else { m.quiet + 1 };
            m.on = if m.on { m.quiet < 24 } else { m.recent.count_ones() >= 5 };
        }
        self.0.iter().map(|m| m.on).collect()
    }
}

/// Le mélange des micros : ceux qui se taisent sont baissés, sans être coupés.
#[derive(Default)]
pub struct Mix {
    gains: HashMap<String, f32>,
    /// Le limiteur.
    hold: f32,
}

/// Un micro qui se tait : −14 dB.
const LOW: f32 = 0.2;

impl Mix {
    /// Ajoute un micro au bloc (stéréo entrelacée).
    pub fn add(&mut self, id: &str, pcm: &[f32], on: bool, out: &mut [f32]) {
        let g = self.gains.entry(id.into()).or_insert(LOW);
        let to = if on { 1.0 } else { LOW };
        // 10 ms pour s'ouvrir, 250 ms pour se refermer.
        let k = 1.0 - (-1.0 / (48.0 * if on { 10.0 } else { 250.0f32 })).exp();
        for (o, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(pcm) {
            *g += (to - *g) * k;
            o[0] += v * *g;
            o[1] += v * *g;
        }
    }

    /// Jamais au-dessus de −1 dBFS.
    pub fn limit(&mut self, out: &mut [f32]) {
        const TOP: f32 = 0.89;
        if self.hold == 0.0 {
            self.hold = 1.0;
        }
        for o in out.as_chunks_mut::<2>().0 {
            let p = o[0].abs().max(o[1].abs()) * self.hold;
            if p > TOP {
                self.hold *= TOP / p;
            } else {
                self.hold = (self.hold + 1.0 / 14_400.0).min(1.0);
            }
            o[0] *= self.hold;
            o[1] *= self.hold;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(v: &mut Voices, l: &[f32], ms: usize) -> Vec<bool> {
        let l: Vec<_> = l.iter().map(|x| Some(*x)).collect();
        (0..ms / 20).map(|_| v.push(&l)).last().unwrap()
    }

    #[test]
    fn only_the_one_who_speaks() {
        let mut v = Voices::default();
        assert_eq!(run(&mut v, &[-62.0, -60.0], 2000), [false, false]);
        // Le micro du voisin l'entend aussi, plus bas.
        assert_eq!(run(&mut v, &[-22.0, -34.0], 300), [true, false]);
        // Entre deux mots.
        assert_eq!(run(&mut v, &[-60.0, -60.0], 200), [true, false]);
        assert_eq!(run(&mut v, &[-60.0, -60.0], 600), [false, false]);
        // Les deux.
        assert_eq!(run(&mut v, &[-22.0, -25.0], 300), [true, true]);
    }

    #[test]
    fn a_click_is_not_a_voice() {
        let mut v = Voices::default();
        run(&mut v, &[-60.0], 1000);
        assert_eq!(run(&mut v, &[-10.0], 60), [false]);
        assert_eq!(v.push(&[None]), [false]);
    }

    #[test]
    fn a_noisy_place_is_learned() {
        let mut v = Voices::default();
        run(&mut v, &[-47.0], 60_000);
        assert_eq!(run(&mut v, &[-45.0], 2000), [false]);
        assert_eq!(run(&mut v, &[-28.0], 300), [true]);
    }

    #[test]
    fn the_mix_is_opened_and_limited() {
        let mut m = Mix::default();
        let (loud, mut o) = (vec![0.8f32; 4800], vec![0.0f32; 9600]);
        m.add("a", &loud, true, &mut o);
        m.add("b", &loud, true, &mut o);
        assert!(o[9599] > 1.5);
        m.limit(&mut o);
        assert!(o.iter().all(|v| *v <= 0.9));
        let mut o = vec![0.0f32; 96_000];
        m.add("a", &vec![0.8; 48_000], false, &mut o);
        assert!((o[95_999] - 0.8 * LOW).abs() < 0.02);
    }

    #[test]
    fn a_channel_or_all() {
        let l = vec![vec![1.0], vec![0.0], vec![0.5]];
        assert_eq!(
            (mono(&l, 0), mono(&l, 3), mono(&l, 4), mono(&[], 0)),
            (Some(vec![0.5]), Some(vec![0.5]), None, None)
        );
    }
}
