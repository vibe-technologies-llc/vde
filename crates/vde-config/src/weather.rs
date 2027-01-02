use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use toml_edit::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Degrees {
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fast {
    #[serde(rename = "km/h")]
    KilometresAnHour,
    #[serde(rename = "mph")]
    MilesAnHour,
    #[serde(rename = "m/s")]
    MetresASecond,
    #[serde(rename = "kn")]
    Knots,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Deep {
    #[serde(rename = "mm")]
    Millimetres,
    #[serde(rename = "in")]
    Inches,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tenths(i16);

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Weather {
    pub temperature: Option<Degrees>,
    pub wind: Option<Fast>,
    pub precipitation: Option<Deep>,
    pub places: Vec<WeatherPlace>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WeatherPlace {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub region: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub country_code: String,
    pub latitude: Tenths,
    pub longitude: Tenths,
}

impl Degrees {
    pub(crate) fn written(self) -> Value {
        Value::from(match self {
            Self::Celsius => "celsius",
            Self::Fahrenheit => "fahrenheit",
        })
    }
}

impl Fast {
    pub(crate) fn written(self) -> Value {
        Value::from(match self {
            Self::KilometresAnHour => "km/h",
            Self::MilesAnHour => "mph",
            Self::MetresASecond => "m/s",
            Self::Knots => "kn",
        })
    }
}

impl Deep {
    pub(crate) fn written(self) -> Value {
        Value::from(match self {
            Self::Millimetres => "mm",
            Self::Inches => "in",
        })
    }
}

impl Tenths {
    const FARTHEST: f64 = 180.0;

    pub fn of(degrees: f64) -> Self {
        let degrees = if degrees.is_finite() { degrees } else { 0.0 };

        Self((degrees.clamp(-Self::FARTHEST, Self::FARTHEST) * 10.0).round() as i16)
    }

    pub fn degrees(self) -> f64 {
        f64::from(self.0) / 10.0
    }
}

impl<'de> Deserialize<'de> for Tenths {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let degrees = f64::deserialize(deserializer)?;

        if degrees.is_finite() && degrees.abs() <= Self::FARTHEST {
            Ok(Self::of(degrees))
        } else {
            Err(de::Error::invalid_value(
                de::Unexpected::Float(degrees),
                &"a coordinate in degrees",
            ))
        }
    }
}

impl Serialize for Tenths {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.degrees())
    }
}
