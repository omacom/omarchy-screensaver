use super::{
    Canvas, NIGHT, mix, smooth,
    themes::{THEMES, Theme},
    tint, word_width,
};

const SHORTCUTS: [(f32, &str, &str); 9] = [
    (5.75, "SUPER  RETURN", "Terminal"),
    (6.85, "SUPER  SHIFT  B", "Browser"),
    (7.83, "SUPER  SHIFT  N", "Editor"),
    (8.84, "SUPER  SHIFT  T", "Activity"),
    (9.72, "SUPER  LEFT", "Move focus"),
    (9.99, "SUPER  LEFT", "Move focus"),
    (10.22, "SUPER  SHIFT  RIGHT", "Swap windows"),
    (10.98, "SUPER  F", "Full screen"),
    (11.57, "SUPER  CTRL  T", "Pick a theme"),
];

impl Canvas<'_> {
    pub(super) fn desktop(&mut self, t: f32) {
        let cuts = [
            11.5, 12.47, 13., 13.53, 14., 14.5, 15., 15.5, 16., 16.5, 16.94, 17.31,
        ];
        let index = cuts.partition_point(|&cut| cut <= t).saturating_sub(1);
        // Keep the desktop subdued behind the picker, especially for light themes.
        let selected = THEMES[index];
        let dim = |color| tint(color, NIGHT, 0.61 * smooth(11.56, 11.96, t));
        let p = Theme {
            bg: dim(selected.bg),
            shadow: dim(selected.shadow),
            panel: dim(selected.panel),
            accent: dim(selected.accent),
            ink: dim(selected.ink),
            swatches: selected.swatches.map(dim),
            ..selected
        };
        self.clear(tint(p.shadow, NIGHT, smooth(11.56, 11.96, t)));
        let show = smooth(5.75, 6.08, t) * (1. - smooth(17.68, 18., t));
        if show <= 0. {
            return;
        }
        let action = SHORTCUTS.partition_point(|s| s.0 <= t);
        let (at, keys, name) = SHORTCUTS[action - 1];
        let scale = self.scale;
        let (left, top) = (self.left, self.top);
        self.scale *= show;
        self.left += 960. * scale * (1. - show);
        self.top += 540. * scale * (1. - show);
        self.caption(193., 30., "omarchy   1  2  3  4  5", 23., p.ink);
        self.caption(960., 30., "Friday  19:30", 23., p.ink);
        self.caption(1810., 30., "▂▄▆█  74%", 23., p.ink);
        let browser = smooth(6.85, 7.32, t);
        let editor = smooth(7.83, 8.26, t);
        let active = smooth(8.84, 9.26, t);
        let swap = smooth(10.22, 10.73, t);
        let full = smooth(10.98, 11.28, t) * (1. - smooth(11.43, 11.72, t));
        let focus = match action {
            1 | 6 | 7 => 0,
            3 | 5 => 2,
            4 => 3,
            _ => 1,
        };
        let w = 1880. - 950. * browser;
        let h = 904. - 462. * editor;
        let mut panel = |id: usize, x: f32, y: f32, w: f32, h: f32| {
            self.rect(x, y, w, h, p.bg);
            self.border(x, y, w, h, if focus == id { p.accent } else { p.panel });
            if w < 360. || h < 350. || (id == 2 && h < 422.) || (id == 3 && w < 445.) {
                return;
            }
            let mid = x + w / 2.;
            match id {
                0 => {
                    let size = (w * 0.8).min(1370.);
                    let center = y + h / 2. - 84. * (1. - swap);
                    self.mark(mid, center, size / 81., p.accent);
                    if h > 670. {
                        let base = center + size * 0.12 + 50.;
                        let info = [
                            ("OS", "Omarchy"),
                            ("WM", "Hyprland"),
                            ("THEME", p.name),
                            ("FONT", "JetBrains Mono"),
                        ];
                        for (i, (key, val)) in info.iter().enumerate() {
                            if t >= 6.32 + i as f32 * 0.08 {
                                let y = base + i as f32 * 43.;
                                self.caption(
                                    mid - 280. + key.len() as f32 * 7.8,
                                    y,
                                    key,
                                    26.,
                                    p.accent,
                                );
                                self.caption(
                                    mid - 80. + val.len() as f32 * 7.8,
                                    y,
                                    val,
                                    26.,
                                    p.ink,
                                );
                            }
                        }
                    }
                }
                1 => {
                    self.rect(x + 4., y + 4., w - 8., 56., p.panel);
                    self.caption(mid, y + 31., "omarchy.org", 22., p.ink);
                    self.mark(mid, y + 176., w.min(900.) * 0.61 / 81., p.ink);
                    if w > 735. {
                        self.caption(
                            mid,
                            y + 297.,
                            "A beautiful, fun & agentic Linux distribution",
                            24.,
                            p.ink,
                        );
                    }
                    self.rect(mid - 101., y + 327., 202., 56., p.accent);
                    self.caption(mid, y + 355., "Download", 25., p.bg);
                    if h > 510. {
                        self.landscape(x + 42., y + 430., w - 84., h - 474., t, p);
                    }
                }
                2 => {
                    self.rect(x + 3., y + 3., w - 6., 47., p.panel);
                    self.caption(x + 123., y + 26., "colors.toml", 25., p.ink);
                    let names = [
                        "accent",
                        "background",
                        "red",
                        "yellow",
                        "green",
                        "cyan",
                        "blue",
                        "magenta",
                    ];
                    for (i, key) in names.iter().enumerate() {
                        let color = match i {
                            0 => p.accent,
                            1 => p.bg,
                            _ => p.swatches[i - 2],
                        };
                        let y = y + 81. + i as f32 * 40.;
                        self.caption(x + 28. + key.len() as f32 * 6.6, y, key, 22., p.accent);
                        self.caption(x + 286., y, &format!("= \"#{color:06x}\""), 22., p.ink);
                        self.rect(x + w - 55., y - 11., 22., 22., color);
                    }
                    self.rect(x + 3., y + h - 43., 122., 40., p.accent);
                    self.caption(x + 64., y + h - 23., "NORMAL", 21., p.bg);
                }
                _ => {
                    self.caption(x + 55., y + 34., "CPU", 25., p.accent);
                    for i in 0..24 {
                        let wave = (t * 4. + i as f32 * 0.4).sin() * 5.
                            + (t * 7. - i as f32 * 0.83).cos() * 4.;
                        let bars = ((14. + wave) * smooth(8.96, 9.4, t)) as usize;
                        for j in 0..bars {
                            let color = p.swatches[if j > 18 {
                                0
                            } else if j > 12 {
                                1
                            } else {
                                2
                            }];
                            self.rect(
                                x + 25. + i as f32 * 17.,
                                y + h - 85. - j as f32 * 12.,
                                14.,
                                9.,
                                color,
                            );
                        }
                    }
                    self.caption(x + 55., y + h - 38., "MEM", 22., p.ink);
                    self.rect(x + 93., y + h - 47., w - 117., 19., p.panel);
                    self.rect(
                        x + 93.,
                        y + h - 47.,
                        (w - 117.) * (0.47 + 0.08 * (t * 2.).sin()),
                        19.,
                        p.accent,
                    );
                }
            }
        };
        if editor > 0. {
            panel(
                2,
                970.,
                966. - 442. * editor,
                930. - 474. * active,
                442. * editor,
            );
        }
        if active > 0. {
            panel(3, 1900. - 456. * active, 524., 456. * active, 442.);
        }
        let term = (20. + 950. * swap, w, mix(904., h, swap));
        let web = (
            mix(1900. - 930. * browser, 20., swap),
            930. * browser + 950. * full,
            mix(h, 904., swap),
        );
        if swap < 0.5 && browser > 0. {
            panel(1, web.0, 62., web.1, web.2);
        }
        panel(0, term.0, 62., term.1, term.2);
        if swap >= 0.5 {
            panel(1, web.0, 62., web.1, web.2);
        }
        let p = selected;
        let key_w = keys.len() as f32 * 20. + 52.;
        let x = 960. - (key_w + name.len() as f32 * 20. + 44.) / 2.;
        let y = 1021. + 10. * (1. - smooth(at, at + 0.2, t));
        self.rect(x, y - 33., key_w, 66., p.accent);
        self.caption(x + key_w / 2., y, keys, 32., p.bg);
        self.caption(
            x + key_w + 37. + name.len() as f32 * 10.,
            y,
            name,
            32.,
            super::ICE,
        );
        if t >= 11.56 {
            let y = 516. + 105. * (1. - smooth(11.56, 11.96, t));
            self.rect(354., y - 205., 1240., 438., p.shadow);
            self.rect(340., y - 219., 1240., 438., p.bg);
            self.border(340., y - 219., 1240., 438., p.accent);
            self.caption(441., y - 162., "THEME", 25., p.ink);
            self.caption(
                1448.,
                y - 162.,
                &format!("{:02} / 12", index + 1),
                25.,
                p.ink,
            );
            for (i, color) in p.swatches.iter().enumerate() {
                self.rect(400. + i as f32 * 58., y + 125., 54., 44., *color);
            }
            self.caption(1448., y + 146., "colors.toml", 23., p.ink);
            let r = smooth(cuts[index], cuts[index] + 0.23, t);
            let width = 1120f32.min(word_width(p.name) * 12.);
            self.word(
                960.,
                y - 6. + 17. * (1. - r),
                p.name,
                width,
                tint(p.bg, p.accent, 0.72 + 0.28 * r),
            );
        }
        self.scale = scale;
        self.left = left;
        self.top = top;
        if t > 17.68 {
            self.rect(0., 0., 1920., 1080. * smooth(17.68, 18., t), NIGHT);
        }
    }

    fn landscape(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, p: Theme) {
        let pitch = w / 160.;
        self.rect(x, y, w, h, p.panel);
        let radius = (pitch * 12.).min(h * 0.22);
        for i in -12..=12 {
            let half = (144. - (i * i) as f32).sqrt() * radius / 12.;
            self.rect(
                x + w * 0.7 - half,
                y + h * 0.32 + i as f32 * radius / 12.,
                half * 2.,
                radius / 12.,
                p.swatches[1],
            );
        }
        for k in 0..3 {
            let color = tint(p.accent, p.shadow, 0.38 + 0.3 * k as f32);
            for i in 0..160 {
                let phase = i as f32 + t * (k + 1) as f32 * 1.8;
                let level = 0.47 - 0.15 * k as f32
                    + 0.08 * (phase * 0.08 + k as f32 * 4.).cos()
                    + 0.04 * (phase * 0.34).sin();
                let high = h * level;
                self.rect(x + i as f32 * pitch, y + h - high, pitch, high, color);
            }
        }
    }
}
