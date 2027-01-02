use vde_toolkit::document::{Encoding, Ending, Indentation, OneByte};

use crate::words;

pub(super) fn indentation_told(indentation: Indentation) -> String {
    let columns = indentation.stop.columns();

    if indentation.uses_spaces {
        words::spaces_of(columns)
    } else {
        words::tabs_of(columns)
    }
}

pub(super) fn ending_told(ending: Ending) -> &'static str {
    match ending {
        Ending::Lf => words::lf_as_on_linux(),
        Ending::CrLf => words::crlf_as_on_windows(),
        Ending::Cr => ending_named(ending),
    }
}

pub(super) const fn ending_named(ending: Ending) -> &'static str {
    match ending {
        Ending::Lf => "LF",
        Ending::CrLf => "CRLF",
        Ending::Cr => "CR",
    }
}

pub(super) fn encoding_named(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Utf8 { has_a_mark: false } => "UTF-8",
        Encoding::Utf8 { has_a_mark: true } => words::utf8_with_bom(),
        Encoding::Utf16 { is_big: false } => "UTF-16 LE",
        Encoding::Utf16 { is_big: true } => "UTF-16 BE",
        Encoding::OneByte(encoding) => encoding.name(),
    }
}

pub(super) fn region_of(encoding: OneByte) -> &'static str {
    match encoding {
        OneByte::Windows1252 | OneByte::Latin1 => words::western_european(),
        OneByte::Windows1250 | OneByte::Latin2 => words::central_european(),
        OneByte::Windows1256 => words::arabic(),
    }
}

pub(super) fn encoding_told(encoding: OneByte) -> String {
    words::encoding_of(encoding.name(), region_of(encoding))
}
