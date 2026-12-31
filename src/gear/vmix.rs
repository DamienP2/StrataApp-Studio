//! vMix, par son API réseau (TCP 8099) : une ligne par demande, son état en XML, ses changements au fil de l'eau.
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

use super::{at, Desk, Order, Slot};

const PORT: u16 = 8099;
/// L'état entier est relu à ce rythme : certains changements ne sont pas annoncés.
const READ: Duration = Duration::from_millis(700);
const LOST: Duration = Duration::from_secs(5);

/// `a="1"` dans une balise.
fn attr(tag: &str, k: &str) -> String {
    let find = format!(" {k}=\"");
    let Some(i) = tag.find(&find) else { return String::new() };
    let rest = &tag[i + find.len()..];
    plain(&rest[..rest.find('"').unwrap_or(rest.len())])
}

fn plain(s: &str) -> String {
    [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")]
        .iter()
        .fold(s.to_string(), |s, (a, b)| s.replace(a, b))
}

/// Le contenu d'une balise.
fn inside<'a>(x: &'a str, k: &str) -> Option<&'a str> {
    let i = x.find(&format!("<{k}>")).or_else(|| x.find(&format!("<{k} ")))?;
    let from = i + x[i..].find('>')? + 1;
    let to = from + x[from..].find("</")?;
    Some(x[from..to].trim())
}

/// L'état de vMix. Rend l'entrée à l'antenne.
fn read(x: &str, desk: &Desk) -> Option<u32> {
    let mut l = vec![];
    for t in x.split("<input ").skip(1) {
        let tag = format!(" {}", &t[..t.find('>').unwrap_or(t.len())]);
        let Ok(n) = attr(&tag, "number").parse() else { continue };
        let sound = attr(&tag, "type").starts_with("Audio");
        let video = attr(&tag, "type").starts_with("Video").then(|| attr(&tag, "duration").parse().unwrap_or(0));
        l.push(Slot { n, key: attr(&tag, "key"), name: attr(&tag, "title"), sound, video });
    }
    let version = inside(x, "version").and_then(|v| v.split('.').next()).unwrap_or("").to_string();
    let edition = inside(x, "edition").unwrap_or("");
    desk.note(|s| {
        s.detail = ["vMix", &version, edition].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ");
        s.recording = inside(x, "recording").map(|r| r == "True");
        s.preview = inside(x, "preview").and_then(|n| n.parse().ok());
        (s.inputs, s.online) = (l, true);
    });
    inside(x, "active")?.parse().ok()
}

/// Une valeur dans une demande.
fn quote(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'%' | b'&' | b'+' | b'#' | b'?' | b'=' | b' ' | 0..=31 | 127.. => o += &format!("%{b:02X}"),
            _ => o.push(b as char),
        }
    }
    o
}

fn id_of(s: &Slot) -> String {
    if s.key.is_empty() {
        s.n.to_string()
    } else {
        s.key.clone()
    }
}

fn say(o: &Order, l: &[Slot]) -> Vec<String> {
    let id = |n: &u32| l.iter().find(|s| s.n == *n && !s.key.is_empty()).map_or(n.to_string(), |s| s.key.clone());
    match o {
        Order::Cut(n) => vec![format!("FUNCTION CutDirect Input={}", id(n))],
        Order::Sound(n, on) => vec![format!("FUNCTION {} Input={}", if *on { "AudioOn" } else { "AudioOff" }, id(n))],
        Order::Record { iso: true, .. } => vec!["FUNCTION StartRecording".into(), "FUNCTION StartMultiCorder".into()],
        Order::Record { .. } => vec!["FUNCTION StartRecording".into()],
        Order::Stop => vec!["FUNCTION StopRecording".into(), "FUNCTION StopMultiCorder".into()],
        // Une de ses vidéos, par son identifiant.
        Order::Play { name, repeat } => {
            let own = quote(name);
            let again = if *repeat { "LoopOn" } else { "LoopOff" };
            vec![
                format!("FUNCTION {again} Input={own}"),
                format!("FUNCTION Restart Input={own}"),
                format!("FUNCTION Play Input={own}"),
            ]
        }
        Order::Halt => {
            let l = l.iter().filter(|s| s.video.is_some()).map(id_of);
            l.map(|id| format!("FUNCTION Pause Input={id}")).collect()
        }
        Order::Aux(..) | Order::Cue => vec![],
        Order::Setup(f) if f.is_empty() => vec![],
        Order::Setup(f) => vec![format!("FUNCTION OpenPreset Value={}", quote(f))],
    }
}

pub fn run(address: &str, desk: &Desk, stay: &dyn Fn() -> bool) -> Result<(), String> {
    let to = at(address, PORT)?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(3)).map_err(|_| "Ne répond pas".to_string())?;
    let _ = (s.set_nodelay(true), s.set_write_timeout(Some(Duration::from_secs(2))));
    let _ = s.set_read_timeout(Some(Duration::from_millis(15)));
    let gone = |_| "La liaison est coupée".to_string();
    s.write_all(b"SUBSCRIBE ACTS\r\n").map_err(gone)?;
    let (mut b, mut chunk) = (Vec::<u8>::new(), vec![0u8; 64 * 1024]);
    let (mut asked, mut heard) = (Instant::now() - READ, Instant::now());
    while stay() {
        match s.read(&mut chunk) {
            Ok(0) => return Err("La liaison est coupée".into()),
            Ok(n) => {
                b.extend(&chunk[..n]);
                heard = Instant::now();
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return Err("La liaison est coupée".into()),
        }
        if heard.elapsed() > LOST {
            return Err("Ne répond plus".into());
        }
        while let Some(i) = b.windows(2).position(|w| w == b"\r\n") {
            let line = String::from_utf8_lossy(&b[..i]).to_string();
            let mut w = line.split(' ');
            if w.next() == Some("XML") {
                let Some(n) = w.next().and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 32 << 20) else {
                    return Err("Réponse illisible".into());
                };
                if b.len() < i + 2 + n {
                    break;
                }
                let x = String::from_utf8_lossy(&b[i + 2..i + 2 + n]).to_string();
                b.drain(..i + 2 + n);
                if let Some(n) = read(&x, desk) {
                    desk.program(n);
                }
                continue;
            }
            b.drain(..i + 2);
            match line.split(' ').collect::<Vec<_>>()[..] {
                ["ACTS", "OK", "Input", n, "1"] => {
                    if let Ok(n) = n.parse() {
                        desk.program(n);
                    }
                }
                ["ACTS", "OK", "InputPreview", n, "1"] => desk.note(|s| s.preview = n.parse().ok()),
                ["FUNCTION", "ER", ..] => tracing::warn!("WARN vMix refused: {line}"),
                _ => {}
            }
        }
        while let Some(o) = desk.next().filter(|_| desk.online()) {
            for l in say(&o, &desk.seen().inputs) {
                s.write_all(format!("{l}\r\n").as_bytes()).map_err(gone)?;
            }
        }
        if asked.elapsed() >= READ {
            asked = Instant::now();
            s.write_all(b"XML\r\n").map_err(gone)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
    };

    const XML: &str = r#"<vmix><version>28.0.0.39</version><edition>4K</edition><inputs><input key="aa-1" number="1" type="Capture" title="Cam &amp; 1" state="Running" muted="False">Cam 1</input><input key="aa-2" number="2" type="Capture" title="Cam 2" state="Running">Cam 2</input><input key="aa-3" number="3" type="Audio" title="Micros">x</input></inputs><overlays><overlay number="1" /></overlays><preview>1</preview><active>ACTIVE</active><recording duration="5">True</recording><multiCorder>False</multiCorder></vmix>"#;

    #[test]
    fn its_state() {
        let d = Desk::default();
        assert_eq!(read(&XML.replace("ACTIVE", "2"), &d), Some(2));
        let s = d.seen();
        assert_eq!((s.detail.as_str(), s.recording, s.inputs.len()), ("vMix 28 4K", Some(true), 3));
        assert_eq!((s.inputs[0].name.as_str(), s.inputs[2].sound), ("Cam & 1", true));
        assert_eq!(say(&Order::Cut(2), &s.inputs), ["FUNCTION CutDirect Input=aa-2"]);
        let film = Slot { n: 4, key: "aa-4".into(), video: Some(9000), ..Slot::default() };
        assert_eq!(say(&Order::Halt, &[film]), ["FUNCTION Pause Input=aa-4"]);
        assert_eq!(say(&Order::Play { name: "aa-4".into(), repeat: false }, &[])[2], "FUNCTION Play Input=aa-4");
        assert_eq!(
            say(&Order::Setup("C:\\Mes presets\\a&b.vmix".into()), &[]),
            ["FUNCTION OpenPreset Value=C:\\Mes%20presets\\a%26b.vmix"]
        );
    }

    #[test]
    fn a_session() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap().to_string();
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = got.clone();
        std::thread::spawn(move || {
            let s = l.accept().unwrap().0;
            let mut w = s.try_clone().unwrap();
            let mut on = "1".to_string();
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                match l.as_str() {
                    "XML" => {
                        let x = XML.replace("ACTIVE", &on);
                        // Un changement s'intercale avant la réponse, qui arrive en deux fois.
                        w.write_all(format!("ACTS OK InputPlaying 1 1\r\nXML {}\r\n{}", x.len(), &x[..40]).as_bytes())
                            .unwrap();
                        std::thread::sleep(Duration::from_millis(20));
                        w.write_all(&x.as_bytes()[40..]).unwrap();
                    }
                    l if l.starts_with("FUNCTION CutDirect") => {
                        on = "1".to_string();
                        w.write_all(b"ACTS OK Input 1 0\r\nACTS OK Input 2 1\r\nFUNCTION OK Completed\r\n").unwrap();
                        std::thread::sleep(Duration::from_millis(200));
                        w.write_all(b"ACTS OK Input 1 1\r\n").unwrap();
                    }
                    _ => {}
                }
                seen.lock().unwrap().push(l);
            }
        });
        let (desk, stop) = (Arc::new(Desk::default()), Arc::new(AtomicBool::new(false)));
        let (d, s) = (desk.clone(), stop.clone());
        let client = std::thread::spawn(move || run(&to, &d, &|| !s.load(Ordering::Relaxed)));
        let until = |f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(f());
        };
        until(&|| desk.online() && desk.seen().program == Some(1));
        desk.order(Order::Cut(2));
        until(&|| desk.seen().program == Some(2));
        assert_eq!(desk.foreign(), None);
        // Puis quelqu'un revient sur la 1 dans vMix.
        until(&|| desk.seen().program == Some(1));
        assert_eq!(desk.foreign(), Some(1));
        stop.store(true, Ordering::Relaxed);
        client.join().unwrap().unwrap();
        assert!(got.lock().unwrap().contains(&"FUNCTION CutDirect Input=aa-2".to_string()));
    }
}
