use vde_core::Rgb;

use crate::wear::{BLACK, WHITE, Wear, luminance, mixed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finish {
    #[default]
    Flat,
    Surface,
    Page,
    Raised,
    Sunk,
    Bright,
    Chosen(Rgb),
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gloss {
    pub top: Rgb,
    pub lower: Rgb,
    pub thicker: f32,
    pub rim: f32,
    pub reach: f32,
}

impl Finish {
    pub fn gloss_on(self, colour: Rgb, opacity: f32) -> Option<Gloss> {
        const A_VEIL: f32 = 0.6;
        const THICKER: f32 = 1.45;
        const AS_FAR_AS_IT_GOES: f32 = 130.0;
        const DOWN_A_PAGE: f32 = 150.0;
        const DOWN_AN_EDGE: f32 = 90.0;
        const BRIGHT: f32 = 0.3;

        let is_a_veil =
            opacity < A_VEIL && matches!(self, Self::Raised | Self::Chosen(_) | Self::Line);

        if is_a_veil {
            return Some(Gloss {
                top: colour,
                lower: colour,
                thicker: THICKER,
                rim: 0.0,
                reach: AS_FAR_AS_IT_GOES,
            });
        }

        let is_light = luminance(colour) > BRIGHT;
        let whiter = |share| mixed(colour, WHITE, share);
        let darker = |share| mixed(colour, BLACK, share);

        let (top, lower, rim, reach) = match (self, is_light) {
            (Self::Flat, _) | (Self::Line, true) => return None,

            (Self::Surface, false) => (whiter(0.09), whiter(0.02), 0.0, AS_FAR_AS_IT_GOES),
            (Self::Surface, true) => (whiter(0.5), whiter(0.1), 0.0, AS_FAR_AS_IT_GOES),
            (Self::Page, false) => (whiter(0.04), colour, 0.0, DOWN_A_PAGE),
            (Self::Page, true) => (darker(0.03), colour, 0.0, DOWN_A_PAGE),
            (Self::Raised, false) => (whiter(0.05), darker(0.06), 0.09, AS_FAR_AS_IT_GOES),
            (Self::Raised, true) => (whiter(0.6), whiter(0.2), 0.6, AS_FAR_AS_IT_GOES),
            (Self::Sunk, false) => (darker(0.4), darker(0.16), 0.0, AS_FAR_AS_IT_GOES),
            (Self::Sunk, true) => (darker(0.07), darker(0.015), 0.0, AS_FAR_AS_IT_GOES),
            (Self::Bright, true) => (whiter(0.26), darker(0.09), 0.45, AS_FAR_AS_IT_GOES),
            (Self::Bright, false) => (whiter(0.1), darker(0.09), 0.35, AS_FAR_AS_IT_GOES),

            (Self::Chosen(accent), false) => (
                mixed(colour, accent, 0.2),
                darker(0.08),
                0.2,
                AS_FAR_AS_IT_GOES,
            ),
            (Self::Chosen(accent), true) => (
                whiter(0.3),
                mixed(colour, accent, 0.08),
                0.7,
                AS_FAR_AS_IT_GOES,
            ),

            (Self::Line, false) => (whiter(0.22), colour, 0.0, DOWN_AN_EDGE),
        };

        Some(Gloss {
            top,
            lower,
            thicker: 1.0,
            rim,
            reach,
        })
    }
}

impl Wear {
    pub fn finish_of(&self, colour: Rgb) -> Finish {
        const LEAST_OF_THE_ACCENT: f32 = 0.1;
        const LIKE_THE_ACCENT: f32 = 0.96;
        const COLOURLESS: f32 = 12.0;
        const MOST_RAISED: f32 = 0.34;

        if !self.is_satin {
            return Finish::Flat;
        }

        if colour == self.bar {
            return Finish::Surface;
        }

        if colour == self.ground || colour == self.floor {
            return Finish::Page;
        }

        if [
            self.accent,
            self.danger,
            self.warning,
            self.success,
            self.info,
        ]
        .contains(&colour)
        {
            return Finish::Bright;
        }

        let hue = away_from_grey(colour);
        let of_the_accent = away_from_grey(self.accent);
        let strength = length(hue);
        let whole = length(of_the_accent);

        let is_tinted = whole > COLOURLESS
            && strength > whole * LEAST_OF_THE_ACCENT
            && dot(hue, of_the_accent) > strength * whole * LIKE_THE_ACCENT;

        if is_tinted {
            return Finish::Chosen(self.accent);
        }

        let from_the_ground = share_between(self.ground, self.text, colour);

        if (0.0..=MOST_RAISED).contains(&from_the_ground) && strength < COLOURLESS {
            Finish::Raised
        } else {
            Finish::Flat
        }
    }
}

fn channels(colour: Rgb) -> [f32; 3] {
    [colour.red, colour.green, colour.blue].map(f32::from)
}

fn away_from_grey(colour: Rgb) -> [f32; 3] {
    let all = channels(colour);
    let grey = all.iter().sum::<f32>() / 3.0;

    all.map(|channel| channel - grey)
}

fn dot(one: [f32; 3], other: [f32; 3]) -> f32 {
    one.iter().zip(other).map(|(one, other)| one * other).sum()
}

fn length(of: [f32; 3]) -> f32 {
    dot(of, of).sqrt()
}

fn share_between(from: Rgb, to: Rgb, colour: Rgb) -> f32 {
    let [from, to, colour] = [from, to, colour].map(channels);

    let way = [0, 1, 2].map(|at| to[at] - from[at]);
    let gone = [0, 1, 2].map(|at| colour[at] - from[at]);

    dot(gone, way) / dot(way, way).max(1.0)
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::Finish;
    use crate::{Appearance, Theme, Wear, contrast, luminance, mixed};

    fn worn(appearance: Appearance) -> Wear {
        Wear::of(Theme::of(appearance).in_satin(true))
    }

    #[test]
    fn every_ground_has_its_finish_and_words_have_none() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);

            for (colour, finish) in [
                (wear.bar, Finish::Surface),
                (wear.ground, Finish::Page),
                (wear.floor, Finish::Page),
                (wear.raised, Finish::Raised),
                (wear.lifted, Finish::Raised),
                (mixed(wear.bar, wear.text, 0.07), Finish::Raised),
                (wear.accent, Finish::Bright),
                (
                    mixed(wear.ground, wear.accent, 0.2),
                    Finish::Chosen(wear.accent),
                ),
                (
                    mixed(wear.bar, wear.accent, 0.28),
                    Finish::Chosen(wear.accent),
                ),
                (wear.text, Finish::Flat),
                (wear.faint, Finish::Flat),
                (Rgb::new(40, 130, 60), Finish::Flat),
            ] {
                assert_eq!(wear.finish_of(colour), finish, "{appearance:?} {colour}");
            }
        }
    }

    #[test]
    fn nothing_shines_in_the_flat_look_or_in_high_contrast() {
        let theme = Theme::of(Appearance::Dark);

        for theme in [theme, theme.in_satin(true).in_high_contrast()] {
            let wear = Wear::of(theme);

            for colour in [wear.bar, wear.ground, wear.raised, wear.accent] {
                assert_eq!(wear.finish_of(colour), Finish::Flat);
            }
        }
    }

    #[test]
    fn what_is_written_on_a_shining_ground_stays_legible() {
        const LEGIBLE: f32 = 4.5;

        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);

            for (ground, ink) in [
                (wear.bar, wear.text),
                (wear.bar, wear.faint),
                (wear.raised, wear.text),
                (wear.raised, wear.faint),
                (mixed(wear.ground, wear.accent, 0.2), wear.text),
                (wear.accent, wear.on_accent),
            ] {
                let gloss = wear.finish_of(ground).gloss_on(ground, 1.0).unwrap();

                for shown in [gloss.top, gloss.lower] {
                    let found = contrast(ink, shown);

                    assert!(found >= LEGIBLE, "{appearance:?} {ground} {shown}: {found}");
                }
            }
        }
    }

    #[test]
    fn light_falls_from_above() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);

            for ground in [wear.bar, wear.raised, wear.accent] {
                let gloss = wear.finish_of(ground).gloss_on(ground, 1.0).unwrap();

                assert!(luminance(gloss.top) > luminance(gloss.lower));
            }

            let sunk = Finish::Sunk.gloss_on(wear.raised, 1.0).unwrap();

            assert!(luminance(sunk.top) < luminance(sunk.lower));
        }
    }
}
