use std::collections::BTreeMap;

use read_fonts::{
    FontRef, TableProvider,
    tables::layout::{FeatureList, FeatureParams},
    types::Tag,
};
use serde::{Deserialize, Serialize};

use crate::{read::localized_name, words};

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Feature {
    pub tag: [u8; 4],
    pub name: String,
}

impl Feature {
    pub fn tag_str(&self) -> &str {
        std::str::from_utf8(&self.tag).unwrap_or("????")
    }
}

const ALWAYS_APPLIED: &[[u8; 4]] = &[
    *b"abvf", *b"abvm", *b"abvs", *b"akhn", *b"blwf", *b"blwm", *b"blws", *b"ccmp", *b"cfar",
    *b"cjct", *b"curs", *b"dist", *b"fin2", *b"fin3", *b"fina", *b"half", *b"haln", *b"init",
    *b"isol", *b"ljmo", *b"locl", *b"ltra", *b"ltrm", *b"mark", *b"med2", *b"medi", *b"mkmk",
    *b"nukt", *b"pref", *b"pres", *b"pstf", *b"psts", *b"rand", *b"rclt", *b"rkrf", *b"rlig",
    *b"rphf", *b"rtla", *b"rtlm", *b"rvrn", *b"size", *b"stch", *b"tjmo", *b"vatu", *b"vert",
    *b"vjmo", *b"vkrn", *b"vrt2",
];

pub(crate) fn extract_features(font: &FontRef<'_>, language: &str) -> Vec<Feature> {
    let mut found: BTreeMap<[u8; 4], Option<String>> = BTreeMap::new();

    if let Ok(gsub) = font.gsub()
        && let Ok(list) = gsub.feature_list()
    {
        collect_from_list(font, &list, language, &mut found);
    }

    if let Ok(gpos) = font.gpos()
        && let Ok(list) = gpos.feature_list()
    {
        collect_from_list(font, &list, language, &mut found);
    }

    found
        .into_iter()
        .map(|(tag, custom)| Feature {
            tag,
            name: custom.unwrap_or_else(|| default_feature_name(tag)),
        })
        .collect()
}

fn collect_from_list(
    font: &FontRef<'_>,
    list: &FeatureList<'_>,
    language: &str,
    found: &mut BTreeMap<[u8; 4], Option<String>>,
) {
    let data = list.offset_data();

    for record in list.feature_records() {
        let tag = record.feature_tag();
        let raw = tag.to_be_bytes();

        if is_always_applied(raw) {
            continue;
        }

        let ui_name = record
            .feature(data)
            .ok()
            .and_then(|feature| feature.feature_params().transpose().ok().flatten())
            .and_then(|params| match params {
                FeatureParams::StylisticSet(ss) => localized_name(font, ss.ui_name_id(), language),

                FeatureParams::CharacterVariant(cv) => {
                    localized_name(font, cv.feat_ui_label_name_id(), language)
                }

                FeatureParams::Size(_) => None,
            });

        let entry = found.entry(raw).or_insert(None);

        if entry.is_none() && ui_name.is_some() {
            *entry = ui_name;
        }
    }
}

pub fn is_always_applied(tag: [u8; 4]) -> bool {
    ALWAYS_APPLIED.contains(&tag)
}

pub fn default_feature_name(tag: [u8; 4]) -> String {
    match &tag {
        b"liga" => words::feature_liga().to_owned(),
        b"dlig" => words::feature_dlig().to_owned(),
        b"hlig" => words::feature_hlig().to_owned(),
        b"clig" => words::feature_clig().to_owned(),
        b"calt" => words::feature_calt().to_owned(),
        b"smcp" => words::feature_smcp().to_owned(),
        b"c2sc" => words::feature_c2sc().to_owned(),
        b"pcap" => words::feature_pcap().to_owned(),
        b"c2pc" => words::feature_c2pc().to_owned(),
        b"unic" => words::feature_unic().to_owned(),
        b"titl" => words::feature_titl().to_owned(),
        b"case" => words::feature_case().to_owned(),
        b"cpsp" => words::feature_cpsp().to_owned(),
        b"lnum" => words::feature_lnum().to_owned(),
        b"onum" => words::feature_onum().to_owned(),
        b"pnum" => words::feature_pnum().to_owned(),
        b"tnum" => words::feature_tnum().to_owned(),
        b"frac" => words::feature_frac().to_owned(),
        b"afrc" => words::feature_afrc().to_owned(),
        b"ordn" => words::feature_ordn().to_owned(),
        b"sups" => words::feature_sups().to_owned(),
        b"subs" => words::feature_subs().to_owned(),
        b"sinf" => words::feature_sinf().to_owned(),
        b"zero" => words::feature_zero().to_owned(),
        b"swsh" => words::feature_swsh().to_owned(),
        b"cswh" => words::feature_cswh().to_owned(),
        b"salt" => words::feature_salt().to_owned(),
        b"hist" => words::feature_hist().to_owned(),
        b"ornm" => words::feature_ornm().to_owned(),
        b"ruby" => words::feature_ruby().to_owned(),
        b"fwid" => words::feature_fwid().to_owned(),
        b"pwid" => words::feature_pwid().to_owned(),
        b"hwid" => words::feature_hwid().to_owned(),
        b"qwid" => words::feature_qwid().to_owned(),
        b"twid" => words::feature_twid().to_owned(),
        b"jp78" => words::feature_jp78().to_owned(),
        b"jp83" => words::feature_jp83().to_owned(),
        b"jp90" => words::feature_jp90().to_owned(),
        b"jp04" => words::feature_jp04().to_owned(),
        b"trad" => words::feature_trad().to_owned(),
        b"smpl" => words::feature_smpl().to_owned(),
        b"kern" => words::feature_kern().to_owned(),

        [b's', b's', tens @ b'0'..=b'9', ones @ b'0'..=b'9'] => {
            let number = u64::from((tens - b'0') * 10 + (ones - b'0'));

            words::feature_stylistic_set(number)
        }

        [b'c', b'v', tens @ b'0'..=b'9', ones @ b'0'..=b'9'] => {
            let number = u64::from((tens - b'0') * 10 + (ones - b'0'));

            words::feature_character_variant(number)
        }

        _ => Tag::new(&tag).to_string(),
    }
}
