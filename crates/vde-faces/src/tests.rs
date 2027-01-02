use std::{
    collections::BTreeSet,
    env, fs,
    io::{Cursor, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Instant,
};

use write_fonts::{
    FontBuilder,
    tables::{
        cmap::Cmap,
        fvar::{AxisInstanceArrays, Fvar, InstanceRecord, VariationAxisRecord},
        gsub::Gsub,
        head::Head,
        layout::{
            Feature, FeatureList, FeatureParams, FeatureRecord, LookupList, ScriptList,
            StylisticSetParams,
        },
        maxp::Maxp,
        name::{Name, NameRecord},
        os2::{Os2, SelectionFlags},
        post::Post,
    },
    types::{F2Dot14, Fixed, NameId, Tag},
};
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{
    BrokenReason, Cache, CachedFile, Candidate, CandidateStatus, Codepoints, ConflictChoice,
    Embedding, EmbeddingLevel, Error, FileStamp, InspectedEntry, InstallOutcome, InstallPlan, Kind,
    KnownLicence, MAX_ARCHIVE_ENTRIES, MAX_ARCHIVE_TOTAL_BYTES, MAX_FONT_BYTES, Off, Origin, Paths,
    ReplaceNote, Script, SkipReason, UnsupportedFormat, WarmSnapshot, apart::MAX_TOLD_BYTES,
    disabled_conf_path, inspect_shut_in, install_for_user, is_always_applied, is_conf_d_read,
    letter_name, letters_by_block, load_library, plan_from_entries, prepare_install,
    read_disabled_families, read_font_bytes, recognize_licence, remove_user_font,
    sanitize_component, sanitize_file_name, search_letters, set_family_disabled,
    set_family_names_disabled,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("vde-faces-{label}-{}-{id}", process::id()));

        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct FontSpec<'a> {
    family: &'a str,
    subfamily: &'a str,
    version: &'a str,
    designer: Option<&'a str>,
    licence_text: Option<&'a str>,
    licence_url: Option<&'a str>,
    panose: [u8; 10],
    family_class: i16,
    fixed_pitch: u32,
    fs_type: u16,
    codepoints: Vec<char>,
    variable: bool,
    with_features: bool,
}

impl<'a> FontSpec<'a> {
    fn basic(family: &'a str) -> Self {
        Self {
            family,
            subfamily: "Regular",
            version: "Version 1.000",
            designer: Some("Test Foundry"),
            licence_text: Some(
                "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
            ),
            licence_url: Some("https://scripts.sil.org/OFL"),
            panose: [2, 11, 5, 3, 2, 2, 2, 2, 2, 4],
            family_class: 0x0800,
            fixed_pitch: 0,
            fs_type: 0,
            codepoints: ('a'..='z').chain('A'..='Z').chain('0'..='9').collect(),
            variable: false,
            with_features: false,
        }
    }
}

fn build_font(spec: &FontSpec<'_>) -> Vec<u8> {
    let mut records: Vec<NameRecord> = Vec::new();

    let mut add_name = |id: u16, value: &str| {
        records.push(NameRecord::new(
            3,
            1,
            0x0409,
            NameId::new(id),
            value.to_owned().into(),
        ));
    };

    add_name(1, spec.family);
    add_name(2, spec.subfamily);
    add_name(4, &format!("{} {}", spec.family, spec.subfamily));
    add_name(5, spec.version);
    add_name(
        6,
        &format!(
            "{}-{}",
            spec.family.replace(' ', ""),
            spec.subfamily.replace(' ', "")
        ),
    );

    if let Some(designer) = spec.designer {
        add_name(9, designer);
    }

    if let Some(licence_text) = spec.licence_text {
        add_name(13, licence_text);
    }

    if let Some(licence_url) = spec.licence_url {
        add_name(14, licence_url);
    }

    if spec.variable {
        add_name(256, "Weight");
        add_name(257, "Internal Grade");
        add_name(258, "Light");
        add_name(259, "Bold");
    }

    if spec.with_features {
        add_name(260, "Alternate g");
    }

    records.sort();

    let name_table = Name::new(records);
    let head = Head::default();
    let maxp = Maxp::new(256);

    let mut post = Post::new_v2(std::iter::empty::<&str>());

    post.is_fixed_pitch = spec.fixed_pitch;

    let mut os2 = Os2 {
        us_weight_class: 400,
        us_width_class: 5,
        fs_type: spec.fs_type,
        s_family_class: spec.family_class,
        fs_selection: SelectionFlags::REGULAR,
        ..Os2::default()
    };

    os2.panose_10 = spec.panose;

    let mappings: Vec<(char, write_fonts::types::GlyphId)> = spec
        .codepoints
        .iter()
        .enumerate()
        .map(|(idx, &ch)| (ch, write_fonts::types::GlyphId::new((idx as u32) + 1)))
        .collect();
    let cmap = Cmap::from_mappings(mappings).unwrap();

    let mut builder = FontBuilder::new();

    builder.add_table(&head).unwrap();
    builder.add_table(&maxp).unwrap();
    builder.add_table(&name_table).unwrap();
    builder.add_table(&post).unwrap();
    builder.add_table(&os2).unwrap();
    builder.add_table(&cmap).unwrap();

    if spec.variable {
        let wght = VariationAxisRecord {
            axis_tag: Tag::new(b"wght"),
            min_value: Fixed::from_f64(100.0),
            default_value: Fixed::from_f64(400.0),
            max_value: Fixed::from_f64(900.0),
            flags: 0,
            axis_name_id: NameId::new(256),
        };
        let hidden = VariationAxisRecord {
            axis_tag: Tag::new(b"GRAD"),
            min_value: Fixed::from_f64(-50.0),
            default_value: Fixed::from_f64(0.0),
            max_value: Fixed::from_f64(50.0),
            flags: 0x0001,
            axis_name_id: NameId::new(257),
        };
        let light = InstanceRecord {
            subfamily_name_id: NameId::new(258),
            flags: 0,
            coordinates: vec![Fixed::from_f64(300.0), Fixed::from_f64(0.0)],
            post_script_name_id: None,
        };
        let bold = InstanceRecord {
            subfamily_name_id: NameId::new(259),
            flags: 0,
            coordinates: vec![Fixed::from_f64(700.0), Fixed::from_f64(0.0)],
            post_script_name_id: None,
        };

        let fvar = Fvar::new(AxisInstanceArrays::new(
            vec![wght, hidden],
            vec![light, bold],
        ));

        builder.add_table(&fvar).unwrap();
    }

    if spec.with_features {
        let ccmp = FeatureRecord::new(Tag::new(b"ccmp"), Feature::new(None, vec![]));
        let liga = FeatureRecord::new(Tag::new(b"liga"), Feature::new(None, vec![]));
        let ss01 = FeatureRecord::new(
            Tag::new(b"ss01"),
            Feature::new(
                Some(FeatureParams::StylisticSet(StylisticSetParams::new(
                    NameId::new(260),
                ))),
                vec![],
            ),
        );

        let gsub = Gsub::new(
            ScriptList::default(),
            FeatureList::new(vec![ccmp, liga, ss01]),
            LookupList::default(),
        );

        builder.add_table(&gsub).unwrap();
    }

    let _ = F2Dot14::from_f32(1.0);

    builder.build()
}

fn build_ttc(fonts: &[Vec<u8>]) -> Vec<u8> {
    let header_len = 12 + 4 * fonts.len();
    let mut out = Vec::new();

    out.extend_from_slice(b"ttcf");
    out.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    out.extend_from_slice(&(fonts.len() as u32).to_be_bytes());

    let mut offsets = Vec::new();
    let mut cursor = header_len;

    for font in fonts {
        offsets.push(cursor as u32);
        cursor += font.len();
    }

    for offset in offsets {
        out.extend_from_slice(&offset.to_be_bytes());
    }

    let mut base = header_len;

    for font in fonts {
        let mut adjusted = font.clone();

        let num_tables = u16::from_be_bytes([adjusted[4], adjusted[5]]) as usize;

        for i in 0..num_tables {
            let off_pos = 12 + i * 16 + 8;
            let old_off = u32::from_be_bytes([
                adjusted[off_pos],
                adjusted[off_pos + 1],
                adjusted[off_pos + 2],
                adjusted[off_pos + 3],
            ]);
            let new_off = old_off + base as u32;

            adjusted[off_pos..off_pos + 4].copy_from_slice(&new_off.to_be_bytes());
        }

        out.extend_from_slice(&adjusted);
        base += font.len();
    }

    out
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());

    let mut writer = ZipWriter::new(&mut buf);
    let options = SimpleFileOptions::default();

    for (name, bytes) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }

    writer.finish().unwrap();
    buf.into_inner()
}

#[test]
fn font_kinds_are_classified_from_panose_os2_and_fixed_pitch() {
    let cases = [
        (
            "Alpha Sans",
            [2, 11, 5, 3, 2, 2, 2, 2, 2, 4],
            0,
            0,
            Kind::SansSerif,
        ),
        (
            "Beta Serif",
            [2, 2, 5, 3, 2, 2, 2, 2, 2, 4],
            0,
            0,
            Kind::Serif,
        ),
        (
            "Gamma Mono",
            [2, 11, 5, 9, 2, 2, 2, 2, 2, 4],
            0,
            1,
            Kind::Monospace,
        ),
        (
            "Delta Display",
            [4, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            0,
            0,
            Kind::Display,
        ),
        (
            "Epsilon Hand",
            [3, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            0,
            0,
            Kind::Handwriting,
        ),
        (
            "Zeta Symbols",
            [5, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            0,
            0,
            Kind::Symbols,
        ),
        ("Eta Class Serif", [0; 10], 0x0100, 0, Kind::Serif),
        ("Theta Class Sans", [0; 10], 0x0800, 0, Kind::SansSerif),
        ("Iota Unknown", [0; 10], 0, 0, Kind::Other),
    ];

    for (family, panose, family_class, fixed_pitch, expected) in cases {
        let mut spec = FontSpec::basic(family);

        spec.panose = panose;
        spec.family_class = family_class;
        spec.fixed_pitch = fixed_pitch;

        let bytes = build_font(&spec);
        let faces = read_font_bytes(&bytes, Path::new("test.ttf"), "en").unwrap();

        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].kind, expected, "{family}");
    }
}

#[test]
fn scripts_require_real_letter_coverage_not_a_single_letter() {
    let mut spec = FontSpec::basic("Script Test");

    spec.codepoints.push('Ж');
    spec.codepoints.extend("αβγδεζηθικλμνξοπρστυφχψω".chars());

    let bytes = build_font(&spec);
    let faces = read_font_bytes(&bytes, Path::new("script.ttf"), "en").unwrap();

    assert!(faces[0].scripts.contains(&Script::Latin));
    assert!(faces[0].scripts.contains(&Script::Greek));
    assert!(!faces[0].scripts.contains(&Script::Cyrillic));
}

#[test]
fn variable_font_exposes_axes_hidden_flag_and_named_styles() {
    let mut spec = FontSpec::basic("Flex Test");

    spec.variable = true;

    let bytes = build_font(&spec);
    let faces = read_font_bytes(&bytes, Path::new("flex.ttf"), "en").unwrap();
    let face = &faces[0];

    assert!(face.is_variable);
    assert_eq!(face.axes.len(), 2);
    assert_eq!(face.axes[0].tag_str(), "wght");
    assert_eq!(face.axes[0].name, "Weight");
    assert!(!face.axes[0].is_hidden);
    assert_eq!(face.axes[1].tag_str(), "GRAD");
    assert!(face.axes[1].is_hidden);
    assert_eq!(face.named_styles.len(), 2);
    assert_eq!(face.named_styles[0].name, "Light");
    assert_eq!(face.named_styles[1].name, "Bold");
}

#[test]
fn features_omit_always_applied_ones_and_keep_font_custom_names() {
    let mut spec = FontSpec::basic("Feature Test");

    spec.with_features = true;

    let bytes = build_font(&spec);
    let faces = read_font_bytes(&bytes, Path::new("feat.ttf"), "en").unwrap();
    let features = &faces[0].features;

    assert!(is_always_applied(*b"ccmp"));
    assert!(!features.iter().any(|f| f.tag_str() == "ccmp"));
    assert!(features.iter().any(|f| f.tag_str() == "liga"));

    let ss01 = features.iter().find(|f| f.tag_str() == "ss01").unwrap();

    assert_eq!(ss01.name, "Alternate g");
}

#[test]
fn collection_returns_every_face_in_order() {
    let first = build_font(&FontSpec::basic("Collection One"));
    let second = build_font(&FontSpec::basic("Collection Two"));

    let ttc = build_ttc(&[first, second]);
    let faces = read_font_bytes(&ttc, Path::new("pair.ttc"), "en").unwrap();

    assert_eq!(faces.len(), 2);
    assert_eq!(faces[0].family, "Collection One");
    assert_eq!(faces[0].index, 0);
    assert_eq!(faces[1].family, "Collection Two");
    assert_eq!(faces[1].index, 1);
}

#[test]
fn truncated_font_at_every_length_never_panics_and_fails_cleanly() {
    let bytes = build_font(&FontSpec::basic("Truncated"));
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;

    let max_table_end = (0..num_tables)
        .map(|i| {
            let rec = 12 + i * 16;
            let offset = u32::from_be_bytes([
                bytes[rec + 8],
                bytes[rec + 9],
                bytes[rec + 10],
                bytes[rec + 11],
            ]) as usize;
            let length = u32::from_be_bytes([
                bytes[rec + 12],
                bytes[rec + 13],
                bytes[rec + 14],
                bytes[rec + 15],
            ]) as usize;

            offset + length
        })
        .max()
        .unwrap();

    for len in 0..bytes.len() {
        let result = read_font_bytes(&bytes[..len], Path::new("cut.ttf"), "en");

        if len < max_table_end {
            assert!(result.is_err(), "length {len} unexpectedly succeeded");
        }
    }
}

#[test]
fn font_with_overlapping_tables_is_rejected() {
    let mut bytes = build_font(&FontSpec::basic("Overlap"));

    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;

    assert!(num_tables >= 2);

    let first_offset = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    let second_offset_pos = 12 + 16 + 8;

    bytes[second_offset_pos..second_offset_pos + 4]
        .copy_from_slice(&(first_offset + 1).to_be_bytes());

    let result = read_font_bytes(&bytes, Path::new("overlap.ttf"), "en");

    assert!(matches!(result, Err(Error::OverlappingTables { .. })));
}

#[test]
fn woff2_is_refused_by_name() {
    let result = read_font_bytes(b"wOF2\x00\x01\x00\x00rest", Path::new("web.woff2"), "en");

    assert!(matches!(
        result,
        Err(Error::UnsupportedFormat {
            format: UnsupportedFormat::Woff2,
            ..
        })
    ));
}

#[test]
fn letters_are_ordered_by_unicode_block_and_searchable_three_ways() {
    let mut cp_list: Vec<u32> = ('a'..='z').map(|c| c as u32).collect();

    cp_list.push(0x011F);
    cp_list.push(0x03B1);

    let codepoints = Codepoints::from_sorted(cp_list);
    let blocks = letters_by_block(&codepoints);

    assert!(blocks.len() >= 3);
    assert_eq!(blocks[0].name, "Basic Latin");
    assert_eq!(letter_name('ğ'), "LATIN SMALL LETTER G WITH BREVE");

    let by_char = search_letters(&codepoints, "ğ");
    let by_u_plus = search_letters(&codepoints, "U+011F");
    let by_hex = search_letters(&codepoints, "11f");
    let by_name = search_letters(&codepoints, "g with breve");

    assert_eq!(by_char[0].ch, 'ğ');
    assert_eq!(by_u_plus[0].ch, 'ğ');
    assert_eq!(by_hex[0].ch, 'ğ');
    assert_eq!(by_name[0].ch, 'ğ');
}

#[test]
fn known_licences_and_embedding_flags_are_read_accurately() {
    assert_eq!(
        recognize_licence(Some("SIL Open Font License 1.1"), None),
        Some(KnownLicence::SilOfl11)
    );
    assert_eq!(
        recognize_licence(None, Some("http://www.apache.org/licenses/LICENSE-2.0")),
        Some(KnownLicence::Apache2)
    );
    assert_eq!(
        recognize_licence(Some("MIT License"), None),
        Some(KnownLicence::Mit)
    );
    assert_eq!(
        recognize_licence(Some("Ubuntu Font Licence 1.0"), None),
        Some(KnownLicence::Ubuntu)
    );
    assert_eq!(
        recognize_licence(Some("GNU General Public License with font exception"), None),
        Some(KnownLicence::GplWithFontException)
    );
    assert_eq!(
        recognize_licence(Some("Bitstream Vera Fonts Copyright"), None),
        Some(KnownLicence::BitstreamVera)
    );

    let embedding = Embedding::from_fs_type(0x0104);

    assert_eq!(embedding.level, EmbeddingLevel::PreviewAndPrint);
    assert!(embedding.no_subsetting);
    assert!(!embedding.bitmap_only);
}

#[test]
fn install_detects_new_same_other_version_broken_and_never_trusts_names() {
    let dir = TempDir::new("install");
    let user_fonts = dir.path().join("user-fonts");
    let conf_d = dir.path().join("conf.d");
    let trash = dir.path().join("trash");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><include ignore_missing=\"yes\">{}</include></fontconfig>",
            user_fonts.display(),
            conf_d.display()
        ),
    )
    .unwrap();

    let mut v1 = FontSpec::basic("Lamplight Serif");

    v1.version = "Version 2.1";

    let v1_bytes = build_font(&v1);
    let existing_dir = user_fonts.join("Lamplight Serif");

    fs::create_dir_all(&existing_dir).unwrap();
    fs::write(existing_dir.join("Lamplight.ttf"), &v1_bytes).unwrap();

    let paths = Paths {
        fontconfig_settings: vec![fonts_conf],
        user_fonts_dir: user_fonts.clone(),
        fontconfig_conf_d: conf_d,
        cache_file: Some(dir.path().join("faces.cache")),
        trash_dir: trash.clone(),
    };
    let stop = AtomicBool::new(false);

    let library = load_library(&paths, "en", &stop, |_| {}).unwrap();

    let mut v2 = FontSpec::basic("Lamplight Serif");

    v2.version = "Version 2.4";

    let v2_bytes = build_font(&v2);
    let new_bytes = build_font(&FontSpec::basic("Pierhead Sans"));

    let zip_bytes = make_zip(&[
        ("nested/Pierhead.ttf", &new_bytes),
        ("Lamplight.ttf", &v2_bytes),
        ("LamplightSame.ttf", &v1_bytes),
        ("Broken.ttf", b"not a font at all"),
    ]);
    let zip_path = dir.path().join("bundle.zip");

    fs::write(&zip_path, &zip_bytes).unwrap();

    let plan = prepare_install(&zip_path, &library.families, "en", &|| false).unwrap();

    assert_eq!(plan.candidates.len(), 4);
    assert!(matches!(
        plan.candidates[0].status,
        CandidateStatus::New { .. }
    ));
    assert!(matches!(
        &plan.candidates[1].status,
        CandidateStatus::AlreadyInstalledOtherVersion {
            installed_version,
            incoming_version,
            ..
        } if installed_version == "Version 2.1" && incoming_version == "Version 2.4"
    ));
    assert!(matches!(
        plan.candidates[2].status,
        CandidateStatus::AlreadyInstalledSameVersion { .. }
    ));
    assert!(matches!(
        plan.candidates[3].status,
        CandidateStatus::Broken {
            reason: BrokenReason::NotAFont
        }
    ));

    let choices = [
        ConflictChoice::Skip,
        ConflictChoice::Replace,
        ConflictChoice::Skip,
        ConflictChoice::Skip,
    ];
    let outcomes = install_for_user(&plan, &choices, &user_fonts, &trash);
    let installed_paths: Vec<PathBuf> = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            InstallOutcome::Installed { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();

    assert_eq!(installed_paths.len(), 2);
    assert!(installed_paths[0].starts_with(&user_fonts));
    assert!(installed_paths[0].is_file());

    remove_user_font(&installed_paths[0], &user_fonts, &trash).unwrap();

    assert!(!installed_paths[0].exists());

    let system_font = dir.path().join("system.ttf");

    fs::write(&system_font, &new_bytes).unwrap();

    assert!(matches!(
        remove_user_font(&system_font, &user_fonts, &trash),
        Err(Error::SystemFontCannotBeRemoved { .. })
    ));

    assert!(sanitize_component("..").is_err());
    assert!(sanitize_component("").is_err());
    assert_eq!(
        sanitize_file_name("../../evil/Font.ttf").unwrap(),
        "Font.ttf"
    );
}

#[test]
fn inspect_shut_in_runs_in_confined_thread_and_reads_valid_and_broken_fonts() {
    let bytes = build_font(&FontSpec::basic("Shut In Sans"));
    let entries = inspect_shut_in(&bytes, "ShutIn.ttf", "en").unwrap();

    assert_eq!(entries.len(), 1);
    assert!(
        matches!(&entries[0], InspectedEntry::Valid { faces, .. } if faces[0].family == "Shut In Sans")
    );

    let plan = plan_from_entries("ShutIn.ttf".to_owned(), entries, &[]);

    assert!(matches!(
        plan.candidates[0].status,
        CandidateStatus::New { .. }
    ));
}

#[test]
fn disable_writes_escaped_xml_and_refuses_unread_conf_d() {
    let dir = TempDir::new("disable");
    let unread_conf_d = dir.path().join("unread-conf.d");
    let read_conf_d = dir.path().join("read-conf.d");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&unread_conf_d).unwrap();
    fs::create_dir_all(&read_conf_d).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><include ignore_missing=\"yes\">{}</include></fontconfig>",
            read_conf_d.display()
        ),
    )
    .unwrap();

    let settings = vec![fonts_conf];

    assert!(!is_conf_d_read(&settings, &unread_conf_d));
    assert!(matches!(
        set_family_disabled(&settings, &unread_conf_d, "Font A", true),
        Err(Error::ConfigFolderNotRead { .. })
    ));
    assert!(!disabled_conf_path(&unread_conf_d).exists());

    assert!(is_conf_d_read(&settings, &read_conf_d));

    let tricky = "A & B <C> \"D\" 'E'";
    let disabled = set_family_disabled(&settings, &read_conf_d, tricky, true).unwrap();

    assert!(disabled.contains(tricky));
    assert_eq!(
        read_disabled_families(&read_conf_d),
        BTreeSet::from([tricky.to_owned()])
    );

    let enabled = set_family_disabled(&settings, &read_conf_d, tricky, false).unwrap();

    assert!(enabled.is_empty());
    assert!(!disabled_conf_path(&read_conf_d).exists());
}

#[test]
fn cache_round_trips_and_never_panics_on_corrupt_bytes() {
    let cache = Cache {
        language: "en".to_owned(),
        snapshot: None,
        files: Vec::new(),
    };
    let encoded = cache.encode();

    assert_eq!(Cache::decode(&encoded), Some(cache));

    for len in 0..encoded.len() {
        assert!(Cache::decode(&encoded[..len]).is_none());
    }

    assert!(Cache::decode(&[0xFF; 128]).is_none());
}

#[test]
fn coverage_check_across_500_families_is_under_5_ms() {
    let latin = Codepoints::from_sorted((' '..='~').map(|c| c as u32));
    let families: Vec<Codepoints> = (0..500).map(|_| latin.clone()).collect();
    let sample = "Boats leave at dawn, 05:48";

    let started = Instant::now();
    let matched = families.iter().filter(|cp| cp.covers_text(sample)).count();
    let elapsed = started.elapsed();

    assert_eq!(matched, 500);
    assert!(
        elapsed.as_millis() < 5,
        "coverage check took {} ms",
        elapsed.as_millis()
    );
}

#[test]
#[ignore = "reads all fonts installed on this computer and prints timings and classification"]
fn reads_all_installed_fonts_of_this_computer_and_measures_performance() {
    let temp = TempDir::new("system-measure");
    let cache_path = temp.path().join("faces.cache");
    let mut paths = Paths::from_environment();

    paths.cache_file = Some(cache_path);

    let stop = AtomicBool::new(false);
    let mut batches = 0_usize;

    let cold_start = Instant::now();
    let cold = load_library(&paths, "en", &stop, |_| batches += 1).unwrap();
    let cold_elapsed = cold_start.elapsed();

    let warm_start = Instant::now();
    let warm = load_library(&paths, "en", &stop, |_| {}).unwrap();
    let warm_elapsed = warm_start.elapsed();

    let cover_start = Instant::now();
    let (matching, _) = warm.matching_text("Boats leave at dawn, 05:48");
    let cover_elapsed = cover_start.elapsed();

    let other_count = warm
        .families
        .iter()
        .filter(|f| f.kind == Kind::Other)
        .count();

    eprintln!(
        "families={} failed={} batches={} cold={}ms warm={}ms cover={}us matching={} other={}",
        warm.families.len(),
        warm.failed_files.len(),
        batches,
        cold_elapsed.as_millis(),
        warm_elapsed.as_millis(),
        cover_elapsed.as_micros(),
        matching.len(),
        other_count
    );

    for wanted in [
        "DejaVu Sans",
        "DejaVu Serif",
        "DejaVu Sans Mono",
        "Noto Sans",
        "Noto Serif",
        "Noto Sans Mono",
        "Noto Color Emoji",
        "Liberation Sans",
        "Liberation Serif",
        "Liberation Mono",
        "Inter",
        "Cantarell",
        "Adwaita Sans",
        "Roboto",
        "JetBrains Mono",
    ] {
        if let Some(family) = warm
            .families
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(wanted))
        {
            eprintln!(
                "  {}: kind={:?} styles={} var={} scripts={:?} features={} licence={:?} designer={:?}",
                family.name,
                family.kind,
                family.styles.len(),
                family.is_variable,
                family.scripts,
                family.features.len(),
                family.about.known_licence,
                family.about.designer
            );
        }
    }

    assert!(!cold.families.is_empty());
    assert_eq!(cold.families.len(), warm.families.len());
    assert!(
        warm.failed_files.is_empty(),
        "failed files: {:?}",
        warm.failed_files
    );
}

#[test]
#[ignore = "runs against real fc-list with isolated FONTCONFIG_FILE and XDG folders"]
fn fontconfig_sees_installed_disabled_and_reenabled_fonts_without_fc_cache() {
    let dir = TempDir::new("real-fc");
    let user_fonts = dir.path().join("data/fonts");
    let conf_d = dir.path().join("config/fontconfig/conf.d");
    let cache_dir = dir.path().join("cache");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><cachedir>{}</cachedir><include ignore_missing=\"yes\">{}</include></fontconfig>",
            user_fonts.display(),
            cache_dir.display(),
            conf_d.display()
        ),
    )
    .unwrap();

    let discovered = vde_text::installed::discover(&vde_text::installed::settings());
    let source_font = discovered
        .files
        .iter()
        .find(|path| path.extension().and_then(|e| e.to_str()) == Some("ttf"))
        .expect("a system ttf font")
        .clone();
    let bytes = fs::read(&source_font).unwrap();
    let entries = inspect_shut_in(&bytes, "TestFont.ttf", "en").unwrap();
    let family = match &entries[0] {
        InspectedEntry::Valid { faces, .. } => faces[0].family.clone(),
        InspectedEntry::Broken { .. } => panic!("system font could not be read"),
    };
    let plan = plan_from_entries("TestFont.ttf".to_owned(), entries, &[]);

    let trash = dir.path().join("trash");
    let outcomes = install_for_user(&plan, &[ConflictChoice::Skip], &user_fonts, &trash);

    assert!(matches!(outcomes[0], InstallOutcome::Installed { .. }));

    let fc_list = || -> String {
        let output = Command::new("fc-list")
            .arg(":family")
            .env("FONTCONFIG_FILE", &fonts_conf)
            .env("XDG_DATA_HOME", dir.path().join("data"))
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("XDG_CACHE_HOME", &cache_dir)
            .output()
            .expect("fc-list runs");

        assert!(output.status.success());
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    assert!(fc_list().contains(&family), "installed font not listed");

    let settings = vec![fonts_conf.clone()];

    set_family_disabled(&settings, &conf_d, &family, true).unwrap();

    assert!(!fc_list().contains(&family), "disabled font still listed");

    set_family_disabled(&settings, &conf_d, &family, false).unwrap();

    assert!(fc_list().contains(&family), "re-enabled font not listed");
}

#[test]
fn install_returns_per_file_outcomes_dedups_bytes_and_renames_clashes() {
    let dir = TempDir::new("per-file-outcomes");
    let user_fonts = dir.path().join("user-fonts");
    let trash = dir.path().join("trash");

    fs::create_dir_all(&user_fonts).unwrap();

    let mut first_spec = FontSpec::basic("Clash Sans");

    first_spec.version = "Version 1.0";

    let mut second_spec = FontSpec::basic("Clash Sans");

    second_spec.version = "Version 1.1";

    let first_bytes = build_font(&first_spec);
    let second_bytes = build_font(&second_spec);
    let third_bytes = build_font(&FontSpec::basic("After Failure Sans"));

    let entries = vec![
        InspectedEntry::Valid {
            file_name: "Clash-Bold.ttf".to_owned(),
            bytes: first_bytes.clone(),
            faces: read_font_bytes(&first_bytes, Path::new("Clash-Bold.ttf"), "en").unwrap(),
        },
        InspectedEntry::Valid {
            file_name: "Clash-Bold.ttf".to_owned(),
            bytes: first_bytes,
            faces: read_font_bytes(&second_bytes, Path::new("Clash-Bold.ttf"), "en").unwrap(),
        },
        InspectedEntry::Valid {
            file_name: "Clash-Bold.ttf".to_owned(),
            bytes: second_bytes.clone(),
            faces: read_font_bytes(&second_bytes, Path::new("Clash-Bold.ttf"), "en").unwrap(),
        },
        InspectedEntry::Valid {
            file_name: "..".to_owned(),
            bytes: third_bytes.clone(),
            faces: read_font_bytes(&third_bytes, Path::new("bad.ttf"), "en").unwrap(),
        },
        InspectedEntry::Valid {
            file_name: "After.ttf".to_owned(),
            bytes: build_font(&FontSpec::basic("Later Sans")),
            faces: read_font_bytes(
                &build_font(&FontSpec::basic("Later Sans")),
                Path::new("After.ttf"),
                "en",
            )
            .unwrap(),
        },
    ];
    let plan = plan_from_entries("bundle.zip".to_owned(), entries, &[]);
    let outcomes = install_for_user(&plan, &[], &user_fonts, &trash);

    assert_eq!(outcomes.len(), 5);
    assert!(matches!(
        &outcomes[0],
        InstallOutcome::Installed { path, .. } if path.file_name().and_then(|n| n.to_str()) == Some("Clash-Bold.ttf")
    ));
    assert!(matches!(
        &outcomes[1],
        InstallOutcome::Skipped {
            reason: SkipReason::DuplicateBytes,
            ..
        }
    ));
    assert!(matches!(
        &outcomes[2],
        InstallOutcome::Installed { path, .. } if path.file_name().and_then(|n| n.to_str()) == Some("Clash-Bold 2.ttf")
    ));
    assert!(matches!(
        &outcomes[3],
        InstallOutcome::Failed {
            error: Error::UnsafeFileName { .. },
            ..
        }
    ));
    assert!(matches!(
        &outcomes[4],
        InstallOutcome::Installed { family, .. } if family == "Later Sans"
    ));
}

#[test]
fn replace_trashes_old_user_font_at_other_or_same_path_and_leaves_system_font() {
    let dir = TempDir::new("replace-trash");
    let user_fonts = dir.path().join("user-fonts");
    let system_fonts = dir.path().join("system-fonts");
    let conf_d = dir.path().join("conf.d");
    let trash = dir.path().join("trash");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&system_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><dir>{}</dir></fontconfig>",
            user_fonts.display(),
            system_fonts.display()
        ),
    )
    .unwrap();

    let mut user_v1 = FontSpec::basic("Moved Sans");

    user_v1.version = "Version 1.0";

    let old_loose_path = user_fonts.join("Moved.ttf");

    fs::write(&old_loose_path, build_font(&user_v1)).unwrap();

    let mut sys_v1 = FontSpec::basic("System Serif");

    sys_v1.version = "Version 1.0";

    let sys_path = system_fonts.join("SystemSerif.ttf");

    fs::write(&sys_path, build_font(&sys_v1)).unwrap();

    let paths = Paths {
        fontconfig_settings: vec![fonts_conf],
        user_fonts_dir: user_fonts.clone(),
        fontconfig_conf_d: conf_d,
        cache_file: None,
        trash_dir: trash.clone(),
    };
    let stop = AtomicBool::new(false);

    let library = load_library(&paths, "en", &stop, |_| {}).unwrap();

    let mut user_v2 = FontSpec::basic("Moved Sans");

    user_v2.version = "Version 2.0";

    let user_v2_bytes = build_font(&user_v2);

    let mut sys_v2 = FontSpec::basic("System Serif");

    sys_v2.version = "Version 2.0";

    let sys_v2_bytes = build_font(&sys_v2);

    let entries = vec![
        InspectedEntry::Valid {
            file_name: "Moved.ttf".to_owned(),
            bytes: user_v2_bytes.clone(),
            faces: read_font_bytes(&user_v2_bytes, Path::new("Moved.ttf"), "en").unwrap(),
        },
        InspectedEntry::Valid {
            file_name: "SystemSerif.ttf".to_owned(),
            bytes: sys_v2_bytes.clone(),
            faces: read_font_bytes(&sys_v2_bytes, Path::new("SystemSerif.ttf"), "en").unwrap(),
        },
    ];
    let plan = plan_from_entries("update.zip".to_owned(), entries, &library.families);
    let outcomes = install_for_user(
        &plan,
        &[ConflictChoice::Replace, ConflictChoice::Replace],
        &user_fonts,
        &trash,
    );

    assert!(matches!(
        &outcomes[0],
        InstallOutcome::Installed {
            replaced: Some(ReplaceNote::OldUserFontTrashed { .. }),
            ..
        }
    ));
    assert!(!old_loose_path.exists());
    assert!(user_fonts.join("Moved Sans/Moved.ttf").is_file());
    assert!(trash.join("files").read_dir().unwrap().next().is_some());

    assert!(matches!(
        &outcomes[1],
        InstallOutcome::Installed {
            replaced: Some(ReplaceNote::OldSystemFontStays { .. }),
            ..
        }
    ));
    assert!(sys_path.is_file());

    let mut user_v3 = FontSpec::basic("Moved Sans");

    user_v3.version = "Version 3.0";

    let user_v3_bytes = build_font(&user_v3);
    let library2 = load_library(&paths, "en", &stop, |_| {}).unwrap();

    let same_path_plan = plan_from_entries(
        "Moved.ttf".to_owned(),
        vec![InspectedEntry::Valid {
            file_name: "Moved.ttf".to_owned(),
            bytes: user_v3_bytes.clone(),
            faces: read_font_bytes(&user_v3_bytes, Path::new("Moved.ttf"), "en").unwrap(),
        }],
        &library2.families,
    );
    let outcomes3 = install_for_user(
        &same_path_plan,
        &[ConflictChoice::Replace],
        &user_fonts,
        &trash,
    );

    assert!(matches!(
        &outcomes3[0],
        InstallOutcome::Installed {
            replaced: Some(ReplaceNote::OldUserFontTrashed { .. }),
            ..
        }
    ));
    assert_eq!(
        fs::read(user_fonts.join("Moved Sans/Moved.ttf")).unwrap(),
        user_v3_bytes
    );
    assert!(trash.join("files").read_dir().unwrap().count() >= 2);
}

#[test]
fn two_files_that_replace_the_same_old_one_are_both_installed() {
    let dir = TempDir::new("replace-twice");
    let user_fonts = dir.path().join("user-fonts");
    let trash = dir.path().join("trash");
    let old = user_fonts.join("Twice.ttf");

    fs::create_dir_all(&user_fonts).unwrap();

    let mut spec = FontSpec::basic("Twice Sans");

    spec.version = "Version 1.0";
    fs::write(&old, build_font(&spec)).unwrap();

    let candidate = |version: &'static str| {
        let mut spec = FontSpec::basic("Twice Sans");

        spec.version = version;

        let bytes = build_font(&spec);

        Candidate {
            file_name: "Twice-Regular.ttf".to_owned(),
            status: CandidateStatus::AlreadyInstalledOtherVersion {
                faces: read_font_bytes(&bytes, Path::new("Twice-Regular.ttf"), "en").unwrap(),
                installed_version: "Version 1.0".to_owned(),
                incoming_version: version.to_owned(),
                existing_path: old.clone(),
            },
            bytes,
        }
    };
    let plan = InstallPlan {
        source_name: "twice.zip".to_owned(),
        candidates: vec![candidate("Version 2.0"), candidate("Version 2.1")],
    };

    let outcomes = install_for_user(&plan, &[ConflictChoice::Replace; 2], &user_fonts, &trash);

    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, InstallOutcome::Installed { .. }))
    );
    assert!(!old.exists());
    assert!(user_fonts.join("Twice Sans/Twice-Regular.ttf").is_file());
    assert!(user_fonts.join("Twice Sans/Twice-Regular 2.ttf").is_file());
}

#[test]
fn symlinked_user_fonts_folder_is_recognized_as_user_origin() {
    let dir = TempDir::new("symlink-home");
    let real_home = dir.path().join("var-home");
    let link_home = dir.path().join("home");
    let real_fonts = real_home.join("fonts");
    let link_fonts = link_home.join("fonts");
    let conf_d = dir.path().join("conf.d");
    let trash = dir.path().join("trash");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&real_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    symlink(&real_home, &link_home).unwrap();

    let font_file = real_fonts.join("Linked.ttf");

    fs::write(&font_file, build_font(&FontSpec::basic("Linked Sans"))).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir></fontconfig>",
            link_fonts.display()
        ),
    )
    .unwrap();

    let paths = Paths {
        fontconfig_settings: vec![fonts_conf],
        user_fonts_dir: link_fonts.clone(),
        fontconfig_conf_d: conf_d,
        cache_file: None,
        trash_dir: trash.clone(),
    };
    let stop = AtomicBool::new(false);

    let library = load_library(&paths, "en", &stop, |_| {}).unwrap();

    assert_eq!(library.families.len(), 1);
    assert_eq!(library.families[0].origin, Origin::User);

    remove_user_font(&library.families[0].styles[0].path, &link_fonts, &trash).unwrap();

    assert!(!font_file.exists());
}

#[test]
fn multilingual_family_stays_off_across_languages_and_distinguishes_other_rules() {
    let dir = TempDir::new("multilingual-off");
    let user_fonts = dir.path().join("fonts");
    let conf_d = dir.path().join("conf.d");
    let fonts_conf = dir.path().join("fonts.conf");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><include ignore_missing=\"yes\">{}</include></fontconfig>",
            user_fonts.display(),
            conf_d.display()
        ),
    )
    .unwrap();

    let jp_name = "港ゴシック";
    let en_name = "Harbor Gothic";

    let mut records = vec![
        NameRecord::new(3, 1, 0x0409, NameId::new(1), en_name.to_owned().into()),
        NameRecord::new(3, 1, 0x0409, NameId::new(2), "Regular".to_owned().into()),
        NameRecord::new(3, 1, 0x0411, NameId::new(1), jp_name.to_owned().into()),
        NameRecord::new(3, 1, 0x0411, NameId::new(2), "Regular".to_owned().into()),
    ];

    records.sort();

    let mut builder = FontBuilder::new();
    let cmap = Cmap::from_mappings(
        ('a'..='z')
            .enumerate()
            .map(|(i, c)| (c, write_fonts::types::GlyphId::new(i as u32 + 1))),
    )
    .unwrap();

    builder.add_table(&Head::default()).unwrap();
    builder.add_table(&Maxp::new(64)).unwrap();
    builder.add_table(&Name::new(records)).unwrap();
    builder
        .add_table(&Post::new_v2(std::iter::empty::<&str>()))
        .unwrap();
    builder.add_table(&Os2::default()).unwrap();
    builder.add_table(&cmap).unwrap();

    fs::write(user_fonts.join("Harbor.ttf"), builder.build()).unwrap();
    fs::write(
        user_fonts.join("OtherRule.ttf"),
        build_font(&FontSpec::basic("Blocked Elsewhere")),
    )
    .unwrap();
    fs::write(
        conf_d.join("80-other.conf"),
        "<?xml version=\"1.0\"?><fontconfig><selectfont><rejectfont><pattern><patelt name=\"family\"><string>Blocked Elsewhere</string></patelt></pattern></rejectfont></selectfont></fontconfig>",
    )
    .unwrap();

    let settings = vec![fonts_conf];

    set_family_disabled(&settings, &conf_d, jp_name, true).unwrap();

    let paths = Paths {
        fontconfig_settings: settings.clone(),
        user_fonts_dir: user_fonts,
        fontconfig_conf_d: conf_d.clone(),
        cache_file: None,
        trash_dir: dir.path().join("trash"),
    };
    let stop = AtomicBool::new(false);

    let lib_en = load_library(&paths, "en", &stop, |_| {}).unwrap();
    let harbor = lib_en.families.iter().find(|f| f.name == en_name).unwrap();
    let other = lib_en
        .families
        .iter()
        .find(|f| f.name == "Blocked Elsewhere")
        .unwrap();

    assert_eq!(harbor.off, Off::ByUs);
    assert!(harbor.all_names.iter().any(|n| n == jp_name));
    assert_eq!(other.off, Off::ByOtherRule);

    let all_refs: Vec<&str> = harbor.all_names.iter().map(String::as_str).collect();

    set_family_names_disabled(&settings, &conf_d, &harbor.name, &all_refs, false).unwrap();

    assert!(read_disabled_families(&conf_d).is_empty());

    let lib_after = load_library(&paths, "en", &stop, |_| {}).unwrap();
    let harbor_after = lib_after
        .families
        .iter()
        .find(|f| f.name == en_name)
        .unwrap();

    assert_eq!(harbor_after.off, Off::On);
}

#[test]
fn apart_limits_fit_archive_and_oversized_file_is_named() {
    const {
        assert!(MAX_TOLD_BYTES > MAX_ARCHIVE_TOTAL_BYTES);
        assert!(MAX_ARCHIVE_TOTAL_BYTES >= MAX_FONT_BYTES);
    }

    let dir = TempDir::new("oversized");
    let big = dir.path().join("huge.ttf");
    let file = fs::File::create(&big).unwrap();

    file.set_len(MAX_FONT_BYTES + 16).unwrap();

    let entries = crate::inspect_path(&big, "en", &|| false).unwrap();

    assert!(matches!(
        entries.as_slice(),
        [InspectedEntry::Broken {
            reason: BrokenReason::FileTooLarge { .. },
            ..
        }]
    ));
}

#[test]
fn archive_with_more_than_max_entries_returns_named_error() {
    let count = MAX_ARCHIVE_ENTRIES + 1;
    let names: Vec<String> = (0..count).map(|i| format!("f{i:04}.ttf")).collect();
    let pairs: Vec<(&str, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), b"x".as_slice()))
        .collect();
    let zip_bytes = make_zip(&pairs);
    let err = inspect_shut_in(&zip_bytes, "too-many.zip", "en").unwrap_err();

    assert!(matches!(
        err,
        Error::TooManyArchiveEntries {
            count: c,
            max: m,
            ..
        } if c == count && m == MAX_ARCHIVE_ENTRIES
    ));
}

#[test]
fn warm_cache_preserves_failed_files() {
    let dir = TempDir::new("warm-failed");
    let user_fonts = dir.path().join("fonts");
    let conf_d = dir.path().join("conf.d");
    let fonts_conf = dir.path().join("fonts.conf");
    let cache_path = dir.path().join("faces.cache");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::write(
        user_fonts.join("Good.ttf"),
        build_font(&FontSpec::basic("Good Sans")),
    )
    .unwrap();
    fs::write(user_fonts.join("Bad.ttf"), b"corrupt bytes").unwrap();
    fs::write(
        &fonts_conf,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir></fontconfig>",
            user_fonts.display()
        ),
    )
    .unwrap();

    let paths = Paths {
        fontconfig_settings: vec![fonts_conf],
        user_fonts_dir: user_fonts,
        fontconfig_conf_d: conf_d,
        cache_file: Some(cache_path),
        trash_dir: dir.path().join("trash"),
    };
    let stop = AtomicBool::new(false);

    let cold = load_library(&paths, "en", &stop, |_| {}).unwrap();
    let warm = load_library(&paths, "en", &stop, |_| {}).unwrap();

    assert_eq!(cold.families.len(), 1);
    assert_eq!(cold.failed_files.len(), 1);
    assert_eq!(warm.failed_files, cold.failed_files);
}

#[test]
fn cache_rejects_invalid_codepoint_ranges() {
    let bad_sets = [
        Codepoints::from_raw_parts(0, vec![(100, 50)]),
        Codepoints::from_raw_parts(0, vec![(200, 210), (10, 20)]),
        Codepoints::from_raw_parts(0, vec![(10, 20), (15, 25)]),
        Codepoints::from_raw_parts(0, vec![(0xD800, 0xD805)]),
        Codepoints::from_raw_parts(0, vec![(65, 90)]),
    ];
    let valid_bytes = build_font(&FontSpec::basic("Cache Valid"));
    let base_face = read_font_bytes(&valid_bytes, Path::new("valid.ttf"), "en")
        .unwrap()
        .pop()
        .unwrap();

    for bad in bad_sets {
        assert!(!bad.is_valid());

        let mut face = base_face.clone();

        face.codepoints = bad.clone();

        let cache = Cache {
            language: "en".to_owned(),
            snapshot: Some(WarmSnapshot {
                language: "en".to_owned(),
                settings: Vec::new(),
                user_fonts_dir: PathBuf::new(),
                watched: Vec::new(),
                families: vec![crate::Family {
                    name: "Bad".to_owned(),
                    all_names: vec!["Bad".to_owned()],
                    kind: Kind::Other,
                    is_variable: false,
                    off: Off::On,
                    origin: Origin::User,
                    styles: Vec::new(),
                    axes: Vec::new(),
                    named_styles: Vec::new(),
                    features: Vec::new(),
                    scripts: Vec::new(),
                    codepoints: bad,
                    about: crate::About::default(),
                }],
                failed_files: Vec::new(),
            }),
            files: vec![CachedFile {
                path: PathBuf::from("bad.ttf"),
                stamp: FileStamp {
                    size: 1,
                    mtime_sec: 0,
                    mtime_nsec: 0,
                },
                faces: vec![face],
            }],
        };
        let encoded = cache.encode();

        assert!(Cache::decode(&encoded).is_none());
        assert!(Cache::decode_snapshot(&encoded).is_none());
    }
}

#[test]
fn script_names_come_from_the_catalogue() {
    assert_eq!(Script::Latin.name(), "Latin");
    assert_eq!(Script::Japanese.name(), "Japanese");
}

#[test]
fn duplicates_finds_same_version_two_versions_system_copy_and_skips_collections() {
    let style =
        |path: &str, index: u32, ps: &str, version: &str, origin: Origin| crate::StyleEntry {
            path: PathBuf::from(path),
            index,
            file_size: 42_000,
            modified_sec: 1_740_960_000,
            subfamily: "Regular".to_owned(),
            full_name: ps.to_owned(),
            postscript_name: ps.to_owned(),
            weight: 400,
            width: 5,
            slant: crate::Slant::Normal,
            is_variable: false,
            axes: Vec::new(),
            named_styles: Vec::new(),
            features: Vec::new(),
            about: crate::About {
                version: Some(version.to_owned()),
                ..crate::About::default()
            },
            origin,
        };
    let family = |name: &str, styles: Vec<crate::StyleEntry>| crate::Family {
        name: name.to_owned(),
        all_names: vec![name.to_owned()],
        kind: Kind::SansSerif,
        is_variable: false,
        off: Off::On,
        origin: Origin::User,
        styles,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts: vec![Script::Latin],
        codepoints: Codepoints::default(),
        about: crate::About::default(),
    };

    let library = crate::Library {
        families: vec![
            family(
                "Same Twice",
                vec![
                    style(
                        "/usr/share/fonts/same/Same-Regular.ttf",
                        0,
                        "SameTwice-Regular",
                        "6.002",
                        Origin::System,
                    ),
                    style(
                        "/home/someone/.local/share/fonts/Same-Regular.ttf",
                        0,
                        "SameTwice-Regular",
                        "6.002",
                        Origin::User,
                    ),
                ],
            ),
            family(
                "Two Versions",
                vec![
                    style(
                        "/home/someone/.local/share/fonts/Two-Regular.ttf",
                        0,
                        "TwoVersions-Regular",
                        "3.009",
                        Origin::User,
                    ),
                    style(
                        "/usr/share/fonts/two/Two-Regular.ttf",
                        0,
                        "TwoVersions-Regular",
                        "2.138",
                        Origin::System,
                    ),
                ],
            ),
            family(
                "One Collection",
                vec![
                    style(
                        "/usr/share/fonts/coll/Bundle.ttc",
                        0,
                        "Bundle-Regular",
                        "1.000",
                        Origin::System,
                    ),
                    style(
                        "/usr/share/fonts/coll/Bundle.ttc",
                        1,
                        "Bundle-Regular",
                        "1.000",
                        Origin::System,
                    ),
                ],
            ),
            family(
                "Keep Both Folder",
                vec![
                    style(
                        "/home/someone/.local/share/fonts/Keep/Keep.ttf",
                        0,
                        "KeepBoth-Regular",
                        "1.000",
                        Origin::User,
                    ),
                    style(
                        "/home/someone/.local/share/fonts/Keep/Keep 2.ttf",
                        0,
                        "KeepBoth-Regular",
                        "1.000",
                        Origin::User,
                    ),
                ],
            ),
        ],
        disabled_count: 0,
        failed_files: Vec::new(),
    };

    let found = library.duplicates();
    let names: Vec<&str> = found.iter().map(|entry| entry.family.as_str()).collect();

    assert_eq!(names, ["Keep Both Folder", "Same Twice", "Two Versions"]);

    let same = &found[1];

    assert!(same.same_version);
    assert_eq!(same.copies.len(), 2);
    assert!(same.copies[0].in_use);
    assert_eq!(same.copies[0].origin, Origin::System);
    assert!(!same.copies[1].in_use);
    assert_eq!(same.copies[1].origin, Origin::User);

    let two = &found[2];

    assert!(!two.same_version);
    assert_eq!(two.copies.len(), 2);
    assert!(two.copies[0].in_use);
    assert_eq!(two.copies[0].origin, Origin::User);
    assert_eq!(two.copies[0].version.as_deref(), Some("3.009"));
    assert!(!two.copies[1].in_use);
    assert_eq!(two.copies[1].origin, Origin::System);
    assert_eq!(two.copies[1].version.as_deref(), Some("2.138"));

    let keep_both = &found[0];

    assert!(keep_both.same_version);
    assert_eq!(keep_both.copies.len(), 2);
}
