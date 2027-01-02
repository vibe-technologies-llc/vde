use std::sync::{Arc, LazyLock};

use serde::Deserialize;

use crate::{
    error::{Error, Result},
    vmaf::LumaFeatures,
};

const LARGEST_MODEL: usize = 4 << 20;
const MOST_SUPPORT_VECTORS: usize = 20_000;
const FEATURES: usize = 6;
const NAMES: [&str; FEATURES] = [
    "VMAF_integer_feature_adm2_score",
    "VMAF_integer_feature_motion2_score",
    "VMAF_integer_feature_vif_scale0_score",
    "VMAF_integer_feature_vif_scale1_score",
    "VMAF_integer_feature_vif_scale2_score",
    "VMAF_integer_feature_vif_scale3_score",
];
const ANY_GAIN: f64 = 100.0;
const NO_GAIN: f64 = 1.0;

type Builtin = LazyLock<Result<Model>>;

static USUAL: Builtin =
    LazyLock::new(|| Model::from_json(include_bytes!("../../models/vmaf_v0.6.1.json")));
static UHD: Builtin =
    LazyLock::new(|| Model::from_json(include_bytes!("../../models/vmaf_4k_v0.6.1.json")));

#[derive(Deserialize)]
struct Document {
    model_dict: ModelDictionary,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelDictionary {
    model_type: String,
    norm_type: String,
    feature_names: Vec<String>,
    slopes: Vec<f64>,
    intercepts: Vec<f64>,
    #[serde(default)]
    feature_opts_dicts: Option<Vec<FeatureOptions>>,
    #[serde(default)]
    score_clip: Option<[f64; 2]>,
    #[serde(default)]
    score_transform: Option<TransformDictionary>,
    #[serde(default, rename = "feature_dict")]
    _feature_dict: Option<serde::de::IgnoredAny>,
    model: String,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeatureOptions {
    adm_enhn_gain_limit: Option<f64>,
    vif_enhn_gain_limit: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransformDictionary {
    p0: Option<f64>,
    p1: Option<f64>,
    p2: Option<f64>,
    #[serde(default)]
    enabled: bool,
    out_gte_in: Option<String>,
    out_lte_in: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Transform {
    constant: f64,
    linear: f64,
    square: f64,
    never_lower: bool,
    never_higher: bool,
}

impl Transform {
    fn apply(self, score: f64) -> f64 {
        let mut out = self.constant + self.linear * score + self.square * score * score;

        if self.never_higher {
            out = out.min(score);
        }

        if self.never_lower {
            out = out.max(score);
        }

        out
    }
}

#[derive(Debug, PartialEq)]
struct Regression {
    slopes: [f64; FEATURES + 1],
    intercepts: [f64; FEATURES + 1],
    columns: [usize; FEATURES],
    clip: Option<[f64; 2]>,
    gamma: f64,
    rho: f64,
    coefficients: Vec<f64>,
    vectors: Vec<[f64; FEATURES]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    regression: Arc<Regression>,
    transform: Option<Transform>,
    transformed: bool,
    adm_gain_limit: f64,
    vif_gain_limit: f64,
}

impl Model {
    pub fn usual() -> Result<Self> {
        USUAL.clone()
    }

    pub fn telephone() -> Result<Self> {
        Ok(Self {
            transformed: true,
            ..Self::usual()?
        })
    }

    pub fn uhd() -> Result<Self> {
        UHD.clone()
    }

    pub fn without_enhancement_gain(self) -> Self {
        Self {
            adm_gain_limit: NO_GAIN,
            vif_gain_limit: NO_GAIN,
            ..self
        }
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > LARGEST_MODEL {
            return Err(Error::ModelTooLarge {
                len: bytes.len(),
                limit: LARGEST_MODEL,
            });
        }

        let document: Document =
            serde_json::from_slice(bytes).map_err(|error| Error::ModelMalformed {
                line: error.line(),
                column: error.column(),
            })?;

        Self::from_dictionary(document.model_dict)
    }

    pub(crate) fn adm_gain_limit(&self) -> f64 {
        self.adm_gain_limit
    }

    pub(crate) fn vif_gain_limit(&self) -> f64 {
        self.vif_gain_limit
    }

    pub(crate) fn score(&self, features: &LumaFeatures) -> f64 {
        let regression = &*self.regression;
        let measured = [
            features.adm,
            features.motion2,
            features.vif[0],
            features.vif[1],
            features.vif[2],
            features.vif[3],
        ];
        let mut node = [0.0; FEATURES];

        for (position, (&column, slot)) in regression.columns.iter().zip(&mut node).enumerate() {
            *slot = regression.slopes[position + 1] * measured[column]
                + regression.intercepts[position + 1];
        }

        let mut sum = 0.0;

        for (vector, &coefficient) in regression.vectors.iter().zip(&regression.coefficients) {
            let distance = node
                .iter()
                .zip(vector)
                .fold(0.0, |sum, (&a, &b)| sum + (a - b) * (a - b));

            sum += coefficient * (-regression.gamma * distance).exp();
        }

        let mut score = (sum - regression.rho - regression.intercepts[0]) / regression.slopes[0];

        if let Some(transform) = self.transform.filter(|_| self.transformed) {
            score = transform.apply(score);
        }

        match regression.clip {
            Some([lowest, highest]) => score.max(lowest).min(highest),
            None => score,
        }
    }

    fn from_dictionary(dictionary: ModelDictionary) -> Result<Self> {
        if dictionary.model_type != "LIBSVMNUSVR" {
            return Err(Error::UnknownModelType(dictionary.model_type));
        }

        if dictionary.norm_type != "linear_rescale" {
            return Err(Error::UnknownNormalisation(dictionary.norm_type));
        }

        let columns = columns(&dictionary.feature_names)?;
        let slopes = exactly("slopes", &dictionary.slopes)?;
        let intercepts = exactly("intercepts", &dictionary.intercepts)?;

        if slopes[0] == 0.0
            || !slopes
                .iter()
                .chain(&intercepts)
                .all(|value| value.is_finite())
        {
            return Err(Error::ModelNumberOutOfRange);
        }

        let (adm_gain_limit, vif_gain_limit) =
            gain_limits(dictionary.feature_opts_dicts.as_deref(), &columns)?;
        let clip = match dictionary.score_clip {
            Some([lowest, highest]) if lowest > highest => {
                return Err(Error::ModelNumberOutOfRange);
            }

            clip => clip,
        };
        let transformed = dictionary
            .score_transform
            .as_ref()
            .is_some_and(|transform| transform.enabled);
        let transform = dictionary.score_transform.map(|transform| Transform {
            constant: transform.p0.unwrap_or(0.0),
            linear: transform.p1.unwrap_or(1.0),
            square: transform.p2.unwrap_or(0.0),
            never_lower: transform.out_gte_in.as_deref() == Some("true"),
            never_higher: transform.out_lte_in.as_deref() == Some("true"),
        });
        let support = Support::read(&dictionary.model)?;

        Ok(Self {
            regression: Arc::new(Regression {
                slopes,
                intercepts,
                columns,
                clip,
                gamma: support.gamma,
                rho: support.rho,
                coefficients: support.coefficients,
                vectors: support.vectors,
            }),
            transform,
            transformed,
            adm_gain_limit,
            vif_gain_limit,
        })
    }
}

fn columns(names: &[String]) -> Result<[usize; FEATURES]> {
    if let Some(unknown) = names.iter().find(|name| !NAMES.contains(&name.as_str())) {
        return Err(Error::UnknownFeature(unknown.clone()));
    }

    for name in NAMES {
        if names.iter().filter(|given| *given == name).count() != 1 {
            return Err(Error::FeatureNotOnce(name));
        }
    }

    let mut columns = [0; FEATURES];

    for (column, given) in columns.iter_mut().zip(names) {
        *column = NAMES.iter().position(|name| name == given).unwrap_or(0);
    }

    Ok(columns)
}

fn exactly(list: &'static str, values: &[f64]) -> Result<[f64; FEATURES + 1]> {
    values.try_into().map_err(|_| Error::ModelListLength {
        list,
        expected: FEATURES + 1,
        found: values.len(),
    })
}

fn gain_limits(
    options: Option<&[FeatureOptions]>,
    columns: &[usize; FEATURES],
) -> Result<(f64, f64)> {
    let Some(options) = options else {
        return Ok((ANY_GAIN, ANY_GAIN));
    };

    if options.len() != FEATURES {
        return Err(Error::ModelListLength {
            list: "feature_opts_dicts",
            expected: FEATURES,
            found: options.len(),
        });
    }

    let mut adm = ANY_GAIN;
    let mut vif = [ANY_GAIN; FEATURES];

    for (option, &column) in options.iter().zip(columns) {
        let is_adm = column == 0;
        let is_vif = column >= 2;

        if (option.adm_enhn_gain_limit.is_some() && !is_adm)
            || (option.vif_enhn_gain_limit.is_some() && !is_vif)
        {
            return Err(Error::UnknownFeatureOption);
        }

        if let Some(limit) = option.adm_enhn_gain_limit {
            adm = limit;
        }

        if is_vif {
            vif[column] = option.vif_enhn_gain_limit.unwrap_or(ANY_GAIN);
        }
    }

    if vif[2..].iter().any(|&limit| limit != vif[2]) {
        return Err(Error::UnknownFeatureOption);
    }

    if ![adm, vif[2]]
        .iter()
        .all(|limit| (NO_GAIN..=ANY_GAIN).contains(limit))
    {
        return Err(Error::ModelNumberOutOfRange);
    }

    Ok((adm, vif[2]))
}

struct Support {
    gamma: f64,
    rho: f64,
    coefficients: Vec<f64>,
    vectors: Vec<[f64; FEATURES]>,
}

impl Support {
    fn read(text: &str) -> Result<Self> {
        let mut lines = text.lines().enumerate().map(|(at, line)| (at + 1, line));
        let mut gamma = None;
        let mut rho = None;
        let mut declared = None;

        for (line, setting) in lines.by_ref() {
            let (key, value) = setting.split_once(' ').unwrap_or((setting, ""));

            match (key, value.trim()) {
                ("SV", "") => break,
                ("svm_type", "nu_svr" | "epsilon_svr")
                | ("kernel_type", "rbf")
                | ("nr_class", "2") => {}
                ("gamma", value) => gamma = Some(number(value, line)?),
                ("rho", value) => rho = Some(number(value, line)?),

                ("total_sv", value) => {
                    declared = Some(
                        value
                            .parse::<usize>()
                            .map_err(|_| Error::SupportVectorMalformed { line })?,
                    );
                }

                _ => return Err(Error::UnknownSupportSetting(key.to_owned())),
            }
        }

        let (Some(gamma), Some(rho), Some(declared)) = (gamma, rho, declared) else {
            return Err(Error::SupportVectorMalformed { line: 1 });
        };
        let mut coefficients = Vec::new();
        let mut vectors = Vec::new();

        for (line, vector) in lines.filter(|(_, vector)| !vector.trim().is_empty()) {
            if vectors.len() == MOST_SUPPORT_VECTORS {
                return Err(Error::SupportVectorMalformed { line });
            }

            let mut words = vector.split_ascii_whitespace();

            let coefficient = number(words.next().unwrap_or_default(), line)?;
            let mut values = [0.0; FEATURES];
            let mut last = 0;

            for word in words {
                let malformed = Error::SupportVectorMalformed { line };
                let (index, value) = word.split_once(':').ok_or(malformed.clone())?;

                let index = index.parse::<usize>().map_err(|_| malformed.clone())?;

                if index <= last || index > FEATURES {
                    return Err(malformed);
                }

                values[index - 1] = number(value, line)?;
                last = index;
            }

            coefficients.push(coefficient);
            vectors.push(values);
        }

        if vectors.len() != declared {
            return Err(Error::SupportVectorCount {
                declared,
                found: vectors.len(),
            });
        }

        Ok(Self {
            gamma,
            rho,
            coefficients,
            vectors,
        })
    }
}

fn number(text: &str, line: usize) -> Result<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or(Error::SupportVectorMalformed { line })
}
