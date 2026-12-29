//! Les lumières : l'ambiance d'une émission. Sur grandMA3 onPC, par OSC : il ne répond jamais, un ordre parti est tout ce
//! qu'on en sait. Sur CueCore 2 ou 3, par ses messages UDP. Un node DMX, lui, reçoit tout de Studio ([`super::dmx`]).
use std::{
    net::{TcpStream, UdpSocket},
    sync::Arc,
    time::Duration,
};

use serde::Deserialize;

use crate::{
    rig::{Lights, Scene},
    App,
};

/// Les ports d'usage : OSC de grandMA3, UDP de CueCore.
const PORT: u16 = 8000;
const CUECORE: u16 = 7000;

/// Un message `/cmd` : la commande telle qu'on la taperait sur la console.
fn command(s: &str) -> Vec<u8> {
    let mut b = vec![];
    for p in ["/cmd", ",s", s] {
        b.extend(p.bytes());
        // Fini par un zéro, et jusqu'au multiple de quatre.
        b.resize((b.len() / 4 + 1) * 4, 0);
    }
    b
}

fn line(s: &Scene) -> String {
    if s.cue.is_empty() {
        format!("On Sequence {}", s.sequence)
    } else {
        format!("Goto Sequence {} Cue {}", s.sequence, s.cue)
    }
}

/// Ce qu'on dit à la console pour cette ambiance ; None : tout s'éteint. Les autres s'arrêtent : deux ambiances ne
/// s'ajoutent pas.
fn orders(l: &Lights, one: Option<&Scene>) -> Vec<String> {
    let core = l.kind == "cuecore";
    if one.is_none() && core && l.off == "all" {
        return vec!["core-pb-release".into()];
    }
    if one.is_none() && !core && !l.off.is_empty() {
        return vec![l.off.clone()];
    }
    let mut say: Vec<String> = one
        .map(|s| if core { format!("core-pb-{}-jump={}", s.sequence, s.cue) } else { line(s) })
        .into_iter()
        .collect();
    for s in l.scenes.iter().filter(|s| one.is_none_or(|o| o.sequence != s.sequence)) {
        let off = if core { format!("core-pb-{}-release", s.sequence) } else { format!("Off Sequence {}", s.sequence) };
        if !say.contains(&off) {
            say.push(off);
        }
    }
    say
}

fn tell(l: &Lights, one: Option<&Scene>) -> Result<(), String> {
    let core = l.kind == "cuecore";
    let to = super::at(
        &l.address,
        if l.port > 0 {
            l.port
        } else if core {
            CUECORE
        } else {
            PORT
        },
    )?;
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    for s in orders(l, one) {
        let b = if core { s.into_bytes() } else { command(&s) };
        sock.send_to(&b, to).map_err(|_| "Les lumières ne sont pas joignables".to_string())?;
    }
    Ok(())
}

fn ready(l: &Lights) -> bool {
    !l.kind.is_empty() && (!l.address.is_empty() || (l.kind == "node" && l.multicast && l.protocol != "artnet"))
}

/// Un essai depuis les réglages du Core.
#[derive(Deserialize)]
pub struct Try {
    pub studio: String,
    lights: Lights,
    #[serde(rename = "do")]
    what: String,
    #[serde(default)]
    id: String,
}

impl App {
    /// Une ambiance du studio ; vide : tout s'éteint.
    pub fn light(&self, id: &str) -> Result<(), String> {
        let l = &self.studio().lights;
        if !ready(l) {
            return Err("no lights are set".into());
        }
        let one = l.scenes.iter().find(|s| s.id == id);
        if one.is_none() && !id.is_empty() {
            return Err("this is no longer here".into());
        }
        self.dim();
        self.dmx.scene(id);
        if l.kind != "node" {
            tell(l, one)?;
        }
        *self.scene.lock().unwrap() = id.into();
        let _ = self.change(|c| {
            c.scene = id.into();
            Ok(())
        });
        Ok(())
    }

    /// Les niveaux de l'émission en cours, projecteur par projecteur : un node seulement (une console a les siens).
    pub fn dim(&self) {
        self.dmx.levels(self.config().current().map(|s| s.levels.clone()).unwrap_or_default());
    }

    /// Essaye des lumières, même pas enregistrées ; jamais pendant un tournage.
    pub fn try_lights(&self, t: Try) -> Result<(), String> {
        if t.what == "stop" {
            self.dmx.stop();
            return Ok(());
        }
        if self.rolling() {
            return Err("not while it is running".into());
        }
        if !ready(&t.lights) {
            return Err("no lights are set".into());
        }
        match (t.what.as_str(), t.lights.kind.as_str()) {
            ("locate", "node") => self.dmx.locate(t.lights, &t.id),
            ("scene" | "look", "node") => self.dmx.look(t.lights, &t.id),
            ("scene", _) => {
                tell(&t.lights, Some(t.lights.scenes.iter().find(|s| s.id == t.id).ok_or("this is no longer here")?))?
            }
            _ => return Err("this cannot be tried".into()),
        }
        Ok(())
    }
}

/// Le node ou le CueCore est là ; None : rien ne le dit (onPC, pas d'adresse).
fn answers(l: &Lights) -> Option<bool> {
    if l.address.is_empty() {
        return None;
    }
    match l.kind.as_str() {
        // Sa page web : ouverte ou refusée, il est là.
        "node" => Some(super::at(&l.address, 80).is_ok_and(|mut a| {
            a.set_port(80);
            TcpStream::connect_timeout(&a, Duration::from_millis(1500))
                .map_or_else(|e| e.kind() == std::io::ErrorKind::ConnectionRefused, |_| true)
        })),
        "cuecore" => {
            let ask = || -> Option<()> {
                let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
                sock.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
                sock.connect(super::at(&l.address, if l.port > 0 { l.port } else { CUECORE }).ok()?).ok()?;
                sock.send(b"core-hello").ok()?;
                sock.recv(&mut [0u8; 256]).ok().map(|_| ())
            };
            Some(ask().is_some())
        }
        _ => None,
    }
}

/// Le fil qui regarde s'ils répondent.
pub fn watch(app: &Arc<App>) {
    let mut n = 0;
    while !app.gone() {
        if n % 10 == 0 {
            let seen = answers(&app.studio().lights);
            *app.lamps.lock().unwrap() = seen;
        }
        n += 1;
        std::thread::sleep(Duration::from_millis(400));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_as_the_console_reads_it() {
        assert_eq!(command("Off Sequence 5"), b"/cmd\0\0\0\0,s\0\0Off Sequence 5\0\0");
        let s = Scene { sequence: 5, cue: "3".into(), ..Scene::default() };
        assert_eq!(line(&s), "Goto Sequence 5 Cue 3");
        assert_eq!(command(&line(&s)).len() % 4, 0);
    }

    #[test]
    fn two_ambiances_do_not_add_up() {
        let s = |id: &str, sequence, cue: &str| Scene { id: id.into(), sequence, cue: cue.into(), ..Scene::default() };
        let l = |kind: &str, off: &str| Lights {
            kind: kind.into(),
            off: off.into(),
            scenes: vec![s("a", 1, "1"), s("b", 1, "2"), s("c", 2, "1")],
            ..Lights::default()
        };
        let m = l("ma3", "");
        assert_eq!(orders(&m, Some(&m.scenes[1])), ["Goto Sequence 1 Cue 2", "Off Sequence 2"]);
        assert_eq!(orders(&m, None), ["Off Sequence 1", "Off Sequence 2"]);
        assert_eq!(orders(&l("ma3", "Off Page 1"), None), ["Off Page 1"]);
        let c = l("cuecore", "all");
        assert_eq!(orders(&c, Some(&c.scenes[2])), ["core-pb-2-jump=1", "core-pb-1-release"]);
        assert_eq!(orders(&c, None), ["core-pb-release"]);
        assert_eq!(orders(&l("cuecore", ""), None), ["core-pb-1-release", "core-pb-2-release"]);
    }
}
