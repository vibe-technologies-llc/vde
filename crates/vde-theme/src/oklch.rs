use std::{array, sync::LazyLock};

use vde_core::Rgb;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Oklch {
    pub light: f32,
    pub chroma: f32,
    pub hue: f32,
}

impl Oklch {
    pub const GREY: f32 = 0.035;

    pub const fn is_grey(&self) -> bool {
        self.chroma < Self::GREY
    }

    pub fn away_from(&self, hue: f32) -> f32 {
        let away = (self.hue - hue).rem_euclid(360.0);

        away.min(360.0 - away)
    }

    fn parts(self) -> [f32; 3] {
        let (sine, cosine) = self.hue.to_radians().sin_cos();

        let (a, b) = (self.chroma * cosine, self.chroma * sine);

        let long = (self.light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let middle = (self.light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let short = (self.light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);

        [
            4.076_741_7 * long - 3.307_711_6 * middle + 0.230_969_94 * short,
            -1.268_438 * long + 2.609_757_4 * middle - 0.341_319_4 * short,
            -0.004_196_086_3 * long - 0.703_418_6 * middle + 1.707_614_7 * short,
        ]
    }

    fn can_be_shown(self) -> bool {
        const NEARLY: f32 = 0.002;

        self.parts()
            .into_iter()
            .all(|part| (-NEARLY..=1.0 + NEARLY).contains(&part))
    }
}

impl From<Oklch> for Rgb {
    fn from(colour: Oklch) -> Self {
        const STEPS: u8 = 20;

        let shown = (0..=STEPS)
            .map(|step| Oklch {
                chroma: colour.chroma * (1.0 - f32::from(step) / f32::from(STEPS)),
                ..colour
            })
            .find(|colour| colour.can_be_shown())
            .unwrap_or(colour);
        let [red, green, blue] = shown.parts().map(|value| {
            let value = value.clamp(0.0, 1.0);
            let told = if value <= 0.003_130_8 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };

            (told * 255.0).round() as u8
        });

        Self::new(red, green, blue)
    }
}

impl From<Rgb> for Oklch {
    fn from(colour: Rgb) -> Self {
        let [red, green, blue] = [colour.red, colour.green, colour.blue].map(linear);

        let long = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
        let middle = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
        let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();

        let a = 1.977_998_5 * long - 2.428_592_2 * middle + 0.450_593_7 * short;
        let b = 0.025_904_037 * long + 0.782_771_77 * middle - 0.808_675_77 * short;

        Self {
            light: 0.210_454_26 * long + 0.793_617_8 * middle - 0.004_072_047 * short,
            chroma: a.hypot(b),
            hue: b.atan2(a).to_degrees().rem_euclid(360.0),
        }
    }
}

pub fn linear(part: u8) -> f32 {
    static OF_EACH: LazyLock<[f32; 256]> = LazyLock::new(|| {
        array::from_fn(|part| {
            let value = part as f32 / 255.0;

            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    });

    OF_EACH[usize::from(part)]
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::Oklch;

    #[test]
    fn a_colour_comes_back_as_it_was() {
        for colour in [
            Rgb::new(0xc4, 0xa7, 0xe7),
            Rgb::new(0, 0, 0),
            Rgb::new(255, 255, 255),
            Rgb::new(255, 0, 0),
            Rgb::new(0x12, 0x80, 0x6a),
        ] {
            assert_eq!(Rgb::from(Oklch::from(colour)), colour);
        }
    }

    #[test]
    fn a_colour_no_screen_shows_is_paler_and_not_another() {
        let wanted = Oklch {
            light: 0.8,
            chroma: 0.4,
            hue: 250.0,
        };
        let shown = Oklch::from(Rgb::from(wanted));

        assert!(shown.chroma < 0.2);
        assert!((shown.hue - wanted.hue).abs() < 3.0, "{shown:?}");
        assert!((shown.light - wanted.light).abs() < 0.03);
    }
}
