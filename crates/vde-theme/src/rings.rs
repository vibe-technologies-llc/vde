use vde_core::Rgb;

use crate::{
    Oklch, Wear,
    wear::{BLACK, WHITE, contrast, legible},
};

const LETTERS: f32 = 4.5;
const SIGNS: f32 = 3.0;

struct Tone {
    dark: (f32, f32),
    light: (f32, f32),
    turned: f32,
}

impl Tone {
    const OF_THE_ACCENT: Self = Self::of((0.66, 0.105), (0.70, 0.11), 0.0);
    const OF_THE_REST: Self = Self::of((0.52, 0.012), (0.78, 0.008), 0.0);
    const OTHERS: [Self; 5] = [
        Self::of((0.62, 0.085), (0.74, 0.075), -41.0),
        Self::of((0.63, 0.07), (0.77, 0.06), -81.0),
        Self::of((0.64, 0.07), (0.78, 0.06), -131.0),
        Self::of((0.66, 0.075), (0.80, 0.065), -175.0),
        Self::of((0.64, 0.085), (0.77, 0.07), 47.0),
    ];

    const fn of(dark: (f32, f32), light: (f32, f32), turned: f32) -> Self {
        Self {
            dark,
            light,
            turned,
        }
    }
}

impl Wear {
    pub const TONES_OF_RINGS: usize = Tone::OTHERS.len() + 1;

    fn is_dark(&self) -> bool {
        contrast(WHITE, self.ground) > contrast(BLACK, self.ground)
    }

    pub fn of_a_ring(&self, place: usize) -> Rgb {
        const USUAL: f32 = 303.0;
        const HARDLY_A_COLOUR: f32 = 0.015;

        let accent = Oklch::from(self.accent);
        let tone = match place.checked_sub(1) {
            None => &Tone::OF_THE_ACCENT,
            Some(place) => Tone::OTHERS.get(place).unwrap_or(&Tone::OF_THE_REST),
        };
        let (light, chroma) = if self.is_dark() {
            tone.dark
        } else {
            tone.light
        };

        let (hue, chroma) = match (accent.is_grey(), place) {
            (false, _) => (accent.hue, chroma),
            (true, 0) => (accent.hue, HARDLY_A_COLOUR),
            (true, _) => (USUAL, chroma),
        };

        Oklch {
            light,
            chroma,
            hue: (hue + tone.turned).rem_euclid(360.0),
        }
        .into()
    }

    pub fn in_a_ring(&self, place: usize, outward: f32, is_a_file: bool) -> Rgb {
        const FOLDERS: [f32; 5] = [0.0, 0.26, 0.44, 0.58, 0.68];
        const FILES: [f32; 5] = [0.0, 0.42, 0.58, 0.70, 0.80];

        let fades = if is_a_file { FILES } else { FOLDERS };
        let outward = outward.clamp(0.0, (fades.len() - 1) as f32);
        let inner = outward as usize;

        let outer = (inner + 1).min(fades.len() - 1);
        let faded = fades[inner] + (fades[outer] - fades[inner]) * outward.fract();

        blended(self.of_a_ring(place), self.ground, faded)
    }

    pub fn words_on_a_ring(&self, colour: Rgb) -> Rgb {
        let nearest = if contrast(self.text, colour) >= contrast(self.ground, colour) {
            self.text
        } else {
            self.ground
        };

        legible(nearest, colour, LETTERS)
    }

    pub fn quiet_words_on_a_ring(&self, colour: Rgb) -> Rgb {
        const QUIETER: f32 = 0.2;

        let words = self.words_on_a_ring(colour);

        legible(blended(words, colour, QUIETER), colour, LETTERS)
    }

    pub fn sign_of_a_ring(&self, place: usize) -> Rgb {
        const LIGHTER: f32 = 0.12;
        const AS_LIGHT: f32 = 0.54;
        const AS_STRONG: f32 = 0.12;

        if place >= Self::TONES_OF_RINGS {
            return self.faint;
        }

        let colour = self.of_a_ring(place);

        let sign = if self.is_dark() {
            blended(colour, WHITE, LIGHTER)
        } else {
            let tone = Oklch::from(colour);

            Oklch {
                light: AS_LIGHT,
                chroma: if tone.is_grey() {
                    tone.chroma
                } else {
                    AS_STRONG
                },
                ..tone
            }
            .into()
        };

        legible(sign, self.bar, SIGNS)
    }
}

pub fn blended(from: Rgb, to: Rgb, share: f32) -> Rgb {
    let across = |colour: Rgb| {
        let Oklch { light, chroma, hue } = colour.into();
        let (sine, cosine) = hue.to_radians().sin_cos();

        [light, chroma * cosine, chroma * sine]
    };
    let (from, to) = (across(from), across(to));

    let [light, a, b] = [0, 1, 2].map(|part| from[part] + (to[part] - from[part]) * share);

    Oklch {
        light,
        chroma: a.hypot(b),
        hue: b.atan2(a).to_degrees().rem_euclid(360.0),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{LETTERS, SIGNS, blended};
    use crate::{Accent, Appearance, Theme, Wear, contrast, wear::apart};

    fn worn() -> Vec<(String, Wear)> {
        [Appearance::Dark, Appearance::Light]
            .into_iter()
            .flat_map(|appearance| {
                Accent::READY.into_iter().map(move |(name, accent)| {
                    let theme = Theme {
                        accent: accent.seen_in(appearance, None),
                        ..Theme::of(appearance)
                    };

                    (format!("{name} in {appearance:?}"), Wear::of(theme))
                })
            })
            .collect()
    }

    #[test]
    fn words_in_the_rings_are_legible_in_dark_and_light_and_with_every_accent() {
        for (name, wear) in worn() {
            for place in 0..=Wear::TONES_OF_RINGS {
                for outward in 0..5 {
                    for is_a_file in [false, true] {
                        let rests = wear.in_a_ring(place, outward as f32, is_a_file);

                        for colour in [
                            rests,
                            blended(rests, wear.text, 0.22),
                            blended(rests, wear.accent, 0.22),
                        ] {
                            for words in [
                                wear.words_on_a_ring(colour),
                                wear.quiet_words_on_a_ring(colour),
                            ] {
                                let found = contrast(words, colour);

                                assert!(
                                    found >= LETTERS,
                                    "{name}, tone {place} in ring {outward}: {found}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_tones_of_the_rings_are_told_apart_and_stand_out_from_the_page() {
        for (name, wear) in worn() {
            for place in 0..=Wear::TONES_OF_RINGS {
                let colour = wear.of_a_ring(place);

                for other in 0..place {
                    let found = apart(colour, wear.of_a_ring(other));

                    assert!(
                        found >= 20.0,
                        "{name}: {other} and {place} are {found} apart"
                    );
                }

                let farthest = wear.in_a_ring(place, 4.0, false);

                assert!(contrast(colour, wear.ground) >= 1.5, "{name}: {place}");
                assert!(apart(farthest, wear.ground) >= 20.0, "{name}: {place}");
                assert!(
                    contrast(wear.sign_of_a_ring(place), wear.bar) >= SIGNS,
                    "{name}: {place}"
                );
            }
        }
    }

    #[test]
    fn a_ring_further_out_is_quieter_and_never_jumps() {
        for (name, wear) in worn() {
            let away = |outward| apart(wear.in_a_ring(0, outward, false), wear.ground);

            for step in 1..=40 {
                let (before, after) = (away((step - 1) as f32 / 10.0), away(step as f32 / 10.0));

                assert!(after <= before + 3.0 && before - after < 20.0, "{name}");
            }
        }
    }

    #[test]
    fn two_colours_blend_from_the_one_to_the_other() {
        let (one, other) = (Rgb::new(200, 30, 90), Rgb::new(10, 120, 240));

        assert!(apart(blended(one, other, 0.0), one) < 3.0);
        assert!(apart(blended(one, other, 1.0), other) < 3.0);
    }
}
