//! La file entre le programme et un encodeur : en mémoire, puis sur le disque quand l'encodeur prend du retard. Aucune
//! image n'est jetée tant qu'il reste de la place ; le fichier finit seulement un peu plus tard. Un disque trop lent ne sert
//! pas : attendre après lui ferait manquer les images suivantes.
use std::{
    collections::VecDeque,
    fs::File,
    os::{fd::AsRawFd, unix::fs::FileExt},
    path::{Path, PathBuf},
    sync::{mpsc::RecvTimeoutError, Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use crate::rec::Shot;

/// Ce qui reste toujours libre sur le disque (octets).
const FREE: u64 = if cfg!(test) { 0 } else { 10 << 30 };
/// Le temps d'écrire une image ; trois de suite plus lentes : ce disque ne suit pas, jusqu'à ce que la file se vide.
const SLOW: Duration = Duration::from_millis(25);
const TRIES: u32 = 3;

enum Kept {
    Here(Arc<Vec<u8>>),
    /// Sur le disque : où, combien.
    There(u64, usize),
}

#[derive(Default)]
struct Line {
    l: VecDeque<(u64, Kept)>,
    here: usize,
    /// La fin du fichier d'attente.
    tail: u64,
    file: Option<Arc<File>>,
    closed: bool,
    slow: u32,
}

pub struct Spool {
    line: Mutex<Line>,
    bell: Condvar,
    path: PathBuf,
    /// Images gardées en mémoire, au plus.
    most: usize,
}

/// La mémoire que les files d'un tournage peuvent prendre : un quart de ce qui est libre, 6 Go au plus.
pub fn memory() -> usize {
    let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = t.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.split_whitespace().next()?.parse::<usize>().ok());
    (kb.unwrap_or(0) / 4 * 1024).min(6 << 30)
}

impl Spool {
    /// `file` : l'enregistrement qu'elle sert ; `most` : les images gardées en mémoire.
    pub fn new(file: &Path, most: usize) -> Spool {
        let mut name = file.file_name().unwrap_or_default().to_os_string();
        name.push(".attente");
        Spool { line: Mutex::default(), bell: Condvar::new(), path: file.with_file_name(name), most }
    }

    /// Ajoute une image ; faux : plus de place nulle part, elle est perdue.
    pub fn push(&self, (i, b): Shot) -> bool {
        let mut g = self.line.lock().unwrap();
        if g.here < self.most {
            g.here += 1;
            g.l.push_back((i, Kept::Here(b)));
        } else {
            let at = g.tail;
            if g.slow >= TRIES {
                return false;
            }
            if g.file.is_none() {
                let f = File::options().read(true).write(true).create(true).truncate(true).open(&self.path);
                g.file = f.ok().map(Arc::new);
            }
            let Some(f) = g.file.clone() else { return false };
            // L'écriture ne retient pas l'encodeur.
            drop(g);
            let since = Instant::now();
            let room = crate::takes::free(self.path.parent().unwrap_or(Path::new("/"))).is_some_and(|n| n > FREE);
            let ok = room && f.write_all_at(&b, at).is_ok();
            g = self.line.lock().unwrap();
            g.slow = if !ok || since.elapsed() > SLOW { g.slow + 1 } else { 0 };
            if !ok {
                return false;
            }
            g.tail = at + b.len() as u64;
            g.l.push_back((i, Kept::There(at, b.len())));
        }
        self.bell.notify_all();
        true
    }

    /// Plus rien ne viendra.
    pub fn close(&self) {
        self.line.lock().unwrap().closed = true;
        self.bell.notify_all();
    }

    pub fn next(&self, most: Duration) -> Result<Shot, RecvTimeoutError> {
        let g = self.line.lock().unwrap();
        let (mut g, _) = self.bell.wait_timeout_while(g, most, |g| g.l.is_empty() && !g.closed).unwrap();
        let Some((i, k)) = g.l.pop_front() else {
            return Err(if g.closed { RecvTimeoutError::Disconnected } else { RecvTimeoutError::Timeout });
        };
        if g.l.is_empty() {
            g.slow = 0;
        }
        let (at, len) = match k {
            Kept::Here(b) => {
                g.here -= 1;
                return Ok((i, b));
            }
            Kept::There(at, len) => (at, len),
        };
        let f = g.file.clone();
        drop(g);
        let mut b = vec![0; len];
        if let Some(f) = f {
            let _ = f.read_exact_at(&mut b, at);
            // Ce qui est lu rend sa place.
            // SAFETY: a hole punched in our own file, over bytes already read.
            unsafe {
                let how = libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE;
                libc::fallocate(f.as_raw_fd(), how, at as i64, len as i64);
            }
        }
        Ok((i, Arc::new(b)))
    }

    /// Les images qui attendent.
    pub fn waiting(&self) -> usize {
        self.line.lock().unwrap().l.len()
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        if self.line.lock().is_ok_and(|g| g.file.is_some()) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_encoder_loses_nothing() {
        let dir = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Spool::new(&dir.join("PGM.mp4"), 3);
        let put = |i: u64| s.push((i, Arc::new(vec![i as u8; 5000])));
        let get = |s: &Spool| s.next(Duration::ZERO).map(|(i, b)| (i, b.len(), b[4999]));
        assert!((0..8).all(put) && s.waiting() == 8);
        assert!(dir.join("PGM.mp4.attente").is_file());
        (0..5).for_each(|i| assert_eq!(get(&s), Ok((i, 5000, i as u8))));
        // La mémoire resservie : l'ordre reste le bon.
        assert!((8..14).all(put));
        s.close();
        (5..14).for_each(|i| assert_eq!(get(&s), Ok((i, 5000, i as u8))));
        assert_eq!(get(&s), Err(RecvTimeoutError::Disconnected));
        drop(s);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
