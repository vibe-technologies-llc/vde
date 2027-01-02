mod apart;
mod cache;
mod disable;
mod error;
mod features;
mod glyphs;
mod install;
mod kind;
mod library;
mod licence;
mod read;
mod scripts;
#[cfg(test)]
mod tests;
mod words;

pub use crate::{
    apart::{
        BrokenReason, InspectedEntry, MAX_ARCHIVE_ENTRIES, MAX_ARCHIVE_TOTAL_BYTES, inspect_path,
        inspect_shut_in, reads_apart,
    },
    cache::{Cache, CachedFile, FileStamp, WarmSnapshot, WatchedEntry},
    disable::{
        DISABLED_CONF_NAME, Off, disabled_conf_path, is_conf_d_read, read_disabled_families,
        render_disabled_xml, set_family_disabled, set_family_names_disabled, write_disabled_file,
    },
    error::{Error, Result, UnsupportedFormat},
    features::{Feature, default_feature_name, is_always_applied},
    glyphs::{Block, Letter, letter_name, letters_by_block, search_letters},
    install::{
        Candidate, CandidateStatus, ConflictChoice, InstallOutcome, InstallPlan, ReplaceNote,
        SYSTEM_FONTS_ROOT, SkipReason, SystemInstallFile, SystemInstallPlan, SystemPlanOutcome,
        install_for_user, plan_for_system, plan_for_system_under, plan_from_entries,
        prepare_install, remove_user_font, sanitize_component, sanitize_file_name,
    },
    kind::Kind,
    library::{Family, Library, Origin, Paths, StyleEntry, load_library},
    licence::{About, Embedding, EmbeddingLevel, KnownLicence, recognize_licence},
    read::{
        Axis, Face, MAX_COLLECTION_FACES, MAX_FAMILY_NAMES, MAX_FONT_BYTES,
        MAX_INSTALLED_FONT_BYTES, NamedStyle, Slant, detect_unsupported_format, read_font_bytes,
        read_font_file,
    },
    scripts::{Codepoints, Script},
};
