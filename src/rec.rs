//! L'enregistrement : un ffmpeg par fichier, au profil du Core, nourri image par image depuis MXL. Tous partent du
//! même instant et s'arrêtent au même : ils se superposent au montage.
use std::{
    fs::File,
    io::Write,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use serde_json::Value;
use strata_mxl::{sync::Avail, Follow, Mxl, Video};

use crate::{
    feeds::flow_uuid,
    mix::tall_width,
    spool::Spool,
    voice::{mono, Ear},
};

/// D'où vient l'image d'un fichier.
pub enum Pic {
    /// Un flux MXL, lu avec ce retard (ns).
    Flow(String, Video, u64),
    /// L'image verticale, tirée du programme de ce format.
    Tall(Receiver<Shot>, Video),
}

/// D'où vient son son : ces flux MXL, un canal (0 : les deux premiers), lus avec ce retard (ns).
pub struct Snd(pub Vec<String>, pub Option<u8>, pub u64);

pub struct Job {
    /// L'arrêt (ns TAI ; 0 : il tourne).
    end: AtomicU64,
    /// Les images qui n'étaient pas là : la précédente est répétée.
    pub lost: AtomicU64,
    /// Parmi elles, celles que l'encodeur n'a pas pu prendre (plus de mémoire ni de disque pour les garder).
    pub late: AtomicU64,
    /// Celles qui attendent l'encodeur.
    pub waiting: AtomicU64,
    /// Pourquoi il s'est arrêté tout seul.
    pub error: Mutex<Option<String>>,
    pub done: AtomicBool,
}

fn setting<'a>(p: &'a Value, k: &str) -> Option<&'a str> {
    let l = p["ffmpeg"].as_array()?;
    l.get(l.iter().position(|a| a == k)? + 1)?.as_str()
}

fn h264(p: &Value) -> bool {
    p["kind"] == "video" && setting(p, "-c:v") == Some("libx264")
}

fn still(p: &Value) -> bool {
    p["fps"].as_str().is_some_and(|f| f.ends_with('p'))
}

/// Le profil d'une vidéo : celui choisi, sinon le premier H.264, sinon le premier.
pub fn video<'a>(all: &'a [Value], id: &str) -> Option<&'a Value> {
    let l = || all.iter().filter(|p| p["kind"] == "video");
    l().find(|p| p["id"] == id).or_else(|| l().find(|p| h264(p))).or_else(|| l().next())
}

/// Celui de la version verticale : un H.264 en images entières.
pub fn upright<'a>(all: &'a [Value], id: &str) -> Option<&'a Value> {
    let ok = |p: &&Value| h264(p) && still(p);
    all.iter().filter(ok).find(|p| p["id"] == id).or_else(|| all.iter().find(ok))
}

/// Celui d'un micro ; None : du WAV 24 bits.
pub fn audio<'a>(all: &'a [Value], id: &str) -> Option<&'a Value> {
    all.iter().find(|p| p["kind"] == "audio" && p["id"] == id)
}

/// Le débit d'un profil (bits par seconde).
pub fn rate(p: Option<&Value>) -> f64 {
    match p {
        None => 1_152_000.0,
        Some(p) => p["rate"].as_f64().unwrap_or(10.0) * if p["kind"] == "audio" { 1e3 } else { 1e6 },
    }
}

fn size(p: &Value) -> (u32, u32) {
    let s = p["size"].as_str().and_then(|s| s.split_once('×'));
    s.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920, 1080))
}

/// Le filtre d'image : l'entrelacement, la taille, la cadence du profil.
fn filter(p: &Value, v: &Video, tall: bool) -> String {
    let (w, h) = size(p);
    let (w, h) = if tall { (w.min(h), w.max(h)) } else { (w, h) };
    let fps = p["fps"].as_str().unwrap_or("25p");
    let (fields, fast) = (fps.ends_with('i'), fps.starts_with('5'));
    let rate = v.rate.0 as f64 / v.rate.1.max(1) as f64;
    let mut f = Vec::new();
    if v.interlaced && fields && (v.width, v.height) == (w, h) {
        return format!("setfield=tff,scale={w}:{h}:interl=1");
    }
    if v.interlaced {
        let each = if fields || fast { "send_field" } else { "send_frame" };
        f.extend(["setfield=tff".to_string(), format!("bwdif=mode={each}:parity=tff")]);
    }
    f.push(format!("scale={w}:{h}"));
    if fields && (v.interlaced || rate > 31.0) {
        f.push(format!(
            "fps={},interlace=scan=tff:lowpass=complex",
            if fps.starts_with("59") { "60000/1001" } else { "50" }
        ));
    } else if fields {
        f.push("setfield=tff".into());
    }
    f.join(",")
}

/// Qui encode : une carte graphique, ou le processeur à cette vitesse (`-preset` de x264).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Card(u64),
    Cpu(&'static str),
}

/// Comment un fichier s'encode : son profil, par qui, et les images gardées en mémoire.
#[derive(Clone, Copy)]
pub struct How<'a> {
    pub profile: Option<&'a Value>,
    pub by: By,
    pub most: usize,
    /// L'émission montée : elle passe avant les autres fichiers.
    pub first: bool,
}

/// La vitesse des encodeurs quand `n` fichiers se font ensemble et que `free` cœurs sont libres : la plus soignée qui en
/// laisse un quart. En 1080i, un fichier prend 1,2 cœur en « veryfast », 0,75 en « superfast », 0,45 en « ultrafast ».
pub fn pace(n: usize, free: f32) -> &'static str {
    let fits = |cost: f32| n as f32 * cost <= free * 0.75;
    match () {
        _ if fits(1.2) => "veryfast",
        _ if fits(0.75) => "superfast",
        _ => "ultrafast",
    }
}

/// Ce profil peut-il aller sur une carte graphique ? Les cartes récentes ne font plus d'entrelacé.
pub fn cardable(p: &Value) -> bool {
    h264(p) && still(p)
}

/// Les réglages du profil, sans son filtre ; un MP4 ou un MOV en fragments, lisible même coupé net.
pub fn output(p: &Value, by: By) -> Vec<String> {
    let mut l = p["ffmpeg"].as_array().into_iter().flatten().filter_map(Value::as_str).peekable();
    let mut o: Vec<String> = Vec::new();
    while let Some(a) = l.next() {
        match a {
            "-vf" | "-filter:v" | "-movflags" => {
                l.next();
            }
            "-preset" => {
                l.next();
                match by {
                    By::Cpu(speed) => o.extend(["-preset".into(), speed.into()]),
                    By::Card(n) => o.extend(["-preset".into(), "p4".into(), "-gpu".into(), n.to_string()]),
                }
            }
            "libx264" if matches!(by, By::Card(_)) => o.push("h264_nvenc".into()),
            // Le même ProRes, neuf fois moins cher : `prores_ks` prend dix cœurs par fichier, il ne suit pas le direct.
            "prores_ks" => o.extend(["prores_aw".into(), "-vendor".into(), "apl0".into()]),
            "-minrate" if matches!(by, By::Card(_)) => {
                l.next();
                o.extend(["-rc".into(), "cbr".into()]);
            }
            _ => o.push(a.into()),
        }
    }
    if matches!(p["ext"].as_str(), Some("mp4" | "mov" | "m4a")) {
        let at = o.iter().rposition(|x| x == "-f").unwrap_or(o.len());
        let f = ["-movflags", "+frag_keyframe+delay_moov+default_base_moof", "-frag_duration", "1000000"];
        o.splice(at..at, f.map(String::from));
    }
    o
}

fn args(pic: Option<&Pic>, sound: bool, p: Option<&Value>, by: By) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostats", "-y"].map(String::from).to_vec();
    let mut add = |l: &[&str]| a.extend(l.iter().map(|s| s.to_string()));
    let pcm = |n: &'static str| {
        [
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-thread_queue_size",
            "64",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            n,
            "-i",
        ]
    };
    let Some(pic) = pic else {
        add(&pcm("1"));
        add(&["pipe:0"]);
        match p {
            Some(p) => {
                // Un micro reste sur un canal.
                let mut o = output(p, by);
                if let Some(i) = o.iter().position(|x| x == "-ac") {
                    o[i + 1] = "1".into();
                }
                a.extend(o);
            }
            None => add(&["-c:a", "pcm_s24le", "-rf64", "auto", "-f", "wav"]),
        }
        return a;
    };
    let (v, tall) = match pic {
        Pic::Flow(_, v, _) => (v, false),
        Pic::Tall(_, v) => (v, true),
    };
    let rate = format!("{}/{}", v.rate.0, v.rate.1);
    let wh = format!("{}x{}", if tall { tall_width(v) as u32 } else { v.width }, v.height);
    match tall {
        true => add(&[
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-thread_queue_size",
            "8",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "uyvy422",
        ]),
        false => add(&["-probesize", "32", "-analyzeduration", "0", "-thread_queue_size", "8", "-f", "v210"]),
    }
    add(&["-video_size", &wh, "-framerate", &rate, "-i", "pipe:0"]);
    if sound {
        add(&pcm("2"));
        add(&["pipe:3", "-map", "0:v", "-map", "1:a"]);
    }
    if let Some(p) = p {
        add(&["-vf", &filter(p, v, tall)]);
        a.extend(output(p, by));
    }
    a
}

/// Un tube plus grand : ffmpeg lit par à-coups.
fn widen(f: &impl AsRawFd) {
    // SAFETY: a size asked for our own pipe.
    unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20) };
}

struct Started {
    child: Child,
    first: File,
    second: Option<File>,
}

fn launch(args: &[String], file: &Path, sound: bool, nice: i32) -> Result<Started, String> {
    let mut c = Command::new("ffmpeg");
    c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID")
        .args(args)
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut second = None;
    let mut keep = None;
    if sound {
        let mut fds = [0i32; 2];
        // SAFETY: two descriptors written by the kernel, owned once returned.
        let (r, w) = unsafe {
            if libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1]))
        };
        let fd = r.as_raw_fd();
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            c.pre_exec(move || {
                let ok = if fd == 3 { libc::fcntl(3, libc::F_SETFD, 0) } else { libc::dup2(fd, 3) };
                if ok < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        widen(&w);
        (second, keep) = (Some(w), Some(r));
    }
    let mut child = c.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "ffmpeg is not on this server".to_string(),
        _ => e.to_string(),
    })?;
    drop(keep);
    // Les encodeurs passent après le programme.
    // SAFETY: setpriority on the process just started.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, child.id(), nice);
    }
    let stdin = child.stdin.take().ok_or("no pipe")?;
    widen(&stdin);
    Ok(Started { child, first: File::from(std::os::fd::OwnedFd::from(stdin)), second })
}

impl Job {
    pub fn stop(&self, at: u64) {
        self.end.store(at, Ordering::SeqCst);
    }

    fn over(&self, t: u64) -> bool {
        let e = self.end.load(Ordering::SeqCst);
        e != 0 && t >= e
    }
}

fn index_ns(i: u64, r: (u64, u64)) -> u64 {
    (i as u128 * 1_000_000_000 * r.1 as u128 / r.0.max(1) as u128) as u64
}

/// Une image et son grain.
pub type Shot = (u64, Arc<Vec<u8>>);

/// Ce que l'image verticale peut attendre avant sa file : une seconde.
pub const SPARE: usize = 25;

/// Lit les images d'un flux, chacune à son heure, jusqu'à la fin ; celles qui manquent sont sautées. L'encodeur en
/// retard n'arrête pas la lecture : elles l'attendent dans la file.
fn read(mxl: &Mxl, flow: &str, v: &Video, late: u64, from: u64, job: &Job, to: &Spool) {
    let Some(id) = flow_uuid(flow) else { return };
    let mut f = Follow::new(id);
    let (step, rate) = beat(v);
    let mut i = strata_mxl::grain_at(from - late, rate, v.interlaced);
    let len = strata_mxl::v210_stride(v.width) * v.height as usize;
    // Les images déjà encodées resservent : pas 5 Mo à demander au système 25 fois par seconde.
    let mut used: Vec<Arc<Vec<u8>>> = Vec::new();
    loop {
        let t = index_ns(i, rate);
        loop {
            if job.over(t + late) {
                return;
            }
            let got = f.reader(mxl).filter(|r| {
                r.video.width == v.width && r.video.height == v.height && r.video.interlaced == v.interlaced
            });
            match got.map(|r| (r.avail(i), r)) {
                Some((Avail::Ready, r)) => {
                    let mut b = match used.iter().position(|b| Arc::strong_count(b) == 1) {
                        Some(k) => used.swap_remove(k),
                        None => Arc::new(Vec::new()),
                    };
                    let ok = Arc::get_mut(&mut b).is_some_and(|b| r.grain_into(i, b) && b.len() == len);
                    if ok && !to.push((i, b.clone())) {
                        job.late.fetch_add(1, Ordering::Relaxed);
                    }
                    used.push(b);
                    break;
                }
                Some((Avail::NotYet, _)) | None if mxl.now_ns() < t + 400_000_000 => {
                    std::thread::sleep(Duration::from_millis(4));
                }
                _ => break,
            }
        }
        i += step;
    }
}

/// Les grains d'une image, et leur cadence.
fn beat(v: &Video) -> (u64, (u64, u64)) {
    let step = 1 + v.interlaced as u64;
    (step, (v.rate.0 as u64 * step, v.rate.1.max(1) as u64))
}

/// Donne les images à l'encodeur, chacune à sa place : à celle qui manque, la précédente est répétée et comptée. Le
/// fichier garde ainsi la durée exacte de l'émission.
fn write(
    mut next: impl FnMut(Duration) -> Result<Shot, RecvTimeoutError>,
    v: &Video,
    (late, from): (u64, u64),
    blank: &[u8],
    now: impl Fn() -> u64,
    job: &Job,
    to: &mut impl Write,
) -> std::io::Result<()> {
    let (step, rate) = beat(v);
    let mut at = strata_mxl::grain_at(from - late, rate, v.interlaced);
    let mut last: Option<Arc<Vec<u8>>> = None;
    let mut put = |b: &[u8], times: u64| (0..times).try_for_each(|_| to.write_all(b));
    loop {
        let got = next(Duration::from_millis(200));
        // La fin demandée : ce qui la dépasse n'est pas de l'émission.
        let stop = job.end.load(Ordering::SeqCst);
        let end = match stop {
            0 => u64::MAX,
            t => strata_mxl::grain_at(t.saturating_sub(late), rate, v.interlaced),
        };
        let over = match got {
            // Avant le départ commun.
            Ok((i, _)) if i < at => false,
            Ok((i, b)) if i < end => {
                let miss = (i - at) / step;
                job.lost.fetch_add(miss, Ordering::Relaxed);
                put(last.as_ref().unwrap_or(&b), miss)?;
                put(&b, 1)?;
                (at, last) = (i + step, Some(b));
                false
            }
            Ok(_) | Err(RecvTimeoutError::Disconnected) => true,
            Err(RecvTimeoutError::Timeout) => job.over(now().saturating_sub(late)),
        };
        if over || at >= end {
            if stop != 0 {
                let miss = end.saturating_sub(at) / step;
                job.lost.fetch_add(miss, Ordering::Relaxed);
                put(last.as_ref().map_or(blank, |b| b), miss)?;
            }
            return Ok(());
        }
    }
}

/// Cet instant, ramené au début d'une image : le son part avec elle.
pub fn align(t: u64, v: &Video) -> u64 {
    let (_, rate) = beat(v);
    index_ns(strata_mxl::grain_at(t, rate, v.interlaced), rate)
}

/// Ce fil passe avant les encodeurs : une image lue trop tard n'existe plus, un encodeur peut attendre.
pub fn ahead(nice: i32) {
    // SAFETY: setpriority on the calling thread; refused without the right to, which changes nothing.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, nice);
    }
}

fn black(v: &Video) -> Vec<u8> {
    let mut l = vec![0u8; strata_mxl::v210_stride(v.width)];
    strata_mxl::uyvy_to_v210(&[128u8, 16].repeat(v.width as usize), &mut l, v.width as usize);
    l.repeat(v.height as usize)
}

/// Ce qu'un encodeur peut avoir de retard sans perdre le son : dix minutes. Le son se lit à son heure, quoi que fasse
/// l'encodeur : MXL n'en garde que quelques secondes.
const AHEAD: usize = 30_000;

/// Écrit plus tard, sans attendre l'encodeur.
struct Later(SyncSender<Vec<u8>>);

impl Write for Later {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.send(b.to_vec()).map(|()| b.len()).map_err(|_| std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Le son, par blocs de 20 ms, du même instant au même instant.
fn sounds(mxl: &Mxl, s: &Snd, from: u64, job: &Job, to: &mut impl Write) -> std::io::Result<()> {
    const LEN: usize = 960;
    let ns = |i: u64| (i as u128 * 1_000_000_000 / 48_000) as u64;
    let mut ear = Ear::new(&s.0);
    let mut i = ((from - s.2) as u128 * 48_000 / 1_000_000_000) as u64;
    loop {
        let t = ns(i + LEN as u64);
        if job.over(ns(i) + s.2) {
            return Ok(());
        }
        // Écrit depuis 80 ms au moins ; un bloc encore vide est attendu un peu plus.
        while mxl.now_ns() < t + 80_000_000 {
            std::thread::sleep(Duration::from_millis(4));
        }
        let mut all = ear.read(mxl, i, LEN);
        while all.is_empty() && mxl.now_ns() < t + 250_000_000 {
            std::thread::sleep(Duration::from_millis(10));
            all = ear.read(mxl, i, LEN);
        }
        let mut b = Vec::with_capacity(LEN * 8);
        match s.1 {
            Some(c) => {
                let m = mono(&all, c).unwrap_or_else(|| vec![0.0; LEN]);
                m.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
            }
            None => {
                let side = |k: usize, n: usize| all.get(k).or(all.first()).map_or(0.0, |l| l[n]);
                (0..LEN).for_each(|n| (0..2).for_each(|k| b.extend_from_slice(&side(k, n).to_le_bytes())));
            }
        }
        to.write_all(&b)?;
        i += LEN as u64;
    }
}

/// Un MP4 en fragments devient un MP4 ordinaire, sans rien recompresser.
pub fn tidy(file: &Path) -> Result<(), String> {
    if file.extension().is_none_or(|e| e != "mp4") {
        return Ok(());
    }
    let tmp = file.with_extension("tmp.mp4");
    let r = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(file)
        .args(["-map", "0", "-c", "copy", "-movflags", "+faststart"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if r.status.success() {
        return std::fs::rename(&tmp, file).map_err(|e| e.to_string());
    }
    let _ = std::fs::remove_file(&tmp);
    Err(String::from_utf8_lossy(&r.stderr).lines().last().unwrap_or("").to_string())
}

/// Lance un fichier. `ended` est appelé quand il est fermé, avec ce qui n'a pas marché.
pub fn start(
    mxl: &Arc<Mxl>,
    file: PathBuf,
    pic: Option<Pic>,
    snd: Option<Snd>,
    how: How,
    from: u64,
    ended: impl FnOnce(&Job, Option<String>) + Send + 'static,
) -> Result<Arc<Job>, String> {
    let How { profile, by, most, first } = how;
    let both = pic.is_some() && snd.is_some();
    let st = launch(&args(pic.as_ref(), snd.is_some(), profile, by), &file, both, if first { 5 } else { 15 })?;
    let job = Arc::new(Job {
        end: AtomicU64::new(0),
        lost: AtomicU64::new(0),
        late: AtomicU64::new(0),
        waiting: AtomicU64::new(0),
        error: Mutex::default(),
        done: AtomicBool::new(false),
    });
    let (j, m) = (job.clone(), mxl.clone());
    let run = move || {
        let Started { mut child, mut first, second } = st;
        let err = child.stderr.take();
        let line = Spool::new(&file, most);
        // Lu à part : un ffmpeg bavard ne se bloque pas.
        let said = std::thread::spawn(move || {
            let mut t = String::new();
            if let Some(mut e) = err {
                let _ = std::io::Read::read_to_string(&mut e, &mut t);
            }
            t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect::<String>()
        });
        std::thread::scope(|s| {
            let (j, m, line) = (&*j, &*m, &line);
            if let (Some(mut to), Some(snd)) = (second, snd.as_ref()) {
                let (tx, rx) = sync_channel(AHEAD);
                s.spawn(move || drop(sounds(m, snd, from, j, &mut Later(tx))));
                s.spawn(move || drop(rx.iter().try_for_each(|b: Vec<u8>| to.write_all(&b))));
            }
            let next = |most: Duration| {
                j.waiting.store(line.waiting() as u64, Ordering::Relaxed);
                line.next(most)
            };
            let _ = match (pic, &snd) {
                (Some(Pic::Flow(f, v, late)), _) => {
                    s.spawn(move || {
                        ahead(-5);
                        read(m, &f, &v, late, from, j, line);
                        line.close();
                    });
                    write(next, &v, (late, from), &black(&v), || m.now_ns(), j, &mut first)
                }
                (Some(Pic::Tall(rx, v)), _) => {
                    let blank = [128u8, 16].repeat(tall_width(&v) * v.height as usize);
                    // Le programme n'attend jamais : ses images passent dans la file à part.
                    s.spawn(move || {
                        while !j.over(m.now_ns().saturating_sub(1_000_000_000)) {
                            match rx.recv_timeout(Duration::from_millis(200)) {
                                Ok(x) => {
                                    let kept = line.push(x);
                                    j.late.fetch_add(!kept as u64, Ordering::Relaxed);
                                }
                                Err(RecvTimeoutError::Disconnected) => break,
                                Err(RecvTimeoutError::Timeout) => {}
                            }
                        }
                        line.close();
                    });
                    write(next, &v, (0, from), &blank, || m.now_ns(), j, &mut first)
                }
                (None, Some(snd)) => sounds(m, snd, from, j, &mut first),
                (None, None) => Ok(()),
            };
            drop(first);
        });
        // Fermé par nous : il finit ce qu'il a ; par lui : il s'est arrêté.
        let by_us = j.end.load(Ordering::SeqCst) != 0;
        let t = Instant::now();
        let mut ok = false;
        while t.elapsed() < Duration::from_secs(120) {
            match child.try_wait() {
                Ok(Some(st)) => {
                    ok = st.success();
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        if !ok {
            let _ = child.kill();
            let _ = child.wait();
        }
        let said = said.join().unwrap_or_default();
        let e = match (ok && by_us, said.contains("No space left")) {
            (_, true) => Some("the storage is full".to_string()),
            (true, _) => None,
            (false, _) => Some(if said.is_empty() { "the recording stopped".into() } else { said }),
        };
        if let Err(e) = tidy(&file) {
            tracing::warn!("WARN {}: {e}", file.display());
        }
        *j.error.lock().unwrap() = e.clone();
        ended(&j, e);
        j.done.store(true, Ordering::SeqCst);
    };
    std::thread::Builder::new().name("std-fichier".into()).spawn(run).map_err(|e| e.to_string())?;
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_missing_picture_is_repeated_and_the_length_is_right() {
        let v = Video { width: 48, height: 2, rate: (25, 1), interlaced: true };
        let job = |end: u64| Job {
            end: end.into(),
            lost: 0.into(),
            late: 0.into(),
            waiting: 0.into(),
            error: Mutex::default(),
            done: false.into(),
        };
        // Des images d'un octet, aux grains 102, 106 et 108 ; départ à 2 s (grain 100), fin à 2,2 s (110).
        let one = |l: &[u64]| {
            let (tx, rx) = sync_channel(SPARE);
            l.iter().for_each(|i| tx.send((*i, Arc::new(vec![*i as u8]))).unwrap());
            let (j, mut out) = (job(2_200_000_000), Vec::new());
            drop(tx);
            write(|t| rx.recv_timeout(t), &v, (0, 2_000_000_000), &[0], || 0, &j, &mut out).unwrap();
            (out, j.lost.load(Ordering::Relaxed))
        };
        assert_eq!(one(&[98, 102, 106, 108]), (vec![102, 102, 102, 106, 108], 2));
        assert_eq!(one(&[100, 102]), (vec![100, 102, 102, 102, 102], 3));
        assert_eq!(one(&[]), (vec![0; 5], 5));
        // Le programme continue après la fin.
        assert_eq!(one(&[100, 102, 104, 106, 108, 110, 112]), (vec![100, 102, 104, 106, 108], 0));
    }

    const HD: Video = Video { width: 1920, height: 1080, rate: (25, 1), interlaced: true };

    fn web() -> Value {
        json!({ "id": "web", "kind": "video", "rate": 8, "size": "1920×1080", "fps": "25p", "ext": "mp4", "ffmpeg":
            ["-vf", "scale=1920:1080", "-r", "25", "-c:v", "libx264", "-preset", "fast", "-pix_fmt", "yuv420p", "-b:v", "8M",
             "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2", "-movflags", "+faststart", "-f", "mp4"] })
    }

    fn xdcam() -> Value {
        json!({ "id": "hd", "kind": "video", "rate": 50, "size": "1920×1080", "fps": "50i", "ext": "mxf",
            "ffmpeg": ["-vf", "scale=1920:1080:interl=1", "-c:v", "mpeg2video", "-f", "mxf"] })
    }

    #[test]
    fn the_profile_of_each_file() {
        let all = [xdcam(), web()];
        assert_eq!(video(&all, "").unwrap()["id"], "web");
        assert_eq!(video(&all, "hd").unwrap()["id"], "hd");
        assert_eq!(upright(&all, "hd").unwrap()["id"], "web");
        assert!(upright(&all[..1], "hd").is_none() && audio(&all, "x").is_none());
        assert_eq!((rate(Some(&all[0])), rate(None)), (50e6, 1_152_000.0));
    }

    #[test]
    fn who_encodes() {
        assert_eq!(
            [pace(2, 8.0), pace(6, 8.0), pace(6, 5.0), pace(1, 0.0)],
            ["veryfast", "superfast", "ultrafast", "ultrafast"]
        );
        let say = |by| output(&web(), by).join(" ");
        assert!(say(By::Cpu("superfast")).contains("-c:v libx264 -preset superfast"));
        assert!(say(By::Card(1)).contains("-c:v h264_nvenc -preset p4 -gpu 1 -pix_fmt yuv420p -b:v 8M"));
        let prores = json!({ "ffmpeg": ["-c:v", "prores_ks", "-profile:v", "2", "-pix_fmt", "yuv422p10le"] });
        assert_eq!(
            output(&prores, By::Cpu("superfast")).join(" "),
            "-c:v prores_aw -vendor apl0 -profile:v 2 -pix_fmt yuv422p10le"
        );
        assert!(cardable(&web()) && !cardable(&xdcam()));
    }

    #[test]
    fn interlaced_or_not() {
        assert_eq!(filter(&xdcam(), &HD, false), "setfield=tff,scale=1920:1080:interl=1");
        assert_eq!(filter(&web(), &HD, false), "setfield=tff,bwdif=mode=send_frame:parity=tff,scale=1920:1080");
        assert!(filter(&web(), &HD, true).ends_with("scale=1080:1920"));
        let p50 = Video { rate: (50, 1), interlaced: false, ..HD };
        assert_eq!(filter(&xdcam(), &p50, false), "scale=1920:1080,fps=50,interlace=scan=tff:lowpass=complex");
        assert_eq!(filter(&web(), &p50, false), "scale=1920:1080");
    }

    #[test]
    fn a_file_is_made_from_raw_pictures_and_sound() {
        let dir = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.mp4");
        let pic = Pic::Flow("x".into(), HD, 0);
        let mut s = launch(&args(Some(&pic), true, Some(&web()), By::Cpu("veryfast")), &file, true, 0).unwrap();
        let mut second = s.second.take().unwrap();
        let t = std::thread::spawn(move || second.write_all(&vec![0u8; 48_000 * 8]));
        let line = strata_mxl::v210_stride(1920);
        for _ in 0..25 {
            s.first.write_all(&vec![0u8; line * 1080]).unwrap();
        }
        drop(s.first);
        t.join().unwrap().unwrap();
        assert!(s.child.wait().unwrap().success());
        tidy(&file).unwrap();
        let p = Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=codec_name,nb_frames,duration", "-of", "csv=p=0"])
            .arg(&file)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&p.stdout).to_string();
        assert!(said.contains("h264,1.0") && said.contains(",25") && said.contains("aac"), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
