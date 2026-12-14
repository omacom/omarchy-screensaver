use super::*;

const ROUTE: [(f64, P); 12] = [
    (-1., ZERO),
    (0.48, ZERO),
    (1., P(-4., 1.)),
    (2., P(-1., -4.)),
    (3., P(4., -1.)),
    (4., P(2., 4.)),
    (5.5, P(2., -6.)),
    (6.25, P(6., -6.)),
    (7.5, P(6., 6.)),
    (8.25, P(1., 6.)),
    (9., P(1., 9.5)),
    (10., P(1., 13.)),
];
fn runner(t: f64) -> P {
    track(t, &ROUTE, |i| if i == 6 || i == 8 { 0.36 } else { 0. })
}
fn flip(d: f64, x: f64, y: f64) -> f64 {
    ease(7.68, 8.84, d - 0.139 * x - 0.105 * y)
        + ease(9.64, 10.9, d + 0.154 * x - 0.105 * y)
        + ease(11.62, 12.76, d - 0.21 * x.hypot(y))
}

impl Canvas<'_> {
    fn dots(&mut self, pitch: f64, center: P, opacity: f64) {
        let mut path = PathBuilder::new();
        let mut y = center.1 % pitch - 615.;
        while y < 600. {
            let mut x = center.0 % pitch - 1030.;
            while x < 1000. {
                if let Some(rect) = Rect::from_xywh(x as f32, y as f32, 3.4, 3.4) {
                    path.push_rect(rect);
                }
                x += pitch;
            }
            y += pitch;
        }
        if let Some(path) = path.finish() {
            self.path(&path, 0x7476a4, 0., opacity);
        }
    }
    pub(super) fn escape(&mut self, b: f64) {
        let q = runner(b);
        let zoom = smooth(3.92, 5.52, b) * (1. - smooth(7.78, 9., b));
        let pitch = 44. + 9. * smooth(0., 3.73, b) + zoom * 101. - 9. * smooth(7.78, 9., b);
        let offset = q * (-0.84 * zoom * pitch) + (q - runner(b - 0.13)) * (15. * zoom);
        let map = |p: P| offset + p * pitch;
        self.dots(pitch * 2., offset, 0.21);
        for &(time, pos) in &ROUTE[2..10] {
            let u = ramp(time, time + 1.1, b);
            if u <= 0. || u >= 1. {
                continue;
            }
            for i in 0..3 {
                let a = u - i as f64 * 0.085;
                if a > 0. {
                    let side = pitch * (1. + out(0., 1., a) * 7.);
                    self.rotated_box(
                        map(pos),
                        P(side, side),
                        0.,
                        if i == 0 { MINT } else { PURPLE },
                        1.8,
                        0.47 * (1. - a),
                    );
                }
            }
        }
        let walls = &ROUTE[2..6];
        let punch = walls
            .iter()
            .map(|(t, _)| pulse(t - 0.04, t + 0.41, b))
            .sum::<f64>();
        let angle = 0.044 * (b * 2.7).sin() * pulse(0.4, 4.56, b);
        let bend = |p: P| {
            let mut bent = p;
            for &(time, n) in walls {
                let strength = 0.56 * pulse(time - 0.076, time + 0.44, b);
                if strength < 0.001 {
                    continue;
                }
                let w = if n.0.abs() == 4. {
                    p.1 - n.1
                } else {
                    p.0 - n.0
                };
                let f = (-0.11 * w * w).exp() * strength * 0.25;
                if n.0.abs() == 4. && p.0 * n.0 > 0. {
                    bent.0 += n.0 * f;
                }
                if n.1.abs() == 4. && p.1 * n.1 > 0. {
                    bent.1 += n.1 * f;
                }
            }
            bent.rot(angle)
        };
        for i in (1..=3).rev() {
            let z = (0.18 + 0.1 * punch) * i as f64 * (1. - smooth(4.15, 5.5, b));
            if z > 0.002 {
                self.mark(
                    |p| map(bend(p) + P(z * 0.76, z)),
                    blend(NIGHT, INDIGO, (4 - i) as f64 * 0.24),
                    0.,
                    1.,
                );
            }
        }
        self.mark(|p| map(bend(p)), blend(LEAF, MINT, punch * 0.67), 0., 1.);
        for (k, &(time, n)) in walls.iter().enumerate() {
            let u = ramp(time, time + 0.66, b);
            if u <= 0. || u >= 1. {
                continue;
            }
            for i in 0..9 {
                let x = i as f64 * 0.42 - 1.68;
                let y = 0.66 + 2. * scatter(i + (k as u32 + 2) * 33);
                let velocity = if n.0.abs() == 4. {
                    P(-y * n.0.signum(), x)
                } else {
                    P(x, -y * n.1.signum())
                };
                self.square(
                    map(n + velocity * out(0., 1., u)),
                    pitch * 0.146 * (1. - u),
                    if i % 2 == 1 { MINT } else { PEARL },
                    1.,
                );
            }
        }
        for i in (1..=17).rev() {
            let u = i as f64 / 18.;
            self.square(
                map(runner(b - i as f64 * 0.017)),
                pitch * (1. - 0.83 * u) * 0.73,
                blend(PURPLE, NIGHT, u),
                0.75 * (1. - u),
            );
        }
        let look = if b < 0.48 {
            P(-smooth(0.08, 0.34, b), 0.)
        } else {
            runner(b + 0.20) - q
        };
        let size = 0.82 + 0.14 * (1. - smooth(4., 5.36, b)) + 0.165 * pulse(0.01, 0.4, b);
        self.chip(
            map(q),
            pitch * size,
            0.,
            P(look.0.clamp(-1., 1.), look.1.clamp(-1., 1.)),
            pulse(0.11, 0.27, b),
            PEARL,
        );
    }

    pub(super) fn tiles(&mut self, d: f64) {
        let zoom = ease(0., 3.45, d);
        let pivot = ease(4., 7., d);
        let end = ease(12.66, 15., d);
        let pitch = mix(mix(836., 254., zoom) + 52. * pivot, 1480., end);
        let side = mix(mix(660., 169., zoom) + 38. * pivot, 660., end);
        let y = -pitch * (smooth(0., 2.6, d) + smooth(2.2, 5.1, d) * 2.);
        let angle = 0.19 * pulse(1.1, 6.61, d);
        let tile_in = smooth(5.75, 7., d);
        if d < 7. {
            self.dots(88. - 46. * zoom, P(0., y), 0.21 * (1. - tile_in));
        }
        for j in -4i32..=8 {
            for i in -6i32..=6 {
                let p = P(i as f64, j as f64);
                let center = p * pitch + P(0., y);
                if center.0.abs() > 1100. + 0.71 * pitch || center.1.abs() > 775. + 0.71 * pitch {
                    continue;
                }
                let other = i != 0 || j != 0;
                if other && smooth(0.38, 2.45, d - 0.22 * p.len()) < 0.001 {
                    continue;
                }
                let odd = (i + j) & 1 != 0;
                if d < 7. {
                    let len = (p - P(0., 3.)).len();
                    let delay = 0.125 * len;
                    let spin =
                        ease(1.55 + delay, 3.6 + delay, d) + ease(3.84 + delay, 5.65 + delay, d);
                    let mut front = LEAF;
                    if other {
                        let colors = [LEAF, PURPLE, MINT, PEARL, LEAF, LEAF, PURPLE];
                        let tone = if j % 3 == 0 {
                            LEAF
                        } else {
                            colors[((i * 7 + j * 3 + 333) % 7) as usize]
                        };
                        front = blend(NIGHT, tone, smooth(0.5, 2.65, d - 0.20 * p.len()));
                    }
                    let at = center.rot(angle);
                    if tile_in > 0. {
                        self.rotated_box(
                            at,
                            P(pitch + 1., pitch + 1.),
                            angle,
                            if odd {
                                blend(NIGHT, LEAF, tile_in)
                            } else {
                                NIGHT
                            },
                            0.,
                            1.,
                        );
                        front = blend(front, if odd { NIGHT } else { LEAF }, tile_in);
                    }
                    let a = angle + if odd { PI } else { -PI } * spin;
                    let wink = pulse(1.25, 3.06, d - p.1 * 0.19 - p.0 * 0.05);
                    self.mark(
                        |v| at + v.rot(a) * (side * (1. - 0.32 * wink) / 15.),
                        front,
                        0.,
                        1.,
                    );
                    let light = pulse(2.2, 4.5, d - 0.13 * len);
                    if other && light > 0.001 {
                        self.chip(at, side * 0.26 * light, a, ZERO, 0., front);
                    }
                } else {
                    let phase = flip(d, p.0, p.1 - 3.);
                    let (back, front) = match (phase.round() as i32, odd) {
                        (0, true) => (LEAF, NIGHT),
                        (1, true) => (PURPLE, NIGHT),
                        (1, false) => (PEARL, INDIGO),
                        (2, true) => (NIGHT, MINT),
                        (2, false) => (INDIGO, PEARL),
                        _ => (NIGHT, LEAF),
                    };
                    let (sin, cos) = (phase * PI).sin_cos();
                    let cos = cos.abs();
                    if cos < 0.002 {
                        continue;
                    }
                    // Each plate hinges about the axis perpendicular to its neighbours.
                    let tilt = |P(x, y): P| {
                        let z = if odd { y } else { x } * sin;
                        let pt = if odd { P(x, y * cos) } else { P(x * cos, y) };
                        center + pt * (0.999 / (1. - z * 0.00094))
                    };
                    let r = (pitch + 1.8) * 0.5;
                    let mut path = PathBuilder::new();
                    polygon(
                        &mut path,
                        [P(-r, -r), P(r, -r), P(r, r), P(-r, r)].map(tilt),
                    );
                    if let Some(path) = path.finish() {
                        self.path(&path, blend(back, BLACK, 0.63 * (1. - cos)), 0., 1.);
                    }
                    self.mark(
                        |v| tilt(v * (side / 15.)),
                        blend(front, back, 0.4 * (1. - cos)),
                        0.,
                        1.,
                    );
                }
            }
        }
        if d > 5.6 {
            let f = flip(d, 0., 0.);
            let color = if f < 0.5 {
                NIGHT
            } else if (1.5..2.5).contains(&f) {
                MINT
            } else {
                PEARL
            };
            let size = mix(side * 0.30, 68., ease(13.3, 14.8, d))
                * smooth(5.6, 6.9, d)
                * (f * PI).cos().abs();
            if size > 1. {
                let pos = P(0., (y + 3. * pitch).max(-63.));
                self.square(pos, size, color, 1.);
                for k in [-1., 1.] {
                    self.rect(
                        pos + P(k * 0.153 - 0.056, -0.15) * size,
                        size * 0.12,
                        size * 0.25,
                        if f < 0.5 { LEAF } else { NIGHT },
                        1.,
                    );
                }
            }
        }
        if d < 3.1 {
            self.chip(
                P(44. * (1. - zoom), 418. + 716. * smooth(0., 1.45, d)),
                36.08 + 14. * pulse(0., 1., d),
                0.,
                P(0., 1.),
                0.,
                PEARL,
            );
        }
    }
}
