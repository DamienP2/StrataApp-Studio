//! Ce que dit la personne qui mène lance la suite : une vidéo ou un titre dont elle vient de dire le nom. Seulement
//! pendant un tournage que Studio réalise, et avec le modèle de parole du Core ; sinon, tout se lance d'une touche.
use std::{collections::HashSet, sync::Arc, time::Duration};

use crate::{dress, insert, now_ms, speech, App};

/// Une phrase, et le silence qui la finit (ms).
const PHRASE: i64 = 1200;
const REST: i64 = 550;
/// Ce qu'on relit de ce qui vient d'être dit.
const BACK: i64 = 12_000;

/// Les mots qui comptent, sans accent ni majuscule.
fn words(t: &str) -> Vec<String> {
    crate::hub::slug_long(t).split('-').filter(|w| w.len() >= 4).map(str::to_string).collect()
}

/// Son nom vient d'être dit : tous ses mots s'il en a un ou deux, sinon les deux tiers. Un pluriel ne compte pas.
fn said(name: &str, text: &str) -> bool {
    let bare = |w: &String| w.trim_end_matches(['s', 'x']).to_string();
    let heard: HashSet<String> = words(text).iter().map(bare).collect();
    let l: Vec<String> = words(name).iter().map(bare).collect();
    let n = l.iter().filter(|w| heard.contains(*w)).count();
    !l.is_empty() && n >= if l.len() < 3 { l.len() } else { (l.len() * 2).div_ceil(3) }
}

/// Il ouvre l'émission.
fn opens(name: &str) -> bool {
    let w = words(name);
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.as_str()));
    has(&["generique", "intro", "introduction", "ouverture", "opening"]) && !name.to_lowercase().contains("fin")
}

pub fn run(app: &Arc<App>) {
    let (mut roll, mut done) = (String::new(), HashSet::<String>::new());
    // Depuis quand elle parle, et la dernière fois qu'on l'a entendue.
    let (mut from, mut last) = (0i64, 0i64);
    while !app.gone() {
        std::thread::sleep(Duration::from_millis(120));
        if let Some(e) = app.insert.leaves() {
            crate::player::stopped(app, &e);
        }
        let now = app.roll.lock().unwrap().as_ref().map(|r| (r.id.clone(), r.zero));
        let Some((id, zero)) = now else {
            if !roll.is_empty() {
                roll.clear();
                dress::clear(app);
            }
            continue;
        };
        let c = app.config();
        let Some(s) = c.current() else { continue };
        let ours = !s.manual && app.led().is_none() && !app.out.holds();
        let launch = |id: &str, name: &str| {
            if let Err(e) = insert::play(app, id, false) {
                app.tell(&format!("{name} : {e}"));
            }
        };
        if roll != id {
            roll = id;
            (from, last) = (0, 0);
            done.clear();
            if let Some(j) = s.jingles.iter().find(|j| ours && j.auto && opens(&j.name)) {
                std::thread::sleep(Duration::from_millis((zero - now_ms()).clamp(0, 3000) as u64));
                done.insert(j.id.clone());
                launch(&j.id, &j.name);
            }
            continue;
        }
        let Some(host) = s.people.iter().find(|p| p.host) else { continue };
        let t = now_ms();
        if app.air.lock().unwrap().voices.contains(&host.id) {
            if from == 0 {
                from = t;
            }
            last = t;
            continue;
        }
        if from == 0 || t - last < REST {
            continue;
        }
        let (a, b) = (std::mem::take(&mut from), last);
        let clips: Vec<_> = s.jingles.iter().filter(|j| j.auto && !done.contains(&j.id)).collect();
        let titles: Vec<_> = s
            .dress
            .titles
            .iter()
            .filter(|t| s.dress.on && !s.dress.hand && !s.dress.title.is_empty() && !done.contains(*t))
            .collect();
        if !ours || b - a < PHRASE || (clips.is_empty() && titles.is_empty()) || !app.speech.ready() {
            continue;
        }
        let pcm = app
            .ears
            .lock()
            .unwrap()
            .get(&(host.mic.clone(), host.channel))
            .and_then(|e| e.cut(a.max(b - BACK) - 500, b + 300));
        speech::gentle();
        let Some(text) = pcm.and_then(|p| app.speech.write(&app.core, &p)) else { continue };
        if let Some(j) = clips.iter().find(|j| said(&j.name, &text)) {
            tracing::info!("« {} » is launched by what was said", j.name);
            done.insert(j.id.clone());
            launch(&j.id, &j.name);
        } else if let Some(t) = titles.iter().find(|t| said(t, &text)) {
            done.insert(t.to_string());
            dress::title(app, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_was_said() {
        let t = "Et tout de suite, le reportage de nos équipes au Salon de l’agriculture.";
        assert!(said("Reportage Salon agriculture", t) && said("Reportages", t));
        assert!(!said("Reportage Assemblée", t) && !said("Le duplex de Rome", t) && !said("", t));
        // Deux mots sur trois.
        assert!(said("Reportage salon Paris agricultures", t) && !said("Reportage Marseille canicule", t));
    }

    #[test]
    fn what_opens_the_show() {
        assert!(opens("Générique") && opens("Intro 2026") && !opens("Générique de fin") && !opens("Reportage"));
    }
}
