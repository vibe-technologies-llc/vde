use crate::number::{Number, Reckoned};

const E3: u128 = 1_000;
const E6: u128 = 1_000_000;
const E8: u128 = 100_000_000;
const E9: u128 = 1_000_000_000;
const E12: u128 = 1_000_000_000_000;

const UNITS: &[Unit] = &[
    Unit::of(
        Kind::Length,
        "nm",
        &["nm", "nanometre", "nanometres", "nanometer", "nanometers"],
        1,
        E9,
    ),
    Unit::of(
        Kind::Length,
        "µm",
        &[
            "µm",
            "μm",
            "um",
            "micrometre",
            "micrometres",
            "micrometer",
            "micrometers",
        ],
        1,
        E6,
    ),
    Unit::of(
        Kind::Length,
        "mm",
        &[
            "mm",
            "millimetre",
            "millimetres",
            "millimeter",
            "millimeters",
        ],
        1,
        E3,
    ),
    Unit::of(
        Kind::Length,
        "cm",
        &[
            "cm",
            "centimetre",
            "centimetres",
            "centimeter",
            "centimeters",
        ],
        1,
        100,
    ),
    Unit::of(
        Kind::Length,
        "dm",
        &["dm", "decimetre", "decimetres"],
        1,
        10,
    ),
    Unit::of(
        Kind::Length,
        "m",
        &["m", "metre", "metres", "meter", "meters"],
        1,
        1,
    ),
    Unit::of(
        Kind::Length,
        "km",
        &["km", "kilometre", "kilometres", "kilometer", "kilometers"],
        E3,
        1,
    ),
    Unit::of(Kind::Length, "in", &["in", "inch", "inches"], 254, 10_000),
    Unit::of(Kind::Length, "ft", &["ft", "foot", "feet"], 3_048, 10_000),
    Unit::of(Kind::Length, "yd", &["yd", "yard", "yards"], 9_144, 10_000),
    Unit::of(Kind::Length, "mi", &["mi", "mile", "miles"], 1_609_344, E3),
    Unit::of(Kind::Length, "nmi", &["nmi"], 1_852, 1),
    Unit::of(Kind::Area, "mm²", &["mm2"], 1, E6),
    Unit::of(Kind::Area, "cm²", &["cm2"], 1, 10_000),
    Unit::of(Kind::Area, "m²", &["m2", "sqm"], 1, 1),
    Unit::of(Kind::Area, "ha", &["ha", "hectare", "hectares"], 10_000, 1),
    Unit::of(Kind::Area, "km²", &["km2"], E6, 1),
    Unit::of(Kind::Area, "in²", &["in2"], 64_516, E8),
    Unit::of(Kind::Area, "ft²", &["ft2", "sqft"], 9_290_304, E8),
    Unit::of(Kind::Area, "yd²", &["yd2"], 83_612_736, E8),
    Unit::of(
        Kind::Area,
        "acre",
        &["acre", "acres"],
        40_468_564_224,
        10 * E6,
    ),
    Unit::of(Kind::Area, "mi²", &["mi2"], 2_589_988_110_336, E6),
    Unit::of(
        Kind::Volume,
        "ml",
        &[
            "ml",
            "mL",
            "millilitre",
            "millilitres",
            "milliliter",
            "milliliters",
        ],
        1,
        E6,
    ),
    Unit::of(Kind::Volume, "cl", &["cl", "cL"], 1, 100_000),
    Unit::of(Kind::Volume, "dl", &["dl", "dL"], 1, 10_000),
    Unit::of(
        Kind::Volume,
        "l",
        &["l", "L", "litre", "litres", "liter", "liters"],
        1,
        E3,
    ),
    Unit::of(Kind::Volume, "cm³", &["cm3"], 1, E6),
    Unit::of(Kind::Volume, "m³", &["m3"], 1, 1),
    Unit::of(Kind::Volume, "in³", &["in3"], 16_387_064, E12),
    Unit::of(Kind::Volume, "ft³", &["ft3"], 28_316_846_592, E12),
    Unit::of(
        Kind::Volume,
        "tsp",
        &["tsp", "teaspoon", "teaspoons"],
        492_892_159_375,
        100_000 * E12,
    ),
    Unit::of(
        Kind::Volume,
        "tbsp",
        &["tbsp", "tablespoon", "tablespoons"],
        1_478_676_478_125,
        100_000 * E12,
    ),
    Unit::of(
        Kind::Volume,
        "fl oz",
        &["floz"],
        295_735_295_625,
        10_000 * E12,
    ),
    Unit::of(
        Kind::Volume,
        "cup",
        &["cup", "cups"],
        2_365_882_365,
        10 * E12,
    ),
    Unit::of(
        Kind::Volume,
        "pt",
        &["pt", "pint", "pints"],
        473_176_473,
        E12,
    ),
    Unit::of(
        Kind::Volume,
        "qt",
        &["qt", "quart", "quarts"],
        946_352_946,
        E12,
    ),
    Unit::of(
        Kind::Volume,
        "gal",
        &["gal", "gallon", "gallons"],
        3_785_411_784,
        E12,
    ),
    Unit::of(Kind::Mass, "µg", &["µg", "μg", "ug"], 1, E9),
    Unit::of(Kind::Mass, "mg", &["mg", "milligram", "milligrams"], 1, E6),
    Unit::of(Kind::Mass, "g", &["g", "gram", "grams"], 1, E3),
    Unit::of(
        Kind::Mass,
        "kg",
        &["kg", "kilo", "kilos", "kilogram", "kilograms"],
        1,
        1,
    ),
    Unit::of(Kind::Mass, "t", &["t", "tonne", "tonnes"], E3, 1),
    Unit::of(
        Kind::Mass,
        "oz",
        &["oz", "ounce", "ounces"],
        28_349_523_125,
        E12,
    ),
    Unit::of(
        Kind::Mass,
        "lb",
        &["lb", "lbs", "pound", "pounds"],
        45_359_237,
        E8,
    ),
    Unit::of(
        Kind::Mass,
        "st",
        &["st", "stone", "stones"],
        635_029_318,
        E8,
    ),
    Unit::of(Kind::Temperature, "K", &["K", "kelvin"], 1, 1),
    Unit::of(Kind::Temperature, "°C", &["°C", "C", "celsius"], 1, 1).with_zero(27_315, 100),
    Unit::of(Kind::Temperature, "°F", &["°F", "F", "fahrenheit"], 5, 9).with_zero(45_967, 100),
    Unit::of(
        Kind::Time,
        "ns",
        &["ns", "nanosecond", "nanoseconds"],
        1,
        E9,
    ),
    Unit::of(
        Kind::Time,
        "µs",
        &["µs", "μs", "us", "microsecond", "microseconds"],
        1,
        E6,
    ),
    Unit::of(
        Kind::Time,
        "ms",
        &["ms", "millisecond", "milliseconds"],
        1,
        E3,
    ),
    Unit::of(
        Kind::Time,
        "s",
        &["s", "sec", "secs", "second", "seconds"],
        1,
        1,
    ),
    Unit::of(
        Kind::Time,
        "min",
        &["min", "mins", "minute", "minutes"],
        60,
        1,
    ),
    Unit::of(
        Kind::Time,
        "h",
        &["h", "hr", "hrs", "hour", "hours"],
        3_600,
        1,
    ),
    Unit::of(Kind::Time, "d", &["d", "day", "days"], 86_400, 1),
    Unit::of(Kind::Time, "wk", &["wk", "week", "weeks"], 604_800, 1),
    Unit::of(Kind::Time, "mo", &["mo", "month", "months"], 2_629_746, 1),
    Unit::of(
        Kind::Time,
        "y",
        &["y", "yr", "year", "years"],
        31_556_952,
        1,
    ),
    Unit::of(Kind::Speed, "m/s", &["m/s"], 1, 1),
    Unit::of(Kind::Speed, "km/h", &["km/h", "kmh", "kph"], 5, 18),
    Unit::of(Kind::Speed, "mph", &["mph", "mi/h"], 44_704, 100_000),
    Unit::of(Kind::Speed, "kn", &["kn", "knot", "knots"], 1_852, 3_600),
    Unit::of(Kind::Speed, "ft/s", &["ft/s"], 3_048, 10_000),
    Unit::of(Kind::Data, "bit", &["b", "bit", "bits"], 1, 8),
    Unit::of(Kind::Data, "B", &["B", "byte", "bytes"], 1, 1),
    Unit::of(Kind::Data, "kbit", &["kbit", "Kb"], 125, 1),
    Unit::of(Kind::Data, "kB", &["kB", "KB", "kb"], E3, 1),
    Unit::of(Kind::Data, "Mbit", &["Mbit", "Mb"], 125 * E3, 1),
    Unit::of(Kind::Data, "MB", &["MB", "mb"], E6, 1),
    Unit::of(Kind::Data, "Gbit", &["Gbit", "Gb"], 125 * E6, 1),
    Unit::of(Kind::Data, "GB", &["GB", "gb"], E9, 1),
    Unit::of(Kind::Data, "Tbit", &["Tbit", "Tb"], 125 * E9, 1),
    Unit::of(Kind::Data, "TB", &["TB", "tb"], E12, 1),
    Unit::of(Kind::Data, "PB", &["PB", "pb"], E3 * E12, 1),
    Unit::of(Kind::Data, "Kibit", &["Kibit"], 128, 1),
    Unit::of(Kind::Data, "KiB", &["KiB"], 1 << 10, 1),
    Unit::of(Kind::Data, "Mibit", &["Mibit"], 1 << 17, 1),
    Unit::of(Kind::Data, "MiB", &["MiB"], 1 << 20, 1),
    Unit::of(Kind::Data, "Gibit", &["Gibit"], 1 << 27, 1),
    Unit::of(Kind::Data, "GiB", &["GiB"], 1 << 30, 1),
    Unit::of(Kind::Data, "TiB", &["TiB"], 1 << 40, 1),
    Unit::of(Kind::Data, "PiB", &["PiB"], 1 << 50, 1),
    Unit::of(Kind::Angle, "°", &["°", "deg", "degree", "degrees"], 1, 360),
    Unit {
        kind: Kind::Angle,
        symbol: "rad",
        names: &["rad", "radian", "radians"],
        scale: Scale::PerRadian,
        zero: (0, 1),
    },
    Unit::of(Kind::Angle, "gon", &["gon", "grad"], 1, 400),
    Unit::of(Kind::Angle, "turn", &["turn", "turns", "rev"], 1, 1),
    Unit::of(Kind::Angle, "arcmin", &["arcmin"], 1, 21_600),
    Unit::of(Kind::Angle, "arcsec", &["arcsec"], 1, 1_296_000),
    Unit::of(Kind::Energy, "J", &["J", "joule", "joules"], 1, 1),
    Unit::of(Kind::Energy, "kJ", &["kJ"], E3, 1),
    Unit::of(Kind::Energy, "MJ", &["MJ"], E6, 1),
    Unit::of(
        Kind::Energy,
        "cal",
        &["cal", "calorie", "calories"],
        4_184,
        E3,
    ),
    Unit::of(Kind::Energy, "kcal", &["kcal"], 4_184, 1),
    Unit::of(Kind::Energy, "Wh", &["Wh"], 3_600, 1),
    Unit::of(Kind::Energy, "kWh", &["kWh"], 3_600 * E3, 1),
    Unit::of(Kind::Energy, "MWh", &["MWh"], 3_600 * E6, 1),
    Unit::of(
        Kind::Energy,
        "eV",
        &["eV"],
        1_602_176_634,
        10_000 * E12 * E12,
    ),
    Unit::of(Kind::Energy, "BTU", &["BTU"], 105_505_585_262, E8),
    Unit::of(Kind::Power, "mW", &["mW"], 1, E3),
    Unit::of(Kind::Power, "W", &["W", "watt", "watts"], 1, 1),
    Unit::of(Kind::Power, "kW", &["kW"], E3, 1),
    Unit::of(Kind::Power, "MW", &["MW"], E6, 1),
    Unit::of(Kind::Power, "GW", &["GW"], E9, 1),
    Unit::of(
        Kind::Power,
        "hp",
        &["hp"],
        74_569_987_158_227_022,
        100 * E12,
    ),
    Unit::of(Kind::Power, "PS", &["PS"], 73_549_875, 100_000),
    Unit::of(Kind::Pressure, "Pa", &["Pa", "pascal", "pascals"], 1, 1),
    Unit::of(Kind::Pressure, "hPa", &["hPa"], 100, 1),
    Unit::of(Kind::Pressure, "kPa", &["kPa"], E3, 1),
    Unit::of(Kind::Pressure, "MPa", &["MPa"], E6, 1),
    Unit::of(Kind::Pressure, "mbar", &["mbar"], 100, 1),
    Unit::of(Kind::Pressure, "bar", &["bar"], 100_000, 1),
    Unit::of(Kind::Pressure, "atm", &["atm"], 101_325, 1),
    Unit::of(Kind::Pressure, "torr", &["torr", "Torr"], 101_325, 760),
    Unit::of(Kind::Pressure, "mmHg", &["mmHg"], 133_322_387_415, E9),
    Unit::of(
        Kind::Pressure,
        "psi",
        &["psi"],
        44_482_216_152_605,
        6_451_600_000,
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Length,
    Area,
    Volume,
    Mass,
    Temperature,
    Time,
    Speed,
    Data,
    Angle,
    Energy,
    Power,
    Pressure,
}

#[derive(Debug, PartialEq, Eq)]
enum Scale {
    Of(u128, u128),
    PerRadian,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    pub kind: Kind,
    pub symbol: &'static str,
    names: &'static [&'static str],
    scale: Scale,
    zero: (u128, u128),
}

impl Unit {
    const fn of(
        kind: Kind,
        symbol: &'static str,
        names: &'static [&'static str],
        top: u128,
        bottom: u128,
    ) -> Self {
        Self {
            kind,
            symbol,
            names,
            scale: Scale::Of(top, bottom),
            zero: (0, 1),
        }
    }

    const fn with_zero(mut self, top: u128, bottom: u128) -> Self {
        self.zero = (top, bottom);
        self
    }

    pub fn factor(&self) -> Number {
        match self.scale {
            Scale::Of(top, bottom) => Number::fraction(top, bottom),
            Scale::PerRadian => Number::Near(1.0 / std::f64::consts::TAU),
        }
    }

    pub fn converted(&self, amount: &Number, to: &Self) -> Reckoned {
        if self == to {
            return Ok(amount.clone());
        }

        let (zero, other_zero) = (
            Number::fraction(self.zero.0, self.zero.1),
            Number::fraction(to.zero.0, to.zero.1),
        );

        amount
            .plus(&zero)?
            .times(&self.factor())?
            .divided(&to.factor())?
            .minus(&other_zero)
    }

    pub fn difference(&self, amount: &Number, to: &Self) -> Reckoned {
        if self == to {
            return Ok(amount.clone());
        }

        amount.times(&self.factor())?.divided(&to.factor())
    }
}

pub(crate) fn named(name: &str) -> Option<&'static Unit> {
    let exactly = UNITS.iter().find(|unit| unit.names.contains(&name));

    exactly.or_else(|| {
        let mut alike = UNITS.iter().filter(|unit| {
            unit.names
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
        });

        alike.next().filter(|_| alike.next().is_none())
    })
}

pub(crate) fn begins_a_name(start: &str) -> bool {
    let start = start.to_lowercase();

    UNITS
        .iter()
        .flat_map(|unit| unit.names)
        .any(|name| name.to_lowercase().starts_with(&start))
}

pub(crate) fn of_factor(kind: Kind, factor: &Number) -> Option<&'static Unit> {
    let usual = match kind {
        Kind::Length => "m",
        Kind::Area => "m2",
        Kind::Volume => "m3",
        Kind::Mass => "kg",
        Kind::Temperature => "K",
        Kind::Time => "s",
        Kind::Speed => "m/s",
        Kind::Data => "B",
        Kind::Angle => "rad",
        Kind::Energy => "J",
        Kind::Power => "W",
        Kind::Pressure => "Pa",
    };

    UNITS
        .iter()
        .find(|unit| unit.kind == kind && unit.factor() == *factor)
        .or_else(|| named(usual))
}

#[cfg(test)]
mod tests {
    use super::{UNITS, named};

    #[test]
    fn every_name_leads_to_one_unit_and_back() {
        for unit in UNITS {
            for name in unit.names {
                assert_eq!(
                    named(name).map(|found| found.symbol),
                    Some(unit.symbol),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn a_name_in_the_wrong_letters_is_taken_only_where_one_unit_is_meant() {
        assert_eq!(named("KWH").map(|unit| unit.symbol), Some("kWh"));
        assert_eq!(named("gib").map(|unit| unit.symbol), Some("GiB"));
        assert_eq!(named("mb").map(|unit| unit.symbol), Some("MB"));
        assert_eq!(named("Mb").map(|unit| unit.symbol), Some("Mbit"));
        assert_eq!(named("mw"), None);
    }
}
