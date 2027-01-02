use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

use vde_faces::{
    About, Axis, BrokenReason, Candidate, CandidateStatus, Codepoints, Embedding, EmbeddingLevel,
    Face, Family, Feature, InstallPlan, Kind, KnownLicence, NamedStyle, Off, Origin, Paths, Script,
    Slant, StyleEntry,
};
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::{Fonts, Renderer},
    theme::Appearance,
    wayland::{Pointed, PointerButton},
};

use crate::{
    app::{FontsApp, Message, WorkerEvent},
    filter::SidePage,
    kept::{Kept, Tab},
    preview::Previews,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/fonts");
const USUAL: (u32, u32) = (1060, 760);
const NARROW: (u32, u32) = (560, 760);

struct RealFiles {
    sans: PathBuf,
    serif: PathBuf,
    mono: PathBuf,
}

impl RealFiles {
    fn discover() -> Self {
        let mut sans = None;
        let mut serif = None;
        let mut mono = None;
        let mut any = None;

        let mut dirs = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ];

        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local/share/fonts"));
        }

        for dir in &dirs {
            collect_font_files(dir, &mut sans, &mut serif, &mut mono, &mut any);

            if sans.is_some() && serif.is_some() && mono.is_some() {
                break;
            }
        }

        let fallback = any.unwrap_or_else(|| PathBuf::from("/usr/share/fonts/fallback.ttf"));

        Self {
            sans: sans.unwrap_or_else(|| fallback.clone()),
            serif: serif.unwrap_or_else(|| fallback.clone()),
            mono: mono.unwrap_or(fallback),
        }
    }

    fn for_kind(&self, kind: Kind) -> &Path {
        match kind {
            Kind::Monospace => &self.mono,
            Kind::Serif | Kind::Display | Kind::Handwriting => &self.serif,
            _ => &self.sans,
        }
    }
}

fn collect_font_files(
    dir: &Path,
    sans: &mut Option<PathBuf>,
    serif: &mut Option<PathBuf>,
    mono: &mut Option<PathBuf>,
    any: &mut Option<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();

        if path.is_dir() {
            collect_font_files(&path, sans, serif, mono, any);
            continue;
        }

        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };

        if !ext.eq_ignore_ascii_case("ttf") && !ext.eq_ignore_ascii_case("otf") {
            continue;
        }

        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_lowercase();

        if lower.contains("emoji") || lower.contains("symbol") || lower.contains("italic") {
            continue;
        }

        if any.is_none() {
            *any = Some(path.clone());
        }

        if mono.is_none() && (lower.contains("mono") || lower.contains("code")) {
            *mono = Some(path.clone());
        } else if serif.is_none() && (lower.contains("serif") || lower.contains("garamond")) {
            *serif = Some(path.clone());
        } else if sans.is_none() && (lower.contains("inter") || lower.contains("sans")) {
            *sans = Some(path.clone());
        }
    }
}

fn latin_codepoints() -> Codepoints {
    let mut cps: Vec<u32> = (0x20..=0x7E).collect();

    cps.extend(0x00A0..=0x017F);
    cps.extend([
        0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC, 0x2192,
    ]);
    Codepoints::from_sorted(cps)
}

fn latin_with_lambda() -> Codepoints {
    let mut cps: Vec<u32> = (0x20..=0x7E).collect();

    cps.extend(0x00A0..=0x017F);
    cps.push(0x03BB);
    Codepoints::from_sorted(cps)
}

fn fraunces_letters() -> Codepoints {
    let mut cps: Vec<u32> = ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .map(u32::from)
        .collect();

    cps.extend(0x00C0..=0x00FF);
    cps.extend([
        0x0020, 0x003A, 0x0026, 0x0040, 0x0023, 0x0025, 0x20AC, 0x00A3, 0x00A5, 0x00A7, 0x00B6,
    ]);
    cps.sort_unstable();
    cps.dedup();
    Codepoints::from_sorted(cps)
}

fn make_entry(
    name: &str,
    kind: Kind,
    styles: usize,
    is_variable: bool,
    origin: Origin,
    off: Off,
    (files, installed): (&RealFiles, &std::collections::HashSet<String>),
) -> Family {
    let path = if installed.contains(name) {
        PathBuf::from(format!("/usr/share/fonts/{name}.ttf"))
    } else {
        files.for_kind(kind).to_path_buf()
    };
    let style_entries: Vec<StyleEntry> = (0..styles.max(1))
        .map(|index| StyleEntry {
            path: path.clone(),
            index: 0,
            file_size: 180_000,
            modified_sec: 1_740_960_000,
            subfamily: if index == 0 {
                "Regular".to_owned()
            } else {
                format!("Style {index}")
            },
            full_name: name.to_owned(),
            postscript_name: format!("{}-{index}", name.replace(' ', "")),
            weight: 400,
            width: 5,
            slant: Slant::Normal,
            is_variable,
            axes: Vec::new(),
            named_styles: Vec::new(),
            features: Vec::new(),
            about: About {
                version: Some("1.000".to_owned()),
                known_licence: Some(KnownLicence::SilOfl11),
                ..About::default()
            },
            origin,
        })
        .collect();

    Family {
        name: name.to_owned(),
        all_names: vec![name.to_owned()],
        kind,
        is_variable,
        off,
        origin,
        styles: style_entries,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts: vec![Script::Latin],
        codepoints: latin_codepoints(),
        about: About {
            version: Some("1.000".to_owned()),
            known_licence: Some(KnownLicence::SilOfl11),
            ..About::default()
        },
    }
}

fn demo_families(
    files: &RealFiles,
    installed: &std::collections::HashSet<String>,
    include_features_in_list: bool,
    high_style_count: bool,
) -> Vec<Family> {
    let base: &[(&str, Kind, usize, bool, bool)] = &[
        ("Abril Fatface", Kind::Display, 1, false, true),
        ("Alegreya", Kind::Serif, 12, false, true),
        ("Amatic SC", Kind::Handwriting, 2, false, true),
        ("Archivo", Kind::SansSerif, 18, true, true),
        ("Bebas Neue", Kind::Display, 1, false, true),
        ("Bitter", Kind::Serif, 18, true, true),
        ("Caveat", Kind::Handwriting, 4, true, true),
        ("Cormorant", Kind::Serif, 10, true, true),
        ("Dancing Script", Kind::Handwriting, 4, true, true),
        ("EB Garamond", Kind::Serif, 10, true, true),
        ("Figtree", Kind::SansSerif, 14, true, true),
        ("Fira Code", Kind::Monospace, 5, true, false),
        ("Fira Sans", Kind::SansSerif, 18, false, false),
        ("Fraunces", Kind::Serif, 18, true, true),
        ("IBM Plex Mono", Kind::Monospace, 14, false, false),
        ("IBM Plex Sans", Kind::SansSerif, 14, false, false),
        ("IBM Plex Serif", Kind::Serif, 14, false, false),
        ("Inter", Kind::SansSerif, 18, true, false),
        ("JetBrains Mono", Kind::Monospace, 16, true, false),
        ("Literata", Kind::Serif, 16, true, true),
        ("Lobster", Kind::Handwriting, 1, false, true),
        ("Lora", Kind::Serif, 8, true, true),
        ("Newsreader", Kind::Serif, 14, true, true),
        ("Noto Sans", Kind::SansSerif, 72, false, false),
        ("Noto Serif", Kind::Serif, 72, false, false),
        ("Oswald", Kind::SansSerif, 6, true, true),
        ("Pacifico", Kind::Handwriting, 1, false, true),
        ("Playfair Display", Kind::Serif, 12, true, true),
        ("Recursive", Kind::Monospace, 64, true, true),
        ("Roboto", Kind::SansSerif, 12, false, false),
        ("Shadows Into Light", Kind::Handwriting, 1, false, true),
        ("Space Grotesk", Kind::SansSerif, 5, true, true),
        ("Special Elite", Kind::Display, 1, false, true),
        ("Zilla Slab", Kind::Serif, 10, true, true),
    ];

    let mut families = Vec::with_capacity(89);

    for &(name, kind, styles, is_variable, is_user) in base {
        let off = if name == "Bebas Neue" {
            Off::ByUs
        } else {
            Off::On
        };
        let origin = if is_user {
            Origin::User
        } else {
            Origin::System
        };

        let mut family = make_entry(
            name,
            kind,
            styles,
            is_variable,
            origin,
            off,
            (files, installed),
        );

        if matches!(
            name,
            "Inter" | "Noto Sans" | "Noto Serif" | "Roboto" | "JetBrains Mono"
        ) {
            family.codepoints = latin_with_lambda();
        }

        if name == "Fraunces" {
            family.codepoints = fraunces_letters();
            family.scripts = vec![Script::Latin];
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
                    tag: *b"opsz",
                    name: "Optical size".to_owned(),
                    min: 9.0,
                    default: 14.0,
                    max: 144.0,
                    is_hidden: false,
                },
                Axis {
                    tag: *b"SOFT",
                    name: "Softness".to_owned(),
                    min: 0.0,
                    default: 0.0,
                    max: 100.0,
                    is_hidden: false,
                },
                Axis {
                    tag: *b"WONK",
                    name: "Wonky".to_owned(),
                    min: 0.0,
                    default: 0.0,
                    max: 1.0,
                    is_hidden: false,
                },
            ];
            family.named_styles = [
                ("Thin", 100.0),
                ("Light", 300.0),
                ("Regular", 400.0),
                ("SemiBold", 600.0),
                ("Bold", 700.0),
                ("Black", 900.0),
            ]
            .into_iter()
            .flat_map(|(label, weight)| {
                let italic_label = if label == "Regular" {
                    "Italic".to_owned()
                } else {
                    format!("{label} Italic")
                };

                [
                    NamedStyle {
                        name: label.to_owned(),
                        coordinates: vec![(*b"wght", weight)],
                    },
                    NamedStyle {
                        name: italic_label,
                        coordinates: vec![(*b"wght", weight), (*b"ital", 1.0)],
                    },
                ]
            })
            .collect();
            family.about = About {
                designer: Some("Undercase Type".to_owned()),
                version: Some("1.000".to_owned()),
                known_licence: Some(KnownLicence::SilOfl11),
                embedding: Some(Embedding {
                    level: EmbeddingLevel::Installable,
                    no_subsetting: false,
                    bitmap_only: false,
                }),
                ..About::default()
            };
        }

        if name == "Inter" && include_features_in_list {
            family.features = vec![
                Feature {
                    tag: *b"frac",
                    name: "Fractions".to_owned(),
                },
                Feature {
                    tag: *b"zero",
                    name: "Slashed zero".to_owned(),
                },
                Feature {
                    tag: *b"ss01",
                    name: "Stylistic set 1".to_owned(),
                },
                Feature {
                    tag: *b"ss02",
                    name: "Stylistic set 2".to_owned(),
                },
                Feature {
                    tag: *b"case",
                    name: "Case-sensitive forms".to_owned(),
                },
                Feature {
                    tag: *b"sups",
                    name: "Superscript".to_owned(),
                },
            ];
        }

        let user_fonts_dir = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".local/share/fonts");

        if name == "Fira Code" {
            let mut copy_a = family.styles[0].clone();

            copy_a.path = PathBuf::from("/usr/share/fonts/fira-code/FiraCode-Regular.ttf");
            copy_a.postscript_name = "FiraCode-Regular".to_owned();
            copy_a.about.version = Some("6.002".to_owned());
            copy_a.origin = Origin::System;

            let mut copy_b = copy_a.clone();

            copy_b.path = user_fonts_dir.join("FiraCode-Regular.ttf");
            copy_b.origin = Origin::User;
            copy_b.modified_sec = 1_740_960_000;
            family.styles = vec![copy_a, copy_b];
        }

        if name == "Roboto" {
            let mut copy_a = family.styles[0].clone();

            copy_a.path = user_fonts_dir.join("Roboto-Regular.ttf");
            copy_a.postscript_name = "Roboto-Regular".to_owned();
            copy_a.about.version = Some("3.009".to_owned());
            copy_a.origin = Origin::User;

            let mut copy_b = copy_a.clone();

            copy_b.path = PathBuf::from("/usr/share/fonts/roboto/Roboto-Regular.ttf");
            copy_b.about.version = Some("2.138".to_owned());
            copy_b.origin = Origin::System;
            family.styles = vec![copy_a, copy_b];
        }

        families.push(family);
    }

    let extra_counts = [
        (Kind::SansSerif, 23_usize),
        (Kind::Serif, 17_usize),
        (Kind::Monospace, 7_usize),
        (Kind::Display, 6_usize),
        (Kind::Handwriting, 1_usize),
        (Kind::Symbols, 3_usize),
    ];
    let mut serial = 0_usize;

    for (kind, count) in extra_counts {
        for _ in 0..count {
            if families.len() >= 89 {
                break;
            }

            serial += 1;

            let off = if serial == 1 { Off::ByUs } else { Off::On };
            let styles = if high_style_count { 15 } else { 2 };

            families.push(make_entry(
                &format!("Zz Extra {serial:02}"),
                kind,
                styles,
                false,
                Origin::System,
                off,
                (files, installed),
            ));
        }
    }

    families
}

fn demo_install_plan() -> InstallPlan {
    let face = |name: &str, version: &str| Face {
        index: 0,
        family: name.to_owned(),
        all_family_names: vec![name.to_owned()],
        subfamily: "Regular".to_owned(),
        full_name: name.to_owned(),
        postscript_name: name.replace(' ', ""),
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

    InstallPlan {
        source_name: "Poster fonts.zip".to_owned(),
        candidates: vec![
            Candidate {
                file_name: "AbrilFatface.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::New {
                    faces: vec![face("Abril Fatface", "1.0")],
                },
            },
            Candidate {
                file_name: "Lobster.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::New {
                    faces: vec![face("Lobster", "1.4")],
                },
            },
            Candidate {
                file_name: "Pacifico.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::New {
                    faces: vec![face("Pacifico", "1.0")],
                },
            },
            Candidate {
                file_name: "Bitter.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::AlreadyInstalledOtherVersion {
                    faces: vec![face("Bitter", "3.021")],
                    installed_version: "2.110".to_owned(),
                    incoming_version: "3.021".to_owned(),
                    existing_path: PathBuf::from("/tmp/bitter.ttf"),
                },
            },
            Candidate {
                file_name: "Lora.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::AlreadyInstalledSameVersion {
                    faces: vec![face("Lora", "2.000")],
                    installed_version: "2.000".to_owned(),
                    existing_path: PathBuf::from("/tmp/lora.ttf"),
                },
            },
            Candidate {
                file_name: "Brush Stroke.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::Broken {
                    reason: BrokenReason::NotAFont,
                },
            },
        ],
    }
}

fn make_window(
    renderer: &Renderer,
    appearance: Appearance,
    size: (u32, u32),
    text_scale: f64,
    include_features: bool,
    high_style_count: bool,
) -> Offscreen<FontsApp> {
    let mut settings = Settings {
        appearance,
        ..Settings::default()
    };

    settings.text.size = text_scale;

    let measure = Offscreen::<FontsApp>::measure_of(renderer, &settings);
    let installed: std::collections::HashSet<String> =
        Fonts::default().families().into_iter().collect();
    let files = RealFiles::discover();
    let mut app = FontsApp::with_paths(Paths::from_environment(), Kept::default(), None);

    app.text_scale = text_scale;
    app.installed_families = installed.clone().into();
    app.set_families(demo_families(
        &files,
        &installed,
        include_features,
        high_style_count,
    ));

    let mut window = Offscreen::of(app, &settings, measure);

    window.is_sized(size.0, size.1);
    window.says(Message::OwnIcons(
        own_icons::drawn(own_icons::FONTS, 18, None),
        own_icons::drawn(own_icons::FONTS, 128, None),
    ));
    window
}

fn save(renderer: &Renderer, name: &str, window: &mut Offscreen<FontsApp>) {
    window.waits(Duration::from_millis(500));

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_of_the_design_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    let mut rest_dark = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    save(&renderer, "a-at-rest-dark", &mut rest_dark);

    let mut rest_light = make_window(&renderer, Appearance::Light, USUAL, 1.0, false, false);

    save(&renderer, "a-at-rest-light", &mut rest_light);

    let mut rest_narrow = make_window(&renderer, Appearance::Dark, NARROW, 1.0, false, false);

    save(&renderer, "a-at-rest-narrow-dark", &mut rest_narrow);

    let mut rest_large = make_window(&renderer, Appearance::Dark, USUAL, 1.5, false, false);

    save(&renderer, "a-at-rest-large-dark", &mut rest_large);

    let mut pinned = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    pinned.says(Message::Pin("Inter".to_owned()));
    save(&renderer, "a-one-pinned-dark", &mut pinned);

    for (name, appearance, dims) in [
        ("a-font-open-styles-dark", Appearance::Dark, USUAL),
        ("a-font-open-styles-light", Appearance::Light, USUAL),
        ("a-font-open-styles-narrow-dark", Appearance::Dark, NARROW),
    ] {
        let mut win = make_window(&renderer, appearance, dims, 1.0, false, false);

        win.says(Message::Pin("Inter".to_owned()));
        win.says(Message::ToggleOpen("Fraunces".to_owned()));
        win.says(Message::ApplyNamedStyle(6));
        win.says(Message::SetAxis(*b"wght", 620.0));
        win.says(Message::SetAxis(*b"opsz", 72.0));
        win.says(Message::SetAxis(*b"SOFT", 60.0));
        win.says(Message::SetAxis(*b"WONK", 1.0));
        save(&renderer, name, &mut win);
    }

    let mut open_letters = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    open_letters.says(Message::Pin("Inter".to_owned()));
    open_letters.says(Message::ToggleOpen("Fraunces".to_owned()));
    open_letters.says(Message::SelectTab(Tab::Letters));

    let eszett = open_letters
        .app()
        .letters
        .iter()
        .position(|letter| letter.ch == 'ß')
        .unwrap_or(0);

    open_letters.says(Message::HoverLetter(Some(eszett)));
    open_letters.waits(Duration::from_millis(200));

    let _ = open_letters.shapes();

    save(&renderer, "a-font-open-letters-dark", &mut open_letters);

    let mut open_features = make_window(&renderer, Appearance::Dark, USUAL, 1.0, true, false);

    open_features.says(Message::Pin("Lora".to_owned()));
    open_features.says(Message::ToggleOpen("Inter".to_owned()));
    open_features.says(Message::SelectTab(Tab::Features));
    open_features.says(Message::ToggleFeature(*b"frac"));
    save(&renderer, "a-font-open-features-dark", &mut open_features);

    let mut open_details = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    open_details.says(Message::ToggleOpen("Fraunces".to_owned()));
    open_details.says(Message::SelectTab(Tab::Details));
    save(&renderer, "a-font-open-details-dark", &mut open_details);

    let mut right_click = make_window(&renderer, Appearance::Light, USUAL, 1.0, false, false);

    if let Some(rect) = right_click.lies_where("font-line-Archivo") {
        let (x, y) = right_click.on_the_surface((rect.x + 190.0, rect.y + 30.0));

        right_click.points(Pointed::Moved { x: x - 1.0, y });
        right_click.points(Pointed::Moved { x, y });
        right_click.points(Pointed::Pressed {
            button: PointerButton::Right,
            at: 1,
        });
    }

    save(&renderer, "a-right-click-light", &mut right_click);

    let mut missing = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    missing.says(Message::TypedSample("Ærøskøbing λ 21:45".to_owned()));
    save(&renderer, "a-missing-letters-dark", &mut missing);

    let mut install = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    install.says(Message::Worker(WorkerEvent::Inspected {
        plan: Box::new(demo_install_plan()),
        previews: Previews::default(),
    }));
    save(&renderer, "a-install-dark", &mut install);

    let mut duplicates = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    duplicates.says(Message::SelectPage(SidePage::Duplicates));
    save(&renderer, "a-duplicates-dark", &mut duplicates);

    let mut very_full = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, true);

    very_full.says(Message::SizedSample(22.0));
    very_full.says(Message::TypedSample(
        "Übergroßer Zwergpinguin, Þjóðvegur 1, œuvre, 3½ × 21:45 – naïve café".to_owned(),
    ));
    save(&renderer, "a-very-full-dark", &mut very_full);

    let mut no_results = make_window(&renderer, Appearance::Dark, USUAL, 1.0, false, false);

    no_results.says(Message::SearchedFonts("garamund".to_owned()));
    save(&renderer, "a-no-results-dark", &mut no_results);
}
