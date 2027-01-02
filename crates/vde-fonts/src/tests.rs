use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_faces::{
    About, Axis, BrokenReason, Candidate, CandidateStatus, Codepoints, ConflictChoice, Face,
    Family, Feature, InstallOutcome, InstallPlan, Kind, KnownLicence, Library, NamedStyle, Off,
    Origin, Paths, Script, Slant, StyleEntry, install_for_user,
};
use vde_toolkit::{
    Offscreen, OwnAsked, Wish,
    config::Settings,
    widgets::{Measure, Shape},
};
use vde_work::{FontClash, FontFileOutcome, FontFileTrouble, FontsErrand, FontsTrouble};

use crate::{
    app::{FontsApp, InstallReport, Message, WorkerEvent, sentence_case_unicode_name},
    filter::{MAX_DISPLAY_CHARS, SidePage, safe_http_url, sanitize_text},
    install::{InstallDialog, InstallScope},
    kept::{Kept, KeptSaver, Tab},
    preview::Previews,
    worker::build_system_install_items,
};

fn test_paths(dir: &Path) -> Paths {
    let user_fonts = dir.join("fonts");
    let conf_d = dir.join("conf.d");
    let trash = dir.join("trash");
    let conf_file = dir.join("fonts.conf");

    fs::create_dir_all(&user_fonts).unwrap();
    fs::create_dir_all(&conf_d).unwrap();
    fs::create_dir_all(&trash).unwrap();
    fs::write(
        &conf_file,
        format!(
            "<?xml version=\"1.0\"?><fontconfig><dir>{}</dir><include>{}</include></fontconfig>",
            user_fonts.display(),
            conf_d.display()
        ),
    )
    .unwrap();

    Paths {
        fontconfig_settings: vec![conf_file],
        user_fonts_dir: user_fonts,
        fontconfig_conf_d: conf_d,
        cache_file: None,
        trash_dir: trash,
    }
}

fn latin_codepoints() -> Codepoints {
    let mut codepoints: Vec<u32> = (0x20..=0x7E).collect();

    codepoints.extend(0x00C0..=0x017F);
    Codepoints::from_sorted(codepoints)
}

fn cjk_codepoints() -> Codepoints {
    let mut codepoints: Vec<u32> = (0x20..=0x7E).collect();

    for ch in "夜明けに船が出る".chars() {
        codepoints.push(ch as u32);
    }

    Codepoints::from_sorted(codepoints)
}

fn make_family(name: &str, kind: Kind, origin: Origin, path: PathBuf) -> Family {
    let style = StyleEntry {
        path,
        index: 0,
        file_size: 120_000,
        modified_sec: 1_762_905_600,
        subfamily: "Regular".to_owned(),
        full_name: format!("{name} Regular"),
        postscript_name: format!("{}-Regular", name.replace(' ', "")),
        weight: 400,
        width: 5,
        slant: Slant::Normal,
        is_variable: false,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: vec![Feature {
            tag: *b"liga",
            name: "Ligatures".to_owned(),
        }],
        about: About {
            designer: Some("Jane Maker".to_owned()),
            designer_url: Some("https://example.org/maker".to_owned()),
            version: Some("2.000".to_owned()),
            licence_text: Some("SIL Open Font License 1.1 full text.".to_owned()),
            known_licence: Some(KnownLicence::SilOfl11),
            ..About::default()
        },
        origin,
    };

    Family {
        name: name.to_owned(),
        all_names: vec![name.to_owned()],
        kind,
        is_variable: false,
        off: Off::On,
        origin,
        styles: vec![style.clone()],
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: style.features,
        scripts: vec![Script::Latin],
        codepoints: latin_codepoints(),
        about: style.about,
    }
}

fn make_variable_family(name: &str) -> Family {
    let mut family = make_family(
        name,
        Kind::SansSerif,
        Origin::User,
        PathBuf::from("/tmp/v.ttf"),
    );

    family.is_variable = true;
    family.axes = vec![
        Axis {
            tag: *b"wght",
            name: "Weight".to_owned(),
            min: 100.0,
            default: 400.0,
            max: 900.0,
            is_hidden: false,
        },
        Axis {
            tag: *b"wdth",
            name: "Width".to_owned(),
            min: 75.0,
            default: 100.0,
            max: 150.0,
            is_hidden: false,
        },
        Axis {
            tag: *b"GRAD",
            name: "Grade".to_owned(),
            min: -200.0,
            default: 0.0,
            max: 150.0,
            is_hidden: true,
        },
    ];
    family.named_styles = vec![
        NamedStyle {
            name: "Light".to_owned(),
            coordinates: vec![(*b"wght", 300.0), (*b"wdth", 100.0)],
        },
        NamedStyle {
            name: "Bold".to_owned(),
            coordinates: vec![(*b"wght", 700.0), (*b"wdth", 100.0)],
        },
    ];
    family.features = vec![
        Feature {
            tag: *b"liga",
            name: "Ligatures".to_owned(),
        },
        Feature {
            tag: *b"pnum",
            name: "Proportional numbers".to_owned(),
        },
    ];
    family
}

fn offscreen_with(app: FontsApp) -> Offscreen<FontsApp> {
    offscreen_with_settings(app, Settings::default())
}

fn offscreen_with_settings(app: FontsApp, settings: Settings) -> Offscreen<FontsApp> {
    let mut window = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 16.0));

    window.is_sized(1060, 760);
    window
}

#[test]
fn filters_kinds_scripts_features_search_and_missing_letters() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-filter-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    let serif = make_family(
        "EB Garamond",
        Kind::Serif,
        Origin::System,
        PathBuf::from("/usr/share/fonts/eb.ttf"),
    );
    let variable = make_variable_family("Roboto Flex");
    let mut cjk = make_family(
        "Noto Sans CJK JP",
        Kind::SansSerif,
        Origin::System,
        PathBuf::from("/usr/share/fonts/noto.otf"),
    );

    cjk.scripts = vec![Script::Japanese, Script::Latin];
    cjk.codepoints = cjk_codepoints();

    app.set_families(vec![serif, cjk, variable]);

    let mut window = offscreen_with(app);

    assert_eq!(window.app().filtered.matching.len(), 3);
    assert_eq!(window.app().filtered.missing.len(), 0);

    window.says(Message::SelectPage(SidePage::Kind(Kind::Serif)));

    assert_eq!(window.app().filtered.matching.len(), 1);
    assert_eq!(
        window.app().families[window.app().filtered.matching[0]].name,
        "EB Garamond"
    );

    window.says(Message::ShowAllKinds);

    assert_eq!(window.app().filtered.matching.len(), 3);

    window.says(Message::SelectPage(SidePage::InstalledByYou));

    assert_eq!(window.app().filtered.matching.len(), 1);
    assert_eq!(
        window.app().families[window.app().filtered.matching[0]].name,
        "Roboto Flex"
    );

    window.says(Message::SelectPage(SidePage::All));
    window.says(Message::SetScript(Some(Script::Japanese)));

    assert_eq!(window.app().filtered.matching.len(), 1);
    assert_eq!(
        window.app().families[window.app().filtered.matching[0]].name,
        "Noto Sans CJK JP"
    );

    window.says(Message::ClearFilters);
    window.says(Message::ToggleVariableOnly);

    assert_eq!(window.app().filtered.matching.len(), 1);
    assert_eq!(
        window.app().families[window.app().filtered.matching[0]].name,
        "Roboto Flex"
    );

    window.says(Message::ClearFilters);
    window.says(Message::ToggleVariableOnly);

    assert_eq!(window.app().filtered.matching.len(), 1);

    window.says(Message::ClearFilters);
    window.says(Message::SearchedFonts("garamond".to_owned()));

    assert_eq!(window.app().filtered.matching.len(), 1);

    window.says(Message::ClearFilters);
    window.says(Message::TypedSample("夜明けに船が出る".to_owned()));

    assert_eq!(window.app().filtered.matching.len(), 1);
    assert_eq!(window.app().filtered.missing.len(), 2);
    assert_eq!(
        window.app().families[window.app().filtered.matching[0]].name,
        "Noto Sans CJK JP"
    );

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_tabs_pin_unpin_letters_search_navigation_and_copy() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-nav-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.set_families(vec![
        make_family(
            "EB Garamond",
            Kind::Serif,
            Origin::System,
            PathBuf::from("/usr/share/fonts/eb.ttf"),
        ),
        make_variable_family("Roboto Flex"),
    ]);

    let mut window = offscreen_with(app);

    window.says(Message::Pin("EB Garamond".to_owned()));

    assert_eq!(window.app().kept.pinned.as_deref(), Some("EB Garamond"));

    window.says(Message::Unpin);

    assert_eq!(window.app().kept.pinned, None);

    window.says(Message::ToggleOpen("Roboto Flex".to_owned()));

    assert_eq!(window.app().kept.opened.as_deref(), Some("Roboto Flex"));
    assert_eq!(window.app().kept.tab, Tab::Styles);

    window.says(Message::SelectTab(Tab::Letters));

    assert_eq!(window.app().kept.tab, Tab::Letters);
    assert!(!window.app().letters.is_empty());
    assert!(
        !window.app().letters[0].ch.is_whitespace(),
        "first letter cell must not be an empty space"
    );
    assert_eq!(
        sentence_case_unicode_name("LATIN SMALL LETTER G WITH BREVE"),
        "Latin small letter g with breve"
    );
    assert_eq!(
        sentence_case_unicode_name("LATIN CAPITAL LETTER A WITH ACUTE"),
        "Latin capital letter A with acute"
    );

    window.says(Message::SearchLetters("011F".to_owned()));

    assert_eq!(window.app().letters.len(), 1);
    assert_eq!(window.app().letters[0].ch, 'ğ');

    window.says(Message::SearchLetters("breve".to_owned()));

    assert!(window.app().letters.iter().any(|letter| letter.ch == 'ğ'));

    window.says(Message::SearchLetters(String::new()));
    window.types(&KeyEvent::pressed(Key::Right, Modifiers::NONE));

    assert_eq!(window.app().selected_letter, 1);

    window.types(&KeyEvent::pressed(Key::Down, Modifiers::NONE));

    assert_eq!(
        window.app().selected_letter,
        1 + window.app().letter_columns.get()
    );

    window.types(&KeyEvent::pressed(Key::Home, Modifiers::NONE));

    assert_eq!(window.app().selected_letter, 0);

    window.says(Message::SearchLetters("011F".to_owned()));

    let _ = window.wishes();

    window.says(Message::ClickLetter(0));

    assert!(window.wishes().contains(&Wish::Copy("ğ".to_owned())));

    window.says(Message::CopyLetterCodeAt(0));

    assert!(window.wishes().contains(&Wish::Copy("U+011F".to_owned())));

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    assert_eq!(window.app().kept.opened, None);

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn axes_and_features_reach_the_drawing() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-axes-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    Rc::make_mut(&mut app.installed_families).insert("Roboto Flex".to_owned());
    app.set_families(vec![make_variable_family("Roboto Flex")]);

    let mut window = offscreen_with(app);

    window.says(Message::ToggleOpen("Roboto Flex".to_owned()));
    window.says(Message::SetAxis(*b"wght", 620.0));
    window.says(Message::SetAxis(*b"wdth", 128.0));
    window.says(Message::ToggleFeature(*b"pnum"));
    window.says(Message::ToggleMoreAxes);

    let _ = window.shapes();

    window.waits(Duration::from_secs(1));

    assert!(window.app().show_all_axes);
    assert!(window.app().axes_are_modified());

    let shapes = window.shapes();
    let sample = shapes.iter().find_map(|shape| match shape {
        Shape::Sample(sample) if !sample.axes.is_empty() => Some(sample),
        _ => None,
    });
    let sample = sample.expect("opened font should draw a Sample shape with axes");

    assert!(
        sample
            .axes
            .iter()
            .any(|(tag, value)| *tag == *b"wght" && (*value - 620.0).abs() < 0.1)
    );
    assert!(
        sample
            .axes
            .iter()
            .any(|(tag, value)| *tag == *b"wdth" && (*value - 128.0).abs() < 0.1)
    );
    assert!(
        sample
            .features
            .iter()
            .any(|(tag, value)| *tag == *b"pnum" && *value == 1)
    );

    window.says(Message::ApplyNamedStyle(1));

    assert_eq!(window.app().axis_values.get(b"wght"), Some(&700.0));

    window.says(Message::ResetAxes);

    assert!(!window.app().axes_are_modified());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn two_thousand_large_families_shape_only_seen_and_share_rc_without_cloning() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-2000-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));
    let big_codepoints = Codepoints::from_sorted(0x0021_u32..0x0BE0_u32);

    let families: Vec<Family> = (0..2000_usize)
        .map(|index| {
            let mut family = make_family(
                &format!("Synthetic Font {index:04}"),
                Kind::SansSerif,
                Origin::System,
                PathBuf::from(format!("/nonexistent/f{index}.ttf")),
            );

            family.codepoints = big_codepoints.clone();
            family
        })
        .collect();

    app.set_families(families);

    let before_ptr = Rc::as_ptr(&app.families);
    let start = Instant::now();
    let window = offscreen_with(app);
    let elapsed = start.elapsed();
    let shaped = window.app().shaped_count.get();

    assert_eq!(Rc::as_ptr(&window.app().families), before_ptr);
    assert!(shaped > 0, "visible lines should be shaped");
    assert!(
        shaped < 30,
        "only visible lines out of 2000 should be shaped, got {shaped}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "drawing 2000 large families should stay fast, took {elapsed:?}"
    );

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn undrawable_font_shows_unavailable_message_without_drawing_sample() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-nodraw-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.set_families(vec![make_family(
        "Ghost Font",
        Kind::Serif,
        Origin::System,
        PathBuf::from("/nonexistent/ghost.ttf"),
    )]);

    let window = offscreen_with(app);
    let has_sample = window
        .shapes()
        .iter()
        .any(|shape| matches!(shape, Shape::Sample(_)));

    assert!(
        !has_sample,
        "undrawable font must not draw a Sample with fallback letters"
    );

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn batches_and_reloads_keep_opened_axes_features_and_letter_search() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-keepopen-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));
    let variable = make_variable_family("Roboto Flex");

    app.set_families(vec![variable.clone()]);

    let mut window = offscreen_with(app);

    window.says(Message::ToggleOpen("Roboto Flex".to_owned()));
    window.says(Message::SetAxis(*b"wght", 640.0));
    window.says(Message::ToggleFeature(*b"pnum"));
    window.says(Message::SearchLetters("breve".to_owned()));

    let extra = make_family(
        "Caladea",
        Kind::Serif,
        Origin::System,
        PathBuf::from("/usr/share/fonts/caladea.ttf"),
    );

    window.says(Message::Worker(WorkerEvent::Batch(vec![extra.clone()])));
    window.says(Message::Worker(WorkerEvent::Loaded(Box::new(Library {
        families: vec![extra, variable],
        disabled_count: 0,
        failed_files: Vec::new(),
    }))));

    assert_eq!(window.app().axis_values.get(b"wght"), Some(&640.0));
    assert_eq!(window.app().active_features.get(b"pnum"), Some(&true));
    assert_eq!(window.app().letter_query, "breve");

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_and_install_failures_are_reported_and_not_swallowed() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-err-{}", std::process::id()));
    let paths = test_paths(&dir);

    let app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));
    let mut window = offscreen_with(app);

    window.says(Message::Worker(WorkerEvent::LoadFailed(
        "The file could not be read.".to_owned(),
    )));

    assert!(!window.app().is_loading);

    window.says(Message::Worker(WorkerEvent::Installed(InstallReport {
        installed: 0,
        failed: vec![(
            "Broken.ttf".to_owned(),
            "The font folder could not be written to.".to_owned(),
        )],
    })));

    assert!(window.app().install_dialog.is_none());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_replace_keep_both_tick_and_broken() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-inst-{}", std::process::id()));
    let paths = test_paths(&dir);
    let existing_dir = paths.user_fonts_dir.join("Lamplight Serif");

    fs::create_dir_all(&existing_dir).unwrap();

    let existing_path = existing_dir.join("Lamplight.ttf");

    fs::write(&existing_path, b"old-bytes-v1").unwrap();

    let face_for = |family: &str, version: &str| Face {
        index: 0,
        family: family.to_owned(),
        all_family_names: vec![family.to_owned()],
        subfamily: "Regular".to_owned(),
        full_name: family.to_owned(),
        postscript_name: format!("{}-Regular", family.replace(' ', "")),
        kind: Kind::Serif,
        weight: 400,
        width: 5,
        slant: Slant::Normal,
        is_variable: false,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts: vec![Script::Latin],
        codepoints: latin_codepoints(),
        about: About {
            version: Some(version.to_owned()),
            ..About::default()
        },
    };

    let plan = InstallPlan {
        source_name: "harbor-type.zip".to_owned(),
        candidates: vec![
            Candidate {
                file_name: "Pierhead.ttf".to_owned(),
                bytes: b"new-font-bytes".to_vec(),
                status: CandidateStatus::New {
                    faces: vec![face_for("Pierhead Sans", "1.0")],
                },
            },
            Candidate {
                file_name: "Lamplight.ttf".to_owned(),
                bytes: b"new-bytes-v2".to_vec(),
                status: CandidateStatus::AlreadyInstalledOtherVersion {
                    faces: vec![face_for("Lamplight Serif", "2.4")],
                    installed_version: "2.1".to_owned(),
                    incoming_version: "2.4".to_owned(),
                    existing_path: existing_path.clone(),
                },
            },
            Candidate {
                file_name: "Tidemark.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::Broken {
                    reason: BrokenReason::NotAFont,
                },
            },
        ],
    };

    let mut dialog = InstallDialog::from_plan(plan.clone());

    assert_eq!(dialog.install_count(), 2);

    dialog.toggle_candidate(0);

    assert_eq!(dialog.install_count(), 1);
    assert_eq!(dialog.filtered_for_install().0.candidates.len(), 2);

    dialog.toggle_candidate(0);
    dialog.set_choice(1, ConflictChoice::KeepBoth);

    assert_eq!(dialog.install_count(), 2);

    let keep_outcomes = install_for_user(
        &plan,
        &dialog.choices,
        &paths.user_fonts_dir,
        &paths.trash_dir,
    );

    assert!(matches!(keep_outcomes[0], InstallOutcome::Installed { .. }));
    assert!(matches!(keep_outcomes[1], InstallOutcome::Installed { .. }));
    assert!(matches!(keep_outcomes[2], InstallOutcome::Skipped { .. }));
    assert!(
        existing_path.exists(),
        "KeepBoth must preserve original file"
    );
    assert!(
        existing_dir.join("Lamplight 2.ttf").exists(),
        "KeepBoth must install copy beside original"
    );

    let replace_outcomes = install_for_user(
        &plan,
        &[
            ConflictChoice::Skip,
            ConflictChoice::Replace,
            ConflictChoice::Skip,
        ],
        &paths.user_fonts_dir,
        &paths.trash_dir,
    );

    assert!(matches!(
        replace_outcomes[1],
        InstallOutcome::Installed {
            replaced: Some(_),
            ..
        }
    ));
    assert_eq!(fs::read(&existing_path).unwrap(), b"new-bytes-v2");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn turning_off_on_collection_trash_undo_and_vde_font_protection() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-off-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let user_collection = paths.user_fonts_dir.join("Harbor/Harbor.ttc");
    let protected_user = paths.user_fonts_dir.join("Inter/Inter.ttf");

    fs::create_dir_all(user_collection.parent().unwrap()).unwrap();
    fs::create_dir_all(protected_user.parent().unwrap()).unwrap();
    fs::write(&user_collection, b"collection-bytes").unwrap();
    fs::write(&protected_user, b"protected-bytes").unwrap();

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.set_families(vec![
        make_family(
            "Harbor Sans",
            Kind::SansSerif,
            Origin::User,
            user_collection.clone(),
        ),
        make_family(
            "Harbor Serif",
            Kind::Serif,
            Origin::User,
            user_collection.clone(),
        ),
        make_family(
            "Inter",
            Kind::SansSerif,
            Origin::User,
            protected_user.clone(),
        ),
    ]);

    let mut settings = Settings::default();

    settings.text.font = Some("Inter".to_owned());

    let mut window = offscreen_with_settings(app, settings);

    let shared = window
        .app()
        .shared_collection_families(window.app().family_by_name("Harbor Sans").unwrap());

    assert_eq!(shared, vec!["Harbor Serif".to_owned()]);

    window.says(Message::ToggleAvailable("Inter".to_owned()));

    assert!(!window.app().family_by_name("Inter").unwrap().is_disabled());

    window.says(Message::AskRemove("Inter".to_owned()));
    window.says(Message::ConfirmRemove("Inter".to_owned()));
    std::thread::sleep(Duration::from_millis(80));
    window.hears_what_is_posted();

    assert!(
        protected_user.exists(),
        "protected VDE font must not be removed"
    );

    window.says(Message::ToggleAvailable("Harbor Sans".to_owned()));
    wait_for_worker(&mut window, |app| {
        app.family_by_name("Harbor Sans")
            .is_some_and(Family::is_disabled)
    });

    assert_eq!(window.app().disabled_count, 1);

    window.says(Message::AskRemove("Harbor Sans".to_owned()));
    std::thread::sleep(Duration::from_millis(80));
    window.hears_what_is_posted();

    assert!(
        user_collection.exists(),
        "a file shared with another font goes only after a question"
    );

    window.says(Message::ConfirmRemove("Harbor Sans".to_owned()));
    wait_for_worker(&mut window, |app| {
        app.family_by_name("Harbor Sans").is_none()
    });

    assert!(
        !user_collection.exists(),
        "what was confirmed goes to the trash"
    );
    assert!(window.app().family_by_name("Harbor Serif").is_none());
    assert!(window.app().undo_trash.is_some());

    window.says(Message::UndoTrash);
    wait_for_worker(&mut window, |app| {
        app.family_by_name("Harbor Sans").is_some()
    });

    assert!(
        user_collection.exists(),
        "undo should restore trashed collection file"
    );
    assert!(window.app().family_by_name("Harbor Serif").is_some());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn kept_state_round_trip_debounced_saver_and_unreadable_fallback() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-kept-{}", std::process::id()));
    let state_file = dir.join("fonts");

    let kept = Kept {
        sample: "Hello 05:48".to_owned(),
        size: 48,
        opened: Some("Roboto Flex".to_owned()),
        tab: Tab::Letters,
        pinned: Some("EB Garamond".to_owned()),
    };

    {
        let saver = KeptSaver::start_with_debounce(state_file.clone(), Duration::from_millis(40));

        for step in 12_u32..48 {
            saver.schedule(Kept {
                size: step,
                ..kept.clone()
            });
        }

        saver.schedule(kept.clone());
    }

    assert_eq!(Kept::load_from(&state_file), kept);
    assert_eq!(Tab::from_key("try"), Some(Tab::Styles));
    assert_eq!(Tab::from_key("about"), Some(Tab::Details));

    fs::write(&state_file, "corrupt garbage\nwithout header").unwrap();

    assert_eq!(Kept::load_from(&state_file), Kept::default());
    assert_eq!(Kept::load_from(&dir.join("missing")), Kept::default());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hostile_metadata_is_sanitized_and_links_validated() {
    let long_hostile = format!("\u{202e}\x00\x1b[31m{}\u{200f}", "A".repeat(250));
    let cleaned = sanitize_text(&long_hostile, MAX_DISPLAY_CHARS);

    assert!(!cleaned.contains('\x00'));
    assert!(!cleaned.contains('\x1b'));
    assert!(!cleaned.contains('\u{202e}'));
    assert!(!cleaned.contains('\u{200f}'));
    assert!(cleaned.ends_with('…'));
    assert!(cleaned.chars().count() <= MAX_DISPLAY_CHARS + 1);

    assert_eq!(
        safe_http_url("https://example.org/font"),
        Some("https://example.org/font".to_owned())
    );
    assert_eq!(
        safe_http_url("http://example.org"),
        Some("http://example.org".to_owned())
    );
    assert_eq!(safe_http_url("javascript:alert(1)"), None);
    assert_eq!(safe_http_url("file:///etc/passwd"), None);
    assert_eq!(safe_http_url("https://evil.org/\u{202e}spoof"), None);
}

#[test]
fn language_follows_session_and_pressable_controls_have_names() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-a11y-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    assert_eq!(app.language, vde_words::spoken().code());

    Rc::make_mut(&mut app.installed_families).insert("Roboto Flex".to_owned());
    app.set_families(vec![make_variable_family("Roboto Flex")]);

    let mut window = offscreen_with(app);

    window.says(Message::ToggleOpen("Roboto Flex".to_owned()));

    assert!(window.lies_where("side-ground").is_some());
    assert!(window.lies_where("opened-card-Roboto Flex").is_some());
    assert!(window.lies_where("opened-pin-Roboto Flex").is_some());
    assert!(window.lies_where("opened-collapse-Roboto Flex").is_some());

    window.says(Message::Own(OwnAsked::Open));

    assert!(window.app().own.is_in_front());
    assert!(window.lies_where("opened-card-Roboto Flex").is_none());

    window.types(&KeyEvent::pressed(Key::Escape, Modifiers::NONE));

    assert!(!window.app().own.is_in_front());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

pub fn minimal_face(family: &str, version: &str) -> Face {
    Face {
        index: 0,
        family: family.to_owned(),
        all_family_names: vec![family.to_owned()],
        subfamily: "Regular".to_owned(),
        full_name: family.to_owned(),
        postscript_name: format!("{}-Regular", family.replace(' ', "")),
        kind: Kind::SansSerif,
        weight: 400,
        width: 5,
        slant: Slant::Normal,
        is_variable: false,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts: vec![Script::Latin],
        codepoints: latin_codepoints(),
        about: About {
            version: Some(version.to_owned()),
            ..About::default()
        },
    }
}

fn fake_ttf_bytes(tag: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x00, 0x01, 0x00, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];

    bytes.extend_from_slice(tag);
    bytes
}

fn all_texts(window: &Offscreen<FontsApp>) -> Vec<String> {
    window
        .shapes()
        .into_iter()
        .filter_map(|shape| match shape {
            Shape::Text { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

fn wait_for_worker(window: &mut Offscreen<FontsApp>, until: impl Fn(&FontsApp) -> bool) {
    let start = Instant::now();

    while start.elapsed() < Duration::from_secs(3) {
        window.hears_what_is_posted();

        if until(window.app()) {
            return;
        }

        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn install_choice_defaults_to_only_me_and_switches_to_everyone() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-scope-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let system_fonts = dir.join("system-fonts");

    fs::create_dir_all(&system_fonts).unwrap();

    let canonical_system = fs::canonicalize(&system_fonts).unwrap();
    let runner_root = canonical_system.clone();
    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.system_fonts_dir = canonical_system.clone();
    app.system_fonts_runner = Arc::new(move |errand| errand.done_under(&runner_root));

    let mut window = offscreen_with(app);
    let plan = InstallPlan {
        source_name: "harbor.ttf".to_owned(),
        candidates: vec![Candidate {
            file_name: "Harbor.ttf".to_owned(),
            bytes: fake_ttf_bytes(b"everyone-font"),
            status: CandidateStatus::New {
                faces: vec![minimal_face("Harbor Sans", "1.0")],
            },
        }],
    };

    window.says(Message::Worker(WorkerEvent::Inspected {
        plan: Box::new(plan),
        previews: Previews::default(),
    }));

    assert_eq!(
        window.app().install_dialog.as_ref().unwrap().scope,
        InstallScope::OnlyMe
    );

    window.says(Message::SetInstallScope(InstallScope::Everyone));

    assert_eq!(
        window.app().install_dialog.as_ref().unwrap().scope,
        InstallScope::Everyone
    );

    window.says(Message::ConfirmInstall);
    wait_for_worker(&mut window, |app| app.install_dialog.is_none());

    let placed = canonical_system.join("Harbor Sans/Harbor.ttf");

    assert!(placed.is_file());
    assert_eq!(fs::read(&placed).unwrap(), fake_ttf_bytes(b"everyone-font"));

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refused_password_leaves_install_leaf_open_with_everything_as_it_was() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-dismissed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.system_fonts_runner = Arc::new(|_| Err(FontsTrouble::Dismissed));

    let mut window = offscreen_with(app);
    let plan = InstallPlan {
        source_name: "harbor.zip".to_owned(),
        candidates: vec![
            Candidate {
                file_name: "Pierhead.ttf".to_owned(),
                bytes: fake_ttf_bytes(b"pierhead"),
                status: CandidateStatus::New {
                    faces: vec![minimal_face("Pierhead Sans", "1.0")],
                },
            },
            Candidate {
                file_name: "Lamplight.ttf".to_owned(),
                bytes: fake_ttf_bytes(b"lamplight"),
                status: CandidateStatus::AlreadyInstalledOtherVersion {
                    faces: vec![minimal_face("Lamplight Serif", "2.4")],
                    installed_version: "2.1".to_owned(),
                    incoming_version: "2.4".to_owned(),
                    existing_path: PathBuf::from("/usr/local/share/fonts/Lamplight/Lamplight.ttf"),
                },
            },
        ],
    };

    window.says(Message::Worker(WorkerEvent::Inspected {
        plan: Box::new(plan),
        previews: Previews::default(),
    }));
    window.says(Message::SetInstallScope(InstallScope::Everyone));
    window.says(Message::SetInstallChoice(1, ConflictChoice::KeepBoth));

    let _ = window.wishes();

    window.says(Message::ConfirmInstall);
    wait_for_worker(&mut window, |app| {
        app.install_dialog
            .as_ref()
            .is_some_and(|dialog| !dialog.is_installing)
    });

    let dialog = window
        .app()
        .install_dialog
        .as_ref()
        .expect("install leaf must stay open after refused password");

    assert!(!dialog.is_installing);
    assert_eq!(dialog.scope, InstallScope::Everyone);
    assert_eq!(dialog.choices[1], ConflictChoice::KeepBoth);
    assert_eq!(dialog.plan.candidates.len(), 2);
    assert!(
        !all_texts(&window)
            .iter()
            .any(|text| text.contains("Could not install")),
        "refused password should not show an error toast"
    );

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_of_three_files_failing_reports_that_file_and_reason() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-partial-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.system_fonts_runner = Arc::new(|errand| {
        let FontsErrand::Install(items) = errand else {
            panic!("expected Install errand");
        };

        assert_eq!(items.len(), 3);

        Ok(vec![
            FontFileOutcome::Installed {
                file_name: items[0].file_name.clone(),
                placed_name: items[0].file_name.clone(),
            },
            FontFileOutcome::Failed {
                file_name: items[1].file_name.clone(),
                trouble: FontFileTrouble::AlreadyExists,
            },
            FontFileOutcome::Installed {
                file_name: items[2].file_name.clone(),
                placed_name: items[2].file_name.clone(),
            },
        ])
    });

    let mut window = offscreen_with(app);
    let plan = InstallPlan {
        source_name: "three-fonts.zip".to_owned(),
        candidates: vec![
            Candidate {
                file_name: "First.ttf".to_owned(),
                bytes: fake_ttf_bytes(b"one"),
                status: CandidateStatus::New {
                    faces: vec![minimal_face("First", "1.0")],
                },
            },
            Candidate {
                file_name: "Clashing.ttf".to_owned(),
                bytes: fake_ttf_bytes(b"two"),
                status: CandidateStatus::New {
                    faces: vec![minimal_face("Clashing", "1.0")],
                },
            },
            Candidate {
                file_name: "Third.ttf".to_owned(),
                bytes: fake_ttf_bytes(b"three"),
                status: CandidateStatus::New {
                    faces: vec![minimal_face("Third", "1.0")],
                },
            },
        ],
    };

    window.says(Message::Worker(WorkerEvent::Inspected {
        plan: Box::new(plan),
        previews: Previews::default(),
    }));
    window.says(Message::SetInstallScope(InstallScope::Everyone));

    let _ = window.wishes();

    window.says(Message::ConfirmInstall);
    wait_for_worker(&mut window, |app| app.install_dialog.is_none());

    let shown = all_texts(&window);

    assert!(
        shown.iter().any(|text| {
            text.contains("Installed 2")
                && text.contains("Clashing.ttf")
                && text.contains("already there")
        }),
        "expected per-file failure message, got {shown:?}"
    );

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn removing_everyone_font_uses_helper_while_packaged_font_is_refused() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-sysrm-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let system_fonts = dir.join("system-fonts");
    let harbor_dir = system_fonts.join("Harbor Sans");

    fs::create_dir_all(&harbor_dir).unwrap();

    let harbor_file = harbor_dir.join("Harbor.ttf");

    fs::write(&harbor_file, fake_ttf_bytes(b"harbor")).unwrap();

    let canonical_system = fs::canonicalize(&system_fonts).unwrap();
    let canonical_harbor = fs::canonicalize(&harbor_file).unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);
    let runner_root = canonical_system.clone();

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.system_fonts_dir = canonical_system.clone();
    app.system_fonts_runner = Arc::new(move |errand| {
        if attempts_ref.fetch_add(1, Ordering::Relaxed) == 0 {
            return Err(FontsTrouble::Dismissed);
        }

        errand.done_under(&runner_root)
    });
    app.set_families(vec![
        make_family(
            "Harbor Sans",
            Kind::SansSerif,
            Origin::System,
            canonical_harbor.clone(),
        ),
        make_family(
            "EB Garamond",
            Kind::Serif,
            Origin::System,
            PathBuf::from("/usr/share/fonts/EBGaramond.ttf"),
        ),
    ]);

    let mut window = offscreen_with(app);

    window.says(Message::AskRemove("EB Garamond".to_owned()));
    window.says(Message::ConfirmRemove("EB Garamond".to_owned()));
    std::thread::sleep(Duration::from_millis(60));
    window.hears_what_is_posted();

    assert_eq!(attempts.load(Ordering::Relaxed), 0);
    assert!(window.app().family_by_name("EB Garamond").is_some());

    let _ = window.wishes();

    window.says(Message::AskRemove("Harbor Sans".to_owned()));

    assert!(
        all_texts(&window)
            .iter()
            .any(|text| text.contains("Remove Harbor Sans?")),
        "everyone font should open confirmation question"
    );

    window.says(Message::ConfirmRemove("Harbor Sans".to_owned()));
    std::thread::sleep(Duration::from_millis(80));
    window.hears_what_is_posted();

    assert_eq!(attempts.load(Ordering::Relaxed), 1);
    assert!(canonical_harbor.exists());
    assert!(window.app().family_by_name("Harbor Sans").is_some());

    window.says(Message::ConfirmRemove("Harbor Sans".to_owned()));
    wait_for_worker(&mut window, |app| {
        app.family_by_name("Harbor Sans").is_none()
    });

    assert!(!canonical_harbor.exists());
    assert!(window.app().family_by_name("Harbor Sans").is_none());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn duplicates_page_lists_duplicates_and_trashes_user_copy_with_undo() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-dups-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    let paths = test_paths(&dir);
    let user_copy = paths.user_fonts_dir.join("FiraCode-Regular.ttf");

    fs::write(&user_copy, fake_ttf_bytes(b"fira-user")).unwrap();

    let mut family = make_family(
        "Fira Code",
        Kind::Monospace,
        Origin::System,
        PathBuf::from("/usr/share/fonts/fira-code/FiraCode-Regular.ttf"),
    );

    family.styles[0].postscript_name = "FiraCode-Regular".to_owned();
    family.styles[0].about.version = Some("6.002".to_owned());

    let mut second = family.styles[0].clone();

    second.path = user_copy.clone();
    second.origin = Origin::User;
    family.styles.push(second);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.set_families(vec![family]);

    let mut window = offscreen_with(app);

    assert_eq!(window.app().duplicates.len(), 1);

    window.says(Message::SelectPage(SidePage::Duplicates));

    let shown = all_texts(&window);

    assert!(shown.iter().any(|text| text == "Duplicates"));
    assert!(shown.iter().any(|text| text == "Version 6.002"));

    window.says(Message::RemoveDuplicateCopy(0, 1));
    wait_for_worker(&mut window, |app| app.duplicates.is_empty());

    assert!(!user_copy.exists());
    assert!(window.app().undo_trash.is_some());

    window.says(Message::UndoTrash);
    wait_for_worker(&mut window, |app| app.duplicates.len() == 1);

    assert!(user_copy.exists());

    drop(window);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fonts_of_one_name_in_an_archive_all_go_to_everyone_and_a_replaced_one_keeps_its_place() {
    let one_of = |bytes: &[u8], status| Candidate {
        file_name: "Clash.ttf".to_owned(),
        bytes: fake_ttf_bytes(bytes),
        status,
    };
    let faces = || vec![minimal_face("Clash", "2.0")];

    let plan = InstallPlan {
        source_name: "clash.zip".to_owned(),
        candidates: vec![
            one_of(b"one", CandidateStatus::New { faces: faces() }),
            one_of(b"two", CandidateStatus::New { faces: faces() }),
            one_of(
                b"three",
                CandidateStatus::AlreadyInstalledSameVersion {
                    faces: faces(),
                    installed_version: "2.0".to_owned(),
                    existing_path: "/usr/local/share/fonts/Clash/Older.ttf".into(),
                },
            ),
            one_of(
                b"four",
                CandidateStatus::AlreadyInstalledSameVersion {
                    faces: faces(),
                    installed_version: "2.0".to_owned(),
                    existing_path: "/home/someone/.local/share/fonts/Clash.ttf".into(),
                },
            ),
        ],
    };

    let (items, failed) = build_system_install_items(&plan, &[ConflictChoice::Replace; 4]);
    let told: Vec<(&str, FontClash)> = items
        .iter()
        .map(|item| (item.file_name.as_str(), item.clash))
        .collect();

    assert!(failed.is_empty());
    assert_eq!(
        told,
        [
            ("Clash.ttf", FontClash::KeepBoth),
            ("Clash.ttf", FontClash::KeepBoth),
            ("Older.ttf", FontClash::Replace),
            ("Clash.ttf", FontClash::KeepBoth),
        ]
    );
}

#[test]
fn a_family_shows_itself_in_its_plainest_style_and_not_in_the_first_by_name() {
    let mut family = make_family("Quay", Kind::SansSerif, Origin::System, PathBuf::new());

    let usual = family.styles[0].clone();

    let styled = |name: &str, weight, width, slant| StyleEntry {
        subfamily: name.to_owned(),
        weight,
        width,
        slant,
        ..usual.clone()
    };

    family.styles = vec![
        styled("Extra Light", 200, 5, Slant::Normal),
        styled("Condensed", 400, 3, Slant::Normal),
        styled("Oblique", 400, 5, Slant::Oblique),
        styled("Book", 400, 5, Slant::Normal),
        styled("Bold", 700, 5, Slant::Normal),
    ];

    let plainest = |family: &Family| family.plainest_style().map(|style| style.subfamily.clone());

    assert_eq!(plainest(&family).as_deref(), Some("Book"));

    family.styles.retain(|style| style.weight > 400);

    assert_eq!(plainest(&family).as_deref(), Some("Bold"));

    family.styles.clear();

    assert_eq!(plainest(&family), None);
}

#[test]
fn fonts_window_passes_the_window_check() {
    let dir = std::env::temp_dir().join(format!("vde-fonts-window-check-{}", std::process::id()));
    let paths = test_paths(&dir);

    let mut app = FontsApp::with_paths(paths, Kept::default(), Some(dir.join("state")));

    app.set_families(vec![
        make_family(
            "EB Garamond",
            Kind::Serif,
            Origin::System,
            PathBuf::from("/usr/share/fonts/eb.ttf"),
        ),
        make_variable_family("Roboto Flex"),
    ]);

    let mut window = offscreen_with(app);

    window.check().assert_clean();

    let _ = std::fs::remove_dir_all(&dir);
}
