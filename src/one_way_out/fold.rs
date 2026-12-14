use super::*;

fn opening(d: f64) -> f64 {
    ease(0., 2., d) * (1. - ease(5.6, 8., d))
}
fn curve(d: f64) -> f64 {
    smooth(0., 1.25, d) * (1. - smooth(5.45, 7.8, d))
}
fn position(t: f64) -> P {
    if t < 8. {
        let u = smooth(1.7, 6.07, t);
        P(
            mix(-544., 500., u),
            -94. + 108. * (2.13 * t).sin() - 190. * (PI * u).sin(),
        ) * opening(t)
    } else {
        let d = t - 8.;
        P(157. * (d * 1.62).sin(), 87. * (d * 1.68).cos()) * curve(d)
    }
}

impl Canvas<'_> {
    // Project the same cutout on 33 planes, drawing the farthest first.
    pub(super) fn fan(&mut self, d: f64) {
        let ext = opening(d);
        let angle = ext * (0.96 + 0.28 * ((d - 2.) * 1.65).sin());
        let roll = ext * (0.208 - 0.392 * smooth(1.1, 6.6, d));
        let flap = ext * (0.2 + 0.16 * ((d - 3.) * 1.9).cos());
        let size = 660. + ext * (-63. - 40. * (1.7 * d).cos());
        let depth = ext * (1320. + 128. * (d * 2.9).cos());
        let thickness = ext * (depth / 500.).min(1.);
        for i in (0..=32).rev() {
            if i > 0 && ext < 0.002 {
                continue;
            }
            let u = i as f64 / 32.;
            let twist =
                ext * (0.8 * (u * 5. - d * 1.85).sin() + u * (0.48 + (d * 1.16).sin() * 1.4) - 0.3);
            let project = |q: P| {
                let P(x, y) = q.rot(twist) * (size / 15.);
                let P(x, z) = P(x, depth * (u - 0.5)).rot(-angle);
                let P(y, z) = P(y, z).rot(-flap);
                P(x, y).rot(roll) * (2410. / (2410. + z))
            };
            let shift = u - 0.5 + 0.46 * (d * 2.2).sin();
            let color = if i == 0 {
                LEAF
            } else if shift < -0.23 {
                PURPLE
            } else if shift < -0.14 {
                PEARL
            } else if shift < 0.18 {
                LEAF
            } else if shift < 0.36 {
                MINT
            } else {
                INDIGO
            };
            let light = 0.5 + 0.5 * (twist * 1.8 + u * 6. - d * 1.8).cos();
            let face = blend(color, BLACK, ext * (0.22 * (1. - light) + 0.59 * u));
            self.stacked = i > 0 && thickness > 0.1;
            if let Some(path) = logo(project) {
                if thickness > 0.01 {
                    self.path(&path, BLACK, 8.1 * thickness, 1.);
                }
                self.path(&path, face, 0., 1.);
                if thickness > 0.01 {
                    self.path(
                        &path,
                        blend(face, PEARL, 0.36 * light),
                        1.45 * thickness,
                        1.,
                    );
                }
            }
        }
    }

    pub(super) fn tunnel(&mut self, d: f64) {
        let run = smooth(0., 1.5, d) * (1. - smooth(5.5, 8., d));
        let travel = (d - 0.56) * 1.75 * smooth(0., 1.7, d) + 5.75 * smooth(2., 6.4, d);
        let travel = mix(travel, 17., smooth(5.47, 8., d));
        let bend = curve(d);
        for j in (0..40).rev() {
            let k = travel - j as f64;
            let size = 660. * (0.501 * k).exp();
            if k > 3.7 || size < 3. {
                continue;
            }
            let mut alpha = match j {
                0 | 17 => 1.,
                18.. => smooth(4.3, 5.45, d) * (1. - smooth(6.1, 7.85, d)),
                _ => {
                    smooth(0., 1.65, d - 0.042 * j as f64)
                        * (1. - smooth(6.16, 7.9, d + 0.02 * (j as f64 - 17.)))
                }
            };
            if j < 17 && d > 6.33 {
                alpha = alpha.min(1. - smooth(6.38, 7.82, d));
            }
            if alpha < 0.001 {
                continue;
            }
            let angle =
                bend * (0.41 * (1.75 * d + 0.47 * k).sin() + 0.20 * k + 0.46 * (d * 1.41).sin());
            let center = P(
                157. * (d * 1.62 + 0.32 * k).sin(),
                87. * (d * 1.68 + 0.41 * k).cos(),
            ) * bend;
            let colors = [LEAF, MINT, PEARL, PURPLE, INDIGO, PURPLE, PEARL, MINT];
            let tone = if j == 0 || j == 17 {
                LEAF
            } else {
                colors[(j + 2) % 8]
            };
            let color = blend(NIGHT, tone, smooth(3., 360., size));
            if run > 0. {
                self.mark(
                    |p| center + p.rot(angle) * (size * 1.18 / 15.),
                    color,
                    (size * 0.0025).max(1.2),
                    run * alpha * 0.63,
                );
            }
            self.mark(|p| center + p.rot(angle) * (size / 15.), color, 0., alpha);
        }
    }

    pub(super) fn rider(&mut self, t: f64) {
        let pos = position(t);
        let open = smooth(0.07, 1.81, t) * (1. - smooth(5.67, 7.97, t));
        let dive = smooth(8., 9.6, t) * (1. - smooth(14.1, 16., t));
        let size =
            68. + open * (7. + 9. * (2.17 * t).cos()) + dive * 14. + 8. * smooth(13., 16., t);
        for j in (1..=12).rev() {
            let k = 1. - j as f64 / 13.;
            let q = position(t - 0.023 * j as f64);
            if (q - pos).len() > size * 0.36 {
                self.square(q, size * k, PURPLE, 0.6 * k);
            }
        }
        let v = position(t + 0.08) - position(t - 0.08);
        let angle = -0.31 * (v.0 * 0.015).tanh() + 0.12 * dive * (t * 3.).sin();
        let blink = pulse(2., 2.26, t) + pulse(7.7, 8., t) + pulse(14.4, 14.65, t);
        self.rotated_box(pos, P(size + 18., size + 18.), angle, NIGHT, 0., 1.);
        self.chip(
            pos,
            size,
            angle,
            P((v.0 * 0.05).tanh(), (v.1 * 0.05).tanh()),
            blink,
            PEARL,
        );
    }
}
