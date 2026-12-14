// Selected colors.toml values from omacom/omarchy, in the order shown in Grid.
#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub name: &'static str,
    pub bg: u32,
    pub shadow: u32,
    pub panel: u32,
    pub ink: u32,
    pub accent: u32,
    pub swatches: [u32; 6],
}

#[rustfmt::skip]
pub(super) const THEMES: [Theme; 12] = [
    Theme { name: "TOKYO NIGHT", bg: 0x1a1b26, shadow: 0x13141c, panel: 0x24283b, ink: 0xc0caf5, accent: 0x7aa2f7,
            swatches: [0xf7768e, 0xe0af68, 0x9ece6a, 0x449dab, 0x7aa2f7, 0xad8ee6] },
    Theme { name: "GRUVBOX", bg: 0x282828, shadow: 0x1e1e1e, panel: 0x3c3836, ink: 0xd4be98, accent: 0x7daea3,
            swatches: [0xea6962, 0xd8a657, 0xa9b665, 0x89b482, 0x7daea3, 0xd3869b] },
    Theme { name: "EVERFOREST", bg: 0x2d353b, shadow: 0x21272c, panel: 0x343f44, ink: 0xd3c6aa, accent: 0x7fbbb3,
            swatches: [0xe67e80, 0xdbbc7f, 0xa7c080, 0x83c092, 0x7fbbb3, 0xd699b6] },
    Theme { name: "KANAGAWA", bg: 0x1f1f28, shadow: 0x17171e, panel: 0x223249, ink: 0xdcd7ba, accent: 0xdcd7ba,
            swatches: [0xc34043, 0xc0a36e, 0x76946a, 0x6a9589, 0x7e9cd8, 0x957fb8] },
    Theme { name: "CATPPUCCIN LATTE", bg: 0xeff1f5, shadow: 0xe3e4e8, panel: 0xdce0e8, ink: 0x4c4f69, accent: 0x1e66f5,
            swatches: [0xd20f39, 0xdf8e1d, 0x40a02b, 0x179299, 0x1e66f5, 0xea76cb] },
    Theme { name: "ROSE PINE", bg: 0xfaf4ed, shadow: 0xede7e1, panel: 0xf2e9e1, ink: 0x575279, accent: 0x56949f,
            swatches: [0xb4637a, 0xea9d34, 0x286983, 0xd7827e, 0x56949f, 0x907aa9] },
    Theme { name: "JADE HORSE", bg: 0x142620, shadow: 0x0f1e19, panel: 0x203b31, ink: 0xf0faf4, accent: 0x8bcbb1,
            swatches: [0xd88d91, 0xc5cc91, 0x8bcbb1, 0x86c7c5, 0x96b7d0, 0xb7a1c8] },
    Theme { name: "RISTRETTO", bg: 0x2c2525, shadow: 0x211b1b, panel: 0x3d2f2a, ink: 0xe6d9db, accent: 0xf38d70,
            swatches: [0xfd6883, 0xf9cc6c, 0xadda78, 0x85dacc, 0xf38d70, 0xa8a9eb] },
    Theme { name: "LUMON", bg: 0x16242d, shadow: 0x101b21, panel: 0x1b2d40, ink: 0xf2fcff, accent: 0x8bc9eb,
            swatches: [0x4d86b0, 0x6fa4c9, 0x5e95bc, 0xb4e4f6, 0x6fb8e3, 0x8bc9eb] },
    Theme { name: "NORD", bg: 0x2e3440, shadow: 0x222730, panel: 0x3b4252, ink: 0xd8dee9, accent: 0x81a1c1,
            swatches: [0xbf616a, 0xebcb8b, 0xa3be8c, 0x88c0d0, 0x81a1c1, 0xb48ead] },
    Theme { name: "HACKERMAN", bg: 0x0B0C16, shadow: 0x080910, panel: 0x151828, ink: 0xddf7ff, accent: 0x82FB9C,
            swatches: [0x50f872, 0x50f7d4, 0x4fe88f, 0x7cf8f7, 0x829dd4, 0x86a7df] },
    Theme { name: "CATPPUCCIN", bg: 0x1e1e2e, shadow: 0x161622, panel: 0x313244, ink: 0xcdd6f4, accent: 0x89b4fa,
            swatches: [0xf38ba8, 0xf9e2af, 0xa6e3a1, 0x94e2d5, 0x89b4fa, 0xf5c2e7] },
];
