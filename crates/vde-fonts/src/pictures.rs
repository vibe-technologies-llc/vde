use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

use vde_faces::{
    About, Axis, BrokenReason, Candidate, CandidateStatus, Codepoints, Face, Family, Feature,
    InstallPlan, Kind, KnownLicence, NamedStyle, Off, Origin, Paths, Script, Slant, StyleEntry,
};
use vde_picture::write_a_png;
use vde_programs::own_icons;
use vde_toolkit::{
    Offscreen,
    config::Settings,
    render::{Fonts, Renderer},
    theme::Appearance,
};

use crate::{
    app::{FontsApp, Message, WorkerEvent},
    install::InstallScope,
    kept::{Kept, Tab},
};

const INTO: &str = "/tmp/claude-1000/-home-fedora-vde/ba71b0f9-2131-4d8b-be2e-52a2135f19c9/scratchpad/sprint/fonts-everybody/pictures";
const USUAL: (u32, u32) = (1000, 660);

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
}

fn latin() -> Codepoints {
    let mut codepoints: Vec<u32> = (0x20..=0x7E).collect();

    codepoints.extend(0x00C0..=0x017F);
    Codepoints::from_sorted(codepoints)
}

fn cjk() -> Codepoints {
    let mut codepoints: Vec<u32> = (0x20..=0x7E).collect();

    for ch in "夜明けに船が出る".chars() {
        codepoints.push(ch as u32);
    }

    Codepoints::from_sorted(codepoints)
}

fn sample_family(name: &str, kind: Kind, styles: usize, scripts: Vec<Script>, off: Off) -> Family {
    let style_entries: Vec<StyleEntry> = (0..styles)
        .map(|index| StyleEntry {
            path: PathBuf::from(format!("/usr/share/fonts/{name}-{index}.ttf")),
            index: 0,
            file_size: 1_800_000,
            modified_sec: 1_794_441_600,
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
            is_variable: false,
            axes: Vec::new(),
            named_styles: Vec::new(),
            features: Vec::new(),
            about: About {
                designer: Some("David Berlow, after Christian Robertson".to_owned()),
                version: Some("3.000".to_owned()),
                licence_text: Some("SIL Open Font License 1.1".to_owned()),
                known_licence: Some(KnownLicence::SilOfl11),
                ..About::default()
            },
            origin: Origin::User,
        })
        .collect();

    Family {
        name: name.to_owned(),
        all_names: vec![name.to_owned()],
        kind,
        is_variable: false,
        off,
        origin: Origin::User,
        styles: style_entries,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts,
        codepoints: latin(),
        about: About {
            designer: Some("David Berlow, after Christian Robertson".to_owned()),
            version: Some("3.000".to_owned()),
            licence_text: Some("SIL Open Font License 1.1".to_owned()),
            known_licence: Some(KnownLicence::SilOfl11),
            ..About::default()
        },
    }
}

fn demo_families() -> Vec<Family> {
    let mut cantarell = sample_family(
        "Cantarell",
        Kind::SansSerif,
        1,
        vec![Script::Latin, Script::Greek, Script::Cyrillic],
        Off::On,
    );

    cantarell.is_variable = true;
    cantarell.axes = vec![
        Axis {
            tag: *b"wght",
            name: "Weight".to_owned(),
            min: 100.0,
            default: 400.0,
            max: 1000.0,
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
            tag: *b"opsz",
            name: "Optical size".to_owned(),
            min: 8.0,
            default: 14.0,
            max: 144.0,
            is_hidden: false,
        },
        Axis {
            tag: *b"slnt",
            name: "Slant".to_owned(),
            min: -10.0,
            default: 0.0,
            max: 0.0,
            is_hidden: false,
        },
        Axis {
            tag: *b"GRAD",
            name: "Grade".to_owned(),
            min: -200.0,
            default: 0.0,
            max: 150.0,
            is_hidden: false,
        },
    ];
    cantarell.features = vec![
        Feature {
            tag: *b"liga",
            name: "Ligatures".to_owned(),
        },
        Feature {
            tag: *b"pnum",
            name: "Proportional numbers".to_owned(),
        },
    ];
    cantarell.named_styles = [
        ("Thin", 100.0),
        ("Light", 300.0),
        ("Regular", 400.0),
        ("Medium", 500.0),
        ("Bold", 700.0),
        ("Black", 900.0),
    ]
    .into_iter()
    .map(|(name, weight)| NamedStyle {
        name: name.to_owned(),
        coordinates: vec![(*b"wght", weight)],
    })
    .collect();

    let mut japanese = sample_family(
        "Droid Sans Japanese",
        Kind::SansSerif,
        9,
        vec![
            Script::Japanese,
            Script::Chinese,
            Script::Korean,
            Script::Latin,
        ],
        Off::On,
    );

    japanese.codepoints = cjk();

    let mut japanese_long = sample_family(
        "Droid Sans Japanese with a name that somebody made far too long for any list of fonts",
        Kind::Monospace,
        2,
        vec![Script::Japanese, Script::Latin],
        Off::On,
    );

    japanese_long.codepoints = cjk();

    vec![
        sample_family(
            "Red Hat Display",
            Kind::Display,
            1,
            vec![Script::Latin],
            Off::On,
        ),
        cantarell,
        sample_family("C059", Kind::Serif, 4, vec![Script::Latin], Off::On),
        sample_family("Nimbus Roman", Kind::Serif, 4, vec![Script::Latin], Off::On),
        sample_family(
            "Adwaita Mono",
            Kind::Monospace,
            2,
            vec![Script::Latin],
            Off::On,
        ),
        sample_family(
            "Droid Arabic Kufi",
            Kind::Serif,
            2,
            vec![Script::Arabic, Script::Latin],
            Off::ByUs,
        ),
        japanese,
        japanese_long,
        sample_family(
            "Open Sans",
            Kind::SansSerif,
            14,
            vec![Script::Latin],
            Off::On,
        ),
        sample_family(
            "Nimbus Sans",
            Kind::SansSerif,
            8,
            vec![Script::Latin],
            Off::On,
        ),
    ]
}

fn demo_install_plan() -> InstallPlan {
    let face = |name: &str, version: &str| Face {
        index: 0,
        family: name.to_owned(),
        all_family_names: vec![name.to_owned()],
        subfamily: "Regular".to_owned(),
        full_name: name.to_owned(),
        postscript_name: name.replace(' ', ""),
        kind: Kind::SansSerif,
        weight: 400,
        width: 5,
        slant: Slant::Normal,
        is_variable: false,
        axes: Vec::new(),
        named_styles: Vec::new(),
        features: Vec::new(),
        scripts: vec![Script::Latin],
        codepoints: latin(),
        about: About {
            version: Some(version.to_owned()),
            ..About::default()
        },
    };

    InstallPlan {
        source_name: "harbor-type.zip".to_owned(),
        candidates: vec![
            Candidate {
                file_name: "PierheadSans.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::New {
                    faces: vec![face("Pierhead Sans Variable", "1.0")],
                },
            },
            Candidate {
                file_name: "PierheadHeadlines.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::New {
                    faces: vec![face(
                        "Pierhead Sans Condensed Extra Bold Italic for Headlines",
                        "1.0",
                    )],
                },
            },
            Candidate {
                file_name: "LamplightSerif.ttf".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::AlreadyInstalledOtherVersion {
                    faces: vec![face("Lamplight Serif", "2.4")],
                    installed_version: "2.1".to_owned(),
                    incoming_version: "2.4".to_owned(),
                    existing_path: PathBuf::from("/tmp/lamplight.ttf"),
                },
            },
            Candidate {
                file_name: "Tidemark Script".to_owned(),
                bytes: Vec::new(),
                status: CandidateStatus::Broken {
                    reason: BrokenReason::NotAFont,
                },
            },
        ],
    }
}

fn make_window(renderer: &Renderer, look: Look) -> Offscreen<FontsApp> {
    let mut settings = Settings {
        appearance: look.appearance,
        ..Settings::default()
    };

    settings.text.size = look.text;

    let measure = Offscreen::<FontsApp>::measure_of(renderer, &settings);
    let mut app = FontsApp::with_paths(Paths::from_environment(), Kept::default(), None);

    app.text_scale = look.text;
    app.installed_families = Fonts::default().families().into_iter().collect();
    app.set_families(demo_families());

    let mut window = Offscreen::of(app, &settings, measure);

    window.is_sized(USUAL.0, USUAL.1);
    window.says(Message::OwnIcon(own_icons::drawn(
        own_icons::FONTS,
        20,
        None,
    )));
    window
}

fn save(renderer: &Renderer, look: Look, name: &str, window: &mut Offscreen<FontsApp>) {
    window.waits(Duration::from_millis(500));

    let pixels = window.pictured(renderer).unwrap();
    let path = Path::new(INTO).join(format!("{}-{name}.png", look.name));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_of_the_design_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for look in [
        Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
        Look {
            name: "light",
            appearance: Appearance::Light,
            text: 1.0,
        },
        Look {
            name: "large",
            appearance: Appearance::Dark,
            text: 1.5,
        },
    ] {
        let mut window = make_window(&renderer, look);

        window.says(Message::HoverLine(Some("Nimbus Roman".to_owned())));
        save(&renderer, look, "01-rest", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::ToggleOpen("Cantarell".to_owned()));
        window.says(Message::SetAxis(*b"wght", 620.0));
        window.says(Message::SetAxis(*b"wdth", 128.0));
        window.says(Message::SetAxis(*b"opsz", 72.0));
        save(&renderer, look, "02-try", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::ToggleOpen("Cantarell".to_owned()));
        window.says(Message::SelectTab(Tab::Letters));
        window.says(Message::SelectLetter(95));
        save(&renderer, look, "03-letters", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::Pin("Nimbus Roman".to_owned()));
        window.says(Message::HoverLine(Some("C059".to_owned())));
        save(&renderer, look, "04-pair", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::ToggleOpen("Cantarell".to_owned()));
        window.says(Message::SelectTab(Tab::About));
        save(&renderer, look, "05-about", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::TypedSample("夜明けに船が出る".to_owned()));
        save(&renderer, look, "06-full", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::SetKind(Some(Kind::Serif)));
        window.says(Message::SearchedFonts("lamplihgt".to_owned()));
        save(&renderer, look, "07-none", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::Worker(WorkerEvent::Inspected(Box::new(
            demo_install_plan(),
        ))));
        save(&renderer, look, "08-install", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::Worker(WorkerEvent::Inspected(Box::new(
            demo_install_plan(),
        ))));
        window.says(Message::SetInstallScope(InstallScope::Everyone));
        save(&renderer, look, "09-install-everyone", &mut window);
    }
}

#[test]
#[ignore = "needs a GPU"]
fn install_leaf_with_choice_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(INTO).unwrap();

    for look in [
        Look {
            name: "dark",
            appearance: Appearance::Dark,
            text: 1.0,
        },
        Look {
            name: "light",
            appearance: Appearance::Light,
            text: 1.0,
        },
        Look {
            name: "large",
            appearance: Appearance::Dark,
            text: 1.5,
        },
    ] {
        let mut window = make_window(&renderer, look);

        window.says(Message::Worker(WorkerEvent::Inspected(Box::new(
            demo_install_plan(),
        ))));
        save(&renderer, look, "install-only-me", &mut window);

        let mut window = make_window(&renderer, look);

        window.says(Message::Worker(WorkerEvent::Inspected(Box::new(
            demo_install_plan(),
        ))));
        window.says(Message::SetInstallScope(InstallScope::Everyone));
        save(&renderer, look, "install-everyone", &mut window);
    }
}
