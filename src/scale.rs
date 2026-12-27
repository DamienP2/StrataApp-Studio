//! La réduction des images : une image UYVY (ou une trame) vers un rectangle de l'image composée.
//!
//! Chaque source est gardée à trois tailles (entière, moitié, quart) : la plus proche est prise,
//! puis chaque ligne de sortie est la somme pondérée des lignes qu'elle couvre (vectorisée), et
//! chaque point celle des points qu'il couvre. À l'échelle exacte, la ligne est recopiée.
use std::ops::Range;

/// Une image, ou une trame, prête à être montrée.
#[derive(Default)]
pub struct Pic {
    /// Son instant (ns TAI, le début de son grain).
    pub t: u64,
    /// La taille de l'image entière.
    pub w: usize,
    pub h: usize,
    /// Une trame : 0 celle du haut, 1 celle du bas ; None : une image entière.
    pub field: Option<u8>,
    /// UYVY 8 bits, serrées : entière, moitié, quart (de la trame, ou de l'image). L'entière est
    /// vide quand personne n'en a besoin.
    pub levels: [Vec<u8>; 3],
    /// Le niveau entier est là.
    pub full: bool,
    /// Son timecode (heures, minutes, secondes, images), quand elle en porte un.
    pub tc: Option<[u8; 4]>,
}

impl Pic {
    /// Les lignes du niveau entier (une trame en a la moitié).
    pub fn lines(&self) -> usize {
        if self.field.is_some() {
            self.h / 2
        } else {
            self.h
        }
    }

    /// Un niveau : ses octets, sa largeur et ses lignes.
    fn level(&self, l: usize) -> (&[u8], usize, usize) {
        (&self.levels[l], (self.w >> l) & !1, self.lines() >> l)
    }
}

macro_rules! fast {
    ($(#[$m:meta])* $v:vis fn $name:ident($($a:ident : $t:ty),* $(,)?) $body:block) => {
        $(#[$m])*
        $v fn $name($($a: $t),*) {
            #[inline(always)]
            fn body($($a: $t),*) $body
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                unsafe fn avx2($($a: $t),*) { body($($a),*) }
                if std::arch::is_x86_feature_detected!("avx2") {
                    // SAFETY : AVX2 est là (vérifié juste avant).
                    return unsafe { avx2($($a),*) };
                }
            }
            body($($a),*)
        }
    };
}
pub(crate) use fast;

fast! {
    /// Deux lignes UYVY réduites de moitié dans les deux sens, en une.
    pub fn halve(a: &[u8], b: &[u8], out: &mut [u8]) {
        let (a, b) = (a.as_chunks::<8>().0, b.as_chunks::<8>().0);
        for ((p, q), o) in a.iter().zip(b).zip(out.as_chunks_mut::<4>().0) {
            let s = |i: usize, j: usize| ((p[i] as u16 + p[j] as u16 + q[i] as u16 + q[j] as u16 + 2) >> 2) as u8;
            *o = [s(0, 4), s(1, 3), s(2, 6), s(5, 7)];
        }
    }
}

fast! {
    fn add_first(row: &mut [u16], src: &[u8], w: u16) {
        for (r, s) in row.iter_mut().zip(src) {
            *r = *s as u16 * w;
        }
    }
}

fast! {
    fn add(row: &mut [u16], src: &[u8], w: u16) {
        for (r, s) in row.iter_mut().zip(src) {
            *r += *s as u16 * w;
        }
    }
}

fast! {
    fn narrow(row: &[u16], out: &mut [u8]) {
        for (o, r) in out.iter_mut().zip(row) {
            *o = (*r >> 8) as u8;
        }
    }
}

/// Les poids d'un axe : pour chaque point de sortie, son premier point de source et `taps` poids
/// (leur somme : 256).
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Axis {
    pub taps: usize,
    pub start: Vec<u32>,
    pub weight: Vec<u16>,
}

impl Axis {
    /// `n` points de sortie ; le point `i` tombe en `at + i × step` (en points de source, comptés
    /// au centre) ; `len` points de source.
    fn new(n: usize, at: f64, step: f64, len: usize) -> Axis {
        let reach = step.max(1.0);
        let len = len.max(1);
        let taps = ((2.0 * reach).ceil() as usize + 1).min(len);
        let (mut start, mut weight) = (Vec::with_capacity(n), Vec::with_capacity(n * taps));
        for i in 0..n {
            let c = at + i as f64 * step;
            let first = ((c - reach).ceil() as i64).clamp(0, (len - taps) as i64);
            let mut raw: Vec<f64> =
                (0..taps).map(|k| (1.0 - ((first + k as i64) as f64 - c).abs() / reach).max(0.0)).collect();
            let sum: f64 = raw.iter().sum();
            if sum <= 1e-6 {
                // Au bord : le point le plus proche.
                let near = (c.round() as i64 - first).clamp(0, taps as i64 - 1) as usize;
                raw = (0..taps).map(|k| if k == near { 1.0 } else { 0.0 }).collect();
            } else {
                raw.iter_mut().for_each(|w| *w /= sum);
            }
            // Arrondis sans que la somme bouge.
            let mut acc = 0.0;
            let mut said = 0u16;
            for r in &raw {
                acc += r * 256.0;
                let w = (acc.round() as u16).min(256) - said;
                said += w;
                weight.push(w);
            }
            if said < 256 {
                let k = weight.len() - 1;
                weight[k] += 256 - said;
            }
            start.push(first as u32);
        }
        // Autant de poids que nécessaire, pas plus (l'échelle exacte n'en a qu'un).
        let used = weight.chunks(taps).map(|w| w.iter().filter(|x| **x > 0).count()).max().unwrap_or(1);
        if used < taps {
            let mut out = Vec::with_capacity(n * used);
            for (s, w) in start.iter_mut().zip(weight.chunks(taps)) {
                let skip = w.iter().position(|x| *x > 0).unwrap_or(0).min(taps - used);
                *s += skip as u32;
                out.extend_from_slice(&w[skip..skip + used]);
            }
            return Axis { taps: used, start, weight: out };
        }
        Axis { taps, start, weight }
    }

    /// Chaque point de sortie est un point de source, à la suite ?
    fn exact(&self) -> bool {
        self.taps == 1 && self.start.windows(2).all(|w| w[1] == w[0] + 1)
    }
}

/// Où va une image dans l'image composée, en points : pair en x et en largeur.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Ce qui est pris de l'image : tout (des bandes noires autour), ou de quoi remplir.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit {
    #[cfg(test)]
    Whole,
    Fill,
}

/// La proportion d'une image de cette taille (la définition standard est en 16/9 anamorphosé).
fn aspect(w: usize, h: usize) -> f64 {
    if w == 720 && (h == 576 || h == 480 || h == 486) {
        16.0 / 9.0
    } else {
        w as f64 / h.max(1) as f64
    }
}

/// La place de l'image dans `at`, et ce qui en est pris (x, y, largeur, hauteur, de 0 à 1).
pub fn fit(at: Rect, w: usize, h: usize, how: Fit) -> (Rect, [f64; 4]) {
    if at.w == 0 || at.h == 0 || w == 0 || h == 0 {
        return (at, [0.0, 0.0, 1.0, 1.0]);
    }
    let (a, b) = (aspect(w, h), at.w as f64 / at.h as f64);
    // Moins d'un point et demi de bande : l'image prend toute la place.
    if (a / b - 1.0).abs() * at.w.max(at.h) as f64 <= 3.0 {
        return (at, [0.0, 0.0, 1.0, 1.0]);
    }
    match how {
        #[cfg(test)]
        Fit::Whole if a > b => {
            let nh = ((at.w as f64 / a).round() as usize).clamp(1, at.h);
            (Rect { y: at.y + (at.h - nh) / 2, h: nh, ..at }, [0.0, 0.0, 1.0, 1.0])
        }
        #[cfg(test)]
        Fit::Whole => {
            let nw = ((at.h as f64 * a / 2.0).round() as usize * 2).clamp(2, at.w);
            (Rect { x: at.x + (((at.w - nw) / 2) & !1), w: nw, ..at }, [0.0, 0.0, 1.0, 1.0])
        }
        Fit::Fill if a > b => (at, [(1.0 - b / a) / 2.0, 0.0, b / a, 1.0]),
        Fit::Fill => (at, [0.0, (1.0 - a / b) / 2.0, 1.0, a / b]),
    }
}

/// Les lignes de l'image composée qu'on écrit : toutes, ou celles d'une trame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Scan {
    pub first: usize,
    pub step: usize,
}

pub const ALL: Scan = Scan { first: 0, step: 1 };

/// Tout ce qui se calcule une fois pour une place et un format donnés.
#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    key: Key,
    level: usize,
    /// La première ligne de l'image composée que `scan` y écrit.
    y0: usize,
    rows: Axis,
    luma: Axis,
    chroma: Axis,
    exact: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Key {
    at: Rect,
    crop: [f64; 4],
    w: usize,
    h: usize,
    field: Option<u8>,
    full: bool,
    scan: Scan,
}

impl Plan {
    pub fn new(at: Rect, crop: [f64; 4], p: &Pic, scan: Scan) -> Plan {
        let key = Key { at, crop, w: p.w, h: p.h, field: p.field, full: p.full, scan };
        let (sw, sh) = (crop[2] * p.w as f64, crop[3] * p.h as f64);
        let (hx, vy) = (sw / at.w.max(1) as f64, sh / at.h.max(1) as f64);
        // Le pas d'une ligne à l'autre, en lignes de source (une trame n'en a qu'une sur deux).
        let lines = if p.field.is_some() { 2.0 } else { 1.0 };
        let vstep = scan.step as f64 * vy / lines;
        let fits =
            |l: usize| !p.levels[l].is_empty() && hx >= 0.99 * (1 << l) as f64 && vstep >= 0.99 * (1 << l) as f64;
        let level = if fits(2) {
            2
        } else if fits(1) || !p.full {
            1
        } else {
            0
        };
        let z = (1 << level) as f64;
        let y0 = at.y + (scan.first + scan.step - at.y % scan.step) % scan.step;
        let n = (at.y + at.h).saturating_sub(y0).div_ceil(scan.step);
        // Une ligne de l'image composée → l'image source → sa trame → le niveau pris ; toujours au
        // centre des points.
        let to_line = |y: f64| {
            let v = crop[1] * p.h as f64 + (y + 0.5 - at.y as f64) * vy;
            let k = match p.field {
                Some(f) => (v - 0.5 - f as f64) / 2.0,
                None => v - 0.5,
            };
            (k + 0.5) / z - 0.5
        };
        let (_, lw, lh) = p.level(level);
        let x0 = crop[0] * p.w as f64;
        let rows = Axis::new(n, to_line(y0 as f64), vstep / z, lh);
        let luma = Axis::new(at.w, (x0 + 0.5 * hx) / z - 0.5, hx / z, lw);
        let chroma = Axis::new(at.w / 2, (x0 + hx) / (2.0 * z) - 0.5, hx / z, lw / 2);
        let exact =
            luma.exact() && chroma.exact() && luma.start.first() == chroma.start.first().map(|c| c * 2).as_ref();
        Plan { key, level, y0, rows, luma, chroma, exact }
    }

    /// Pose l'image dans les lignes `band` de l'image composée (`out` : ces lignes, `stride`
    /// octets chacune).
    pub fn draw(&self, p: &Pic, out: &mut [u8], stride: usize, band: Range<usize>, row: &mut Vec<u16>) {
        let (src, lw, lh) = p.level(self.level);
        let pitch = lw * 2;
        if lw == 0 || lh == 0 || src.len() < pitch * lh {
            return;
        }
        let at = self.key.at;
        row.resize(pitch, 0);
        for (i, first) in self.rows.start.iter().enumerate() {
            let y = self.y0 + i * self.key.scan.step;
            if y < band.start {
                continue;
            }
            if y >= band.end {
                break;
            }
            let o = (y - band.start) * stride + at.x * 2;
            let Some(dst) = out.get_mut(o..o + at.w * 2) else { break };
            let line = |k: usize| &src[(*first as usize + k) * pitch..][..pitch];
            let w = &self.rows.weight[i * self.rows.taps..][..self.rows.taps];
            if self.rows.taps == 1 && self.exact {
                let a = self.luma.start[0] as usize * 2;
                dst.copy_from_slice(&line(0)[a..a + at.w * 2]);
                continue;
            }
            add_first(row, line(0), w[0]);
            for (k, w) in w.iter().enumerate().skip(1) {
                if *w > 0 {
                    add(row, line(k), *w);
                }
            }
            if self.exact {
                let a = self.luma.start[0] as usize * 2;
                narrow(&row[a..a + at.w * 2], dst);
            } else {
                self.across(row, dst);
            }
        }
    }

    fn across(&self, row: &[u16], dst: &mut [u8]) {
        let (yt, ct) = (self.luma.taps, self.chroma.taps);
        let (yw, cw) = (self.luma.weight.chunks_exact(yt), self.chroma.weight.chunks_exact(ct));
        for ((d, s), w) in dst.as_chunks_mut::<2>().0.iter_mut().zip(&self.luma.start).zip(yw) {
            let from = &row[*s as usize * 2..][..yt * 2];
            let v: u32 = from.as_chunks::<2>().0.iter().zip(w).map(|(p, w)| p[1] as u32 * *w as u32).sum();
            d[1] = ((v + 32768) >> 16).min(255) as u8;
        }
        for ((d, s), w) in dst.as_chunks_mut::<4>().0.iter_mut().zip(&self.chroma.start).zip(cw) {
            let from = &row[*s as usize * 4..][..ct * 4];
            let (mut u, mut v) = (0u32, 0u32);
            for (p, w) in from.as_chunks::<4>().0.iter().zip(w) {
                u += p[0] as u32 * *w as u32;
                v += p[2] as u32 * *w as u32;
            }
            d[0] = ((u + 32768) >> 16).min(255) as u8;
            d[2] = ((v + 32768) >> 16).min(255) as u8;
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Une image de test : la luminance suit la colonne et la ligne de l'image entière.
    pub fn pic(w: usize, h: usize, field: Option<u8>, f: impl Fn(usize, usize) -> [u8; 3]) -> Pic {
        let lines = if field.is_some() { h / 2 } else { h };
        let mut full = vec![0u8; w * lines * 2];
        for l in 0..lines {
            let y = field.map_or(l, |p| l * 2 + p as usize);
            for x in 0..w {
                let c = f(x, y);
                full[(l * w + x) * 2 + 1] = c[0];
                full[(l * w + x) * 2] = if x % 2 == 0 { c[1] } else { c[2] };
            }
        }
        let mut p = Pic { w, h, field, levels: [full, vec![], vec![]], full: true, ..Pic::default() };
        for l in 1..3 {
            let (pw, pl) = (w >> (l - 1), lines >> (l - 1));
            let (ow, ol) = (w >> l, lines >> l);
            let mut out = vec![0u8; ow * ol * 2];
            for (y, o) in out.chunks_exact_mut(ow * 2).enumerate() {
                let s = &p.levels[l - 1];
                assert!(y * 2 + 1 < pl);
                halve(&s[y * 2 * pw * 2..][..pw * 2], &s[(y * 2 + 1) * pw * 2..][..pw * 2], o);
            }
            p.levels[l] = out;
        }
        p
    }

    fn draw(p: &Pic, at: Rect, how: Fit, scan: Scan, w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 2];
        let (r, c) = fit(at, p.w, p.h, how);
        Plan::new(r, c, p, scan).draw(p, &mut out, w * 2, 0..h, &mut Vec::new());
        out
    }

    #[test]
    fn at_its_own_size_the_picture_is_the_same() {
        let p = pic(64, 32, None, |x, y| [(x * 3 + y) as u8, x as u8, y as u8]);
        let at = Rect { x: 0, y: 0, w: 64, h: 32 };
        assert_eq!(draw(&p, at, Fit::Whole, ALL, 64, 32), p.levels[0]);
        // La moitié exacte : le niveau du dessous, tel quel.
        assert_eq!(draw(&p, Rect { w: 32, h: 16, ..at }, Fit::Whole, ALL, 32, 16), p.levels[1]);
    }

    #[test]
    fn the_two_fields_weave_back_into_the_picture() {
        let f = |x: usize, y: usize| [(x + y * 5) as u8, 100, 90];
        let (a, b, whole) = (pic(64, 32, Some(0), f), pic(64, 32, Some(1), f), pic(64, 32, None, f));
        let at = Rect { x: 0, y: 0, w: 64, h: 32 };
        let mut out = vec![0u8; 64 * 32 * 2];
        for (p, first) in [(&a, 0), (&b, 1)] {
            let scan = Scan { first, step: 2 };
            Plan::new(at, [0.0, 0.0, 1.0, 1.0], p, scan).draw(p, &mut out, 128, 0..32, &mut Vec::new());
        }
        assert_eq!(out, whole.levels[0]);
    }

    #[test]
    fn a_flat_picture_stays_flat_at_any_size() {
        let p = pic(192, 108, Some(1), |_, _| [180, 60, 200]);
        for (w, h) in [(50, 28), (64, 36), (100, 57), (300, 170), (192, 108)] {
            for scan in [ALL, Scan { first: 1, step: 2 }] {
                let out = draw(&p, Rect { x: 0, y: 0, w, h }, Fit::Fill, scan, w, h);
                for y in (scan.first..h).step_by(scan.step) {
                    for px in out[y * w * 2..(y + 1) * w * 2].as_chunks::<4>().0 {
                        assert!(
                            px[1].abs_diff(180) < 2 && px[0].abs_diff(60) < 2 && px[2].abs_diff(200) < 2,
                            "{w}×{h} {px:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_ramp_keeps_its_place_when_reduced() {
        // La luminance dit la ligne : réduite par trois, chaque ligne vaut le centre des siennes.
        for field in [None, Some(0), Some(1)] {
            let p = pic(96, 240, field, |_, y| [y as u8, 128, 128]);
            let out = draw(&p, Rect { x: 0, y: 0, w: 32, h: 80 }, Fit::Fill, ALL, 32, 80);
            for y in 4..76 {
                let want = y as f64 * 3.0 + 1.0;
                assert!(
                    (out[y * 64 + 1] as f64 - want).abs() <= 1.5,
                    "{field:?} line {y}: {} for {want}",
                    out[y * 64 + 1]
                );
            }
        }
    }

    #[test]
    fn the_picture_keeps_its_shape() {
        let at = Rect { x: 0, y: 0, w: 640, h: 330 };
        let (r, _) = fit(at, 1920, 1080, Fit::Whole);
        assert_eq!((r.w, r.h), (586, 330));
        assert!(r.x % 2 == 0);
        let (r, c) = fit(at, 1920, 1080, Fit::Fill);
        assert_eq!(r, at);
        assert!((c[3] - 0.9167).abs() < 0.001 && c[2] == 1.0);
        let (r, _) = fit(Rect { x: 0, y: 0, w: 640, h: 360 }, 720, 576, Fit::Whole);
        assert_eq!((r.w, r.h), (640, 360));
    }
}
