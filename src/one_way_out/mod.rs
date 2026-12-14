//! One Way Out. Sample the original 64-part timeline directly from elapsed
//! time. A late display can skip frames without affecting other outputs.
mod escape;
mod fold;
mod landing;
use std::f64::consts::{PI, TAU};
use std::time::Duration;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, PixmapMut, Rect, Stroke, Transform};

pub const FPS: u32 = 30;

// Round up so a tick never reschedules itself for the same instant.
pub(crate) fn next_tick(elapsed: Duration) -> Duration {
    let frame = elapsed.subsec_nanos() as u64 * u64::from(FPS) / 1_000_000_000;
    let nanos = ((frame + 1) * 1_000_000_000).div_ceil(u64::from(FPS));
    Duration::from_secs(elapsed.as_secs()) + Duration::from_nanos(nanos)
}

pub const LOGO: &str = include_str!("../../assets/logo.txt");
const NIGHT: u32 = 0x11121e;
const BLACK: u32 = 0x0b0c15;
const LEAF: u32 = 0x9ece6a;
const PEARL: u32 = 0xfffbea;
const PURPLE: u32 = 0xaf94ff;
const INDIGO: u32 = 0x5543d1;
const MINT: u32 = 0xbdf987;

// Integer corners of the three contours in omarchy-logo.svg, in 80-unit cells.
#[rustfmt::skip]
const ICON: [&[(u8,u8)];3] = [
 &[(15,15),(9,15),(9,14),(14,14),(14,1),(8,1),(8,3),(3,3),(3,12),(12,12),(12,3),(11,3),(11,2),(13,2),(13,13),(8,13),(8,15),(0,15),(0,0),(15,0)],
 &[(1,14),(7,14),(7,13),(2,13),(2,8),(1,8)],
 &[(1,7),(2,7),(2,2),(7,2),(7,1),(1,1)],
];

#[derive(Clone, Copy, Default)]
struct P(f64, f64);
const ZERO: P = P(0., 0.);
impl std::ops::Add for P {
    type Output = Self;
    fn add(self, r: P) -> P {
        P(self.0 + r.0, self.1 + r.1)
    }
}
impl std::ops::Sub for P {
    type Output = Self;
    fn sub(self, r: P) -> P {
        P(self.0 - r.0, self.1 - r.1)
    }
}
impl std::ops::Mul<f64> for P {
    type Output = Self;
    fn mul(self, k: f64) -> P {
        P(self.0 * k, self.1 * k)
    }
}
impl P {
    fn rot(self, a: f64) -> Self {
        let (s, c) = a.sin_cos();
        P(self.0 * c - self.1 * s, self.1 * c + self.0 * s)
    }
    fn len(self) -> f64 {
        self.0.hypot(self.1)
    }
}
fn mix<T>(a: T, b: T, u: f64) -> T
where
    T: Copy
        + std::ops::Add<Output = T>
        + std::ops::Sub<Output = T>
        + std::ops::Mul<f64, Output = T>,
{
    a + (b - a) * u
}
fn ramp(a: f64, b: f64, t: f64) -> f64 {
    ((t - a) / (b - a)).clamp(0., 1.)
}
fn smooth(a: f64, b: f64, t: f64) -> f64 {
    let x = ramp(a, b, t);
    x * x * (3. - 2. * x)
}
fn ease(a: f64, b: f64, t: f64) -> f64 {
    let x = ramp(a, b, t);
    x * x * x * (10. + x * (-15. + 6. * x))
}
fn out(a: f64, b: f64, t: f64) -> f64 {
    1. - (1. - ramp(a, b, t)).powi(4)
}
fn pulse(a: f64, b: f64, t: f64) -> f64 {
    (PI * ramp(a, b, t)).sin()
}
fn blend(a: u32, b: u32, t: f64) -> u32 {
    let channel = |s: u32| {
        mix(
            ((a >> s) & 255) as f64,
            ((b >> s) & 255) as f64,
            t.clamp(0., 1.),
        )
        .round() as u32
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}
fn scatter(i: u32) -> f64 {
    let n = (i + 71196).wrapping_mul(0x9e3779b1);
    let n = (n ^ (n >> 12)).wrapping_mul(0x85ebca6b);
    (n ^ (n >> 16)) as f64 / 4294967296.
}
fn track(t: f64, keys: &[(f64, P)], smoothing: impl Fn(usize) -> f64) -> P {
    for (i, pair) in keys.windows(2).enumerate() {
        let (a, p) = pair[0];
        let (b, q) = pair[1];
        if t < b {
            let u = ramp(a, b, t);
            return mix(p, q, mix(u, smooth(0., 1., u), smoothing(i + 1)));
        }
    }
    keys.last().unwrap().1
}

// tiny-skia writes RGBA. Swapping the paint channels draws BGRA directly into wl_shm.
fn ink(color: u32, a: f64) -> Color {
    Color::from_rgba8(
        color as u8,
        (color >> 8) as u8,
        (color >> 16) as u8,
        (255. * a).round() as u8,
    )
}
struct Canvas<'a> {
    pix: PixmapMut<'a>,
    view: Transform,
    scale: f64,
    stacked: bool,
}
pub fn render(pixels: &mut [u8], w: i32, h: i32, elapsed: Duration) {
    let Some(mut pix) = PixmapMut::from_bytes(pixels, w as u32, h as u32) else {
        return;
    };
    let scale = (w as f64 / 1920.).min(h as f64 / 1080.);
    let view = Transform::from_row(
        scale as f32,
        0.,
        0.,
        scale as f32,
        w as f32 / 2.,
        h as f32 / 2.,
    );
    pix.fill(ink(NIGHT, 1.));
    let mut c = Canvas {
        pix,
        view,
        scale,
        stacked: false,
    };
    let b = (elapsed.as_secs() % 30) as f64 + elapsed.subsec_nanos() as f64 * 1e-9;
    let b = b * 64. / 30.;
    if b < 9. {
        c.escape(b);
    } else if b < 24. {
        c.tiles(b - 9.);
    } else if b < 40. {
        if b < 32. {
            c.fan(b - 24.);
        } else {
            c.tunnel(b - 32.);
        }
        c.rider(b - 24.);
    } else if b < 48. {
        c.coast(b - 40.);
    } else if b < 56. {
        c.landing(b - 48.);
    } else {
        c.signature(b - 56.);
    }
    // Clip overscan on other aspect ratios without an additional frame-sized mask.
    let dx = ((w as f64 - 1920. * scale) / 2.).round() as usize;
    let dy = ((h as f64 - 1080. * scale) / 2.).round() as usize;
    let bg = (0xff000000 | NIGHT).to_le_bytes();
    let data = pixels.as_chunks_mut::<4>().0;
    let w = w as usize;
    if dy > 0 {
        data[..dy * w].fill(bg);
        data[(h as usize - dy) * w..].fill(bg);
    } else if dx > 0 {
        for row in data.chunks_exact_mut(w) {
            row[..dx].fill(bg);
            row[w - dx..].fill(bg);
        }
    }
}

fn polygon(path: &mut PathBuilder, points: impl IntoIterator<Item = P>) {
    for (i, P(x, y)) in points.into_iter().enumerate() {
        if i == 0 {
            path.move_to(x as f32, y as f32);
        } else {
            path.line_to(x as f32, y as f32);
        }
    }
    path.close();
}
fn logo(map: impl Fn(P) -> P) -> Option<Path> {
    let mut path = PathBuilder::new();
    for points in ICON {
        polygon(
            &mut path,
            points
                .iter()
                .map(|&(x, y)| map(P(x as f64 - 7.5, y as f64 - 7.5))),
        );
    }
    path.finish()
}
impl Canvas<'_> {
    fn path(&mut self, path: &Path, color: u32, line: f64, alpha: f64) {
        if alpha < 0.002 {
            return;
        }
        let mut paint = Paint::default();
        paint.set_color(ink(color, alpha));
        // Avoid supersampling strokes and covered faces on all 33 stacked cutouts.
        paint.anti_alias = line == 0. && !self.stacked;
        if line > 0. {
            let stroke = Stroke {
                width: line as f32,
                ..Default::default()
            };
            self.pix.stroke_path(path, &paint, &stroke, self.view, None);
        } else {
            self.pix
                .fill_path(path, &paint, FillRule::EvenOdd, self.view, None);
        }
    }
    fn mark(&mut self, map: impl Fn(P) -> P, color: u32, line: f64, alpha: f64) {
        if let Some(path) = logo(map) {
            self.path(&path, color, line, alpha);
        }
    }
    fn rect(&mut self, p: P, w: f64, h: f64, color: u32, a: f64) {
        if let Some(rect) = Rect::from_xywh(p.0 as f32, p.1 as f32, w as f32, h as f32) {
            let mut paint = Paint::default();
            paint.set_color(ink(color, a));
            self.pix.fill_rect(rect, &paint, self.view, None);
        }
    }
    fn square(&mut self, p: P, s: f64, color: u32, a: f64) {
        self.rect(p - P(s, s) * 0.5, s, s, color, a);
    }
    fn rotated_box(&mut self, p: P, size: P, angle: f64, color: u32, line: f64, a: f64) {
        let x = P(size.0 * 0.5, 0.).rot(angle);
        let y = P(0., size.1 * 0.5).rot(angle);
        let mut path = PathBuilder::new();
        polygon(&mut path, [p - x - y, p + x - y, p + x + y, p - x + y]);
        if let Some(path) = path.finish() {
            self.path(&path, color, line, a);
        }
    }
    fn chip(&mut self, p: P, size: f64, angle: f64, look: P, blink: f64, color: u32) {
        self.rotated_box(p, P(size, size), angle, color, 0., 1.);
        for side in [-1., 1.] {
            let eye = p + ((P(side * 0.166, -0.064) + look * 0.109) * size).rot(angle);
            self.rotated_box(
                eye,
                P(0.144, 0.26 - 0.19 * blink) * size,
                angle,
                BLACK,
                0.,
                1.,
            );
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
    fn opening_shows_the_runner_inside_the_green_maze() {
        let mut pixels = vec![0; 960 * 540 * 4];
        render(&mut pixels, 960, 540, Duration::ZERO);
        let at = |x, y| {
            let p: usize = 4 * (y * 960usize + x);
            u32::from_le_bytes(pixels[p..p + 4].try_into().unwrap()) & 0xffffff
        };
        assert_eq!(at(480usize, 270usize), PEARL);
        assert_eq!(at(325, 270), LEAF);
        assert_eq!(at(540, 270), NIGHT);
    }

    #[test]
    fn scenes_are_opaque_and_repeat_on_different_outputs() {
        for (w, h) in [(1, 1), (143, 257), (320, 180), (433, 137)] {
            let mut image = vec![0; w * h * 4];
            for ms in [
                0, 1400, 3900, 5750, 9375, 13180, 14300, 18700, 21400, 22750, 24900, 28000, 29990,
            ] {
                let t = Duration::from_millis(ms);
                image.fill(0);
                render(&mut image, w as i32, h as i32, t);
                assert!(image.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                let first = image.clone();
                image.fill(99);
                render(&mut image, w as i32, h as i32, t + Duration::from_secs(30));
                assert_eq!(image, first);
            }
        }
    }
}
