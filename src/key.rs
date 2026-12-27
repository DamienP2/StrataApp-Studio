//! L'incrustation de l'habillage : une image v210 (déjà multipliée par sa transparence) et sa key (la transparence en
//! luminance, plage légale) sur l'image du plateau, en 10 bits.

/// Un bloc v210 : six points, douze composantes (Cb Y Cr Y…).
#[inline(always)]
fn unpack(b: &[u8; 16]) -> [i32; 12] {
    let w = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mut o = [0i32; 12];
    for k in 0..4 {
        let v = w(k * 4);
        o[k * 3] = (v & 0x3ff) as i32;
        o[k * 3 + 1] = (v >> 10 & 0x3ff) as i32;
        o[k * 3 + 2] = (v >> 20 & 0x3ff) as i32;
    }
    o
}

#[inline(always)]
fn pack(o: &[i32; 12]) -> [u8; 16] {
    let mut b = [0u8; 16];
    for k in 0..4 {
        let v = o[k * 3] as u32 | (o[k * 3 + 1] as u32) << 10 | (o[k * 3 + 2] as u32) << 20;
        b[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// Une ligne : `back` devient l'image avec l'habillage par-dessus.
fn line(back: &mut [u8], fill: &[u8], key: &[u8]) {
    let (b, f, k) = (back.as_chunks_mut::<16>().0, fill.as_chunks::<16>().0, key.as_chunks::<16>().0);
    for ((b, f), k) in b.iter_mut().zip(f).zip(k) {
        let k = unpack(k);
        // Rien ici : le cas de presque toute l'image.
        if k[1] <= 64 && k[3] <= 64 && k[5] <= 64 && k[7] <= 64 && k[9] <= 64 && k[11] <= 64 {
            continue;
        }
        let (mut p, f) = (unpack(b), unpack(f));
        for i in 0..12 {
            // Cb Y Cr Y : la couleur prend la transparence du point qui la porte.
            let luma = i % 2 == 1;
            let a = k[if luma { i } else { i / 4 * 4 + 1 }].clamp(64, 940) - 64;
            let zero = if luma { 64 } else { 512 };
            p[i] = (f[i] + ((p[i] - zero) * (876 - a) + if p[i] < zero { -438 } else { 438 }) / 876).clamp(4, 1019);
        }
        *b = pack(&p);
    }
}

/// Toute l'image (des lignes de `stride` octets), sur deux fils.
pub fn over(back: &mut [u8], fill: &[u8], key: &[u8], stride: usize) {
    if stride == 0 || back.len() != fill.len() || back.len() != key.len() {
        return;
    }
    let half = back.len() / stride / 2 * stride;
    let ((a, b), (fa, fb), (ka, kb)) = (back.split_at_mut(half), fill.split_at(half), key.split_at(half));
    let run = |b: &mut [u8], f: &[u8], k: &[u8]| {
        for ((b, f), k) in b.chunks_mut(stride).zip(f.chunks(stride)).zip(k.chunks(stride)) {
            line(b, f, k);
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| run(a, fa, ka));
        run(b, fb, kb);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(y: i32, cb: i32, cr: i32) -> Vec<u8> {
        pack(&[cb, y, cr, y, cb, y, cr, y, cb, y, cr, y]).repeat(8)
    }

    #[test]
    fn a_block_goes_there_and_back() {
        let o = [1, 200, 3, 400, 5, 600, 7, 800, 9, 1000, 11, 1023];
        assert_eq!(unpack(&pack(&o)), o);
    }

    #[test]
    fn a_graphic_is_laid_over() {
        let back = flat(500, 400, 600);
        let mut b = back.clone();
        // Transparent : l'image ne bouge pas d'un bit.
        over(&mut b, &flat(64, 512, 512), &flat(64, 512, 512), 64);
        assert_eq!(b, back);
        // Opaque : l'habillage seul.
        over(&mut b, &flat(700, 300, 650), &flat(940, 512, 512), 64);
        assert_eq!(b, flat(700, 300, 650));
        // À moitié : la moitié de chacun.
        let mut b = back;
        over(&mut b, &flat(64 + 200, 512, 512), &flat(64 + 438, 512, 512), 64);
        let p = unpack(b[..16].try_into().unwrap());
        assert_eq!((p[1], p[0], p[2]), (64 + 200 + 218, 456, 556));
    }
}
