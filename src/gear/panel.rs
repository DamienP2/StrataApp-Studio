//! Un écran qui se commande par le réseau : l'allumer, l'éteindre, choisir son entrée, savoir où il en est. Samsung
//! (MDC, TCP 1515), LG professionnel (TCP 9761), Sony Bravia (HTTP, clé partagée), et PJLink (TCP 4352) que parlent NEC,
//! Panasonic, Epson, Christie…
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    time::Duration,
};

use serde_json::{json, Value};

use super::at;
use crate::{rig::Net, App};

const WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Power(bool),
    /// L'entrée où est branché le studio.
    Input,
    /// Où en est-il ?
    Ask,
}

/// Ce qu'il dit de lui.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub on: Option<bool>,
    pub input: String,
}

impl State {
    pub fn said(&self) -> String {
        let plug = match self.input.as_str() {
            "" => String::new(),
            "dp" => ", DisplayPort".into(),
            "sdi" => ", SDI".into(),
            x => format!(", {}", x.to_uppercase().replace("HDMI", "HDMI ")),
        };
        match self.on {
            Some(true) => format!("Allumé{plug}"),
            Some(false) => "En veille".into(),
            None => "Il répond".into(),
        }
    }
}

fn open(n: &Net, port: u16) -> Result<TcpStream, String> {
    let to = at(&n.address, port)?;
    let s = TcpStream::connect_timeout(&to, WAIT).map_err(|_| "Ne répond pas".to_string())?;
    let _ = (s.set_nodelay(true), s.set_read_timeout(Some(WAIT)), s.set_write_timeout(Some(WAIT)));
    Ok(s)
}

fn cut<T>(_: T) -> String {
    "La liaison est coupée".into()
}

// ---------- Samsung ----------

/// Une demande MDC : `AA`, la commande, l'écran (tous), la longueur, les données, la somme.
fn mdc(cmd: u8, data: &[u8]) -> Vec<u8> {
    let mut b = vec![0xAA, cmd, 0x00, data.len() as u8];
    b.extend(data);
    let sum = b[1..].iter().fold(0u8, |a, x| a.wrapping_add(*x));
    b.push(sum);
    b
}

const MDC: [(&str, u8); 5] = [("hdmi1", 0x21), ("hdmi2", 0x23), ("hdmi3", 0x31), ("hdmi4", 0x33), ("dp", 0x25)];

/// Les données d'une réponse acceptée : `AA FF id len 'A' cmd …`.
fn mdc_ask(s: &mut TcpStream, cmd: u8, data: &[u8]) -> Result<Vec<u8>, String> {
    s.write_all(&mdc(cmd, data)).map_err(cut)?;
    let mut h = [0u8; 4];
    s.read_exact(&mut h).map_err(|_| "Il ne répond pas en MDC".to_string())?;
    if h[0] != 0xAA || h[1] != 0xFF {
        return Err("Ce n’est pas un écran Samsung".into());
    }
    let mut d = vec![0u8; h[3] as usize + 1];
    s.read_exact(&mut d).map_err(cut)?;
    d.pop();
    match d.first() {
        Some(b'A') => Ok(d.split_off(2.min(d.len()))),
        _ => Err("Commande refusée".into()),
    }
}

fn samsung(n: &Net, what: Do) -> Result<State, String> {
    let mut s = open(n, 1515)?;
    match what {
        Do::Power(on) => mdc_ask(&mut s, 0x11, &[on as u8]).map(|_| State { on: Some(on), ..State::default() }),
        Do::Input => {
            let code = MDC.iter().find(|x| x.0 == n.input).ok_or("Cet écran n’a pas cette entrée")?.1;
            mdc_ask(&mut s, 0x14, &[code]).map(|_| State { on: Some(true), input: n.input.clone() })
        }
        Do::Ask => {
            // Son état : l'alimentation, le volume, le silence, l'entrée…
            let d = mdc_ask(&mut s, 0x00, &[])?;
            let input = d.get(3).and_then(|c| MDC.iter().find(|x| x.1 == *c || x.1 + 1 == *c)).map_or("", |x| x.0);
            Ok(State { on: d.first().map(|p| *p == 1), input: input.into() })
        }
    }
}

// ---------- LG ----------

const LG: [(&str, u8); 4] = [("hdmi1", 0x90), ("hdmi2", 0x91), ("hdmi3", 0x92), ("dp", 0xC0)];

/// `ka 01 01` → `a 01 OK01x`.
fn lg_ask(s: &mut TcpStream, cmd: &str, data: u8) -> Result<u8, String> {
    s.write_all(format!("{cmd} 01 {data:02x}\r").as_bytes()).map_err(cut)?;
    let mut b = vec![];
    let mut c = [0u8; 1];
    while b.len() < 64 && !b.ends_with(b"x") {
        s.read_exact(&mut c).map_err(|_| "Il ne répond pas à cette commande".to_string())?;
        b.push(c[0]);
    }
    lg_said(&String::from_utf8_lossy(&b))
}

fn lg_said(t: &str) -> Result<u8, String> {
    let i = t.find("OK").ok_or("Commande refusée")?;
    u8::from_str_radix(t.get(i + 2..i + 4).unwrap_or(""), 16).map_err(|_| "Réponse illisible".into())
}

fn lg(n: &Net, what: Do) -> Result<State, String> {
    let mut s = open(n, 9761)?;
    match what {
        Do::Power(on) => lg_ask(&mut s, "ka", on as u8).map(|_| State { on: Some(on), ..State::default() }),
        Do::Input => {
            let code = LG.iter().find(|x| x.0 == n.input).ok_or("Cet écran n’a pas cette entrée")?.1;
            lg_ask(&mut s, "xb", code).map(|_| State { on: Some(true), input: n.input.clone() })
        }
        Do::Ask => {
            let on = lg_ask(&mut s, "ka", 0xFF)? == 1;
            let at = if on { lg_ask(&mut s, "xb", 0xFF).ok() } else { None };
            // Le même port, avec un ordinateur branché dessus, se dit seize plus loin.
            let input = LG.iter().find(|x| at.is_some_and(|a| a == x.1 || a == x.1 + 16)).map_or("", |x| x.0);
            Ok(State { on: Some(on), input: input.into() })
        }
    }
}

// ---------- Sony ----------

fn bravia(n: &Net, service: &str, method: &str, params: Value) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into();
    let r = agent
        .post(format!("http://{}/sony/{service}", n.address))
        .header("X-Auth-PSK", &n.key)
        .send_json(json!({ "method": method, "id": 1, "params": params, "version": "1.0" }));
    let mut r = r.map_err(|_| "Ne répond pas".to_string())?;
    match r.status().as_u16() {
        401 | 403 => return Err("Clé refusée".into()),
        200..=299 => {}
        c => return Err(format!("Réponse {c}")),
    }
    let v: Value = r.body_mut().read_json().map_err(|_| "Ce n’est pas une télé Sony Bravia".to_string())?;
    if let Some(e) = v["error"].as_array() {
        // 40005 : l'écran est éteint.
        return match e.first().and_then(Value::as_i64) {
            Some(40005) => Ok(Value::Null),
            Some(403) => Err("Clé refusée".into()),
            _ => Err(e.get(1).and_then(Value::as_str).unwrap_or("Commande refusée").into()),
        };
    }
    Ok(v["result"][0].clone())
}

fn sony(n: &Net, what: Do) -> Result<State, String> {
    match what {
        Do::Power(on) => {
            bravia(n, "system", "setPowerStatus", json!([{ "status": on }]))?;
            Ok(State { on: Some(on), ..State::default() })
        }
        Do::Input => {
            let port = n.input.strip_prefix("hdmi").ok_or("Cet écran n’a pas cette entrée")?;
            bravia(n, "avContent", "setPlayContent", json!([{ "uri": format!("extInput:hdmi?port={port}") }]))?;
            Ok(State { on: Some(true), input: n.input.clone() })
        }
        Do::Ask => {
            let on = bravia(n, "system", "getPowerStatus", json!([]))?["status"] == "active";
            let v = if on { bravia(n, "avContent", "getPlayingContentInfo", json!([]))? } else { Value::Null };
            let input = v["uri"].as_str().and_then(|u| u.strip_prefix("extInput:hdmi?port="));
            Ok(State { on: Some(on), input: input.map_or(String::new(), |p| format!("hdmi{p}")) })
        }
    }
}

// ---------- PJLink ----------

/// Les entrées numériques : `31` à `36`.
const PJ: [(&str, &str); 6] =
    [("hdmi1", "31"), ("hdmi2", "32"), ("hdmi3", "33"), ("hdmi4", "34"), ("dp", "35"), ("sdi", "36")];

fn line(s: &mut TcpStream) -> Result<String, String> {
    let (mut b, mut c) = (vec![], [0u8; 1]);
    while b.len() < 256 {
        s.read_exact(&mut c).map_err(cut)?;
        if c[0] == b'\r' {
            return Ok(String::from_utf8_lossy(&b).to_string());
        }
        b.push(c[0]);
    }
    Err("Réponse illisible".into())
}

/// `%1POWR=OK` : la valeur, ou ce que veut dire l'erreur.
fn pj_said(t: &str) -> Result<String, String> {
    if t.starts_with("PJLINK ERRA") {
        return Err("Mot de passe refusé".into());
    }
    let v = t.split_once('=').ok_or("Réponse illisible")?.1;
    Err(match v {
        "ERR1" => "Il ne connaît pas cette commande",
        "ERR2" => "Cet écran n’a pas cette entrée",
        "ERR3" => "Pas maintenant : il s’allume ou s’éteint",
        "ERR4" => "Il a une panne",
        v => return Ok(v.into()),
    }
    .into())
}

fn pjlink(n: &Net, what: Do) -> Result<State, String> {
    let mut s = open(n, 4352)?;
    let hello = line(&mut s)?;
    let mut key = match hello.split(' ').collect::<Vec<_>>()[..] {
        ["PJLINK", "0"] => String::new(),
        ["PJLINK", "1", _] if n.key.is_empty() => return Err("Mot de passe demandé".into()),
        ["PJLINK", "1", salt] => format!("{:x}", md5::compute(format!("{salt}{}", n.key))),
        _ => return Err("Il ne parle pas PJLink".into()),
    };
    let mut ask = |m: &str| -> Result<String, String> {
        s.write_all(format!("{key}%1{m}\r").as_bytes()).map_err(cut)?;
        // Le mot de passe n'est donné qu'à la première demande.
        key.clear();
        pj_said(&line(&mut s)?)
    };
    match what {
        Do::Power(on) => ask(&format!("POWR {}", on as u8)).map(|_| State { on: Some(on), ..State::default() }),
        Do::Input => {
            let code = PJ.iter().find(|x| x.0 == n.input).ok_or("Cet écran n’a pas cette entrée")?.1;
            ask(&format!("INPT {code}")).map(|_| State { on: Some(true), input: n.input.clone() })
        }
        Do::Ask => {
            let on = matches!(ask("POWR ?")?.as_str(), "1" | "3");
            let at = if on { ask("INPT ?").unwrap_or_default() } else { String::new() };
            Ok(State { on: Some(on), input: PJ.iter().find(|x| x.1 == at).map_or("", |x| x.0).into() })
        }
    }
}

/// Une commande, ou une question, à un écran.
pub fn tell(n: &Net, what: Do) -> Result<State, String> {
    if n.address.is_empty() {
        return Err("Adresse à donner".into());
    }
    match n.brand.as_str() {
        "samsung" => samsung(n, what),
        "lg" => lg(n, what),
        "sony" => sony(n, what),
        _ => pjlink(n, what),
    }
}

/// Ce qui se commande par le réseau : (`back` pour l'écran de contrôle, sinon l'écran), son nom, sa commande.
pub fn list(app: &App) -> Vec<(String, String, Net)> {
    let st = app.studio();
    let mut l: Vec<_> = st.set.screens.iter().map(|x| (x.id.clone(), x.name.clone(), x.net.clone())).collect();
    l.push(("back".into(), "Écran de contrôle".into(), st.back.clone()));
    l.retain(|x| x.2.on && !x.2.address.is_empty());
    l
}

/// Allume ou éteint ceux-là, chacun de son côté ; un écran qui s'allume prend ensuite son entrée.
pub fn power(app: &Arc<App>, on: bool, which: impl Fn(&str) -> bool) {
    for (id, name, n) in list(app).into_iter().filter(|x| which(&x.0)) {
        let app = app.clone();
        std::thread::spawn(move || {
            let mut r = tell(&n, Do::Power(on));
            // Il n'écoute son entrée qu'une fois réveillé.
            for _ in 0..12 {
                if !on || r.is_err() || n.input.is_empty() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(2));
                r = tell(&n, Do::Input);
                if r.is_ok() {
                    break;
                }
            }
            if let Err(e) = &r {
                tracing::warn!("WARN the screen {name}: {e}");
            }
            app.panels.lock().unwrap().insert(id, r);
        });
    }
}

/// Le fil qui demande à chacun où il en est.
pub fn watch(app: &Arc<App>) {
    while !app.gone() {
        let l = list(app);
        app.panels.lock().unwrap().retain(|id, _| l.iter().any(|x| x.0 == *id));
        for (id, _, n) in l {
            let r = tell(&n, Do::Ask);
            app.panels.lock().unwrap().insert(id, r);
        }
        for _ in 0..30 {
            if app.gone() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Un faux écran : à chaque demande reçue, la réponse prévue ; rend ce qu'il a lu.
    fn fake(hello: &'static [u8], answers: Vec<&'static [u8]>) -> (String, std::thread::JoinHandle<Vec<Vec<u8>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap().to_string();
        let t = std::thread::spawn(move || {
            let mut s = l.accept().unwrap().0;
            s.write_all(hello).unwrap();
            let mut got = vec![];
            for a in answers {
                let mut b = [0u8; 256];
                let n = s.read(&mut b).unwrap();
                got.push(b[..n].to_vec());
                s.write_all(a).unwrap();
            }
            got
        });
        (to, t)
    }

    fn net(brand: &str, address: String) -> Net {
        Net { on: true, brand: brand.into(), address, key: "secret".into(), input: "hdmi2".into() }
    }

    #[test]
    fn samsung_and_lg() {
        assert_eq!(mdc(0x11, &[1]), [0xAA, 0x11, 0, 1, 1, 0x13]);
        let (to, t) = fake(b"", vec![&[0xAA, 0xFF, 0, 6, b'A', 0, 1, 20, 0, 0x23, 0x00]]);
        let s = tell(&net("samsung", to), Do::Ask).unwrap();
        assert_eq!((s.on, s.said().as_str()), (Some(true), "Allumé, HDMI 2"));
        assert_eq!(t.join().unwrap(), [vec![0xAA, 0, 0, 0, 0]]);
        let (to, t) = fake(b"", vec![&[0xAA, 0xFF, 0, 3, b'N', 0x14, 1, 0]]);
        assert_eq!(tell(&net("samsung", to), Do::Input), Err("Commande refusée".into()));
        assert_eq!(t.join().unwrap()[0][4], 0x23);
        let (to, t) = fake(b"", vec![b"a 01 OK01x", b"b 01 OKa1x"]);
        assert_eq!(tell(&net("lg", to), Do::Ask).unwrap(), State { on: Some(true), input: "hdmi2".into() });
        assert_eq!(t.join().unwrap(), [b"ka 01 ff\r".to_vec(), b"xb 01 ff\r".to_vec()]);
        assert!(lg_said("a 01 NG01x").is_err());
    }

    #[test]
    fn pjlink_with_its_password() {
        let (to, t) = fake(b"PJLINK 1 498e4a67\r", vec![b"%1POWR=1\r", b"%1INPT=32\r"]);
        assert_eq!(tell(&net("pjlink", to), Do::Ask).unwrap().said(), "Allumé, HDMI 2");
        let got = t.join().unwrap();
        // La somme n'accompagne que la première demande.
        assert_eq!(got[0], format!("{:x}%1POWR ?\r", md5::compute("498e4a67secret")).into_bytes());
        assert_eq!(got[1], b"%1INPT ?\r");
        let (to, _t) = fake(b"PJLINK 1 498e4a67\r", vec![b"PJLINK ERRA\r"]);
        assert_eq!(tell(&net("pjlink", to), Do::Power(true)), Err("Mot de passe refusé".into()));
        assert_eq!(pj_said("%1POWR=ERR3").unwrap_err(), "Pas maintenant : il s’allume ou s’éteint");
        assert_eq!(tell(&Net::default(), Do::Ask), Err("Adresse à donner".into()));
    }
}
