use vde_color::Primaries;
use vde_core::Written;

const KNOWN: [(Primaries, &str); 4] = [
    (Primaries::BT709, "sRGB"),
    (Primaries::DISPLAY_P3, "Display P3"),
    (Primaries::BT2020, "BT.2020"),
    (Primaries::ADOBE_RGB, "Adobe RGB"),
];

pub fn name_of_the_colours(written: Written) -> Option<&'static str> {
    let primaries = match written {
        Written::InEightBits(None) => Primaries::BT709,
        Written::InEightBits(Some(colours)) => colours.primaries,
        Written::InTenBits(deep) => deep.colours.primaries,
        Written::InHalfFloats(lit) => lit.primaries,
    };

    KNOWN
        .into_iter()
        .find(|(known, _)| are_alike(*known, primaries))
        .map(|(_, name)| name)
}

fn are_alike(one: Primaries, other: Primaries) -> bool {
    const APART: f64 = 0.01;

    [
        (one.red, other.red),
        (one.green, other.green),
        (one.blue, other.blue),
    ]
    .iter()
    .all(|(one, other)| (one.x - other.x).abs() < APART && (one.y - other.y).abs() < APART)
}

#[cfg(test)]
mod tests {
    use vde_color::{Chromaticity, Colours, Primaries, Signal};
    use vde_core::Written;

    use super::name_of_the_colours;

    #[test]
    fn colours_are_named_by_their_corners_and_others_have_no_name() {
        let with = |primaries| {
            name_of_the_colours(Written::InEightBits(Some(Colours {
                primaries,
                signal: Signal::Srgb,
            })))
        };
        let of_its_own = Primaries {
            green: Chromaticity { x: 0.1, y: 0.8 },
            ..Primaries::BT709
        };

        assert_eq!(
            name_of_the_colours(Written::InEightBits(None)),
            Some("sRGB")
        );
        assert_eq!(with(Primaries::DISPLAY_P3), Some("Display P3"));
        assert_eq!(with(of_its_own), None);
    }
}
