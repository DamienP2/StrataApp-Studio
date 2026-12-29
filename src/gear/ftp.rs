//! Les fichiers d'un HyperDeck (FTP, port 21, sans compte ou avec le sien) : la liste, et la copie au fil de l'eau.
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, SocketAddr, TcpStream},
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(20);

pub struct Ftp {
    to: SocketAddr,
    out: TcpStream,
    lines: BufReader<TcpStream>,
}

/// Un fichier, ou un dossier.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}

fn no(e: impl std::fmt::Display) -> String {
    format!("les fichiers de l'appareil ne se lisent pas : {e}")
}

impl Ftp {
    pub fn open(ip: IpAddr, port: u16, user: &str, password: &str) -> Result<Ftp, String> {
        let to = SocketAddr::new(ip, port);
        let out = TcpStream::connect_timeout(&to, Duration::from_secs(4)).map_err(no)?;
        let _ = (out.set_read_timeout(Some(WAIT)), out.set_write_timeout(Some(WAIT)));
        let lines = BufReader::new(out.try_clone().map_err(no)?);
        let mut f = Ftp { to, out, lines };
        f.answer()?;
        let (user, password) = if user.is_empty() { ("anonymous", "studio") } else { (user, password) };
        if f.say(&format!("USER {user}"))?.0 == 331 {
            f.want(&format!("PASS {password}"), 200..300)?;
        }
        f.want("TYPE I", 200..300)?;
        Ok(f)
    }

    fn answer(&mut self) -> Result<(u16, String), String> {
        loop {
            let mut l = String::new();
            if self.lines.read_line(&mut l).map_err(no)? == 0 {
                return Err(no("la liaison est coupée"));
            }
            // `226-…` : la suite vient, la dernière ligne a une espace.
            if let (Some(code), Some(b' ')) = (l.get(..3).and_then(|c| c.parse().ok()), l.as_bytes().get(3)) {
                return Ok((code, l[4..].trim().into()));
            }
        }
    }

    fn say(&mut self, s: &str) -> Result<(u16, String), String> {
        if s.contains(['\r', '\n']) {
            return Err(no("un nom ne va pas"));
        }
        self.out.write_all(format!("{s}\r\n").as_bytes()).map_err(no)?;
        self.answer()
    }

    fn want(&mut self, s: &str, codes: std::ops::Range<u16>) -> Result<String, String> {
        let (code, text) = self.say(s)?;
        if codes.contains(&code) {
            Ok(text)
        } else {
            Err(no(text))
        }
    }

    /// Une demande dont la réponse passe par une autre liaison : toujours vers le même appareil.
    fn data(&mut self, s: &str) -> Result<TcpStream, String> {
        let t = self.want("PASV", 227..228)?;
        let n: Vec<u16> = t
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|p| p.parse().ok())
            .collect::<Vec<u16>>()
            .into_iter()
            .rev()
            .take(2)
            .collect();
        let [lo, hi] = n[..] else { return Err(no("réponse illisible")) };
        let to = SocketAddr::new(self.to.ip(), (hi & 0xFF) << 8 | (lo & 0xFF));
        let d = TcpStream::connect_timeout(&to, Duration::from_secs(4)).map_err(no)?;
        let _ = d.set_read_timeout(Some(WAIT));
        self.want(s, 100..200)?;
        Ok(d)
    }

    pub fn list(&mut self, dir: &str) -> Result<Vec<Item>, String> {
        let mut t = Vec::new();
        self.data(&format!("LIST {dir}"))?.take(4 << 20).read_to_end(&mut t).map_err(no)?;
        self.answer()?;
        Ok(String::from_utf8_lossy(&t).lines().filter_map(item).collect())
    }

    /// Le fichier, écrit dans `to` ; `step` voit passer les octets et peut arrêter.
    pub fn get(&mut self, path: &str, to: &mut impl Write, step: &mut dyn FnMut(u64) -> bool) -> Result<u64, String> {
        let mut d = self.data(&format!("RETR {path}"))?;
        let (mut b, mut n) = (vec![0u8; 1 << 20], 0u64);
        loop {
            let got = d.read(&mut b).map_err(no)?;
            if got == 0 {
                break;
            }
            to.write_all(&b[..got]).map_err(|e| format!("la copie ne s'écrit pas : {e}"))?;
            n += got as u64;
            if !step(n) {
                return Err("la copie est arrêtée".into());
            }
        }
        drop(d);
        match self.answer()? {
            (200..=299, _) => Ok(n),
            (_, t) => Err(no(t)),
        }
    }

    /// Envoie un fichier.
    pub fn put(&mut self, path: &str, from: &mut impl Read) -> Result<u64, String> {
        let mut d = self.data(&format!("STOR {path}"))?;
        let _ = d.set_write_timeout(Some(WAIT));
        let n = std::io::copy(from, &mut d).map_err(no)?;
        drop(d);
        match self.answer()? {
            (200..=299, _) => Ok(n),
            (_, t) => Err(no(t)),
        }
    }
}

/// Une ligne de liste : `-rw-r--r-- 1 u g 1234 Dec 28 10:00 Mon fichier.mov`.
fn item(l: &str) -> Option<Item> {
    let mut rest = l.trim_end();
    let dir = match rest.chars().next()? {
        'd' => true,
        '-' => false,
        _ => return None,
    };
    let mut size = 0;
    for i in 0..8 {
        let end = rest.find(char::is_whitespace)?;
        if i == 4 {
            size = rest[..end].parse().ok()?;
        }
        rest = rest[end..].trim_start();
    }
    (!rest.is_empty() && rest != "." && rest != "..").then(|| Item { name: rest.into(), dir, size })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Un appareil avec ces fichiers (chemin entier, contenu).
    pub fn server(files: Vec<(&'static str, Vec<u8>)>) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().map_while(Result::ok) {
                let files = files.clone();
                std::thread::spawn(move || {
                    let mut w = s.try_clone().unwrap();
                    let mut data: Option<TcpListener> = None;
                    let mut r = BufReader::new(s);
                    w.write_all(b"220-HyperDeck\r\n220 ready\r\n").unwrap();
                    loop {
                        let mut l = String::new();
                        if r.read_line(&mut l).unwrap_or(0) == 0 {
                            return;
                        }
                        let l = l.trim_end();
                        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
                        let mut send = |b: &[u8]| {
                            w.write_all(b"150 here\r\n").unwrap();
                            data.take().unwrap().accept().unwrap().0.write_all(b).unwrap();
                            w.write_all(b"226 done\r\n").unwrap();
                        };
                        match k {
                            "USER" => w.write_all(b"331 password\r\n").unwrap(),
                            "PASV" => {
                                let d = TcpListener::bind("127.0.0.1:0").unwrap();
                                let p = d.local_addr().unwrap().port();
                                data = Some(d);
                                let a = format!("227 Entering (10,9,9,9,{},{}).\r\n", p >> 8, p & 255);
                                w.write_all(a.as_bytes()).unwrap();
                            }
                            "LIST" => {
                                let v = v.trim_matches('/');
                                let mut out = String::new();
                                let mut dirs = vec![];
                                for (p, b) in &files {
                                    let Some(rest) = p.strip_prefix(v).map(|r| r.trim_start_matches('/')) else {
                                        continue;
                                    };
                                    match rest.split_once('/') {
                                        Some((d, _)) if !dirs.contains(&d) => {
                                            dirs.push(d);
                                            out += &format!("drwxr-xr-x 2 0 0 0 Dec 28 10:00 {d}\r\n");
                                        }
                                        Some(_) => {}
                                        None => out += &format!("-rw-r--r-- 1 0 0 {} Dec 28 10:00 {rest}\r\n", b.len()),
                                    }
                                }
                                send(out.as_bytes());
                            }
                            "STOR" => {
                                w.write_all(b"150 go\r\n").unwrap();
                                let mut b = vec![];
                                data.take().unwrap().accept().unwrap().0.read_to_end(&mut b).unwrap();
                                let ok = v.starts_with("/1/") && !b.is_empty();
                                w.write_all(if ok { b"226 done\r\n" } else { b"550 no disk\r\n" }).unwrap();
                            }
                            "RETR" => match files.iter().find(|f| f.0 == v.trim_matches('/')) {
                                Some(f) => send(&f.1),
                                None => w.write_all(b"550 no such file\r\n").unwrap(),
                            },
                            _ => w.write_all(b"230 ok\r\n").unwrap(),
                        }
                    }
                });
            }
        });
        at
    }

    #[test]
    fn lists_and_copies() {
        let at = server(vec![("1/Debat 01.mov", vec![7; 3_000_000]), ("2/x.mov", vec![1])]);
        let mut f = Ftp::open(at.ip(), at.port(), "", "").unwrap();
        let l = f.list("/").unwrap();
        assert_eq!(l.iter().map(|i| (i.name.as_str(), i.dir)).collect::<Vec<_>>(), [("1", true), ("2", true)]);
        assert_eq!(f.list("/1").unwrap(), [Item { name: "Debat 01.mov".into(), dir: false, size: 3_000_000 }]);
        let mut out = vec![];
        assert_eq!(f.get("/1/Debat 01.mov", &mut out, &mut |_| true).unwrap(), 3_000_000);
        assert!(out.len() == 3_000_000 && f.get("/1/no.mov", &mut vec![], &mut |_| true).is_err());
        assert!(f.list("/a\r\nDELE x").is_err());
        assert_eq!(f.put("/1/Generique.mov", &mut &b"film"[..]).unwrap(), 4);
        assert!(f.put("/9/Generique.mov", &mut &b"film"[..]).is_err());
    }
}
