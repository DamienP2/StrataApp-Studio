//! Un HyperDeck (TCP 9993, le protocole publié par Blackmagic) : lancer, arrêter, dire la place qui reste.
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{at, ftp::Ftp, Desk, Order};
use crate::{hub::Recorder, App};

const PORT: u16 = 9993;
const FILES: u16 = 21;
const ASK: Duration = Duration::from_secs(2);
const LOST: Duration = Duration::from_secs(8);

/// Une réponse : son code, sa première ligne, ses valeurs.
struct Said {
    code: u16,
    text: String,
    values: HashMap<String, String>,
}

/// La prochaine réponse entière, retirée du tampon.
fn said(b: &mut Vec<u8>) -> Option<Said> {
    let line = b.windows(2).position(|w| w == b"\r\n")?;
    let first = String::from_utf8_lossy(&b[..line]).to_string();
    // `:` à la fin : des lignes suivent, jusqu'à une vide.
    let end = if first.ends_with(':') { b.windows(4).position(|w| w == b"\r\n\r\n")? + 4 } else { line + 2 };
    let all = String::from_utf8_lossy(&b[..end]).to_string();
    b.drain(..end);
    let (code, text) = first.split_once(' ').unwrap_or((&first, ""));
    let values = all.lines().skip(1).filter_map(|l| l.split_once(": "));
    Some(Said {
        code: code.parse().unwrap_or(0),
        text: text.trim_end_matches(':').into(),
        values: values.map(|(k, v)| (k.trim().to_lowercase(), v.trim().into())).collect(),
    })
}

/// Ce que veut dire un refus.
fn refusal(code: u16, text: &str) -> Option<String> {
    Some(match code {
        104 => "Le disque est plein".into(),
        105 => "Pas de disque".into(),
        106 => "Le disque a une erreur".into(),
        110 => "Pas d’image à l’entrée".into(),
        111 => "Commande à distance refusée".into(),
        122 => "Compte demandé".into(),
        120 => "Déjà commandé par un autre".into(),
        101..=199 => format!("Refusé : {text}"),
        _ => return None,
    })
}

pub fn run(r: &Recorder, desk: &Desk, stay: &dyn Fn() -> bool) -> Result<(), String> {
    let to = at(&r.address, PORT)?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(3)).map_err(|_| "Ne répond pas".to_string())?;
    let _ = (s.set_nodelay(true), s.set_write_timeout(Some(Duration::from_secs(2))));
    let _ = s.set_read_timeout(Some(Duration::from_millis(30)));
    let gone = |_: std::io::Error| "La liaison est coupée".to_string();
    let (mut b, mut chunk) = (Vec::new(), [0u8; 8192]);
    let (mut asked, mut heard) = (Instant::now() - ASK, Instant::now());
    // Un compte n'est donné qu'une fois : le même mot de passe serait refusé de même.
    let mut tried = false;
    while stay() {
        match s.read(&mut chunk) {
            Ok(0) => return Err("La liaison est coupée".into()),
            Ok(n) => {
                b.extend(&chunk[..n]);
                heard = Instant::now();
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(gone(e)),
        }
        if heard.elapsed() > LOST {
            return Err("Ne répond plus".into());
        }
        while let Some(a) = said(&mut b) {
            let v = |k: &str| a.values.get(k).cloned().unwrap_or_default();
            match a.code {
                500 => {
                    desk.note(|s| (s.online, s.detail) = (true, v("model")));
                    s.write_all(b"remote: enable: true\r\nnotify: transport: true slot: true\r\n").map_err(gone)?;
                }
                122 if !tried && !r.user.is_empty() => {
                    tried = true;
                    let (u, p) = (r.user.replace(['\r', '\n'], ""), r.password.replace(['\r', '\n'], ""));
                    let m = format!("authenticate:\r\nusername: {u}\r\npassword: {p}\r\n\r\nremote: enable: true\r\n");
                    s.write_all(m.as_bytes()).map_err(gone)?;
                }
                122 => {
                    let why = if tried { "Mot de passe refusé" } else { "Compte demandé" };
                    desk.note(|s| (s.auth, s.error) = (true, why.into()));
                }
                120 => return Err(refusal(120, "").unwrap_or_default()),
                208 | 508 if !v("status").is_empty() => {
                    desk.note(|s| {
                        s.recording = Some(v("status") == "record");
                        if s.recording == Some(true) {
                            s.error = String::new();
                        }
                    });
                }
                202 | 502 if !v("status").is_empty() => {
                    let left = v("recording time").parse().ok().filter(|_| v("status") == "mounted");
                    desk.note(|s| {
                        s.left = left;
                        let none = "Pas de disque";
                        if left.is_none() && s.error.is_empty() {
                            s.error = none.into();
                        } else if left.is_some() && s.error == none {
                            s.error = String::new();
                        }
                    });
                }
                200 if tried => desk.note(|s| {
                    if s.auth {
                        (s.auth, s.error) = (false, String::new());
                    }
                }),
                // Pas de disque dans la fente choisie, commandes inconnues d'un vieux modèle : rien à en dire ici.
                100 | 103 => {}
                c => {
                    if let Some(why) = refusal(c, &a.text) {
                        desk.note(|s| s.error = why);
                    }
                }
            }
        }
        if !desk.online() {
            continue;
        }
        while let Some(o) = desk.next() {
            let m = match o {
                Order::Record { name, .. } => {
                    desk.note(|s| s.error = String::new());
                    format!("record: name: {}\r\n", super::plain(&name))
                }
                Order::Stop | Order::Halt => "stop\r\n".into(),
                // Le premier clip du disque, arrêté sur sa première image.
                Order::Cue => "preview: enable: false\r\ngoto: clip: start\r\n".into(),
                Order::Play { name, repeat } => {
                    desk.note(|s| s.error = String::new());
                    let name = name.replace(['\r', '\n'], "");
                    // Une liste d'un seul clip : le bon, quel que soit le reste du disque.
                    format!("preview: enable: false\r\nclips clear\r\nclips add: name: {name}\r\ngoto: clip id: 1\r\nplay: single clip: true loop: {repeat}\r\n")
                }
                _ => continue,
            };
            s.write_all(m.as_bytes()).map_err(gone)?;
            asked = Instant::now() - ASK + Duration::from_millis(150);
        }
        if asked.elapsed() >= ASK {
            asked = Instant::now();
            s.write_all(b"transport info\r\nslot info\r\n").map_err(gone)?;
        }
    }
    let _ = s.write_all(b"quit\r\n");
    Ok(())
}

/// Le fil d'un appareil (HyperDeck, vMix, voie d'Air), tant que ses réglages sont ceux-là.
fn keep(app: &Arc<App>, r: Recorder, desk: Arc<Desk>) {
    let stay = || !app.gone() && app.studio().decks().contains(&r);
    let mut told = String::new();
    while stay() {
        let done = match r.kind.as_str() {
            "air" => super::air::run(app, &r, &desk, &stay),
            "vmix" => super::vmix::run(&r.address, &desk, &stay),
            _ => run(&r, &desk, &stay),
        };
        let why = done.err().unwrap_or_default();
        if why != told && !why.is_empty() {
            tracing::warn!("WARN {} {}{}: {why}", r.name, r.address, r.channel);
        }
        desk.lost(&why);
        told = why;
        // Un appareil occupé ou absent n'est pas harcelé.
        let from = Instant::now();
        while stay() && from.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Un fil par HyperDeck réglé.
fn files(r: &Recorder) -> Result<Ftp, String> {
    // Le port de l'adresse est celui des commandes.
    let host = r.address.rsplit_once(':').map_or(r.address.as_str(), |a| a.0);
    let to = at(host, FILES)?;
    let (user, password) = if r.user.is_empty() { ("anonymous", "anonymous") } else { (&*r.user, &*r.password) };
    Ftp::open(to.ip(), to.port(), user, password)
}

/// Ses fichiers dont le nom commence ainsi, sur tous ses disques : le chemin et la taille.
pub fn clips(r: &Recorder, start: &str) -> Result<Vec<(String, u64)>, String> {
    let mut f = files(r)?;
    let mut l = vec![];
    let mut look = vec![(String::new(), 0)];
    while let Some((dir, deep)) = look.pop() {
        for i in f.list(&format!("{dir}/"))? {
            let path = format!("{dir}/{}", i.name);
            if i.dir && deep < 2 {
                look.push((path, deep + 1));
            } else if !i.dir && i.name.starts_with(start) {
                l.push((path, i.size));
            }
        }
    }
    l.sort();
    Ok(l)
}

/// Copie un de ses fichiers ici ; `step` voit passer les octets et peut arrêter.
pub fn bring(r: &Recorder, path: &str, to: &Path, step: &mut dyn FnMut(u64) -> bool) -> Result<u64, String> {
    let mut o = std::fs::File::create(to).map_err(|e| e.to_string())?;
    files(r)?.get(path, &mut o, step)
}

/// Pose un fichier sur son disque (le premier qui en a un).
pub fn put(r: &Recorder, from: &Path, name: &str) -> Result<(), String> {
    let mut f = files(r)?;
    let disks: Vec<String> = f.list("/")?.into_iter().filter(|i| i.dir).map(|i| i.name).collect();
    let mut why = "Pas de disque".to_string();
    // Certains modèles ont un dossier par disque, d'autres tout à la racine.
    for d in disks.iter().map(|d| format!("/{d}/{name}")).chain([format!("/{name}")]) {
        let mut file = std::fs::File::open(from).map_err(|e| e.to_string())?;
        match f.put(&d, &mut file) {
            Ok(_) => return Ok(()),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// Le même appareil, sous deux noms.
fn same(a: &Recorder, b: &Recorder) -> bool {
    (&a.kind, &a.address, &a.channel) == (&b.kind, &b.address, &b.channel)
}

pub fn follow(app: &Arc<App>) {
    let mut had: Vec<Recorder> = vec![];
    while !app.gone() {
        let mut want = app.studio().decks();
        want.retain(|r| !r.address.is_empty() || !r.channel.is_empty());
        if want != had {
            let mut l = app.recorders.lock().unwrap();
            // Celui qui tenait une liaison à deux s'en va : l'autre reprend la sienne.
            let shared = |r: &Recorder| had.iter().any(|x| x.id != r.id && same(x, r));
            l.retain(|id, _| want.iter().any(|r| r.id == *id && had.contains(r) && !shared(r)));
            let new: Vec<_> = want.iter().filter(|r| !l.contains_key(&r.id)).cloned().collect();
            for r in &new {
                let d = Arc::new(Desk::default());
                l.insert(r.id.clone(), d.clone());
                // Un appareil qui lit et enregistre n'a qu'une liaison : le premier la tient, l'autre s'en sert.
                if let Some(x) = want.iter().take_while(|x| x.id != r.id).find(|x| same(x, r)) {
                    if let Some(own) = l.get(&x.id).cloned() {
                        l.insert(r.id.clone(), own);
                        continue;
                    }
                }
                let (a, r) = (app.clone(), r.clone());
                std::thread::Builder::new()
                    .name("std-hyperdeck".into())
                    .spawn(move || keep(&a, r, d))
                    .expect("a thread");
            }
            had = want;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::{
            atomic::{AtomicBool, Ordering},
            Mutex,
        },
    };

    #[test]
    fn answers() {
        let mut b = b"500 connection info:\r\nprotocol version: 1.11\r\nmodel: HyperDeck Studio HD Plus\r\n\r\n200 ok\r\n104 disk full\r\n202 slot".to_vec();
        let a = said(&mut b).unwrap();
        assert_eq!((a.code, a.values["model"].as_str()), (500, "HyperDeck Studio HD Plus"));
        assert_eq!(said(&mut b).unwrap().code, 200);
        let a = said(&mut b).unwrap();
        assert_eq!(refusal(a.code, &a.text).unwrap(), "Le disque est plein");
        assert!(said(&mut b).is_none() && b == b"202 slot");
    }

    #[test]
    fn a_session() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let r = Recorder {
            address: l.local_addr().unwrap().to_string(),
            user: "studio".into(),
            password: "secret".into(),
            ..Recorder::default()
        };
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = got.clone();
        std::thread::spawn(move || {
            let s = l.accept().unwrap().0;
            let mut w = s.try_clone().unwrap();
            w.write_all(b"500 connection info:\r\nmodel: HyperDeck Extreme 8K\r\n\r\n").unwrap();
            let (mut known, mut rec) = (false, false);
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                known |= l == "password: secret";
                rec = (rec || l.starts_with("record")) && l != "stop";
                let a = match l.as_str() {
                    _ if !known => "122 authentication required\r\n".to_string(),
                    "transport info" => format!(
                        "208 transport info:\r\nstatus: {}\r\nslot id: 1\r\n\r\n",
                        if rec { "record" } else { "stopped" }
                    ),
                    "slot info" => {
                        "202 slot info:\r\nslot id: 1\r\nstatus: mounted\r\nrecording time: 5400\r\n\r\n".into()
                    }
                    "" => continue,
                    _ => "200 ok\r\n".into(),
                };
                w.write_all(a.as_bytes()).unwrap();
                seen.lock().unwrap().push(l);
            }
        });
        let (desk, stop) = (Arc::new(Desk::default()), Arc::new(AtomicBool::new(false)));
        let (d, s) = (desk.clone(), stop.clone());
        let client = std::thread::spawn(move || run(&r, &d, &|| !s.load(Ordering::Relaxed)));
        let until = |f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() && t.elapsed() < Duration::from_secs(6) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(f(), "{:?} {:?}", desk.seen(), got.lock().unwrap());
        };
        until(&|| desk.seen().left == Some(5400) && !desk.seen().auth);
        assert_eq!((desk.seen().detail.as_str(), desk.seen().recording), ("HyperDeck Extreme 8K", Some(false)));
        desk.order(Order::Record { name: "Le débat · PGM".into(), iso: false });
        until(&|| desk.seen().recording == Some(true));
        desk.order(Order::Stop);
        until(&|| desk.seen().recording == Some(false));
        stop.store(true, Ordering::Relaxed);
        client.join().unwrap().unwrap();
        assert!(got.lock().unwrap().iter().any(|l| l == "record: name: Le_debat_PGM"));
    }
}
