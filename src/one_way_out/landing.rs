use super::*;

fn sea(x: f64, j: f64, d: f64) -> f64 {
    let a = 0.0055 * x + 2.83 * d - 0.128 * j;
    108. + j * (6.4 + j * 0.195)
        + (-j * 0.047).exp()
            * (95. * a.sin()
                + 31. * (0.011 * x + 4.2 * d - 0.07 * j).sin()
                + 18. * (0.002 * x - d).sin())
}
fn surfer(d: f64) -> f64 {
    mix(-230., 155., smooth(0.25, 6.75, d)) + 106. * (d * 1.49).sin()
}
fn jump(d: f64) -> P {
    let x = surfer(d);
    let u = (d / 2.).fract();
    let h = if d < 2. {
        292.
    } else if d < 4. {
        368.
    } else if d < 6. {
        306.
    } else {
        710.
    };
    P(
        x,
        sea(x, 0., d) - 61. - h * u * (1. - u) * 4. - 920. * smooth(6.97, 7.98, d),
    )
}

impl Canvas<'_> {
    // Split the horizontal stripes at icon corners. No per-frame clip mask.
    fn stripes(&mut self, center: P, size: f64, d: f64, show: f64) {
        let pitch = size / 15.;
        let origin = center - P(size, size) * 0.5;
        for j in -31..=31 {
            let y = j as f64 * 20. + (d * 34.) % 20.;
            let height = 1.8 + smooth(-400., 340., j as f64 * 20.) * 14.;
            for row in 0..15 {
                let top = origin.1 + row as f64 * pitch;
                let start = top.max(y);
                let end = (top + pitch).min(y + height);
                if end <= start {
                    continue;
                }
                // Even-odd fill, using only vertical edges that cross this row.
                let mut xs = [0u8; 16];
                let mut n = 0;
                for path in ICON {
                    let mut prev = path[path.len() - 1];
                    for &pt in path {
                        if (prev.1 > row) != (pt.1 > row) {
                            xs[n] = pt.0;
                            n += 1;
                        }
                        prev = pt;
                    }
                }
                xs[..n].sort_unstable();
                for &[a, b] in xs[..n].as_chunks::<2>().0 {
                    self.rect(
                        P(origin.0 + a as f64 * pitch, start),
                        (b - a) as f64 * pitch,
                        end - start,
                        NIGHT,
                        0.91 * show,
                    );
                }
            }
        }
    }

    pub(super) fn coast(&mut self, d: f64) {
        let show = smooth(0.24, 1.65, d);
        let away = smooth(5.83, 7.45, d);
        for i in 0..99 {
            let p = P(
                (scatter(i + 3) - 0.124 * d).rem_euclid(1.) * 2000. - 1000.,
                660. * scatter(i + 211) - 550.,
            );
            let width = if i % 9 == 0 { 44. } else { 5. };
            self.rect(
                p,
                width + away * 20.,
                4.,
                PURPLE,
                show * 0.64 * scatter(i + 500),
            );
        }
        let size = 660. + show * (236. + 94. * (0.43 * d).sin());
        let back = P(mix(0., 801. - 202. * d, show), -10. * show + 1030. * away);
        self.mark(
            |p| back + p * (size / 15.),
            blend(LEAF, PURPLE, show),
            0.,
            1.,
        );
        if show > 0. {
            self.stripes(back, size, d, show);
        }
        let offset = 730. * (1. - show) + 770. * away;
        if show > 0.001 && away < 0.99 {
            let point = |x: f64, j: f64| P(x, sea(x, j, d) + offset);
            let mut path = PathBuilder::new();
            polygon(
                &mut path,
                (-99..=99)
                    .map(|x| point(x as f64 * 10., 0.))
                    .chain([P(990., 620.), P(-990., 620.)]),
            );
            if let Some(path) = path.finish() {
                self.path(&path, NIGHT, 0., 1.);
            }
            for j in 0..45 {
                let j = j as f64;
                if sea(0., j, d) + offset > 760. {
                    continue;
                }
                let tone = if j > 16. {
                    blend(LEAF, PURPLE, smooth(16., 30., j))
                } else {
                    blend(MINT, LEAF, j * 0.123)
                };
                let foot = 1. / self.scale / (10. + j);
                let contrast = mix(
                    smooth(0.25 + foot, 0.25 - foot, 0.),
                    0.5,
                    smooth(0.14, 0.37, foot),
                );
                let mut path = PathBuilder::new();
                let upper = (0..=247).map(|x| point(-990. + 8. * x as f64, j));
                let lower = (0..=247).map(|x| point(990. - 8. * x as f64, j + 0.49));
                polygon(&mut path, upper.chain(lower));
                if let Some(path) = path.finish() {
                    self.path(&path, blend(NIGHT, tone, contrast), 0., 1.);
                }
            }
        }
        for time in [2., 4., 6.] {
            let u = ramp(time, time + 0.97, d);
            if u <= 0. || u >= 1. {
                continue;
            }
            let x = surfer(time);
            let impact = P(x - 340. * u, sea(x, 0., time) - 25.);
            for i in 0..21 {
                let a = i as f64 * PI / 20.;
                let p = impact
                    + P(
                        a.cos() * 340. * u,
                        -(116. + 95. * scatter(i)) * a.sin() * 4. * u * (1. - u),
                    );
                self.square(
                    p,
                    (7. + 13. * scatter(i + 68)) * (1. - u),
                    if i % 2 == 1 { PEARL } else { MINT },
                    1.,
                );
            }
        }
        for i in (0..=15).rev() {
            let u = d - 0.022 * i as f64;
            if u < 0. {
                continue;
            }
            let enter = smooth(0., 1.45, u);
            let p = jump(u) * enter;
            let size = 76. + 42. * out(0., 0.85, u);
            let phase = (u / 2.).fract();
            let a = if u >= 6. {
                -TAU * ease(0.01, 0.78, phase)
            } else if u >= 2. {
                TAU * ease(0.03, 0.96, phase) * if u >= 4. { -1. } else { 1. }
            } else {
                0.
            };
            if i == 0 {
                self.chip(
                    p,
                    size,
                    a,
                    P(0.9, (1.4 * d).cos()),
                    pulse(3.95, 4.22, d),
                    PEARL,
                );
            } else if enter > 0.1 {
                self.rotated_box(
                    p,
                    P(size, size) * (1. - i as f64 * 0.044),
                    a,
                    PURPLE,
                    4.,
                    (1. - i as f64 / 16.) * 0.63,
                );
            }
        }
    }

    pub(super) fn landing(&mut self, d: f64) {
        let spin = PI * (1. + ease(5.4, 7.94, d));
        let z = 40. + 20. * pulse(1., 5.55, d) + 4. * smooth(5., 7., d);
        let push = smooth(1., 2.75, d) * (1. - smooth(4.86, 6., d));
        let center = P(0., (1. - ease(0., 2., d)) * 1100.);
        let route = [
            (0., P(1., 24.)),
            (1.5, P(1., 10.)),
            (2., P(1., 6.)),
            (2.75, P(6., 6.)),
            (4., P(6., -6.)),
            (4.72, P(2., -6.)),
            (5.55, P(2., 0.)),
            (6.14, ZERO),
        ];
        let position = |t| track(t, &route, |i| if i > 2 { 0.43 } else { 0. });
        let speed = 1. - smooth(1., 2.3, d);
        if speed > 0. {
            for i in 0..114 {
                let p = P(
                    1890. * scatter(i * 3) - 945.,
                    (scatter(i + 42) - 0.68 * d).rem_euclid(1.) * 1350. - 740.,
                );
                self.rect(
                    p,
                    4.,
                    5. + 95. * scatter(i + 200) * speed,
                    blend(NIGHT, PURPLE, speed),
                    0.7,
                );
            }
        }
        let release = smooth(5.47, 5.94, d) * (1. - smooth(7.06, 8., d));
        if release > 0.001 {
            for i in (1..=11).rev() {
                let i = i as f64;
                let a = PI * (1. + ease(5.4, 7.94, d - i * 0.082));
                let k = 1. + 0.088 * i * release;
                self.mark(
                    |p| p.rot(a) * (z * k),
                    blend(LEAF, PURPLE, i / 11.),
                    6. - i * 0.31,
                    release * (1. - 0.053 * i),
                );
            }
        }
        for sign in [-1., 1.] {
            for i in 0..15 {
                let i = i as f64;
                let width = 31. - 1.5 * i;
                let x = (z * 8.9 + 66. * i) * sign;
                let lift = (1.26 * d + 0.35 * i).sin() * 148.;
                let len = 720. * push * (1. - i * 0.032);
                if len > 1. {
                    self.rect(
                        P(x - width * 0.5, lift - 0.5 * len),
                        width,
                        len,
                        blend(PURPLE, LEAF, i / 14.),
                        0.88 * push,
                    );
                }
            }
        }
        let map = |p: P| center + (p * z).rot(spin);
        for i in (1..=3).rev() {
            let i = i as f64;
            self.mark(
                |p| map(p) + P(6., 8.).rot(spin) * (push * i),
                blend(INDIGO, NIGHT, 0.25 * i),
                0.,
                1.,
            );
        }
        self.mark(map, LEAF, 0., 1.);
        let p = position(d);
        let at = mix(P(-40., -640. + 380. * d), map(p), smooth(0.56, 1.6, d));
        let size = mix(113., 0.82 * z, smooth(0., 1.35, d));
        if d >= 1.65 {
            for i in (1..=14).rev() {
                let q = position(d - 0.017 * i as f64);
                if (q - p).len() > 0.2 {
                    self.square(map(q), size * (1. - i as f64 * 0.055), PURPLE, 0.20);
                }
            }
        }
        self.chip(
            at,
            size,
            0.,
            P(0.75 * (d * 2.).sin(), 0.45),
            pulse(6.22, 6.5, d),
            PEARL,
        );
    }

    // The stock logo text packs the exact 81 x 19 wordmark into double-height cells.
    fn wordmark(&mut self, right: f64) {
        let mut path = PathBuilder::new();
        let pitch = 1005. / 81.;
        let height = pitch * 50. / 51.;
        for (j, line) in LOGO.lines().enumerate() {
            for (i, ch) in line.chars().enumerate() {
                let x = -341.5 + i as f64 * pitch;
                if x >= right {
                    break;
                }
                let y = 6. + (j as f64 * 2. - 10.5) * height;
                let (y, h) = match ch {
                    '▀' => (y, height),
                    '▄' => (y + height, height),
                    '█' => (y, 2. * height),
                    _ => continue,
                };
                if let Some(rect) =
                    Rect::from_xywh(x as f32, y as f32, pitch.min(right - x) as f32, h as f32)
                {
                    path.push_rect(rect);
                }
            }
        }
        if let Some(path) = path.finish() {
            self.path(&path, PEARL, 0., 1.);
        }
    }

    pub(super) fn signature(&mut self, d: f64) {
        let set = ease(0.83, 3.16, d);
        let size = 660. - 355. * set;
        let pos = P(-549. * set, 0.);
        let step = ease(2.51, 4.31, d);
        let q = P(mix(pos.0, 740., step), -270. * pulse(2.51, 4.31, d));
        let end = smooth(4.32, 4.66, d);
        if step > 0.001 {
            self.wordmark(q.0 - 17.);
        }
        self.mark(|p| pos + p * (size / 15.), LEAF, 0., 1.);
        if end < 1. {
            let s = 36.08 + 30. * pulse(0., 1.58, d) + 16. * pulse(2.46, 4.29, d);
            let length = 132. * ramp(-340., -160., q.0) * pulse(2.51, 4.31, d);
            if length > 0. {
                self.rect(q - P(length, 3.), length, 6., PURPLE, 0.73);
            }
            if (2.52..3.5).contains(&d) {
                self.square(q, s * 1.4, NIGHT, 1.);
            }
            self.chip(
                q,
                s * (1. - end),
                0.,
                P(0.85 * (1. - step), -0.12),
                pulse(0.32, 0.53, d),
                PEARL,
            );
        }
        let u = ramp(4.28, 5.26, d);
        if u > 0. && u < 1. {
            for j in 0..8 {
                let len = 111. * if j % 2 == 1 { 0.59 } else { 1. };
                let from = len * (0.12 + 0.88 * u * u);
                let to = len * out(0., 1., u);
                let angle = j as f64 * PI / 4.;
                self.rotated_box(
                    P(740., 0.) + P((from + to) / 2., 0.).rot(angle),
                    P((to - from).abs(), 9. * (1. - 0.72 * u)),
                    angle,
                    LEAF,
                    0.,
                    1.,
                );
            }
        }
    }
}
