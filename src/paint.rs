//! Le dessin (comme dans Multiview) : fonds, textes, pictogrammes, en UYVY 8 bits (BT.709). L'écran de contrôle et les
//! touches des Stream Deck s'en servent.
use std::{collections::HashMap, ops::Range, sync::OnceLock};

use fontdue::{Font, FontSettings};

/// Une couleur : Y, Cb, Cr.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color(pub u8, pub u8, pub u8);

/// Du RVB (`0xRRGGBB`) en BT.709, plage légale.
pub const fn rgb(c: u32) -> Color {
    let (r, g, b) = (((c >> 16) & 255) as f64 / 255.0, ((c >> 8) & 255) as f64 / 255.0, (c & 255) as f64 / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    Color((16.5 + 219.0 * y) as u8, (128.5 + 224.0 * (b - y) / 1.8556) as u8, (128.5 + 224.0 * (r - y) / 1.5748) as u8)
}

pub const WHITE: Color = rgb(0xffffff);
#[cfg(test)]
const BLACK: Color = rgb(0);

/// Une forme à poser : sa couverture (0 à 255), point par point.
#[derive(Clone, Default)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Inter, demi-gras.
    Semi,
    /// Inter, gras.
    Bold,
}

fn font(f: Face) -> &'static Font {
    static F: OnceLock<[Font; 2]> = OnceLock::new();
    let load = |b: &[u8]| {
        Font::from_bytes(b, FontSettings { scale: 60.0, ..Default::default() }).expect("the built-in fonts are valid")
    };
    let all = F.get_or_init(|| {
        [load(include_bytes!("../fonts/inter-600.ttf")), load(include_bytes!("../fonts/inter-700.ttf"))]
    });
    &all[f as usize]
}

struct Glyph {
    m: Mask,
    dx: i32,
    /// Du haut du glyphe à la ligne de base.
    up: i32,
    advance: f32,
}

/// Les lettres et les pictogrammes déjà dessinés, à leur taille.
#[derive(Default)]
pub struct Cache {
    glyphs: HashMap<(Face, u32, char), Glyph>,
    icons: HashMap<(Icon, usize), Mask>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Left,
    Right,
    Redo,
    Undo,
    Star,
    Stop,
    Start,
    Auto,
    Hold,
    Live,
    Now,
    Power,
    Screen,
    Music,
    Check,
    Warn,
}

impl Cache {
    fn glyph(&mut self, f: Face, px: f32, c: char) -> &Glyph {
        if self.glyphs.len() > 4000 {
            self.glyphs.clear();
        }
        self.glyphs.entry((f, (px * 8.0) as u32, c)).or_insert_with(|| {
            let fnt = font(f);
            // Un caractère que la police n'a pas : une espace, pas un carré.
            let c = if c != ' ' && fnt.lookup_glyph_index(c) == 0 { ' ' } else { c };
            let (m, a) = fnt.rasterize(c, px);
            Glyph {
                m: Mask { w: m.width, h: m.height, a },
                dx: m.xmin,
                up: m.height as i32 + m.ymin,
                advance: m.advance_width,
            }
        })
    }

    pub fn width(&mut self, f: Face, px: f32, spacing: f32, s: &str) -> f32 {
        s.chars().map(|c| self.glyph(f, px, c).advance + spacing).sum()
    }

    /// Le texte, coupé avec « … » s'il est plus large que `max`.
    pub fn clip(&mut self, f: Face, px: f32, spacing: f32, s: &str, max: f32) -> String {
        if self.width(f, px, spacing, s) <= max {
            return s.to_string();
        }
        let dots = self.width(f, px, spacing, "…");
        let (mut out, mut w) = (String::new(), dots);
        for c in s.chars() {
            w += self.glyph(f, px, c).advance + spacing;
            if w > max {
                break;
            }
            out.push(c);
        }
        out.truncate(out.trim_end().len());
        out.push('…');
        out
    }

    /// Le texte en lignes de `max` au plus ; la dernière finit par « … » s'il en faudrait plus que `most`.
    pub fn wrap(&mut self, f: Face, px: f32, s: &str, max: f32, most: usize) -> Vec<String> {
        let mut l: Vec<String> = vec![String::new()];
        for w in s.split_whitespace() {
            let last = l.last_mut().unwrap();
            let one = if last.is_empty() { w.to_string() } else { format!("{last} {w}") };
            if last.is_empty() || self.width(f, px, 0.0, &one) <= max {
                *last = one;
            } else {
                l.push(w.into());
            }
        }
        if l.len() > most {
            let rest = l.split_off(most - 1).join(" ");
            l.push(rest);
        }
        l.into_iter().map(|x| self.clip(f, px, 0.0, &x, max)).collect()
    }

    fn icon(&mut self, i: Icon, size: usize) -> &Mask {
        self.icons.entry((i, size)).or_insert_with(|| {
            // Dessinés dans un carré de 24, comme ceux de l'interface.
            let ring = |r: f32, from: f32, to: f32| -> Vec<[f32; 4]> {
                let at = |i: f32| {
                    let a = (from + (to - from) * i / 24.0).to_radians();
                    [12.0 + r * a.cos(), 12.0 + r * a.sin()]
                };
                (0..24).map(|i| [at(i as f32), at(i as f32 + 1.0)]).map(|[a, b]| [a[0], a[1], b[0], b[1]]).collect()
            };
            let l: Vec<[f32; 4]> = match i {
                Icon::Left => vec![[19.0, 12.0, 5.0, 12.0], [5.0, 12.0, 11.0, 6.0], [5.0, 12.0, 11.0, 18.0]],
                Icon::Right => vec![[5.0, 12.0, 19.0, 12.0], [19.0, 12.0, 13.0, 6.0], [19.0, 12.0, 13.0, 18.0]],
                Icon::Redo => {
                    let mut l = ring(8.5, -140.0, 170.0);
                    l.extend([[3.5, 3.5, 3.5, 8.5], [3.5, 8.5, 8.5, 8.5]]);
                    l
                }
                Icon::Undo => {
                    vec![
                        [9.0, 14.0, 4.0, 9.0],
                        [4.0, 9.0, 9.0, 4.0],
                        [4.0, 9.0, 15.0, 9.0],
                        [15.0, 9.0, 20.0, 14.0],
                        [20.0, 14.0, 15.0, 19.5],
                        [15.0, 19.5, 11.0, 19.5],
                    ]
                }
                Icon::Star => {
                    let p = |i: usize| {
                        let (r, a) =
                            (if i.is_multiple_of(2) { 9.5 } else { 3.2 }, (i as f32 * 45.0 - 90.0).to_radians());
                        [12.0 + r * a.cos(), 12.0 + r * a.sin()]
                    };
                    (0..8).map(|i| [p(i), p(i + 1)]).map(|[a, b]| [a[0], a[1], b[0], b[1]]).collect()
                }
                Icon::Stop => (0..12).map(|i| [6.5, 6.5 + i as f32, 17.5, 6.5 + i as f32]).collect(),
                Icon::Start => (0..9).flat_map(|i| ring(i as f32, 0.0, 360.0)).collect(),
                Icon::Auto => vec![
                    [4.0, 20.0, 15.0, 9.0],
                    [18.0, 2.5, 18.0, 6.5],
                    [16.0, 4.5, 20.0, 4.5],
                    [20.0, 11.0, 20.0, 14.0],
                    [18.5, 12.5, 21.5, 12.5],
                    [9.0, 3.5, 9.0, 6.5],
                    [7.5, 5.0, 10.5, 5.0],
                ],
                Icon::Hold => vec![
                    [3.0, 4.5, 21.0, 4.5],
                    [21.0, 4.5, 21.0, 19.5],
                    [21.0, 19.5, 3.0, 19.5],
                    [3.0, 19.5, 3.0, 4.5],
                    [3.5, 17.0, 9.0, 11.0],
                    [9.0, 11.0, 13.0, 15.0],
                    [13.0, 15.0, 16.0, 12.5],
                    [16.0, 12.5, 20.5, 17.0],
                ],
                Icon::Live => {
                    let mut l = ring(5.5, -45.0, 45.0);
                    l.extend(ring(5.5, 135.0, 225.0));
                    l.extend(ring(9.5, -45.0, 45.0));
                    l.extend(ring(9.5, 135.0, 225.0));
                    l.push([12.0, 12.0, 12.01, 12.0]);
                    l
                }
                Icon::Power => {
                    let mut l = ring(8.0, -50.0, 230.0);
                    l.push([12.0, 3.0, 12.0, 11.5]);
                    l
                }
                Icon::Screen => vec![
                    [3.0, 4.0, 21.0, 4.0],
                    [21.0, 4.0, 21.0, 16.0],
                    [21.0, 16.0, 3.0, 16.0],
                    [3.0, 16.0, 3.0, 4.0],
                    [12.0, 16.0, 12.0, 20.5],
                    [8.0, 20.5, 16.0, 20.5],
                ],
                Icon::Music => {
                    // Les deux notes : l'anneau, déplacé.
                    let note = |x: f32, y: f32| {
                        ring(2.6, 0.0, 360.0)
                            .into_iter()
                            .map(move |[a, b, c, d]| [a + x - 12.0, b + y - 12.0, c + x - 12.0, d + y - 12.0])
                    };
                    let mut l: Vec<_> = note(6.4, 18.0).chain(note(17.4, 16.0)).collect();
                    l.extend([[9.0, 18.0, 9.0, 5.5], [9.0, 5.5, 20.0, 3.5], [20.0, 3.5, 20.0, 16.0]]);
                    l
                }
                Icon::Check => vec![[4.5, 12.5, 9.5, 17.5], [9.5, 17.5, 19.5, 7.0]],
                Icon::Warn => vec![
                    [12.0, 3.5, 21.5, 20.0],
                    [21.5, 20.0, 2.5, 20.0],
                    [2.5, 20.0, 12.0, 3.5],
                    [12.0, 9.5, 12.0, 13.5],
                    [12.0, 16.8, 12.01, 16.8],
                ],
                Icon::Now => vec![
                    [13.0, 2.5, 4.0, 13.5],
                    [4.0, 13.5, 11.5, 13.5],
                    [11.5, 13.5, 10.5, 21.5],
                    [10.5, 21.5, 20.0, 10.0],
                    [20.0, 10.0, 12.5, 10.0],
                    [12.5, 10.0, 13.0, 2.5],
                ],
            };
            let k = size as f32 / 24.0;
            let l: Vec<([f32; 4], f32)> = l.iter().map(|s| (s.map(|v| v * k), k)).collect();
            strokes(size, size, &l)
        })
    }
}

/// Des traits à bouts ronds (x1, y1, x2, y2, demi-épaisseur).
pub fn strokes(w: usize, h: usize, l: &[([f32; 4], f32)]) -> Mask {
    let mut m = Mask { w, h, a: vec![0; w * h] };
    for ([x1, y1, x2, y2], half) in l {
        let (dx, dy) = (x2 - x1, y2 - y1);
        let len = (dx * dx + dy * dy).max(1e-6);
        let r = half + 1.0;
        let xs = ((x1.min(*x2) - r).max(0.0) as usize)..((x1.max(*x2) + r + 1.0).max(0.0) as usize).min(w);
        let ys = ((y1.min(*y2) - r).max(0.0) as usize)..((y1.max(*y2) + r + 1.0).max(0.0) as usize).min(h);
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((px - x1) * dx + (py - y1) * dy) / len).clamp(0.0, 1.0);
                let d = (px - x1 - t * dx).hypot(py - y1 - t * dy);
                let c = ((half + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                let o = &mut m.a[y * w + x];
                *o = (*o).max(c);
            }
        }
    }
    m
}

/// Où se place un texte par rapport à son point.
#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Une bande de lignes de l'image composée ; tout ce qui en sort est coupé.
pub struct Canvas<'a> {
    pub px: &'a mut [u8],
    /// Points par ligne.
    pub w: usize,
    pub band: Range<usize>,
    /// Le rectangle hors duquel rien n'est posé (x, y, x fin, y fin).
    pub clip: [i32; 4],
}

impl<'a> Canvas<'a> {
    pub fn new(px: &'a mut [u8], w: usize, band: Range<usize>) -> Canvas<'a> {
        let clip = [0, 0, w as i32, i32::MAX];
        Canvas { px, w, band, clip }
    }

    /// Les lignes de [y, y + h) que la bande et le cadre laissent.
    fn lines(&self, y: i32, h: i32) -> Range<i32> {
        y.max(self.clip[1]).max(self.band.start as i32)..(y + h).min(self.clip[3]).min(self.band.end as i32)
    }

    fn row(&mut self, y: i32) -> &mut [u8] {
        let s = self.w * 2;
        let o = (y as usize - self.band.start) * s;
        &mut self.px[o..o + s]
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color) {
        self.shade(x, y, w, h, c, 255);
    }

    /// Un rectangle, plus ou moins opaque.
    pub fn shade(&mut self, x: i32, y: i32, w: i32, h: i32, c: Color, a: u8) {
        let (x0, x1) = (x.max(self.clip[0]).max(0), (x + w).min(self.clip[2]).min(self.w as i32));
        if x1 <= x0 {
            return;
        }
        let (x0, x1) = (x0 as usize, x1 as usize);
        for y in self.lines(y, h) {
            flat(self.row(y), x0, x1, c, a);
        }
    }

    /// Un rectangle aux coins ronds (haut gauche, haut droite, bas droite, bas gauche).
    #[allow(clippy::too_many_arguments)]
    pub fn round(&mut self, x: i32, y: i32, w: i32, h: i32, r: [i32; 4], c: Color, a: u8) {
        let top = r[0].max(r[1]).min(h);
        let bottom = r[2].max(r[3]).min(h - top);
        self.shade(x, y + top, w, h - top - bottom, c, a);
        let rows = (0..top).map(|i| (y + i, i, r[0], r[1])).chain((0..bottom).map(|i| (y + h - 1 - i, i, r[3], r[2])));
        for (y, i, l, rr) in rows {
            if !self.lines(y, 1).contains(&y) {
                continue;
            }
            let (lc, rc) = (corner(l, i), corner(rr, i));
            self.shade(x + l, y, w - l - rr, 1, c, a);
            for (k, v) in lc.iter().enumerate() {
                self.shade(x + k as i32, y, 1, 1, c, mul(*v, a));
            }
            for (k, v) in rc.iter().enumerate() {
                self.shade(x + w - 1 - k as i32, y, 1, 1, c, mul(*v, a));
            }
        }
    }

    pub fn mask(&mut self, m: &Mask, x: i32, y: i32, c: Color) {
        let (x0, x1) = (x.max(self.clip[0]).max(0), (x + m.w as i32).min(self.clip[2]).min(self.w as i32));
        if x1 <= x0 {
            return;
        }
        for ly in self.lines(y, m.h as i32) {
            let from = (ly - y) as usize * m.w;
            let cov = &m.a[from + (x0 - x) as usize..from + (x1 - x) as usize];
            blend(self.row(ly), x0 as usize, cov, c);
        }
    }

    pub fn icon(&mut self, k: &mut Cache, i: Icon, x: f32, cy: f32, size: f32, c: Color) {
        let s = (size.round() as usize).max(4);
        self.mask(k.icon(i, s), x.round() as i32, (cy - s as f32 / 2.0).round() as i32, c);
    }

    /// Une ligne de texte, centrée en hauteur sur `cy` ; rend sa largeur.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        k: &mut Cache,
        f: Face,
        px: f32,
        spacing: f32,
        x: f32,
        cy: f32,
        align: Align,
        c: Color,
        s: &str,
    ) -> f32 {
        let w = k.width(f, px, spacing, s);
        let mut at = match align {
            Align::Left => x,
            Align::Center => x - (w - spacing) / 2.0,
            Align::Right => x - w + spacing,
        };
        // Les capitales d'Inter et des chiffres font 0,73 de la taille.
        let base = (cy + px * 0.364).round() as i32;
        if base + (px as i32) < self.band.start as i32 || base - (px as i32) * 2 > self.band.end as i32 {
            return w;
        }
        for ch in s.chars() {
            let g = k.glyph(f, px, ch);
            let step = g.advance + spacing;
            self.mask(&g.m, at.round() as i32 + g.dx, base - g.up, c);
            at += step;
        }
        w
    }
}

/// La couverture des `r` premiers points d'une ligne à `dy` du bord.
pub fn corner(r: i32, dy: i32) -> Vec<u8> {
    (0..r)
        .map(|i| {
            let (dx, dy) = (r as f32 - i as f32 - 0.5, r as f32 - dy as f32 - 0.5);
            if dy <= 0.0 {
                return 255;
            }
            ((r as f32 + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * 255.0) as u8
        })
        .collect()
}

fn mul(a: u8, b: u8) -> u8 {
    ((a as u16 * b as u16 + 127) / 255) as u8
}

#[inline(always)]
fn mix(from: u8, to: u8, a: u32) -> u8 {
    // a : 0 à 256.
    ((from as u32 * (256 - a) + to as u32 * a + 128) >> 8) as u8
}

/// Un trait horizontal de [x0, x1).
fn flat(row: &mut [u8], x0: usize, x1: usize, c: Color, a: u8) {
    let a = a as u32 + (a > 127) as u32;
    let (e0, e1) = (x0.next_multiple_of(2).min(x1), x1 & !1);
    // Un bord au milieu d'une paire : sa couleur à moitié.
    let mut half = |x: usize| {
        let p = x & !1;
        row[x * 2 + 1] = mix(row[x * 2 + 1], c.0, a);
        row[p * 2] = mix(row[p * 2], c.1, a / 2);
        row[p * 2 + 2] = mix(row[p * 2 + 2], c.2, a / 2);
    };
    if e0 != x0 {
        half(x0);
    }
    if e1 != x1 && e1 >= e0 {
        half(x1 - 1);
    }
    if e1 <= e0 {
        return;
    }
    let mid = &mut row[e0 * 2..e1 * 2];
    if a >= 256 {
        for p in mid.as_chunks_mut::<4>().0 {
            *p = [c.1, c.0, c.2, c.0];
        }
    } else {
        for p in mid.as_chunks_mut::<4>().0 {
            *p = [mix(p[0], c.1, a), mix(p[1], c.0, a), mix(p[2], c.2, a), mix(p[3], c.0, a)];
        }
    }
}

/// Une ligne de couverture posée à partir de `x`.
fn blend(row: &mut [u8], x: usize, cov: &[u8], c: Color) {
    for (i, v) in cov.iter().enumerate() {
        if *v == 0 {
            continue;
        }
        let a = *v as u32 + (*v > 127) as u32;
        let p = x + i;
        row[p * 2 + 1] = mix(row[p * 2 + 1], c.0, a);
        let q = (p & !1) * 2;
        row[q] = mix(row[q], c.1, a / 2);
        row[q + 2] = mix(row[q + 2], c.2, a / 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(b: &[u8], w: usize, x: usize, y: usize) -> u8 {
        b[(y * w + x) * 2 + 1]
    }

    #[test]
    fn colors_are_bt709() {
        assert_eq!(WHITE, Color(235, 128, 128));
        assert_eq!(BLACK, Color(16, 128, 128));
        let r = rgb(0xff0000);
        assert!(r.0.abs_diff(63) < 2 && r.1.abs_diff(102) < 2 && r.2.abs_diff(240) < 2, "{r:?}");
    }

    #[test]
    fn a_band_only_gets_its_lines() {
        let mut whole = vec![0u8; 64 * 32 * 2];
        let mut parts = vec![0u8; 64 * 32 * 2];
        let draw = |cv: &mut Canvas| {
            let mut k = Cache::default();
            cv.round(3, 2, 40, 27, [8, 0, 5, 3], WHITE, 200);
            cv.text(&mut k, Face::Bold, 14.0, 0.4, 32.0, 16.0, Align::Center, rgb(0xff8800), "PGM");
            cv.icon(&mut k, Icon::Redo, 40.0, 12.0, 18.0, WHITE);
        };
        draw(&mut Canvas::new(&mut whole, 64, 0..32));
        let (a, b) = parts.split_at_mut(64 * 2 * 13);
        draw(&mut Canvas::new(a, 64, 0..13));
        draw(&mut Canvas::new(b, 64, 13..32));
        assert!(whole == parts);
        assert_eq!(at(&whole, 64, 0, 0), 0);
        assert!(at(&whole, 64, 20, 4) > 100);
    }

    #[test]
    fn text_is_centered_and_cut_to_its_place() {
        let mut k = Cache::default();
        let mut b = vec![0u8; 200 * 40 * 2];
        Canvas::new(&mut b, 200, 0..40).text(&mut k, Face::Bold, 20.0, 0.0, 100.0, 20.0, Align::Center, WHITE, "HHHH");
        let lit = |x: usize| (0..40).any(|y| at(&b, 200, x, y) > 40);
        let (l, r) = ((0..200).find(|x| lit(*x)).unwrap(), (0..200).rfind(|x| lit(*x)).unwrap());
        assert!((l as i32 + r as i32 - 199).abs() <= 3, "{l}..{r}");
        let rows: Vec<usize> = (0..40).filter(|y| (0..200).any(|x| at(&b, 200, x, *y) > 40)).collect();
        assert!((rows[0] as i32 + rows[rows.len() - 1] as i32 - 39).abs() <= 2, "{rows:?}");
        let s = k.clip(Face::Bold, 20.0, 0.0, "UN NOM BEAUCOUP TROP LONG", 100.0);
        assert!(s.ends_with('…') && k.width(Face::Bold, 20.0, 0.0, &s) <= 100.0, "{s}");
        assert_eq!(k.clip(Face::Bold, 20.0, 0.0, "CAM 1", 100.0), "CAM 1");
    }
}
