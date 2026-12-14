//! Grid is a 30-second silent loop. All outputs sample one clock, so a slow
//! display can skip straight to the current scene without simulating missed frames.
mod desktop;
mod letters;
mod themes;

use crate::raster::Rasterizer;
use std::{sync::LazyLock, time::Duration};

pub const FPS: u32 = 30;

// Round up so a tick never reschedules itself for the same instant.
pub(crate) fn next_tick(elapsed: Duration) -> Duration {
    let frame = elapsed.subsec_nanos() as u64 * u64::from(FPS) / 1_000_000_000;
    let nanos = ((frame + 1) * 1_000_000_000).div_ceil(u64::from(FPS));
    Duration::from_secs(elapsed.as_secs()) + Duration::from_nanos(nanos)
}

const NIGHT: u32 = 0x13141c;
const ICE: u32 = 0xc0caf5;
const BLUE: u32 = 0x7aa2f7;
const GREEN: u32 = 0x9ece6a;
pub const LOGO: &str = include_str!("../../assets/logo.txt");

// Omarchy's stock text art packs two rows per character, with one blank row at the top.
static LOGO_CELLS: LazyLock<Vec<(usize, usize)>> = LazyLock::new(|| {
    let mut cells = Vec::new();
    for (row, line) in LOGO.lines().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            if matches!(ch, '▀' | '█') {
                cells.push((x, row * 2 - 1));
            }
            if matches!(ch, '▄' | '█') {
                cells.push((x, row * 2));
            }
        }
    }
    cells.sort_unstable();
    cells
});

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let t = ((t - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn tint(a: u32, b: u32, t: f32) -> u32 {
    let channel = |s: u32| mix(((a >> s) & 255) as f32, ((b >> s) & 255) as f32, t).round() as u32;
    channel(16) << 16 | channel(8) << 8 | channel(0)
}
fn word_width(text: &str) -> f32 {
    text.bytes()
        .map(|ch| letters::columns(ch).len() + 2)
        .sum::<usize>() as f32
        - 2.
}

struct Canvas<'a> {
    pixels: &'a mut [[u8; 4]],
    raster: &'a mut Rasterizer,
    width: usize,
    height: usize,
    scale: f32,
    left: f32,
    top: f32,
}

pub fn render(
    raster: &mut Rasterizer,
    pixels: &mut [u8],
    width: i32,
    height: i32,
    elapsed: Duration,
) {
    assert!(width > 0 && height > 0 && pixels.len() == width as usize * height as usize * 4);
    let scale = (width as f32 / 1920.).min(height as f32 / 1080.);
    let mut c = Canvas {
        pixels: pixels.as_chunks_mut::<4>().0,
        raster,
        width: width as usize,
        height: height as usize,
        scale,
        left: (width as f32 - 1920. * scale) * 0.5,
        top: (height as f32 - 1080. * scale) * 0.5,
    };
    let t = (elapsed.as_secs() % 30) as f32 + elapsed.subsec_nanos() as f32 * 1e-9;
    if !(5.75..18.).contains(&t) {
        c.clear(NIGHT);
    }
    if t < 5.75 {
        c.intro(t);
    } else if t < 18. {
        c.desktop(t);
    } else if t < 23.55 {
        c.titles(t);
    } else {
        c.relief(t);
    }
}

impl Canvas<'_> {
    fn clear(&mut self, color: u32) {
        self.pixels.fill((color | 0xff000000).to_le_bytes());
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let px = |x: f32| (self.left + x * self.scale).round() as usize;
        let py = |y: f32| (self.top + y * self.scale).round() as usize;
        let (x0, x1) = (px(x.max(0.)), px((x + w).min(1920.)).min(self.width));
        if x0 >= x1 {
            return;
        }
        let value = (color | 0xff000000).to_le_bytes();
        for row in py(y.max(0.))..py((y + h).min(1080.)).min(self.height) {
            let start = row * self.width;
            self.pixels[start + x0..start + x1].fill(value);
        }
    }

    fn border(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let line = (1. / self.scale).max(2.);
        self.rect(x, y, w, line, color);
        self.rect(x, y + h - line, w, line, color);
        self.rect(x, y, line, h, color);
        self.rect(x + w - line, y, line, h, color);
    }

    fn caption(&mut self, x: f32, y: f32, text: &str, size: f32, color: u32) {
        if y < 0. || y > 1080. || size * self.scale < 5. {
            return;
        }
        let size = (size * self.scale).round().min(160.) as i32;
        self.raster.label(
            self.pixels,
            self.width,
            (self.left + x * self.scale) as i32,
            (self.top + y * self.scale) as i32,
            text,
            size,
            color,
        );
    }

    fn mark(&mut self, x: f32, y: f32, pitch: f32, color: u32) {
        for &(i, j) in LOGO_CELLS.iter() {
            self.rect(
                x + (i as f32 - 40.5) * pitch,
                y + (j as f32 - 9.5) * pitch,
                pitch,
                pitch,
                color,
            );
        }
    }

    fn word(&mut self, x: f32, y: f32, text: &str, width: f32, color: u32) {
        let pitch = width / word_width(text);
        let mut offset = x - width / 2.;
        for ch in text.bytes() {
            for &col in letters::columns(ch) {
                for row in 0..16 {
                    if col & (1 << row) != 0 {
                        self.rect(offset, y + (row as f32 - 8.) * pitch, pitch, pitch, color);
                    }
                }
                offset += pitch;
            }
            offset += 2. * pitch;
        }
    }

    fn intro(&mut self, t: f32) {
        if t < 1.95 {
            let spread = smooth(0.35, 1.1, t);
            let w = mix(36. + 30. * smooth(0., 0.3, t), 1458., spread);
            let h = mix(36. + 30. * smooth(0., 0.3, t), 18., spread);
            if t < 1.25 {
                self.rect(960. - w / 2., 540. - h / 2., w, h, ICE);
                return;
            }
            let fade = smooth(1.25, 1.65, t);
            self.rect(231., 531., 1458., 18., tint(ICE, NIGHT, fade));
            for &(i, j) in LOGO_CELLS.iter() {
                let r = smooth(1.25, 1.77, t - i as f32 * 0.002);
                let spring = r + 0.58 * (r * std::f32::consts::PI).sin();
                self.rect(
                    231. + i as f32 * 18.,
                    531. + (j as f32 - 9.) * 18. * spring,
                    18.,
                    18.,
                    ICE,
                );
            }
            return;
        }
        let pitch = 18. + 2. * smooth(1.95, 5.4, t);
        let guides = smooth(1.95, 2.6, t) * (1. - smooth(4.8, 5.5, t));
        let hair = tint(NIGHT, 0x29314a, guides);
        let ink = tint(NIGHT, BLUE, guides);
        let line = (1. / self.scale).max(1.);
        for i in -53..54 {
            self.rect(960. + (i as f32 + 0.5) * pitch, 0., line, 1080., hair);
        }
        for j in -30..31 {
            self.rect(0., 540. + (j as f32 + 0.5) * pitch, 1920., line, hair);
        }
        let x = 960. - 40.5 * pitch;
        let y = 540. - 9.5 * pitch;
        self.border(x, y, 81. * pitch, 19. * pitch, ink);
        self.caption(960., y - 72., "81 CELLS", 25., ink);
        self.caption(1920. - x + 48., 540., "19", 25., ink);
        self.caption(157., 64., "OMARCHY  /  GRID", 23., ink);
        self.caption(1740., 1016., "1215 x 285", 23., ink);
        let wipe = smooth(2.55, 3.9, t);
        for &(i, j) in LOGO_CELLS.iter() {
            let lift = (smooth(3.92, 4.29, t - i as f32 * 0.012) * std::f32::consts::PI).sin();
            let color = if (i as f32) < wipe * 81. { ICE } else { BLUE };
            self.rect(
                x + i as f32 * pitch,
                y + (j as f32 - 2.2 * lift) * pitch,
                pitch,
                pitch,
                tint(color, GREEN, lift),
            );
        }
        if wipe > 0. && wipe < 1. {
            self.rect(
                x + wipe * 81. * pitch,
                y - 32.,
                4.,
                19. * pitch + 64.,
                GREEN,
            );
        }
        let cover = smooth(5.27, 5.75, t);
        if cover > 0. {
            self.rect(960. - 960. * cover, 0., 1920. * cover, 1080., NIGHT);
        }
    }

    fn titles(&mut self, t: f32) {
        if t < 20.5 {
            for row in -2i32..=2 {
                let d = if row % 2 == 0 { 1. } else { -1. };
                let offset = d * (19.2 - t) * 400.;
                for j in -1..=1 {
                    self.word(
                        960. + offset + j as f32 * 1240.,
                        540. + row as f32 * 246.,
                        "BEAUTIFUL",
                        1190.,
                        if row == 0 { ICE } else { 0x34456a },
                    );
                }
            }
        }
        if t < 22. {
            for (i, ch) in ["F", "U", "N"].iter().enumerate() {
                let phase = t - 0.09 * i as f32;
                let y = (1. - smooth(19.8, 20.32, phase) + smooth(21.38, 21.82, phase))
                    * 1080.
                    * if i == 1 { 1. } else { -1. };
                let x = i as f32 * 640.;
                let colors = [0xf7768e, 0xe0af68, GREEN, BLUE, 0xbb9af7];
                let color = tint(colors[i], colors[i + 2], smooth(20.8, 21.3, phase));
                self.rect(x, y, 640., 1080., tint(NIGHT, color, 0.79));
                self.word(x + 320., y + 540., ch, 397., NIGHT);
            }
            return;
        }
        let name = "AGENTIC";
        let width = word_width(name);
        let mut pos = 0.;
        let mut index = 0;
        let mut points = [(0., 0.); 16 * 81];
        for ch in name.bytes() {
            for col in letters::columns(ch) {
                for row in 0..16 {
                    if col & (1 << row) != 0 {
                        points[index] = (
                            960. + (pos - width / 2.) * 22.,
                            540. + (row as f32 - 8.) * 22.,
                        );
                        index += 1;
                    }
                }
                pos += 1.;
            }
            pos += 2.;
        }
        for (n, &(i, j)) in LOGO_CELLS.iter().enumerate() {
            let (x, y) = points[n * index / LOGO_CELLS.len()];
            let r = smooth(21.97, 22.52, t - (n % 17) as f32 * 0.017);
            let m = smooth(23., 23.38, t - i as f32 * 0.002);
            let size = mix(22. * r, 19., m);
            let start = if n % 2 == 0 { -40. } else { 1120. };
            self.rect(
                mix(x, 960. + (i as f32 - 40.5) * 19., m),
                mix(mix(start, y, r), 540. + (j as f32 - 9.5) * 19., m),
                size,
                size,
                tint(GREEN, ICE, r),
            );
        }
    }

    // Orthographic projection. Walking from the back row and right edge
    // towards the viewer lets each column paint over any faces behind it.
    fn relief(&mut self, t: f32) {
        let fold = smooth(23.55, 24.5, t) * (1. - smooth(26.05, 27., t));
        let close = smooth(28.4, 30., t);
        let title = smooth(26.55, 27.4, t) * (1. - smooth(28.4, 29.2, t));
        let (sin, cos) = ((0.50 - 0.35 * smooth(24.25, 26.32, t)) * fold).sin_cos();
        let (rise, flat) = (0.82 * fold).sin_cos();
        let step = 19. + 2. * fold;
        let eye = |x: f32, y: f32, z: f32| {
            let (x, y) = (x - 40.5, y - 9.5);
            (
                960. + step * (cos * x + sin * y),
                540. + 75. * fold - 68. * title + step * (flat * (cos * y - sin * x) - rise * z),
            )
        };
        if fold > 0. {
            let mut heights = [[0f32; 81]; 19];
            for &(i, j) in LOGO_CELLS.iter() {
                let wave = (i as f32 * 0.206 + j as f32 * 0.105 - (t - 24.) * 6.).cos();
                heights[j][i] = fold * (3.4 + 5.9 * (0.5 + 0.5 * wave).powi(2));
            }
            for j in 0..19 {
                for i in (0..81).rev() {
                    let h = heights[j][i];
                    if h == 0. {
                        continue;
                    }
                    let l = if i > 0 { heights[j][i - 1] } else { 0. };
                    let f = if j < 18 { heights[j + 1][i] } else { 0. };
                    let (x, y) = (i as f32, j as f32);
                    let a = eye(x, y, h);
                    let b = eye(x, y + 1., h);
                    let c = eye(x + 1., y + 1., h);
                    if h > l {
                        self.quad(
                            [a, b, eye(x, y + 1., l), eye(x, y, l)],
                            tint(0x344889, 0x6289e6, h / 10.),
                        );
                    }
                    if h > f {
                        self.quad(
                            [b, c, eye(x + 1., y + 1., f), eye(x, y + 1., f)],
                            tint(0x5572c2, BLUE, h / 10.),
                        );
                    }
                    self.quad([a, b, c, eye(x + 1., y, h)], tint(ICE, 0xf2ffff, h / 10.));
                }
            }
        } else {
            for &(i, j) in LOGO_CELLS.iter() {
                let (x, y) = eye(i as f32, j as f32, 0.);
                self.rect(
                    mix(x, 942., close),
                    mix(y, 522., close),
                    mix(step, 36., close),
                    mix(step, 36., close),
                    ICE,
                );
            }
        }
        if title > 0. {
            self.caption(
                960.,
                764.,
                "A beautiful, fun & agentic Linux distribution",
                41.,
                tint(NIGHT, ICE, title),
            );
            self.caption(960., 852., "omarchy.org", 50., tint(NIGHT, BLUE, title));
        }
    }

    fn quad(&mut self, mut points: [(f32, f32); 4], color: u32) {
        for p in &mut points {
            p.0 = self.left + p.0 * self.scale;
            p.1 = self.top + p.1 * self.scale;
        }
        let min = points.iter().map(|p| p.1).fold(f32::MAX, f32::min).round() as usize;
        let max = points.iter().map(|p| p.1).fold(f32::MIN, f32::max).round() as usize;
        for row in min..max.min(self.height) {
            let y = row as f32 + 0.5;
            let (mut lo, mut hi) = (self.width, 0);
            for i in 0..4 {
                let (a, b) = points[i];
                let (c, d) = points[(i + 1) % 4];
                if (b > y) != (d > y) {
                    let x = mix(a, c, (y - b) / (d - b)).round() as usize;
                    lo = lo.min(x);
                    hi = hi.max(x.min(self.width));
                }
            }
            if lo < hi {
                let base = row * self.width;
                self.pixels[base + lo..base + hi].fill((color | 0xff000000).to_le_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_skips_missed_frames_and_never_spins() {
        let mut elapsed = Duration::ZERO;
        for _ in 0..900 {
            let next = next_tick(elapsed);
            assert!(next > elapsed);
            elapsed = next;
        }
        assert_eq!(elapsed, Duration::from_secs(30));
        assert_eq!(next_tick(Duration::from_millis(29_999)), elapsed);
    }

    #[test]
    fn artwork_is_complete() {
        assert_eq!(LOGO_CELLS.len(), 738);
        assert!(LOGO_CELLS.iter().all(|&(x, y)| x < 81 && y < 19));
        for text in themes::THEMES
            .iter()
            .map(|p| p.name)
            .chain(["BEAUTIFUL", "FUN", "AGENTIC"])
        {
            for ch in text.bytes() {
                assert!(!letters::columns(ch).is_empty(), "{text}");
            }
        }
    }

    #[test]
    fn scenes_are_opaque_and_repeat_on_different_outputs() {
        let mut raster = Rasterizer::load().unwrap();
        for (w, h) in [(1, 1), (143, 257), (320, 180), (433, 137)] {
            let mut image = vec![0; w * h * 4];
            for ms in [
                0, 1400, 3900, 5750, 9375, 13180, 14300, 18700, 21400, 22750, 24900, 28000, 29990,
            ] {
                let t = Duration::from_millis(ms);
                image.fill(0);
                render(&mut raster, &mut image, w as i32, h as i32, t);
                assert!(image.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                let first = image.clone();
                image.fill(99);
                render(
                    &mut raster,
                    &mut image,
                    w as i32,
                    h as i32,
                    t + Duration::from_secs(30),
                );
                assert_eq!(image, first);
            }
        }
    }
}
