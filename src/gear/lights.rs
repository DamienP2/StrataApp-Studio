//! Les lumières : l'ambiance d'une émission, rappelée sur grandMA3 onPC par OSC. Il ne répond jamais : un ordre parti
//! est tout ce qu'on en sait.
use std::net::UdpSocket;

use crate::{rig::Scene, App};

/// Le port d'OSC, si le Core n'en dit pas d'autre.
const PORT: u16 = 8000;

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

impl App {
    /// Une ambiance du studio ; vide : tout s'éteint.
    pub fn light(&self, id: &str) -> Result<(), String> {
        let l = self.studio().lights.clone();
        if l.kind.is_empty() || l.address.is_empty() {
            return Err("no lights are set".into());
        }
        let one = l.scenes.iter().find(|s| s.id == id);
        if one.is_none() && !id.is_empty() {
            return Err("this is no longer here".into());
        }
        let to = super::at(&l.address, if l.port == 0 { PORT } else { l.port })?;
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        // Les autres d'abord : deux ambiances ne s'ajoutent pas.
        let mut say: Vec<String> = vec![];
        for s in l.scenes.iter().filter(|s| one.is_none_or(|o| o.sequence != s.sequence)) {
            let off = format!("Off Sequence {}", s.sequence);
            if !say.contains(&off) {
                say.push(off);
            }
        }
        if let Some(s) = one {
            say.insert(0, line(s));
        }
        for s in &say {
            sock.send_to(&command(s), to).map_err(|_| "les lumières ne sont pas joignables".to_string())?;
        }
        *self.scene.lock().unwrap() = id.into();
        Ok(())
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
}
