use vde_core::Rgb;
use vde_toolkit::{
    config::{self, Settings},
    theme::{Appearance, Wear, mixed},
};
use vde_vt::Colours;

const NAMED: usize = 16;

pub const SCHEMES: [Scheme; 16] = [
    Scheme {
        id: "carbonfox",
        name: "Carbonfox",
        background: 0x161616,
        foreground: 0xf2f4f8,
        cursor: 0xf2f4f8,
        selection: 0x2a2a2a,
        named: [
            0x282828, 0xee5396, 0x25be6a, 0x08bdba, 0x78a9ff, 0xbe95ff, 0x33b1ff, 0xdfdfe0,
            0x484848, 0xf16da6, 0x46c880, 0x2dc7c4, 0x8cb6ff, 0xc8a5ff, 0x52bdff, 0xe4e4e5,
        ],
    },
    Scheme {
        id: "catppuccin-latte",
        name: "Catppuccin Latte",
        background: 0xeff1f5,
        foreground: 0x4c4f69,
        cursor: 0xdc8a78,
        selection: 0xccd0da,
        named: [
            0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
            0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc,
        ],
    },
    Scheme {
        id: "catppuccin-mocha",
        name: "Catppuccin Mocha",
        background: 0x1e1e2e,
        foreground: 0xcdd6f4,
        cursor: 0xf5e0dc,
        selection: 0x45475a,
        named: [
            0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
            0x7f849c, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xcdd6f4,
        ],
    },
    Scheme {
        id: "dracula",
        name: "Dracula",
        background: 0x282a36,
        foreground: 0xf8f8f2,
        cursor: 0xf8f8f2,
        selection: 0x44475a,
        named: [
            0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
            0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
        ],
    },
    Scheme {
        id: "everforest-dark",
        name: "Everforest Dark",
        background: 0x2d353b,
        foreground: 0xd3c6aa,
        cursor: 0xd3c6aa,
        selection: 0x475258,
        named: [
            0x475258, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa,
            0x859289, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa,
        ],
    },
    Scheme {
        id: "gruvbox-dark",
        name: "Gruvbox Dark",
        background: 0x282828,
        foreground: 0xebdbb2,
        cursor: 0xebdbb2,
        selection: 0x504945,
        named: [
            0x3c3836, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
            0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
        ],
    },
    Scheme {
        id: "gruvbox-light",
        name: "Gruvbox Light",
        background: 0xfbf1c7,
        foreground: 0x3c3836,
        cursor: 0x3c3836,
        selection: 0xebdbb2,
        named: [
            0x3c3836, 0xcc241d, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x7c6f64,
            0x928374, 0x9d0006, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x3c3836,
        ],
    },
    Scheme {
        id: "kanagawa",
        name: "Kanagawa",
        background: 0x1f1f28,
        foreground: 0xdcd7ba,
        cursor: 0xc8c093,
        selection: 0x2d4f67,
        named: [
            0x16161d, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093,
            0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba,
        ],
    },
    Scheme {
        id: "nord",
        name: "Nord",
        background: 0x2e3440,
        foreground: 0xd8dee9,
        cursor: 0xd8dee9,
        selection: 0x434c5e,
        named: [
            0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
            0x616e88, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
        ],
    },
    Scheme {
        id: "rose-pine",
        name: "Rosé Pine",
        background: 0x191724,
        foreground: 0xe0def4,
        cursor: 0xe0def4,
        selection: 0x403d52,
        named: [
            0x26233a, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
            0x6e6a86, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
        ],
    },
    Scheme {
        id: "rose-pine-dawn",
        name: "Rosé Pine Dawn",
        background: 0xfaf4ed,
        foreground: 0x575279,
        cursor: 0x575279,
        selection: 0xdfdad9,
        named: [
            0x575279, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x9893a5,
            0x797593, 0xb4637a, 0x286983, 0xea9d34, 0x56949f, 0x907aa9, 0xd7827e, 0x575279,
        ],
    },
    Scheme {
        id: "ruby-plum",
        name: "Ruby Plum",
        background: 0x1f1a24,
        foreground: 0xf9f8fb,
        cursor: 0xdb2777,
        selection: 0x362d3d,
        named: [
            0x362d3d, 0xf16f7e, 0x7bcba1, 0xf0c781, 0xa0ccfa, 0xf181af, 0x8dd1dd, 0xd4c7e1,
            0x968d9f, 0xff909a, 0x9ce4bd, 0xfada99, 0xbadbfe, 0xf7b1df, 0xb0eaf1, 0xf9f8fb,
        ],
    },
    Scheme {
        id: "ruby-plum-light",
        name: "Ruby Plum Light",
        background: 0xf7f3f8,
        foreground: 0x2a2032,
        cursor: 0xc9286f,
        selection: 0xdfd5e4,
        named: [
            0xdfd5e4, 0xbd2c43, 0x23744d, 0x875700, 0x28639f, 0xad2163, 0x1d6f7d, 0x43374c,
            0x6c6075, 0xc63f53, 0x2f8259, 0x966512, 0x3a74b0, 0xa03b7c, 0x2a7e8c, 0x2a2032,
        ],
    },
    Scheme {
        id: "solarized-dark",
        name: "Solarized Dark",
        background: 0x002b36,
        foreground: 0x93a1a1,
        cursor: 0x93a1a1,
        selection: 0x073642,
        named: [
            0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
            0x586e75, 0xcb4b16, 0x859900, 0xb58900, 0x268bd2, 0x6c71c4, 0x2aa198, 0xfdf6e3,
        ],
    },
    Scheme {
        id: "solarized-light",
        name: "Solarized Light",
        background: 0xfdf6e3,
        foreground: 0x586e75,
        cursor: 0x586e75,
        selection: 0xeee8d5,
        named: [
            0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0x93a1a1,
            0x657b83, 0xcb4b16, 0x859900, 0xb58900, 0x268bd2, 0x6c71c4, 0x2aa198, 0x002b36,
        ],
    },
    Scheme {
        id: "tokyo-night",
        name: "Tokyo Night",
        background: 0x1a1b26,
        foreground: 0xc0caf5,
        cursor: 0xc0caf5,
        selection: 0x283457,
        named: [
            0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
            0x565f89, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
        ],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub id: &'static str,
    pub name: &'static str,
    background: u32,
    foreground: u32,
    cursor: u32,
    selection: u32,
    named: [u32; NAMED],
}

impl Scheme {
    pub fn chosen(terminal: &config::Terminal) -> Option<&'static Self> {
        let asked = terminal.colours.as_deref()?;

        SCHEMES.iter().find(|scheme| scheme.id == asked)
    }

    fn colours(&self) -> Colours {
        Colours {
            foreground: of(self.foreground),
            background: of(self.background),
            cursor: of(self.cursor),
            selection_background: of(self.selection),
            selection_foreground: None,
            indexed: indexed(self.named.map(of)),
        }
    }
}

pub fn colours_for(settings: &Settings) -> Colours {
    Scheme::chosen(&settings.terminal).map_or_else(|| of_the_desktop(settings), Scheme::colours)
}

fn of_the_desktop(settings: &Settings) -> Colours {
    const SELECTED: f32 = 0.28;

    const DARK: [u32; NAMED] = [
        0x1c1c20, 0xe5737f, 0x8fc98b, 0xe0b872, 0x7ea6e0, 0xc4a7e7, 0x76c5c0, 0xc8c8cf, 0x6e6e7a,
        0xf28d98, 0xa9dba5, 0xf0cd8d, 0x9bbcf0, 0xd6bff2, 0x93dad5, 0xf2f2f5,
    ];
    const LIGHT: [u32; NAMED] = [
        0x26262b, 0xb3303f, 0x2f7a34, 0x8a5d00, 0x2559a8, 0x7a4fb5, 0x0f7470, 0x6a6a75, 0x55555f,
        0xc93f4f, 0x3b8b40, 0x9c6b06, 0x3069bd, 0x8a5fc5, 0x1b827e, 0x8a8a95,
    ];

    let wear = Wear::of(settings.theme());
    let named = match settings.appearance {
        Appearance::Dark => DARK,
        Appearance::Light => LIGHT,
    };

    Colours {
        foreground: wear.text,
        background: wear.ground,
        cursor: wear.accent,
        selection_background: mixed(wear.ground, wear.accent, SELECTED),
        selection_foreground: None,
        indexed: indexed(named.map(of)),
    }
}

const fn of(hex: u32) -> Rgb {
    let [_, red, green, blue] = hex.to_be_bytes();

    Rgb::new(red, green, blue)
}

fn indexed(named: [Rgb; NAMED]) -> [Rgb; 256] {
    std::array::from_fn(|index| {
        named
            .get(index)
            .copied()
            .unwrap_or_else(|| beyond_the_named(index))
    })
}

fn beyond_the_named(index: usize) -> Rgb {
    const FIRST_GREY: usize = 232;
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    const SIDE: usize = LEVELS.len();

    if index >= FIRST_GREY {
        let grey = 8 + 10 * (index - FIRST_GREY) as u8;

        return Rgb::new(grey, grey, grey);
    }

    let place = index - NAMED;

    Rgb::new(
        LEVELS[place / (SIDE * SIDE)],
        LEVELS[place / SIDE % SIDE],
        LEVELS[place % SIDE],
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vde_core::Rgb;
    use vde_toolkit::{
        config::{Settings, Terminal},
        theme::{Appearance, Wear, contrast},
    };

    use super::{SCHEMES, beyond_the_named, colours_for};

    fn settings(colours: Option<&str>, appearance: Appearance) -> Settings {
        Settings {
            appearance,
            terminal: Terminal {
                colours: colours.map(str::to_owned),
                ..Terminal::default()
            },
            ..Settings::default()
        }
    }

    #[test]
    fn the_cube_and_the_greys_are_those_of_xterm() {
        assert_eq!(beyond_the_named(16), Rgb::new(0, 0, 0));
        assert_eq!(beyond_the_named(67), Rgb::new(95, 135, 175));
        assert_eq!(beyond_the_named(231), Rgb::new(255, 255, 255));
        assert_eq!(beyond_the_named(232), Rgb::new(8, 8, 8));
        assert_eq!(beyond_the_named(255), Rgb::new(238, 238, 238));
    }

    #[test]
    fn unless_a_scheme_is_chosen_the_colours_are_those_of_the_desktop() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let usual = settings(None, appearance);
            let wear = Wear::of(usual.theme());
            let colours = colours_for(&usual);

            assert_eq!(colours.background, wear.ground);
            assert_eq!(colours.foreground, wear.text);
            assert_eq!(colours.is_dark(), appearance == Appearance::Dark);
            assert_eq!(colours_for(&settings(Some("gone"), appearance)), colours);
        }
    }

    #[test]
    fn every_scheme_has_a_name_of_its_own_and_can_be_read() {
        let ids: HashSet<_> = SCHEMES.iter().map(|scheme| scheme.id).collect();
        let names: HashSet<_> = SCHEMES.iter().map(|scheme| scheme.name).collect();

        assert_eq!((ids.len(), names.len()), (SCHEMES.len(), SCHEMES.len()));

        for scheme in SCHEMES {
            let colours = colours_for(&settings(Some(scheme.id), Appearance::Dark));

            assert!(
                contrast(colours.foreground, colours.background) > 4.0,
                "{}",
                scheme.id
            );
        }
    }
}
