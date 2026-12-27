//! Тональные палитры из цвета обоев. Упрощённый аналог M3: CIELAB LCh вместо HCT.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seed {
    /// Оттенок в радианах.
    pub hue: f32,
    pub chroma: f32,
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round() as u8
}

const EPS: f32 = 216.0 / 24389.0;
const KAPPA: f32 = 24389.0 / 27.0;

/// Возвращает (L, a, b).
fn lab(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(linear);
    let x = (0.412_456 * r + 0.357_576 * g + 0.180_437 * b) / 0.950_47;
    let y = 0.212_673 * r + 0.715_152 * g + 0.072_175 * b;
    let z = (0.019_334 * r + 0.119_192 * g + 0.950_304 * b) / 1.088_83;
    let f = |t: f32| {
        if t > EPS {
            t.cbrt()
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

/// Цвет заданного тона (0..100). Насыщенность снижается, пока цвет не влезет в sRGB.
pub fn tone(hue: f32, chroma: f32, tone: f32) -> [u8; 3] {
    // На краях шкалы оттенка нет; без этого допуск гаммы даёт почти-чёрный.
    if tone <= 0.0 {
        return [0; 3];
    }
    if tone >= 100.0 {
        return [255; 3];
    }
    let mut c = chroma.max(0.0);
    loop {
        let (a, b) = (c * hue.cos(), c * hue.sin());
        let fy = (tone + 16.0) / 116.0;
        let inverse = |f: f32| {
            if f * f * f > EPS {
                f * f * f
            } else {
                (116.0 * f - 16.0) / KAPPA
            }
        };
        let x = inverse(fy + a / 500.0) * 0.950_47;
        let y = inverse(fy);
        let z = inverse(fy - b / 200.0) * 1.088_83;
        let rgb = [
            3.240_454 * x - 1.537_138 * y - 0.498_531 * z,
            -0.969_266 * x + 1.876_011 * y + 0.041_556 * z,
            0.055_643 * x - 0.204_026 * y + 1.057_225 * z,
        ];
        if c <= 0.0 || rgb.iter().all(|v| (-0.001..=1.001).contains(v)) {
            return rgb.map(encode);
        }
        c = (c - 1.0).max(0.0);
    }
}

/// Преобладающий насыщенный оттенок. Для серой картинки chroma = 0.
pub fn seed(pixels: impl Iterator<Item = [u8; 3]>) -> Seed {
    const BINS: usize = 36;
    let mut weight = [0.0f32; BINS];
    let mut sin = [0.0f32; BINS];
    let mut cos = [0.0f32; BINS];
    let mut count = [0usize; BINS];
    let (mut total, mut colored) = (0usize, 0usize);
    for pixel in pixels {
        total += 1;
        let (l, a, b) = lab(pixel);
        let chroma = a.hypot(b);
        if chroma < 8.0 || !(10.0..=95.0).contains(&l) {
            continue;
        }
        colored += 1;
        let hue = b.atan2(a);
        let turn = hue.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        let bin = ((turn * BINS as f32) as usize).min(BINS - 1);
        weight[bin] += chroma;
        sin[bin] += hue.sin() * chroma;
        cos[bin] += hue.cos() * chroma;
        count[bin] += 1;
    }
    if colored * 100 < total.max(1) {
        return Seed {
            hue: 0.0,
            chroma: 0.0,
        };
    }
    let around = |i: usize| [(i + BINS - 1) % BINS, i, (i + 1) % BINS];
    let score = |i: usize| around(i).iter().map(|&j| weight[j]).sum::<f32>();
    let best = (0..BINS)
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))
        .unwrap_or(0);
    let near = around(best);
    let s: f32 = near.iter().map(|&j| sin[j]).sum();
    let c: f32 = near.iter().map(|&j| cos[j]).sum();
    let n: usize = near.iter().map(|&j| count[j]).sum();
    Seed {
        hue: s.atan2(c),
        chroma: (score(best) / n.max(1) as f32).max(30.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_is_neutral() {
        assert_eq!(seed([[128, 128, 128]; 50].into_iter()).chroma, 0.0);
    }

    #[test]
    fn tone_extremes() {
        assert_eq!(tone(1.0, 40.0, 100.0), [255, 255, 255]);
        assert_eq!(tone(1.0, 40.0, 0.0), [0, 0, 0]);
    }

    #[test]
    fn keeps_blue_hue() {
        let s = seed([[30, 90, 220]; 50].into_iter());
        let [r, _, b] = tone(s.hue, s.chroma, 50.0);
        assert!(b > r);
    }
}
