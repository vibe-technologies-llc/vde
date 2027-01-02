use serde::{Deserialize, Serialize};

use crate::words;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum KnownLicence {
    SilOfl11,
    Apache2,
    Mit,
    Ubuntu,
    GplWithFontException,
    BitstreamVera,
}

impl KnownLicence {
    pub fn label(self) -> &'static str {
        match self {
            Self::SilOfl11 => words::licence_sil_ofl_11(),
            Self::Apache2 => words::licence_apache_2(),
            Self::Mit => words::licence_mit(),
            Self::Ubuntu => words::licence_ubuntu(),
            Self::GplWithFontException => words::licence_gpl_font(),
            Self::BitstreamVera => words::licence_bitstream_vera(),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum EmbeddingLevel {
    Installable,
    Restricted,
    PreviewAndPrint,
    Editable,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Embedding {
    pub level: EmbeddingLevel,
    pub no_subsetting: bool,
    pub bitmap_only: bool,
}

impl Embedding {
    pub const fn from_fs_type(fs_type: u16) -> Self {
        let bits = fs_type & 0x000F;
        let level = if bits == 0 {
            EmbeddingLevel::Installable
        } else if bits & 0x0008 != 0 {
            EmbeddingLevel::Editable
        } else if bits & 0x0004 != 0 {
            EmbeddingLevel::PreviewAndPrint
        } else if bits & 0x0002 != 0 {
            EmbeddingLevel::Restricted
        } else {
            EmbeddingLevel::Installable
        };

        Self {
            level,
            no_subsetting: fs_type & 0x0100 != 0,
            bitmap_only: fs_type & 0x0200 != 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct About {
    pub designer: Option<String>,
    pub designer_url: Option<String>,
    pub manufacturer: Option<String>,
    pub vendor_url: Option<String>,
    pub version: Option<String>,
    pub copyright: Option<String>,
    pub trademark: Option<String>,
    pub description: Option<String>,
    pub licence_text: Option<String>,
    pub licence_url: Option<String>,
    pub known_licence: Option<KnownLicence>,
    pub embedding: Option<Embedding>,
}

pub fn recognize_licence(text: Option<&str>, url: Option<&str>) -> Option<KnownLicence> {
    let combined_url = url.unwrap_or_default().to_ascii_lowercase();
    let combined_text = text.unwrap_or_default().to_ascii_lowercase();

    if combined_url.contains("scripts.sil.org/ofl")
        || combined_url.contains("openfontlicense.org")
        || combined_url.contains("spdx.org/licenses/ofl-1.1")
        || (combined_text.contains("sil open font license")
            && (combined_text.contains("1.1") || !combined_text.contains("1.0")))
        || combined_text.contains("ofl-1.1")
    {
        return Some(KnownLicence::SilOfl11);
    }

    if combined_url.contains("apache.org/licenses/license-2.0")
        || combined_url.contains("spdx.org/licenses/apache-2.0")
        || (combined_text.contains("apache license") && combined_text.contains("2.0"))
        || combined_text.contains("apache-2.0")
    {
        return Some(KnownLicence::Apache2);
    }

    if combined_url.contains("ubuntu.com/legal/font-licence")
        || combined_url.contains("font.ubuntu.com/ufl")
        || combined_text.contains("ubuntu font licence")
        || combined_text.contains("ubuntu font license")
    {
        return Some(KnownLicence::Ubuntu);
    }

    if (combined_text.contains("gnu general public license")
        || combined_text.contains("gpl")
        || combined_url.contains("gnu.org/licenses/gpl"))
        && (combined_text.contains("font exception")
            || combined_text
                .contains("as a special exception, if you create a document which uses this font"))
    {
        return Some(KnownLicence::GplWithFontException);
    }

    if combined_url.contains("gnome.org/fonts")
        || combined_url.contains("dejavu-fonts.github.io/license")
        || combined_text.contains("bitstream vera")
    {
        return Some(KnownLicence::BitstreamVera);
    }

    if combined_url.contains("opensource.org/licenses/mit")
        || combined_url.contains("spdx.org/licenses/mit")
        || combined_text.contains("mit license")
        || (combined_text.contains("permission is hereby granted, free of charge")
            && combined_text.contains("without restriction"))
    {
        return Some(KnownLicence::Mit);
    }

    None
}
