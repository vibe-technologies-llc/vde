use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Resampling {
    Light,
    Fine,
    Best,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Depth {
    #[serde(rename = "16-bit")]
    Sixteen,
    #[serde(rename = "24-bit")]
    TwentyFour,
    #[serde(rename = "32-bit")]
    ThirtyTwo,
    #[serde(rename = "32-bit-float")]
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Sbc,
    SbcXq,
    Mpeg,
    Aac,
    AacEld,
    Aptx,
    AptxHd,
    Ldac,
    AptxLl,
    AptxLlDuplex,
    Faststream,
    FaststreamDuplex,
    Lc3plusHr,
    Opus05,
    Opus0551,
    Opus0571,
    Opus05Duplex,
    Opus05Pro,
    OpusG,
    Cvsd,
    Msbc,
    Lc3Swb,
    Lc3A127,
    Lc3,
    G722,
}

impl Codec {
    pub const ALL: [Self; 25] = [
        Self::Sbc,
        Self::SbcXq,
        Self::Mpeg,
        Self::Aac,
        Self::AacEld,
        Self::Aptx,
        Self::AptxHd,
        Self::Ldac,
        Self::AptxLl,
        Self::AptxLlDuplex,
        Self::Faststream,
        Self::FaststreamDuplex,
        Self::Lc3plusHr,
        Self::Opus05,
        Self::Opus0551,
        Self::Opus0571,
        Self::Opus05Duplex,
        Self::Opus05Pro,
        Self::OpusG,
        Self::Cvsd,
        Self::Msbc,
        Self::Lc3Swb,
        Self::Lc3A127,
        Self::Lc3,
        Self::G722,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sbc => "sbc",
            Self::SbcXq => "sbc-xq",
            Self::Mpeg => "mpeg",
            Self::Aac => "aac",
            Self::AacEld => "aac-eld",
            Self::Aptx => "aptx",
            Self::AptxHd => "aptx-hd",
            Self::Ldac => "ldac",
            Self::AptxLl => "aptx-ll",
            Self::AptxLlDuplex => "aptx-ll-duplex",
            Self::Faststream => "faststream",
            Self::FaststreamDuplex => "faststream-duplex",
            Self::Lc3plusHr => "lc3plus-hr",
            Self::Opus05 => "opus-05",
            Self::Opus0551 => "opus-05-51",
            Self::Opus0571 => "opus-05-71",
            Self::Opus05Duplex => "opus-05-duplex",
            Self::Opus05Pro => "opus-05-pro",
            Self::OpusG => "opus-g",
            Self::Cvsd => "cvsd",
            Self::Msbc => "msbc",
            Self::Lc3Swb => "lc3-swb",
            Self::Lc3A127 => "lc3-a127",
            Self::Lc3 => "lc3",
            Self::G722 => "g722",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|codec| codec.name() == name)
    }
}

fn known_codec<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Codec>, D::Error> {
    Ok(Codec::named(&String::deserialize(deserializer)?))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct DeviceSound {
    pub bits: Option<Depth>,
    pub rate: Option<u32>,
    #[serde(deserialize_with = "known_codec")]
    pub codec: Option<Codec>,
    pub pause_when_taken_out: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ProgramSound {
    pub heard_as: Vec<String>,
    pub rate: Option<u32>,
    pub resampling: Option<Resampling>,
    pub buffer: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Sound {
    pub rates: Vec<u32>,
    pub resampling: Option<Resampling>,
    pub buffer: Option<u32>,
    pub devices: BTreeMap<String, DeviceSound>,
    pub programs: BTreeMap<String, ProgramSound>,
}

impl Sound {
    pub const RATES: [u32; 10] = [
        44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000,
    ];
    pub const BUFFERS: [u32; 6] = [64, 128, 256, 512, 1024, 2048];

    pub fn card_of(address: &str) -> String {
        format!("bluez_card.{}", address.replace(':', "_"))
    }

    pub fn pauses_when_taken_out(&self, address: &str) -> bool {
        self.devices
            .get(&Self::card_of(address))
            .and_then(|device| device.pause_when_taken_out)
            .unwrap_or(true)
    }
}
