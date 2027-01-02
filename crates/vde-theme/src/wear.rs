use vde_core::Rgb;

use crate::{
    Hue, Theme,
    oklch::{Oklch, linear},
};

pub const WHITE: Rgb = Rgb::new(255, 255, 255);
pub const BLACK: Rgb = Rgb::new(0, 0, 0);
const TEXT: f32 = 7.0;
const LETTER: f32 = 4.6;
const ON_ACCENT: f32 = 4.5;

pub const TINTED: f32 = 0.16;

struct Contrasts {
    letter: f32,
    accent: f32,
    off: f32,
    bar: f32,
    raised: f32,
    lifted: f32,
    line: f32,
    faint: f32,
}

impl Contrasts {
    const USUAL: Self = Self {
        letter: LETTER,
        accent: 3.0,
        off: 2.0,
        bar: 0.035,
        raised: 0.08,
        lifted: 0.14,
        line: 0.16,
        faint: 0.62,
    };
    const HIGH: Self = Self {
        letter: 9.0,
        accent: 7.0,
        off: 4.5,
        bar: 0.0,
        raised: 0.1,
        lifted: 0.2,
        line: 0.65,
        faint: 0.9,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wear {
    pub ground: Rgb,
    pub floor: Rgb,
    pub bar: Rgb,
    pub raised: Rgb,
    pub lifted: Rgb,
    pub line: Rgb,
    pub off: Rgb,
    pub text: Rgb,
    pub faint: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
    pub accent_ink: Rgb,
    pub on_accent: Rgb,
    pub together: Rgb,
    pub danger: Rgb,
    pub warning: Rgb,
    pub success: Rgb,
    pub info: Rgb,
    pub is_in_high_contrast: bool,
    pub is_satin: bool,
}

impl Wear {
    pub fn on_the_way_to(&self, to: &Self, share: f32) -> Self {
        const TURNS_IN_A: f32 = 5.0;

        let turned = ((share - 0.5) * TURNS_IN_A + 0.5).clamp(0.0, 1.0);
        let between = |colour: fn(&Self) -> Rgb| mixed(colour(self), colour(to), share);
        let ink = |colour: fn(&Self) -> Rgb| mixed(colour(self), colour(to), turned);

        Self {
            ground: between(|wear| wear.ground),
            floor: between(|wear| wear.floor),
            bar: between(|wear| wear.bar),
            raised: between(|wear| wear.raised),
            lifted: between(|wear| wear.lifted),
            line: between(|wear| wear.line),
            off: between(|wear| wear.off),
            text: ink(|wear| wear.text),
            faint: ink(|wear| wear.faint),
            dim: ink(|wear| wear.dim),
            accent: between(|wear| wear.accent),
            accent_ink: ink(|wear| wear.accent_ink),
            on_accent: ink(|wear| wear.on_accent),
            together: ink(|wear| wear.together),
            danger: ink(|wear| wear.danger),
            warning: ink(|wear| wear.warning),
            success: ink(|wear| wear.success),
            info: ink(|wear| wear.info),
            is_satin: to.is_satin,
            is_in_high_contrast: if share >= 0.5 {
                to.is_in_high_contrast
            } else {
                self.is_in_high_contrast
            },
        }
    }

    pub const fn promised_letter(&self) -> f32 {
        if self.is_in_high_contrast {
            Contrasts::HIGH.letter
        } else {
            Contrasts::USUAL.letter
        }
    }

    pub fn readable(&self, first: Rgb, fallback: Rgb, behind: Rgb) -> Rgb {
        let first_ratio = contrast(first, behind);

        if first_ratio >= self.promised_letter() || first_ratio >= contrast(fallback, behind) {
            first
        } else {
            fallback
        }
    }

    pub fn colour_of(&self, hue: Hue) -> Rgb {
        const APART: f32 = 360.0 / Hue::ALL.len() as f32;

        legible(of_a_hue(hue as u8 as f32 * APART), self.lifted, LETTER)
    }

    pub fn of(theme: impl Into<Theme>) -> Self {
        const LINE_IN_SATIN: f32 = 0.11;

        let theme = &theme.into();
        let contrasts = if theme.is_in_high_contrast() {
            Contrasts::HIGH
        } else {
            Contrasts::USUAL
        };
        let is_satin = theme.is_satin && !theme.is_in_high_contrast();
        let toward_text = |share: f32| mixed(theme.background, theme.foreground, share);

        let bar = toward_text(contrasts.bar);
        let raised = toward_text(contrasts.raised);
        let lifted = toward_text(contrasts.lifted);

        let text = legible(theme.foreground, lifted, TEXT);
        let ink = |colour: Rgb| legible(colour, lifted, contrasts.letter);
        let accent = legible(theme.accent, bar, contrasts.accent);

        let on_accent = [theme.background, text, BLACK, WHITE]
            .into_iter()
            .find(|colour| contrast(*colour, accent) >= ON_ACCENT)
            .unwrap_or(BLACK);

        let danger = ink(theme.danger);
        let warning = ink(theme.warning);
        let info = ink(theme.info);

        let together = [warning, danger, info]
            .into_iter()
            .find(|colour| apart(*colour, accent) >= 80.0)
            .unwrap_or(danger);

        Self {
            ground: theme.background,
            floor: floor_under(theme),
            bar,
            raised,
            lifted,
            line: toward_text(if is_satin {
                LINE_IN_SATIN
            } else {
                contrasts.line
            }),
            off: legible(toward_text(0.3), raised, contrasts.off),
            text,
            faint: ink(toward_text(contrasts.faint)),
            dim: legible(theme.faint, theme.background, contrasts.letter),
            accent,
            accent_ink: ink(theme.accent),
            on_accent,
            together,
            danger,
            warning,
            success: ink(theme.success),
            info,
            is_in_high_contrast: theme.is_in_high_contrast(),
            is_satin,
        }
    }
}

fn of_a_hue(hue: f32) -> Rgb {
    Oklch {
        light: 0.74,
        chroma: 0.13,
        hue,
    }
    .into()
}

pub fn apart(one: Rgb, other: Rgb) -> f32 {
    let red = f32::from(one.red) - f32::from(other.red);
    let green = f32::from(one.green) - f32::from(other.green);
    let blue = f32::from(one.blue) - f32::from(other.blue);

    (red * red + green * green + blue * blue).sqrt()
}

fn floor_under(theme: &Theme) -> Rgb {
    const DEEPER: f32 = 0.28;
    const GREYER: f32 = 0.09;

    let ground = theme.background;

    if contrast(WHITE, ground) > contrast(BLACK, ground) {
        mixed(ground, BLACK, DEEPER)
    } else {
        mixed(ground, theme.foreground, GREYER)
    }
}

pub fn legible(colour: Rgb, behind: Rgb, least: f32) -> Rgb {
    const STEPS: u8 = 20;

    let toward = if contrast(WHITE, behind) > contrast(BLACK, behind) {
        WHITE
    } else {
        BLACK
    };

    (0..=STEPS)
        .map(|step| mixed(colour, toward, f32::from(step) / f32::from(STEPS)))
        .find(|colour| contrast(*colour, behind) >= least)
        .unwrap_or(toward)
}

pub fn mixed(from: Rgb, to: Rgb, share: f32) -> Rgb {
    let part = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * share).round() as u8
    };

    Rgb::new(
        part(from.red, to.red),
        part(from.green, to.green),
        part(from.blue, to.blue),
    )
}

pub fn contrast(one: Rgb, other: Rgb) -> f32 {
    let one = luminance(one) + 0.05;
    let other = luminance(other) + 0.05;

    one.max(other) / one.min(other)
}

pub fn luminance(colour: Rgb) -> f32 {
    0.2126 * linear(colour.red) + 0.7152 * linear(colour.green) + 0.0722 * linear(colour.blue)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use vde_core::Rgb;

    use super::{Contrasts, LETTER, ON_ACCENT, TEXT, TINTED, Wear, contrast, mixed};
    use crate::{Appearance, Hue, Theme};

    const SHIPPED: [Appearance; 2] = [Appearance::Dark, Appearance::Light];
    const ACCENT: f32 = Contrasts::USUAL.accent;

    #[test]
    fn every_theme_shipped_leaves_the_interface_legible() {
        for name in SHIPPED {
            let wear = Wear::of(Theme::of(name));

            for (what, letter, behind, least) in [
                ("text", wear.text, wear.lifted, TEXT),
                ("faint text", wear.faint, wear.lifted, LETTER),
                ("text in the accent", wear.accent_ink, wear.lifted, LETTER),
                ("text on a warning", wear.ground, wear.warning, LETTER),
                ("text on the accent", wear.on_accent, wear.accent, ON_ACCENT),
                ("the accent", wear.accent, wear.bar, ACCENT),
            ] {
                let found = contrast(letter, behind);

                assert!(found >= least, "{name:?}: {what} has {found}");
            }
        }
    }

    #[test]
    fn in_high_contrast_everything_that_is_read_and_every_edge_stands_out() {
        for name in SHIPPED {
            let wear = Wear::of(Theme::of(name).in_high_contrast());

            for (what, letter, behind, least) in [
                ("text", wear.text, wear.lifted, 12.0),
                ("faint text", wear.faint, wear.lifted, 9.0),
                ("dim text", wear.dim, wear.ground, 9.0),
                ("text in the accent", wear.accent_ink, wear.lifted, 9.0),
                ("a danger", wear.danger, wear.lifted, 9.0),
                ("text on the accent", wear.on_accent, wear.accent, ON_ACCENT),
                ("the accent", wear.accent, wear.bar, 7.0),
                ("a line", wear.line, wear.ground, 7.0),
                ("what is off", wear.off, wear.raised, 4.5),
            ] {
                let found = contrast(letter, behind);

                assert!(found >= least, "{name:?}: {what} has {found}");
            }
        }
    }

    #[test]
    fn a_host_has_one_colour_that_is_read_in_every_theme_shipped() {
        for name in SHIPPED {
            let wear = Wear::of(Theme::of(name));
            let hosts = ["box", "web-1", "web-2", "db.example.org", "10.0.0.7", "pi"];

            for host in hosts {
                let of = |name: &str| wear.colour_of(Hue::of_a_name(name));
                let colour = of(host);
                let tinted = mixed(wear.bar, colour, TINTED);

                assert_eq!(colour, of(&host.to_uppercase()));
                assert!(contrast(wear.ground, colour) >= LETTER, "{name:?}: {host}");
                assert!(contrast(wear.text, tinted) >= LETTER, "{name:?}: {host}");
            }

            let colours: BTreeSet<_> = hosts
                .iter()
                .map(|host| {
                    let Rgb { red, green, blue } = wear.colour_of(Hue::of_a_name(host));

                    (red, green, blue)
                })
                .collect();

            assert!(colours.len() >= 4, "{name:?}: {colours:?}");
        }
    }

    #[test]
    fn cards_stand_out_from_the_floor_in_every_theme_shipped() {
        for name in SHIPPED {
            let wear = Wear::of(Theme::of(name));

            assert_ne!(wear.floor, wear.ground, "{name:?}");
            assert!(contrast(wear.accent, wear.floor) >= 2.5, "{name:?}");
            assert_ne!(wear.together, wear.accent, "{name:?}");
            assert!(contrast(wear.together, wear.floor) >= 2.5, "{name:?}");
        }
    }

    #[test]
    fn a_theme_nobody_can_read_still_has_a_legible_interface() {
        let mut theme = Theme::of(Appearance::Dark);

        theme.foreground = mixed(theme.background, theme.foreground, 0.1);
        theme.accent = theme.background;

        let wear = Wear::of(theme);

        assert!(contrast(wear.text, wear.raised) >= TEXT);
        assert!(contrast(wear.accent, wear.bar) >= ACCENT);
    }
}
