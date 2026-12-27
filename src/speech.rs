//! Écrire la question à reprendre : le modèle de parole choisi dans le Core (besoin `studio.speech`), sur ce serveur,
//! sans rien envoyer ailleurs. Chargé au lancement d'un tournage, rendu un peu après sa fin. Sans modèle, Studio dit
//! seulement de reprendre à la dernière question.
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use ort::{
    session::{Session, SessionInputValue},
    value::Tensor,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{core::Core, hub::Hub};

pub const NEED: &str = "studio.speech";
/// La cadence que lit le modèle.
pub const RATE: usize = 16_000;
/// Il lit toujours trente secondes.
const LONG: usize = 30 * RATE;
const MELS: usize = 80;
const FRAMES: usize = 3000;
const FFT: usize = 400;
const HOP: usize = 160;
/// Gardé en mémoire après la fin du tournage.
const KEEP: Duration = Duration::from_secs(180);

const START: i64 = 50258;
const FRENCH: i64 = 50265;
const WRITE: i64 = 50359;
const NO_TIMES: i64 = 50363;
const END: i64 = 50257;
/// Une question ne demande pas plus de mots.
const MOST: usize = 160;

/// Le modèle choisi, tel que le Core le donne.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub model: String,
    pub ready: bool,
    pub why: Option<String>,
    pub files: BTreeMap<String, String>,
    pub gpu: Option<Gpu>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Gpu {
    pub pci: String,
    pub index: Option<i32>,
}

#[derive(Default)]
pub struct Speech {
    choice: Mutex<Option<Choice>>,
    model: Mutex<Option<(Choice, Whisper)>>,
}

impl Speech {
    pub fn set(&self, v: &Value) {
        let c = serde_json::from_value::<Choice>(v.clone()).ok().filter(|c| !c.model.is_empty());
        *self.choice.lock().unwrap() = c;
    }

    /// Il y a de quoi écrire la question.
    pub fn ready(&self) -> bool {
        self.choice.lock().unwrap().as_ref().is_some_and(|c| c.ready)
    }

    /// Le modèle chargé, ou pourquoi il ne l'est pas.
    fn load(&self, core: &Core) -> Result<std::sync::MutexGuard<'_, Option<(Choice, Whisper)>>, String> {
        let c = self.choice.lock().unwrap().clone().ok_or("no model")?;
        if !c.ready {
            return Err(c.why.unwrap_or_else(|| "the model is not ready".into()));
        }
        let mut m = self.model.lock().unwrap();
        if m.as_ref().is_none_or(|(had, _)| *had != c) {
            *m = None;
            let t = Instant::now();
            let w = Whisper::open(&c)?;
            tracing::info!("speech: {} loaded in {:.1} s ({})", c.model, t.elapsed().as_secs_f32(), w.on);
            let gpu = c.gpu.as_ref().map(|g| g.pci.clone());
            let _ = core.post("/api/ai/loaded", &json!({ "need": NEED, "model": c.model, "gpu": gpu }));
            *m = Some((c, w));
        }
        Ok(m)
    }

    /// Ce qui est dit (16 kHz) ; None : pas compris.
    pub fn write(&self, core: &Core, pcm: &[f32]) -> Option<String> {
        let mut m = self.load(core).inspect_err(|e| tracing::debug!("speech: {e}")).ok()?;
        let (_, w) = m.as_mut()?;
        let t = Instant::now();
        match w.write(pcm) {
            Ok(s) => {
                tracing::info!(
                    "speech: {:.1} s heard, read in {:.1} s",
                    pcm.len() as f32 / 16e3,
                    t.elapsed().as_secs_f32()
                );
                s
            }
            Err(e) => {
                tracing::warn!("WARN speech: {e}");
                None
            }
        }
    }
}

/// Le fil : le modèle est là pendant un tournage, et rendu trois minutes après.
pub fn run(hub: &std::sync::Arc<Hub>) {
    let app = &hub.shared;
    gentle();
    let mut seen: Option<Instant> = None;
    let mut told = String::new();
    loop {
        if hub.apps().iter().any(|a| a.rolling() || a.guide.lock().unwrap().count.is_some()) {
            seen = Some(Instant::now());
            if app.speech.ready() {
                if let Err(e) = app.speech.load(&app.core).map(|_| ()) {
                    if e != told {
                        tracing::warn!("WARN speech: {e}");
                        told = e;
                    }
                }
            }
        } else if seen.is_some_and(|t| t.elapsed() > KEEP) {
            seen = None;
            if app.speech.model.lock().unwrap().take().is_some() {
                let _ = app.core.post("/api/ai/loaded", &json!({ "need": NEED, "model": null }));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Le fil appelant, et ceux qu'il ouvre, passent après l'image et les enregistrements.
pub fn gentle() {
    // SAFETY: a system call on the calling thread only.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, 10);
    }
}

/// Essaie un modèle, à part (le bouton « Tester » du Core) : combien de fois plus vite que la parole.
pub fn test(v: &Value) -> Value {
    let run = || -> Result<f64, String> {
        let c: Choice = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        if !c.ready {
            return Err(c.why.unwrap_or_else(|| "the model is not ready".into()));
        }
        let mut w = Whisper::open(&c)?;
        let tone: Vec<f32> = (0..10 * RATE).map(|i| (i as f32 * 0.09).sin() * 0.1).collect();
        let t = Instant::now();
        w.write(&tone)?;
        Ok(10.0 / t.elapsed().as_secs_f64().max(0.001))
    };
    match run() {
        Ok(s) => json!({ "speed": (s * 10.0).round() / 10.0 }),
        Err(e) => json!({ "error": e }),
    }
}

/// ONNX Runtime, celui qu'installe le Core, chargé une fois.
fn runtime() -> Result<(), String> {
    static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            let path = ["STRATA_ONNXRUNTIME", "ORT_DYLIB_PATH"]
                .iter()
                .find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty()))
                .ok_or("ONNX Runtime is not installed")?;
            // ort attend sans fin une bibliothèque qui ne se charge pas : essayée d'abord.
            // SAFETY: loading the library the Core installed runs its initialisers.
            unsafe { libloading::Library::new(&path) }.map_err(|e| format!("ONNX Runtime: {e}"))?;
            let ok = std::panic::catch_unwind(|| ort::init_from(Path::new(&path)).map(|b| b.commit()));
            match ok {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(format!("ONNX Runtime: {e}")),
                Err(_) => Err("ONNX Runtime cannot be used".into()),
            }
        })
        .clone()
}

fn session(file: &str, gpu: Option<i32>) -> Result<Session, String> {
    let b = Session::builder().map_err(|e| e.to_string())?;
    let mut b = match gpu {
        Some(i) => {
            let cuda = ort::ep::CUDA::default().with_device_id(i).build().error_on_failure();
            b.with_execution_providers([cuda]).map_err(|e| e.to_string())?
        }
        None => {
            let n = std::thread::available_parallelism().map_or(2, |n| n.get());
            b.with_intra_threads((n / 2).clamp(1, 6)).map_err(|e| e.to_string())?
        }
    };
    b.commit_from_file(file).map_err(|e| e.to_string())
}

struct Whisper {
    encoder: Session,
    decoder: Session,
    /// Les noms de la mémoire du décodeur, et ses dimensions (têtes, taille).
    past: Vec<String>,
    heads: (usize, usize),
    words: HashMap<i64, Vec<u8>>,
    never: Vec<i64>,
    ear: Ear,
    on: &'static str,
}

/// Une mémoire du décodeur : sa forme, ses valeurs.
type Cache = (Vec<usize>, Vec<f32>);

impl Whisper {
    fn open(c: &Choice) -> Result<Whisper, String> {
        runtime()?;
        let file = |n: &str| c.files.get(n).cloned().ok_or_else(|| format!("{n} is missing"));
        let read = |n: &str| -> Result<Value, String> {
            let b = std::fs::read(file(n)?).map_err(|e| format!("{n}: {e}"))?;
            serde_json::from_slice(&b).map_err(|e| format!("{n}: {e}"))
        };
        let (enc, dec) = (file("encoder_model.onnx")?, file("decoder_model_merged.onnx")?);
        let both = |g| Ok::<_, String>((session(&enc, g)?, session(&dec, g)?));
        // La carte ne veut pas : le processeur, plus lent.
        let gpu = c.gpu.as_ref().and_then(|g| g.index);
        let (on, (encoder, decoder)) = match gpu.map(|i| both(Some(i))) {
            Some(Ok(s)) => ("CUDA", s),
            Some(Err(e)) => {
                tracing::warn!("WARN speech: {e}");
                ("processor", both(None)?)
            }
            None => ("processor", both(None)?),
        };
        let conf = read("config.json")?;
        let n = |k: &str| conf[k].as_u64().map(|v| v as usize).ok_or_else(|| format!("config.json: {k}"));
        let heads = n("decoder_attention_heads")?;
        let past = decoder.inputs().iter().map(|i| i.name().to_string()).filter(|n| n.starts_with("past_")).collect();
        let gen = read("generation_config.json").unwrap_or_default();
        let never = gen["suppress_tokens"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let words = words(&read("tokenizer.json")?);
        if words.is_empty() {
            return Err("tokenizer.json is not readable".into());
        }
        let ear = Ear::new();
        Ok(Whisper { encoder, decoder, past, heads: (heads, n("d_model")? / heads.max(1)), words, never, ear, on })
    }

    fn write(&mut self, pcm: &[f32]) -> Result<Option<String>, String> {
        let e = |e: ort::Error| e.to_string();
        let mel = self.ear.mel(pcm);
        let x = Tensor::from_array(([1usize, MELS, FRAMES], mel)).map_err(e)?;
        let heard = {
            let out = self.encoder.run(ort::inputs![x]).map_err(e)?;
            let (s, d) = out[0].try_extract_tensor::<f32>().map_err(e)?;
            Tensor::from_array((s.iter().map(|v| *v as usize).collect::<Vec<_>>(), d.to_vec())).map_err(e)?
        };
        let mut cache: HashMap<String, Cache> = HashMap::new();
        let (mut next, mut said, mut sure) = (vec![START, FRENCH, WRITE, NO_TIMES], Vec::<i64>::new(), 0f32);
        while said.len() < MOST {
            let first = cache.is_empty();
            let mut l: Vec<(String, SessionInputValue)> = vec![
                ("input_ids".into(), Tensor::from_array(([1, next.len()], next.clone())).map_err(e)?.into()),
                ("encoder_hidden_states".into(), (&heard).into()),
                ("use_cache_branch".into(), Tensor::from_array(([1usize], vec![!first])).map_err(e)?.into()),
            ];
            for k in &self.past {
                let (h, w) = self.heads;
                let t = match cache.get(k) {
                    Some((s, d)) => Tensor::from_array((s.clone(), d.clone())),
                    None => Tensor::<f32>::new(&ort::memory::Allocator::default(), [1, h, 0, w]),
                };
                l.push((k.clone(), t.map_err(e)?.into()));
            }
            let out = self.decoder.run(l).map_err(e)?;
            let (s, d) = out["logits"].try_extract_tensor::<f32>().map_err(e)?;
            let many = *s.last().unwrap_or(&0) as usize;
            let last = &d[d.len() - many..];
            let allowed = |i: i64| {
                // Des mots, ou la fin ; jamais un blanc d'abord.
                i <= END && !self.never.contains(&i) && !(said.is_empty() && (i == 220 || i == END))
            };
            let best =
                (0..many as i64).filter(|i| allowed(*i)).max_by(|a, b| last[*a as usize].total_cmp(&last[*b as usize]));
            let best = best.ok_or("no word")?;
            // À quel point il en est sûr.
            let top = last.iter().copied().fold(f32::MIN, f32::max);
            sure += last[best as usize] - top - last.iter().map(|v| (v - top).exp()).sum::<f32>().ln();
            for k in &self.past {
                // Ce qu'il tient du son ne change plus : la branche rapide ne le redonne pas.
                if !first && k.contains(".encoder.") {
                    continue;
                }
                let (s, d) = out[k.replacen("past_key_values", "present", 1)].try_extract_tensor::<f32>().map_err(e)?;
                cache.insert(k.clone(), (s.iter().map(|v| *v as usize).collect(), d.to_vec()));
            }
            if best == END {
                break;
            }
            said.push(best);
            next = vec![best];
        }
        let sure = sure / (said.len() + 1) as f32;
        let bytes: Vec<u8> = said.iter().filter_map(|t| self.words.get(t)).flatten().copied().collect();
        let text = String::from_utf8_lossy(&bytes).trim().to_string();
        tracing::debug!("speech: {sure:.2} « {text} »");
        // Pas sûr de lui, ou il radote : rien plutôt que n'importe quoi.
        let ok = sure > -0.9 && said.len() < MOST && text.split_whitespace().count() > 1 && !stutters(&text);
        Ok(ok.then_some(text))
    }
}

fn stutters(t: &str) -> bool {
    let l: Vec<&str> = t.split_whitespace().collect();
    (1..=4).any(|n| l.windows(n * 4).any(|w| (n..n * 4).all(|i| w[i] == w[i - n])))
}

/// Les mots du modèle, en octets (l'écriture de GPT-2).
fn words(t: &Value) -> HashMap<i64, Vec<u8>> {
    let mut back: HashMap<char, u8> = HashMap::new();
    let mut n = 0;
    for b in 0..=255u8 {
        let plain = matches!(b, 33..=126 | 161..=172 | 174..=255);
        let c = if plain { b as char } else { char::from_u32(256 + n).unwrap_or('?') };
        n += !plain as u32;
        back.insert(c, b);
    }
    let l = t["model"]["vocab"].as_object().into_iter().flatten();
    l.filter_map(|(w, i)| Some((i.as_i64()?, w.chars().filter_map(|c| back.get(&c).copied()).collect()))).collect()
}

/// Ce que le modèle entend : l'énergie de 80 bandes, cent fois par seconde.
struct Ear {
    window: Vec<f32>,
    /// Pour chaque fréquence, son cosinus et son sinus.
    waves: Vec<(f32, f32)>,
    bands: Vec<Vec<(usize, f32)>>,
}

impl Ear {
    fn new() -> Ear {
        let turn = std::f32::consts::TAU / FFT as f32;
        let window = (0..FFT).map(|i| 0.5 - 0.5 * (turn * i as f32).cos()).collect();
        let waves = (0..FFT).map(|i| ((turn * i as f32).cos(), (turn * i as f32).sin())).collect();
        // L'échelle de Slaney : droite jusqu'à 1 kHz, puis logarithmique.
        let step = 6.4f32.ln() / 27.0;
        let to_mel = |f: f32| if f < 1000.0 { f * 3.0 / 200.0 } else { 15.0 + (f / 1000.0).ln() / step };
        let to_hz = |m: f32| if m < 15.0 { m * 200.0 / 3.0 } else { 1000.0 * ((m - 15.0) * step).exp() };
        let top = to_mel(RATE as f32 / 2.0);
        let at: Vec<f32> = (0..MELS + 2).map(|i| to_hz(top * i as f32 / (MELS + 1) as f32)).collect();
        let bands = (0..MELS)
            .map(|b| {
                let (l, c, r) = (at[b], at[b + 1], at[b + 2]);
                let one = |k: usize| {
                    let f = k as f32 * RATE as f32 / FFT as f32;
                    let v = ((f - l) / (c - l)).min((r - f) / (r - c)).max(0.0) * 2.0 / (r - l);
                    (v > 0.0).then_some((k, v))
                };
                (0..=FFT / 2).filter_map(one).collect()
            })
            .collect();
        Ear { window, waves, bands }
    }

    fn mel(&self, pcm: &[f32]) -> Vec<f32> {
        let pcm = &pcm[pcm.len().saturating_sub(LONG)..];
        let mut out = vec![1e-10f32.log10(); MELS * FRAMES];
        // Le son commence au milieu de la première fenêtre, replié avant.
        let at = |i: isize| pcm.get(i.unsigned_abs()).copied().unwrap_or(0.0);
        let mut x = [0f32; FFT];
        for t in 0..FRAMES.min(pcm.len() / HOP + 2) {
            for (i, v) in x.iter_mut().enumerate() {
                *v = at((t * HOP + i) as isize - FFT as isize / 2) * self.window[i];
            }
            let power: Vec<f32> = (0..=FFT / 2)
                .map(|k| {
                    let (mut re, mut im, mut p) = (0f32, 0f32, 0usize);
                    for v in x {
                        let (c, s) = self.waves[p];
                        re += v * c;
                        im += v * s;
                        p += k;
                        if p >= FFT {
                            p -= FFT;
                        }
                    }
                    re * re + im * im
                })
                .collect();
            for (b, l) in self.bands.iter().enumerate() {
                out[b * FRAMES + t] = l.iter().map(|(k, w)| power[*k] * w).sum::<f32>().max(1e-10).log10();
            }
        }
        let top = out.iter().copied().fold(f32::MIN, f32::max);
        out.iter_mut().for_each(|v| *v = (v.max(top - 8.0) + 4.0) / 4.0);
        out
    }
}

/// De quoi relire une question : les derniers mots, une ou deux phrases, pas tout un discours.
pub fn short(t: &str) -> String {
    const FIT: usize = 140;
    let mut l: Vec<&str> = t.split_inclusive(['.', '?', '!', '…']).map(str::trim).filter(|s| !s.is_empty()).collect();
    // Après la question, un mot en l'air (« Karim. ») ne compte pas.
    if let Some(q) = l.iter().rposition(|s| s.ends_with('?')) {
        l.truncate(q + 1);
    }
    let mut out = String::new();
    while let Some(s) = l.pop() {
        let long = out.chars().count() + s.chars().count() + 1;
        if !out.is_empty() && long > FIT {
            break;
        }
        out = if out.is_empty() { s.into() } else { format!("{s} {out}") };
    }
    let n = out.chars().count();
    if n > FIT + 40 {
        let cut: String = out.chars().skip(n - FIT).collect();
        out = format!("… {}", cut.split_once(' ').map_or(cut.as_str(), |x| x.1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_kept_short() {
        assert_eq!(
            short("Bonjour à tous. Karim, cette loi change-t-elle quelque chose ? Karim."),
            "Bonjour à tous. Karim, cette loi change-t-elle quelque chose ?"
        );
        let long = format!("{} Et vous ?", "Une phrase qui dure assez longtemps pour ne pas tenir. ".repeat(5));
        assert!(short(&long).ends_with("Et vous ?") && short(&long).chars().count() <= 141);
        assert!(short(&"mot ".repeat(100)).starts_with("… mot"));
        assert_eq!(short(""), "");
    }

    #[test]
    fn a_model_that_stutters_is_not_believed() {
        assert!(stutters("oui oui oui oui") && stutters("a b a b a b a b c"));
        assert!(!stutters("est-ce que cette loi change vraiment quelque chose"));
    }

    #[test]
    fn the_words_are_bytes() {
        let t = json!({ "model": { "vocab": { "Ġété": 0, "Ã©": 7 } } });
        assert_eq!(words(&t)[&7], "é".as_bytes());
        assert_eq!(words(&t)[&0][0], b' ');
    }

    #[test]
    fn a_tone_is_in_its_band() {
        let ear = Ear::new();
        let tone: Vec<f32> =
            (0..RATE).map(|i| (i as f32 * 1000.0 * std::f32::consts::TAU / RATE as f32).sin()).collect();
        let m = ear.mel(&tone);
        let at = |b: usize| m[b * FRAMES + 50];
        let best = (0..MELS).max_by(|a, b| at(*a).total_cmp(&at(*b))).unwrap();
        assert!((25..=29).contains(&best), "{best}");
        assert_eq!(m.len(), MELS * FRAMES);
    }

    /// Avec le vrai modèle : `STUDIO_SPEECH=<dossier> STUDIO_WAV=<16 kHz mono f32> cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_real_model() {
        let d = std::env::var("STUDIO_SPEECH").unwrap();
        let files = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|f| (f.file_name().into_string().unwrap(), f.path().display().to_string()));
        let mut w = Whisper::open(&Choice { files: files.collect(), ..Choice::default() }).unwrap();
        for f in std::env::var("STUDIO_WAV").unwrap().split(',') {
            let b = std::fs::read(f).unwrap();
            let pcm: Vec<f32> = b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            let t = Instant::now();
            println!("{f}: {:?} en {:?}", w.write(&pcm).unwrap(), t.elapsed());
        }
    }
}
