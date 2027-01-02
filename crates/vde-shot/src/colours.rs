use vde_core::Rgb;
use vde_toolkit::{config::ColourFormat, theme::Oklch};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour {
    pub near: [u8; 3],
    past_srgb: Option<[f32; 3]>,
}

impl Colour {
    pub const fn plain(near: [u8; 3]) -> Self {
        Self {
            near,
            past_srgb: None,
        }
    }

    pub fn seen(near: [u8; 3], signal: Option<[f32; 3]>) -> Self {
        const A_STEP: f32 = 1.0 / 255.0;

        let is_past = |signal: &[f32; 3]| {
            signal
                .iter()
                .any(|part| !(-A_STEP..=1.0 + A_STEP).contains(part))
        };

        Self {
            near,
            past_srgb: signal
                .filter(|signal| signal.iter().all(|part| part.is_finite()))
                .filter(is_past),
        }
    }

    pub const fn is_past_srgb(&self) -> bool {
        self.past_srgb.is_some()
    }

    pub const fn shown(&self) -> Rgb {
        let [red, green, blue] = self.near;

        Rgb::new(red, green, blue)
    }

    fn oklch(&self) -> Oklch {
        match self.past_srgb {
            Some(signal) => oklch_of(signal.map(light_of)),
            None => self.shown().into(),
        }
    }

    pub fn kept(&self) -> String {
        let hex = written(*self, ColourFormat::Hex);

        match self.past_srgb {
            Some([red, green, blue]) => format!("{hex} {red} {green} {blue}"),
            None => hex,
        }
    }

    pub fn read(line: &str) -> Option<Self> {
        let mut words = line.split(' ');

        let near = read(words.next()?)?;
        let parts: Vec<f32> = words.map(str::parse).collect::<Result<_, _>>().ok()?;

        match parts[..] {
            [] => Some(Self::plain(near)),
            [red, green, blue] => Some(Self::seen(near, Some([red, green, blue]))),
            _ => None,
        }
    }
}

pub const fn name_of(format: ColourFormat) -> &'static str {
    match format {
        ColourFormat::Hex => "HEX",
        ColourFormat::Rgb => "RGB",
        ColourFormat::Hsl => "HSL",
        ColourFormat::Oklch => "OKLCH",
        ColourFormat::Css => "CSS",
    }
}

pub fn written(colour: Colour, format: ColourFormat) -> String {
    let [red, green, blue] = colour.near;

    match format {
        ColourFormat::Hex => format!("#{red:02X}{green:02X}{blue:02X}"),
        ColourFormat::Rgb => format!("{red}, {green}, {blue}"),

        ColourFormat::Hsl => {
            let [hue, strength, light] = hsl(colour.near);

            format!("{hue}, {strength}%, {light}%")
        }

        ColourFormat::Oklch => {
            const TOO_GREY_FOR_A_HUE: f32 = 0.0005;

            let Oklch { light, chroma, hue } = colour.oklch();
            let light = light.max(0.0) * 100.0;

            if chroma < TOO_GREY_FOR_A_HUE {
                format!("oklch({light:.1}% 0 0)")
            } else {
                format!("oklch({light:.1}% {chroma:.3} {:.1})", turned_once(hue))
            }
        }

        ColourFormat::Css => match colour.past_srgb {
            None => format!("rgb({red} {green} {blue})"),

            Some(signal) => {
                let [red, green, blue] = in_display_p3(signal).map(in_thousandths);

                format!("color(display-p3 {red} {green} {blue})")
            }
        },
    }
}

fn in_thousandths(part: f32) -> f32 {
    const AT_THE_EDGE: f32 = 0.002;

    if part.abs() <= AT_THE_EDGE {
        0.0
    } else if (part - 1.0).abs() <= AT_THE_EDGE {
        1.0
    } else {
        (part * 1000.0).round() / 1000.0
    }
}

pub fn in_the_glass(colour: Colour, format: ColourFormat) -> String {
    match format {
        ColourFormat::Oklch => {
            let Oklch { light, chroma, hue } = colour.oklch();

            format!(
                "{:.0}% {chroma:.3} {:.0}",
                light.max(0.0) * 100.0,
                hue.round() % 360.0
            )
        }

        ColourFormat::Css => written(colour, ColourFormat::Rgb).replace(',', ""),
        _ => written(colour, format),
    }
}

fn read(written: &str) -> Option<[u8; 3]> {
    let digits = written
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.is_ascii())?;
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();

    Some([part(0)?, part(2)?, part(4)?])
}

pub fn light_of(signal: f32) -> f32 {
    let strength = signal.abs();
    let light = if strength <= 0.040_45 {
        strength / 12.92
    } else {
        ((strength + 0.055) / 1.055).powf(2.4)
    };

    light.copysign(signal)
}

pub fn signal_of(light: f32) -> f32 {
    let strength = light.abs();
    let signal = if strength <= 0.003_130_8 {
        strength * 12.92
    } else {
        1.055 * strength.powf(1.0 / 2.4) - 0.055
    };

    signal.copysign(light)
}

fn in_display_p3(signal: [f32; 3]) -> [f32; 3] {
    const FROM_SRGB: [[f32; 3]; 3] = [
        [0.822_462, 0.177_538, 0.0],
        [0.033_194_2, 0.966_805_8, 0.0],
        [0.017_082_6, 0.072_397_4, 0.910_52],
    ];

    const PLACES: f32 = 1000.0;

    let light = signal.map(light_of);

    FROM_SRGB.map(|row| {
        let part: f32 = row.iter().zip(light).map(|(by, part)| by * part).sum();

        (signal_of(part) * PLACES).round() / PLACES + 0.0
    })
}

fn oklch_of([red, green, blue]: [f32; 3]) -> Oklch {
    let long = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let middle = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();

    let a = 1.977_998_5 * long - 2.428_592_2 * middle + 0.450_593_7 * short;
    let b = 0.025_904_037 * long + 0.782_771_77 * middle - 0.808_675_77 * short;

    Oklch {
        light: 0.210_454_26 * long + 0.793_617_8 * middle - 0.004_072_047 * short,
        chroma: a.hypot(b),
        hue: b.atan2(a).to_degrees().rem_euclid(360.0),
    }
}

fn turned_once(hue: f32) -> f32 {
    const LAST_THAT_IS_NOT_WRITTEN_AS_360: f32 = 359.95;

    if hue >= LAST_THAT_IS_NOT_WRITTEN_AS_360 {
        0.0
    } else {
        hue
    }
}

fn hsl(colour: [u8; 3]) -> [u32; 3] {
    let [red, green, blue] = colour.map(|part| f64::from(part) / f64::from(u8::MAX));

    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));

    let (light, apart) = (f64::midpoint(most, least), most - least);

    let strength = if apart > 0.0 {
        apart / (1.0 - (2.0 * light - 1.0).abs())
    } else {
        0.0
    };
    let sixth = if apart <= 0.0 {
        0.0
    } else if colour[0] >= colour[1] && colour[0] >= colour[2] {
        ((green - blue) / apart).rem_euclid(6.0)
    } else if colour[1] >= colour[2] {
        (blue - red) / apart + 2.0
    } else {
        (red - green) / apart + 4.0
    };

    [
        (sixth * 60.0).round() as u32 % 360,
        (strength * 100.0).round() as u32,
        (light * 100.0).round() as u32,
    ]
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::ColourFormat;

    use super::{Colour, in_the_glass, light_of, signal_of, written};

    const LILAC: Colour = Colour::plain([0xc4, 0xa7, 0xe7]);

    fn red_of_display_p3() -> Colour {
        let light = [1.224_94_f32, -0.042_057, -0.019_638];

        Colour::seen([255, 0, 0], Some(light.map(signal_of)))
    }

    #[test]
    fn a_colour_is_written_in_every_format() {
        let all = ColourFormat::ALL.map(|format| written(LILAC, format));

        assert_eq!(
            all,
            [
                "#C4A7E7",
                "196, 167, 231",
                "267, 57%, 78%",
                "oklch(77.6% 0.095 305.0)",
                "rgb(196 167 231)",
            ]
        );
        assert_eq!(in_the_glass(LILAC, ColourFormat::Oklch), "78% 0.095 305");
        assert_eq!(in_the_glass(LILAC, ColourFormat::Css), "196 167 231");
        assert_eq!(in_the_glass(LILAC, ColourFormat::Hex), "#C4A7E7");
    }

    #[test]
    fn every_edge_of_the_colours_is_written_without_a_hue_that_is_none() {
        let as_written = |near, format| written(Colour::plain(near), format);
        let hsl = |near| as_written(near, ColourFormat::Hsl);

        assert_eq!(hsl([255, 0, 0]), "0, 100%, 50%");
        assert_eq!(hsl([0, 255, 0]), "120, 100%, 50%");
        assert_eq!(hsl([0, 0, 255]), "240, 100%, 50%");
        assert_eq!(hsl([255, 0, 1]), "0, 100%, 50%");
        assert_eq!(hsl([128, 128, 128]), "0, 0%, 50%");
        assert_eq!(hsl([0, 0, 0]), "0, 0%, 0%");
        assert_eq!(hsl([255, 255, 255]), "0, 0%, 100%");
        assert_eq!(as_written([0; 3], ColourFormat::Oklch), "oklch(0.0% 0 0)");
        assert_eq!(
            as_written([255; 3], ColourFormat::Oklch),
            "oklch(100.0% 0 0)"
        );
    }

    #[test]
    fn the_reddest_red_of_display_p3_is_past_srgb_and_written_as_what_it_is() {
        let red = red_of_display_p3();

        assert!(red.is_past_srgb());
        assert_eq!(written(red, ColourFormat::Css), "color(display-p3 1 0 0)");
        assert_eq!(written(red, ColourFormat::Oklch), "oklch(64.9% 0.299 29.0)");
        assert_eq!(written(red, ColourFormat::Hex), "#FF0000");
    }

    #[test]
    fn a_part_of_a_color_is_written_in_thousandths_and_whole_at_the_edges() {
        let as_written = |part| super::in_thousandths(part).to_string();

        assert_eq!(as_written(-0.001), "0");
        assert_eq!(as_written(0.9985), "1");
        assert_eq!(as_written(0.917_53), "0.918");
        assert_eq!(as_written(-0.25), "-0.25");
    }

    #[test]
    fn what_differs_from_srgb_by_less_than_a_step_is_within_it() {
        assert!(!Colour::seen([255, 0, 0], Some([1.003, -0.003, 0.0])).is_past_srgb());
        assert!(!Colour::seen([255, 0, 0], Some([f32::NAN, 0.0, 0.0])).is_past_srgb());
        assert!(!Colour::seen([255, 0, 0], None).is_past_srgb());
        assert!(Colour::seen([255; 3], Some([1.8, 1.8, 1.8])).is_past_srgb());
    }

    #[test]
    fn light_and_signal_are_each_the_way_back_from_the_other() {
        for signal in [-0.4_f32, -0.01, 0.0, 0.02, 0.5, 1.0, 1.6] {
            assert!(
                (signal_of(light_of(signal)) - signal).abs() < 0.0005,
                "{signal}"
            );
        }
    }

    #[test]
    fn a_colour_that_was_kept_is_read_again() {
        for colour in [LILAC, red_of_display_p3()] {
            assert_eq!(Colour::read(&colour.kept()), Some(colour));
        }

        for spoilt in [
            "c4a7e7",
            "#c4a7",
            "#c4a7eä",
            "#zzzzzz",
            "#c4a7e7 1",
            "#c4a7e7 a b c",
        ] {
            assert_eq!(Colour::read(spoilt), None, "{spoilt}");
        }
    }
}
