use crate::words;

#[derive(Clone, Copy, Debug)]
pub struct Measured {
    pub name: &'static str,
    pub called: fn() -> &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Category {
    pub id: &'static str,
    pub called: fn() -> &'static str,
    pub usual: (usize, usize),
    pub units: &'static [Measured],
}

const fn measured(name: &'static str, called: fn() -> &'static str) -> Measured {
    Measured { name, called }
}

pub const CATEGORIES: [Category; 6] = [
    Category {
        id: "length",
        called: words::length,
        usual: (0, 4),
        units: &[
            measured("km", words::kilometres),
            measured("m", words::metres),
            measured("cm", words::centimetres),
            measured("mm", words::millimetres),
            measured("mi", words::miles),
            measured("ft", words::feet),
            measured("yd", words::yards),
            measured("in", words::inches),
            measured("nmi", words::nautical_miles),
        ],
    },
    Category {
        id: "mass",
        called: words::mass,
        usual: (0, 4),
        units: &[
            measured("kg", words::kilograms),
            measured("g", words::grams),
            measured("mg", words::milligrams),
            measured("t", words::tonnes),
            measured("lb", words::pounds),
            measured("oz", words::ounces),
            measured("st", words::stones),
        ],
    },
    Category {
        id: "temperature",
        called: words::temperature,
        usual: (0, 1),
        units: &[
            measured("°C", words::celsius),
            measured("°F", words::fahrenheit),
            measured("K", words::kelvin),
        ],
    },
    Category {
        id: "data",
        called: words::data,
        usual: (3, 7),
        units: &[
            measured("B", words::single_bytes),
            measured("kB", words::kilobytes),
            measured("MB", words::megabytes),
            measured("GB", words::gigabytes),
            measured("TB", words::terabytes),
            measured("KiB", words::kibibytes),
            measured("MiB", words::mebibytes),
            measured("GiB", words::gibibytes),
            measured("Mbit", words::megabits),
        ],
    },
    Category {
        id: "time",
        called: words::time,
        usual: (2, 1),
        units: &[
            measured("s", words::seconds),
            measured("min", words::minutes),
            measured("h", words::hours),
            measured("d", words::days),
            measured("wk", words::weeks),
            measured("y", words::years),
            measured("ms", words::milliseconds),
        ],
    },
    Category {
        id: "speed",
        called: words::speed,
        usual: (0, 1),
        units: &[
            measured("km/h", words::kilometres_an_hour),
            measured("mph", words::miles_an_hour),
            measured("m/s", words::metres_a_second),
            measured("kn", words::knots),
        ],
    },
];

impl Category {
    pub fn others(&self, from: usize, to: usize) -> impl Iterator<Item = (usize, Measured)> {
        const MOST_OTHERS: usize = 4;

        self.units
            .iter()
            .copied()
            .enumerate()
            .filter(move |(place, _)| *place != from && *place != to)
            .take(MOST_OTHERS)
    }

    pub fn place_of(&self, name: &str) -> Option<usize> {
        self.units.iter().position(|unit| unit.name == name)
    }
}

#[cfg(test)]
mod tests {
    use vde_sums::{Ways, converted};

    use super::CATEGORIES;

    #[test]
    fn every_unit_that_is_offered_can_be_turned_into_every_other_of_its_kind() {
        for category in CATEGORIES {
            for from in category.units {
                for to in category.units {
                    let turned = converted("5", from.name, to.name, &Ways::USUAL);

                    assert!(turned.is_ok(), "{} to {}: {turned:?}", from.name, to.name);
                }
            }
        }
    }

    #[test]
    fn a_category_offers_two_of_its_units_and_others_beside_them() {
        for category in CATEGORIES {
            let (from, to) = category.usual;

            assert!(from != to && from < category.units.len() && to < category.units.len());
            assert!(
                category
                    .others(from, to)
                    .all(|(place, _)| place != from && place != to)
            );
        }
    }
}
