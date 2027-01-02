use vde_core::Rgb;

use crate::wear::{BLACK, WHITE, Wear, luminance, mixed};

const STRENGTH: f32 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finish {
    #[default]
    Flat,
    Surface,
    Deep(Depth),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Depth {
    pub piece: Piece,
    pub is_dark: bool,
    pub lies_on_itself: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Card,
    Raised,
    Bright,
    Chosen(Rgb),
    Sunk,
    Held,
    LitTrack,
    KnobOn,
    KnobOff,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falling {
    pub top: Rgb,
    pub reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relief {
    pub top: Rgb,
    pub low: Rgb,
    pub rim: [f32; 2],
    pub within: f32,
    pub below: f32,
}

impl Finish {
    pub const fn lying_on_itself(self) -> Self {
        match self {
            Self::Deep(depth) => Self::Deep(Depth {
                lies_on_itself: true,
                ..depth
            }),
            other => other,
        }
    }

    pub const fn is_raised(self) -> bool {
        matches!(
            self,
            Self::Deep(Depth {
                piece: Piece::Card | Piece::Raised | Piece::Bright | Piece::Chosen(_),
                ..
            })
        )
    }
}

pub fn falling_on(surface: Rgb) -> Falling {
    const ON_DARK: f32 = 0.03;
    const ON_LIGHT: f32 = 0.25;
    const LIGHT: f32 = 0.3;
    const REACH: f32 = 130.0;

    let share = if luminance(surface) > LIGHT {
        ON_LIGHT
    } else {
        ON_DARK
    };

    Falling {
        top: mixed(surface, WHITE, share),
        reach: REACH,
    }
}

impl Depth {
    pub fn relief_of(self, colour: Rgb) -> Relief {
        let relief = if self.is_dark {
            self.piece.in_the_dark(colour)
        } else {
            self.piece.in_the_light(colour)
        };

        let strength = if matches!(self.piece, Piece::KnobOn | Piece::KnobOff) {
            1.0
        } else {
            STRENGTH
        };

        Relief {
            rim: relief.rim.map(|share| share * strength),
            within: relief.within * strength,
            below: if self.lies_on_itself {
                0.0
            } else {
                relief.below * strength
            },
            ..relief
        }
    }

    pub const fn as_tall_as(self, height: f32) -> Self {
        const TALLEST_BUTTON: f32 = 64.0;

        match self.piece {
            Piece::Raised if height > TALLEST_BUTTON => Self {
                piece: Piece::Card,
                ..self
            },
            _ => self,
        }
    }
}

impl Piece {
    fn in_the_dark(self, colour: Rgb) -> Relief {
        const SHADOW: f32 = -0.55;
        const LIP: f32 = 0.1;
        const WELL: Relief = Relief {
            top: BLACK,
            low: BLACK,
            rim: [-0.5, 0.03],
            within: 0.55,
            below: LIP,
        };

        let whiter = |share: f32| mixed(colour, WHITE, share * STRENGTH);
        let darker = |share: f32| mixed(colour, BLACK, share * STRENGTH);
        let raised = |top, low, rim| Relief {
            top,
            low,
            rim,
            within: 0.0,
            below: SHADOW,
        };
        let sunk = |top, low| Relief { top, low, ..WELL };
        let darkened = |share: f32| mixed(colour, BLACK, 0.1 + share * STRENGTH);

        match self {
            Self::Card => Relief {
                below: -0.42,
                ..raised(whiter(0.016), darker(0.05), [0.035, 0.008])
            },
            Self::Raised => raised(whiter(0.07), darker(0.14), [0.09, 0.02]),
            Self::Bright => raised(whiter(0.18), darker(0.13), [0.26, 0.02]),
            Self::Chosen(accent) => raised(
                mixed(colour, accent, 0.12 * STRENGTH),
                darker(0.14),
                [0.13, 0.03],
            ),
            Self::Sunk => sunk(darker(0.5), darker(0.14)),
            Self::Held => sunk(darker(0.46), darker(0.2)),
            Self::LitTrack => Relief {
                rim: [-0.5, 0.0],
                ..sunk(darkened(0.3), darkened(0.16))
            },
            Self::KnobOn => raised(
                Rgb::new(0xf8, 0xf6, 0xfc),
                Rgb::new(0xc3, 0xc0, 0xc8),
                [0.5, 0.05],
            ),
            Self::KnobOff => raised(
                Rgb::new(0xa9, 0xa9, 0xb1),
                Rgb::new(0x78, 0x78, 0x80),
                [0.3, 0.05],
            ),
        }
    }

    fn in_the_light(self, colour: Rgb) -> Relief {
        const SHADE: Rgb = Rgb::new(0x2a, 0x24, 0x40);
        const SHADOW: f32 = -0.2;
        const LIP: f32 = 0.95;
        const WELL: Relief = Relief {
            top: WHITE,
            low: WHITE,
            rim: [-0.15, -0.045],
            within: 0.17,
            below: LIP,
        };

        let whiter = |share: f32| mixed(colour, WHITE, share);
        let darker = |share: f32| mixed(colour, BLACK, share * STRENGTH);
        let shaded = |share: f32| mixed(colour, SHADE, share * STRENGTH);
        let raised = |top, low, rim| Relief {
            top,
            low,
            rim,
            within: 0.0,
            below: SHADOW,
        };
        let sunk = |top, low| Relief { top, low, ..WELL };

        match self {
            Self::Card => Relief {
                below: -0.11,
                ..raised(whiter(0.75), whiter(0.6), [-0.05, -0.085])
            },
            Self::Raised => raised(whiter(0.9), whiter(0.45), [-0.075, -0.14]),
            Self::Bright => raised(whiter(0.1), darker(0.1), [0.2, -0.12]),

            Self::Chosen(accent) => {
                raised(whiter(0.38), mixed(colour, accent, 0.05), [-0.08, -0.16])
            }

            Self::Sunk => sunk(shaded(0.08), shaded(0.03)),
            Self::Held => sunk(shaded(0.11), shaded(0.04)),
            Self::LitTrack => Relief {
                rim: [-0.15, 0.0],
                ..sunk(darker(0.2), whiter(0.08))
            },
            Self::KnobOn => raised(WHITE, mixed(WHITE, BLACK, 0.09), [-0.16, -0.3]),
            Self::KnobOff => raised(
                Rgb::new(0x9a, 0x9a, 0xa5),
                Rgb::new(0x78, 0x78, 0x82),
                [-0.1, -0.2],
            ),
        }
    }
}

impl Wear {
    pub fn finish_as(&self, piece: Piece) -> Finish {
        if self.is_satin {
            Finish::Deep(Depth {
                piece,
                is_dark: luminance(self.ground) < luminance(self.text),
                lies_on_itself: false,
            })
        } else {
            Finish::Flat
        }
    }

    pub fn finish_of(&self, colour: Rgb) -> Finish {
        const LEAST_OF_THE_ACCENT: f32 = 0.1;
        const LIKE_THE_ACCENT: f32 = 0.96;
        const COLOURLESS: f32 = 12.0;
        const MOST_RAISED: f32 = 0.34;

        if !self.is_satin || colour == self.ground || colour == self.floor {
            return Finish::Flat;
        }

        if colour == self.bar {
            return Finish::Surface;
        }

        if colour == self.raised {
            return self.finish_as(Piece::Card);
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
            return self.finish_as(Piece::Bright);
        }

        let hue = away_from_grey(colour);
        let of_the_accent = away_from_grey(self.accent);
        let strength = length(hue);
        let whole = length(of_the_accent);

        let is_tinted = whole > COLOURLESS
            && strength > whole * LEAST_OF_THE_ACCENT
            && dot(hue, of_the_accent) > strength * whole * LIKE_THE_ACCENT;

        if is_tinted {
            return self.finish_as(Piece::Chosen(self.accent));
        }

        let from_the_ground = |colour| share_between(self.ground, self.text, colour);
        let least_raised = (from_the_ground(self.raised) + from_the_ground(self.lifted)) / 2.0;
        let is_grey = strength < COLOURLESS;

        if is_grey && (least_raised..=MOST_RAISED).contains(&from_the_ground(colour)) {
            self.finish_as(Piece::Raised)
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

    use super::{Finish, Piece, falling_on};
    use crate::{Appearance, Theme, Wear, contrast, luminance, mixed};

    const LEGIBLE: f32 = 4.5;

    fn worn(appearance: Appearance) -> Wear {
        Wear::of(Theme::of(appearance).in_satin(true))
    }

    #[test]
    fn every_ground_has_its_finish_and_pages_and_words_have_none() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);
            let chosen = wear.finish_as(Piece::Chosen(wear.accent));

            for (colour, finish) in [
                (wear.bar, Finish::Surface),
                (wear.ground, Finish::Flat),
                (wear.floor, Finish::Flat),
                (wear.raised, wear.finish_as(Piece::Card)),
                (wear.lifted, wear.finish_as(Piece::Raised)),
                (mixed(wear.bar, wear.text, 0.04), Finish::Flat),
                (wear.accent, wear.finish_as(Piece::Bright)),
                (mixed(wear.ground, wear.accent, 0.2), chosen),
                (mixed(wear.bar, wear.accent, 0.28), chosen),
                (wear.text, Finish::Flat),
                (wear.faint, Finish::Flat),
                (Rgb::new(40, 130, 60), Finish::Flat),
            ] {
                assert_eq!(wear.finish_of(colour), finish, "{appearance:?} {colour}");
            }
        }
    }

    #[test]
    fn nothing_has_depth_in_the_flat_look_or_in_high_contrast() {
        let theme = Theme::of(Appearance::Dark);

        for theme in [theme, theme.in_satin(true).in_high_contrast()] {
            let wear = Wear::of(theme);

            for colour in [wear.bar, wear.ground, wear.raised, wear.accent] {
                assert_eq!(wear.finish_of(colour), Finish::Flat);
            }

            assert_eq!(wear.finish_as(Piece::Sunk), Finish::Flat);
        }
    }

    #[test]
    fn what_is_written_on_a_ground_with_depth_stays_legible() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);
            let chosen = mixed(wear.ground, wear.accent, 0.2);

            for (ground, ink) in [
                (wear.raised, wear.text),
                (wear.raised, wear.faint),
                (wear.lifted, wear.text),
                (chosen, wear.text),
                (wear.accent, wear.on_accent),
            ] {
                let Finish::Deep(depth) = wear.finish_of(ground) else {
                    panic!("{appearance:?} {ground} has no depth");
                };
                let relief = depth.relief_of(ground);

                for shown in [relief.top, relief.low] {
                    let found = contrast(ink, shown);

                    assert!(found >= LEGIBLE, "{appearance:?} {ground} {shown}: {found}");
                }
            }

            for ink in [wear.text, wear.faint] {
                assert!(contrast(ink, falling_on(wear.bar).top) >= LEGIBLE);
            }

            let Finish::Deep(depth) = wear.finish_as(Piece::Sunk) else {
                panic!("a field has no depth");
            };

            for shown in [
                depth.relief_of(wear.ground).top,
                depth.relief_of(wear.ground).low,
            ] {
                assert!(contrast(wear.faint, shown) >= LEGIBLE, "{appearance:?}");
            }
        }
    }

    #[test]
    fn what_stands_out_is_lit_from_above_and_what_is_sunk_is_darker_there() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let wear = worn(appearance);
            let relief = |piece, colour| match wear.finish_as(piece) {
                Finish::Deep(depth) => depth.relief_of(colour),
                _ => panic!("{piece:?} has no depth"),
            };

            for (piece, colour) in [
                (Piece::Card, wear.raised),
                (Piece::Raised, wear.lifted),
                (Piece::Bright, wear.accent),
                (Piece::KnobOn, wear.accent),
            ] {
                let relief = relief(piece, colour);

                assert!(luminance(relief.top) > luminance(relief.low), "{piece:?}");
                assert!(relief.below < 0.0, "{piece:?}");
            }

            for (piece, colour) in [(Piece::Sunk, wear.ground), (Piece::Held, wear.lifted)] {
                let relief = relief(piece, colour);

                assert!(luminance(relief.top) < luminance(relief.low), "{piece:?}");
                assert!(relief.below > 0.0 && relief.within > 0.0, "{piece:?}");
            }
        }
    }

    #[test]
    fn what_lies_on_itself_casts_no_second_shadow() {
        let wear = worn(Appearance::Dark);
        let Finish::Deep(depth) = wear.finish_of(wear.lifted).lying_on_itself() else {
            panic!("a button has no depth");
        };

        assert_eq!(depth.relief_of(wear.lifted).below, 0.0);
    }
}
