use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_config::{Page, Settings};
use vde_picture::write_a_png;
use vde_programs::{Entry, Mimes, Openers};
use vde_theme::Appearance;
use vde_toolkit::{
    App, Desk, Element, Offscreen, Setting, Stepping, render::Renderer, widgets::Measure,
};
use vde_words::Language;

use super::{Asked, Defaults, FileType, Kind, TypeGroup, fill};
use crate::{
    Message, SettingsApp,
    sheet::{Body, Sheet},
    words,
};

struct TempFixture {
    folder: PathBuf,
    mime_folder: PathBuf,
    own_list: PathBuf,
    sys_list: PathBuf,
}

impl TempFixture {
    fn new(tag: &str) -> Self {
        let folder = env::temp_dir().join(format!(
            "vde-settings-file-types-{tag}-{}-{:?}",
            process::id(),
            thread::current().id()
        ));
        let mime_folder = folder.join("mime");
        let own_list = folder.join("mimeapps.list");
        let sys_list = folder.join("system-mimeapps.list");

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&mime_folder).unwrap();

        Self {
            folder,
            mime_folder,
            own_list,
            sys_list,
        }
    }

    fn write_xml(&self, mime: &str, comment: &str) {
        let path = self.mime_folder.join(format!("{mime}.xml"));

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <mime-type type=\"{mime}\">\n\
               <comment>{comment}</comment>\n\
             </mime-type>\n"
        );

        fs::write(path, xml).unwrap();
    }

    fn write_xml_langs(&self, mime: &str, en: &str, de: &str) {
        let path = self.mime_folder.join(format!("{mime}.xml"));

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <mime-type type=\"{mime}\">\n\
               <comment>{en}</comment>\n\
               <comment xml:lang=\"de\">{de}</comment>\n\
             </mime-type>\n"
        );

        fs::write(path, xml).unwrap();
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn program(id: &str, name: &str, opens: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        name: name.to_owned(),
        about: String::new(),
        icon: None,
        window: None,
        command: format!("/usr/bin/{id} %U"),
        folder: None,
        needs: None,
        is_in_a_terminal: false,
        group: vde_programs::Group::Other,
        kind: vde_programs::Kind::Other,
        opens: opens
            .split(';')
            .filter(|mime| !mime.is_empty())
            .map(str::to_owned)
            .collect(),
        actions: Vec::new(),
    }
}

fn rich_fixture(tag: &str) -> (TempFixture, Openers, Arc<Mimes>) {
    let fixture = TempFixture::new(tag);

    fs::write(
        fixture.mime_folder.join("globs2"),
        "50:image/png:*.png\n\
         50:image/jpeg:*.jpg\n\
         50:image/jpeg:*.jpeg\n\
         50:image/jpeg:*.jpe\n\
         50:image/jpeg:*.jfif\n\
         50:image/jpeg:*.pjpeg\n\
         50:image/jpeg:*.pjp\n\
         50:image/jpeg:*.jif\n\
         50:video/mp4:*.mp4\n\
         50:audio/flac:*.flac\n\
         50:text/plain:*.txt\n\
         50:application/json:*.json\n\
         50:application/pdf:*.pdf\n\
         50:application/zip:*.zip\n\
         50:model/stl:*.stl\n\
         50:application/x-dup-a:*.dupa\n\
         50:application/x-dup-b:*.dupb\n",
    )
    .unwrap();
    fs::write(
        fixture.mime_folder.join("subclasses"),
        "application/json text/plain\n",
    )
    .unwrap();
    fs::write(
        fixture.mime_folder.join("aliases"),
        "image/x-png image/png\n",
    )
    .unwrap();

    for (mime, name) in [
        ("image/png", "PNG image"),
        ("image/jpeg", "JPEG image"),
        ("video/mp4", "MP4 video"),
        ("audio/flac", "FLAC audio"),
        ("text/plain", "Plain text"),
        ("application/json", "JSON document"),
        ("application/pdf", "PDF document"),
        ("application/zip", "ZIP archive"),
        ("model/stl", "STL 3D model"),
        ("application/x-no-ext", "Mystery format"),
        ("application/x-dup-a", "Shared name"),
        ("application/x-dup-b", "Shared name"),
    ] {
        fixture.write_xml(mime, name);
    }

    fs::write(
        &fixture.own_list,
        "[Default Applications]\n\
         image/png=painter.desktop;\n\
         model/stl=gone-cad.desktop;\n",
    )
    .unwrap();
    fs::write(
        &fixture.sys_list,
        "[Default Applications]\n\
         image/png=viewer.desktop;\n\
         image/jpeg=viewer.desktop;\n",
    )
    .unwrap();

    let mimes = Arc::new(Mimes::within(std::slice::from_ref(&fixture.mime_folder)));
    let entries = vec![
        program("viewer", "Image Viewer", "image/png;image/jpeg;"),
        program("painter", "Painter", "image/png;image/jpeg;"),
        program("cinema", "Cinema", "video/mp4;"),
        program("player", "Music Player", "audio/flac;"),
        program("editor", "Text Editor", "text/plain;application/json;"),
        program("reader", "Document Reader", "application/pdf;"),
        program("archiver", "Archive Manager", "application/zip;"),
        program(
            "inspector",
            "Inspector",
            "application/x-no-ext;application/x-dup-a;application/x-dup-b;",
        ),
    ];
    let openers = Openers::with_lists(
        entries,
        Some(&fixture.own_list),
        &[fixture.own_list.clone(), fixture.sys_list.clone()],
    );

    (fixture, openers, mimes)
}

fn app_on_by_type(openers: Openers, mimes: Arc<Mimes>) -> SettingsApp {
    let mut defaults = Defaults::showing_with_mimes(openers, mimes, Vec::new(), Vec::new());

    defaults.by_type.open(&defaults.openers, &defaults.mimes);

    SettingsApp {
        page: Page::Defaults,
        defaults,
        ..SettingsApp::default()
    }
}

fn group_rows(app: &SettingsApp) -> Vec<(String, Vec<(String, String)>)> {
    let mut sheet = Sheet::of(&app.settings);

    fill(&mut sheet, app);
    sheet
        .groups
        .into_iter()
        .filter_map(|group| match group.body {
            Body::Rows(rows) => Some((
                group.name,
                rows.into_iter().map(|row| (row.name, row.about)).collect(),
            )),
            Body::Free(_) => None,
        })
        .collect()
}

fn offer_texts(element: &Element<Message>) -> Vec<String> {
    match element {
        Element::Setting {
            control: Setting::Offers(offers),
            ..
        } => offers.all.iter().map(|offer| offer.text.clone()).collect(),
        Element::Several(_, all) => all.iter().flat_map(offer_texts).collect(),

        Element::Around(_, inner) | Element::Told(_, inner) | Element::Called(_, inner) => {
            offer_texts(inner)
        }

        _ => Vec::new(),
    }
}

fn setting_about(element: &Element<Message>) -> Option<String> {
    match element {
        Element::Setting { about, .. } => Some(about.clone()),
        Element::Several(_, all) => all.iter().find_map(setting_about),

        Element::Around(_, inner) | Element::Told(_, inner) | Element::Called(_, inner) => {
            setting_about(inner)
        }

        _ => None,
    }
}

#[test]
fn groups_follow_the_settled_order_with_endings_and_duplicate_names() {
    let (_fixture, openers, mimes) = rich_fixture("groups");

    let app = app_on_by_type(openers, mimes);
    let groups = group_rows(&app);
    let names: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();

    assert_eq!(
        names,
        [
            words::defaults_group_chosen(),
            words::defaults_pictures(),
            words::defaults_films(),
            words::defaults_group_audio(),
            words::defaults_group_text(),
            words::defaults_group_documents(),
            words::defaults_archives(),
            words::defaults_group_other(),
        ]
    );

    let chosen = &groups[0].1;

    assert_eq!(chosen[0].0, "PNG image");
    assert_eq!(chosen[0].1, ".png");
    assert_eq!(chosen[1].0, "STL 3D model");
    assert_eq!(chosen[1].1, ".stl");

    let images = &groups[1].1;

    assert_eq!(images[0].0, "JPEG image");
    assert_eq!(images[0].1, ".jpg, .jpeg, .jpe, .jfif and 3 more");

    let text = &groups[4].1;

    assert_eq!(text[0].0, "JSON document");
    assert_eq!(text[1].0, "Plain text");

    let other = &groups[7].1;

    assert_eq!(other[0].0, "Mystery format");
    assert_eq!(other[0].1, "application/x-no-ext");
    assert_eq!(other[1].0, "Shared name");
    assert_eq!(other[1].1, ".dupa · application/x-dup-a");
    assert_eq!(other[2].0, "Shared name");
    assert_eq!(other[2].1, ".dupb · application/x-dup-b");
}

#[test]
fn search_finds_by_name_ending_mime_and_app_and_says_when_nothing_matches() {
    let (_fixture, openers, mimes) = rich_fixture("search");

    let mut app = app_on_by_type(openers, mimes);
    let found_names = |app: &mut SettingsApp, query: &str| -> Vec<String> {
        app.defaults.by_type.sought = query.to_owned();
        group_rows(app)
            .into_iter()
            .flat_map(|(_, rows)| rows.into_iter().map(|(name, _)| name))
            .collect()
    };

    assert_eq!(found_names(&mut app, "FLAC audio"), ["FLAC audio"]);
    assert_eq!(found_names(&mut app, "png"), ["PNG image"]);
    assert_eq!(found_names(&mut app, ".png"), ["PNG image"]);
    assert_eq!(found_names(&mut app, ".stl"), ["STL 3D model"]);
    assert_eq!(found_names(&mut app, "application/pdf"), ["PDF document"]);
    assert_eq!(found_names(&mut app, "Painter"), ["PNG image"]);
    assert_eq!(found_names(&mut app, "gone-cad"), ["STL 3D model"]);
    assert!(found_names(&mut app, "does-not-exist-anywhere").is_empty());

    app.defaults.by_type.sought = "zzz-nothing".to_owned();

    let mut sheet = Sheet::of(&app.settings);

    fill(&mut sheet, &app);

    let has_nothing_sentence = sheet.groups.iter().any(|group| match &group.body {
        Body::Free(element) => matches!(
            element.as_ref(),
            Element::Text(text) if text.text == words::defaults_nothing_found("zzz-nothing")
        ),
        Body::Rows(_) => false,
    });

    assert!(has_nothing_sentence);
}

#[test]
fn choosing_writes_that_type_alone_and_as_usual_takes_it_out_without_jumping() {
    let (fixture, openers, mimes) = rich_fixture("choose-reset");

    let mut app = app_on_by_type(openers, Arc::clone(&mimes));

    app.defaults
        .openers
        .make_usual_in(&fixture.own_list, &["image/jpeg"], "painter")
        .unwrap();

    let written = fs::read_to_string(&fixture.own_list).unwrap();

    assert!(written.contains("image/jpeg=painter.desktop;\n"));
    assert!(written.contains("image/png=painter.desktop;\n"));
    assert!(!written.contains("image/webp="));

    let groups_while_open = group_rows(&app);

    assert!(
        groups_while_open[1]
            .1
            .iter()
            .any(|(n, _)| n == "JPEG image")
    );

    let mut sheet = Sheet::of(&app.settings);

    fill(&mut sheet, &app);

    let png_offers = sheet
        .groups
        .iter()
        .flat_map(|group| match &group.body {
            Body::Rows(rows) => rows.as_slice(),
            Body::Free(_) => &[],
        })
        .find(|row| row.name == "PNG image")
        .map(|row| offer_texts(&row.element))
        .unwrap();

    assert!(png_offers.contains(&words::defaults_as_usual_named("Image Viewer")));

    app.defaults
        .openers
        .take_back_in(&fixture.own_list, "image/png", &mimes)
        .unwrap();

    let after_reset = fs::read_to_string(&fixture.own_list).unwrap();

    assert!(!after_reset.contains("image/png="));
    assert!(after_reset.contains("image/jpeg=painter.desktop;\n"));
    assert_eq!(app.defaults.openers.of("image/png", &mimes)[0].id, "viewer");

    let still_open = group_rows(&app);

    assert!(still_open[0].1.iter().any(|(n, _)| n == "PNG image"));

    app.defaults
        .by_type
        .open(&app.defaults.openers, &app.defaults.mimes);

    let reopened = group_rows(&app);

    assert!(!reopened[0].1.iter().any(|(n, _)| n == "PNG image"));
    assert!(reopened[0].1.iter().any(|(n, _)| n == "JPEG image"));
}

#[test]
fn kind_row_says_when_some_types_open_in_another_app() {
    let (_fixture, openers, mimes) = rich_fixture("differ");

    let mut app = SettingsApp {
        page: Page::Defaults,
        defaults: Defaults::showing_with_mimes(openers, mimes, Vec::new(), Vec::new()),
        ..SettingsApp::default()
    };
    let images_about = |app: &SettingsApp| -> Option<String> {
        let mut sheet = Sheet::of(&app.settings);

        fill(&mut sheet, app);
        sheet
            .groups
            .iter()
            .flat_map(|group| match &group.body {
                Body::Rows(rows) => rows.as_slice(),
                Body::Free(_) => &[],
            })
            .find(|row| row.name == Kind::Pictures.name())
            .and_then(|row| setting_about(&row.element))
    };

    assert_eq!(
        images_about(&app).as_deref(),
        Some(words::defaults_some_types_differ())
    );

    app.defaults
        .openers
        .remember_usual(Kind::Pictures.written(), "viewer");

    assert_eq!(images_about(&app).as_deref(), Some(""));
}

#[test]
fn two_thousand_types_lay_out_quickly_with_show_all() {
    let mut opens = String::new();

    for index in 0..2000 {
        opens.push_str(&format!("application/x-synthetic-{index:04};"));
    }

    let entries = vec![program("bulk", "Bulk Viewer", &opens)];
    let openers = Openers::with(entries, &[]);
    let mimes = Arc::new(Mimes::default());

    let catalog = FileType::catalog(&openers, &mimes);

    assert_eq!(catalog.len(), 2000);

    let app = app_on_by_type(openers, mimes);
    let settings = Settings::default();
    let measure = Measure::like(1.0, 8.0, 17.0);

    let mut window = Offscreen::of(app, &settings, measure);

    window.is_sized(1060, 760);

    let start = Instant::now();
    let _shapes = window.shapes();
    let elapsed = start.elapsed();

    assert!(
        elapsed < Duration::from_secs(2),
        "laying out 2000 types took {elapsed:?}"
    );

    let rows = group_rows(window.app());

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.len(), super::file_types::GROUP_LIMIT + 1);
    assert_eq!(rows[0].1.last().unwrap().1, words::defaults_show_all());

    window.says(Message::Defaults(Asked::ShowAll(TypeGroup::Other)));

    let expanded = group_rows(window.app());

    assert_eq!(expanded[0].1.len(), 2000);
}

#[test]
fn settings_search_finds_the_row_and_opens_the_deeper_page() {
    let mut app = SettingsApp::default();
    let mut desk = Desk::default();

    for query in ["by type of file", "extensions", "mime"] {
        app.update(Message::Seek(query.to_owned()), &mut desk);

        assert!(app.finds(Page::Defaults), "did not find for {query}");
    }

    app.update(Message::Defaults(Asked::ByType(true)), &mut desk);

    assert!(!app.is_searching());
    assert_eq!(app.page, Page::Defaults);
    assert!(app.defaults.is_deeper());

    app.update(Message::Step(Stepping::Back), &mut desk);

    assert_eq!(app.page, Page::Defaults);
    assert!(!app.defaults.is_deeper());
}

#[test]
fn screen_reader_names_the_row_search_back_button_and_file_types() {
    let (_fixture, openers, mimes) = rich_fixture("aloud");
    let settings = Settings::default();
    let measure = Measure::like(1.0, 8.0, 17.0);

    let main_app = SettingsApp {
        page: Page::Defaults,
        defaults: Defaults::showing_with_mimes(
            openers.clone(),
            Arc::clone(&mimes),
            Vec::new(),
            Vec::new(),
        ),
        ..SettingsApp::default()
    };
    let mut main_window = Offscreen::of(main_app, &settings, measure.clone());

    main_window.is_sized(1060, 900);

    let main_aloud = main_window.reads_aloud();

    assert!(
        main_aloud
            .iter()
            .any(|spoken| spoken.contains(words::defaults_by_type())),
        "{main_aloud:?}"
    );
    assert!(
        main_aloud
            .iter()
            .any(|spoken| spoken.contains(words::defaults_some_types_differ())),
        "{main_aloud:?}"
    );

    let by_type_app = app_on_by_type(openers, mimes);
    let mut by_type_window = Offscreen::of(by_type_app, &settings, measure);

    by_type_window.is_sized(1060, 900);

    let aloud = by_type_window.reads_aloud();

    assert!(
        aloud
            .iter()
            .any(|spoken| spoken.contains(words::defaults_search())),
        "{aloud:?}"
    );
    assert!(
        aloud
            .iter()
            .any(|spoken| spoken.contains(words::network_back())),
        "{aloud:?}"
    );
    assert!(
        aloud.iter().any(|spoken| spoken.contains("PNG image")),
        "{aloud:?}"
    );
    assert!(
        aloud.iter().any(|spoken| spoken.contains("STL 3D model")),
        "{aloud:?}"
    );
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_file_types_is_drawn_in_every_look() {
    let out_dir = env::var("VDE_PICTURES_DIR").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures").to_owned()
    });
    let out_dir = PathBuf::from(out_dir);

    fs::create_dir_all(&out_dir).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let fixture = TempFixture::new("pictures");

    fs::write(
        fixture.mime_folder.join("globs2"),
        "50:image/png:*.png\n\
         50:image/jpeg:*.jpg\n\
         50:image/jpeg:*.jpeg\n\
         50:image/jpeg:*.jpe\n\
         50:image/jpeg:*.jfif\n\
         50:image/jpeg:*.pjpeg\n\
         50:image/jpeg:*.pjp\n\
         50:image/jpeg:*.jif\n\
         50:video/mp4:*.mp4\n\
         50:audio/flac:*.flac\n\
         50:text/plain:*.txt\n\
         50:application/json:*.json\n\
         50:application/pdf:*.pdf\n\
         50:application/zip:*.zip\n\
         50:model/stl:*.stl\n\
         50:application/x-dup-a:*.dupa\n\
         50:application/x-dup-b:*.dupb\n",
    )
    .unwrap();
    fs::write(
        fixture.mime_folder.join("subclasses"),
        "application/json text/plain\n",
    )
    .unwrap();

    for (mime, en, de) in [
        ("image/png", "PNG image", "Portables Netzwerk-Grafikbild"),
        ("image/jpeg", "JPEG image", "JPEG-Grafikdatei"),
        ("video/mp4", "MP4 video", "MPEG-4-Videodatei"),
        ("audio/flac", "FLAC audio", "Verlustfreie FLAC-Audiodatei"),
        ("text/plain", "Plain text", "Einfaches Textdokument"),
        (
            "application/json",
            "JSON document",
            "JSON-Konfigurationsdokument",
        ),
        ("application/pdf", "PDF document", "Adobe-PDF-Dokument"),
        ("application/zip", "ZIP archive", "Komprimiertes ZIP-Archiv"),
        ("model/stl", "STL 3D model", "Dreidimensionales STL-Modell"),
        (
            "application/x-no-ext",
            "Mystery format",
            "Unbekanntes Dateiformat",
        ),
        (
            "application/x-dup-a",
            "Shared name",
            "Doppelter Dateitypname",
        ),
        (
            "application/x-dup-b",
            "Shared name",
            "Doppelter Dateitypname",
        ),
    ] {
        fixture.write_xml_langs(mime, en, de);
    }

    fs::write(
        &fixture.own_list,
        "[Default Applications]\n\
         image/png=painter.desktop;\n\
         model/stl=gone-cad.desktop;\n",
    )
    .unwrap();
    fs::write(
        &fixture.sys_list,
        "[Default Applications]\n\
         image/png=viewer.desktop;\n\
         image/jpeg=viewer.desktop;\n",
    )
    .unwrap();

    let mimes = Arc::new(Mimes::within(std::slice::from_ref(&fixture.mime_folder)));
    let entries = vec![
        program("viewer", "Image Viewer", "image/png;image/jpeg;"),
        program("painter", "Painter", "image/png;image/jpeg;"),
        program("cinema", "Cinema", "video/mp4;"),
        program("player", "Music Player", "audio/flac;"),
        program("editor", "Text Editor", "text/plain;application/json;"),
        program("reader", "Document Reader", "application/pdf;"),
        program("archiver", "Archive Manager", "application/zip;"),
        program(
            "inspector",
            "Inspector",
            "application/x-no-ext;application/x-dup-a;application/x-dup-b;",
        ),
    ];
    let openers = Openers::with_lists(
        entries,
        Some(&fixture.own_list),
        &[fixture.own_list.clone(), fixture.sys_list.clone()],
    );

    let save = |name: &str, app: SettingsApp, settings: &Settings, height: u32| {
        let measure = Offscreen::<SettingsApp>::measure_of(&renderer, settings);
        let mut window = Offscreen::of(app, settings, measure);

        window.is_sized(1060, height);

        let pixels = window.pictured(&renderer).unwrap();
        let path = Path::new(&out_dir).join(name);

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    };

    for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        vde_words::settle(settings.language);

        let main_app = SettingsApp {
            page: Page::Defaults,
            settings: settings.clone(),
            defaults: Defaults::showing_with_mimes(
                openers.clone(),
                Arc::clone(&mimes),
                Vec::new(),
                Vec::new(),
            ),
            ..SettingsApp::default()
        };

        save(
            &format!("defaults-main-{look}.png"),
            main_app,
            &settings,
            980,
        );

        let mut full_app = app_on_by_type(openers.clone(), Arc::clone(&mimes));

        full_app.settings = settings.clone();
        save(
            &format!("file-types-full-{look}.png"),
            full_app,
            &settings,
            1380,
        );
    }

    let dark = Settings {
        appearance: Appearance::Dark,
        language: Some(Language::English),
        ..Settings::default()
    };

    vde_words::settle(dark.language);

    let mut searched = app_on_by_type(openers.clone(), Arc::clone(&mimes));

    searched.settings = dark.clone();
    searched.defaults.by_type.sought = "png".to_owned();
    save("file-types-searched-dark.png", searched, &dark, 540);

    let mut nothing = app_on_by_type(openers.clone(), Arc::clone(&mimes));

    nothing.settings = dark.clone();
    nothing.defaults.by_type.sought = "zzz-none".to_owned();
    save("file-types-nothing-found-dark.png", nothing, &dark, 460);

    let mut chosen = app_on_by_type(openers.clone(), Arc::clone(&mimes));

    chosen.settings = dark.clone();
    chosen
        .defaults
        .openers
        .remember_usual(&["image/jpeg"], "painter");
    save("file-types-chosen-dark.png", chosen, &dark, 1380);

    let mut large = dark.clone();

    large.text.size = 1.5;

    let mut large_app = app_on_by_type(openers.clone(), Arc::clone(&mimes));

    large_app.settings = large.clone();
    save("file-types-large-text-dark.png", large_app, &large, 1920);

    let german = Settings {
        appearance: Appearance::Dark,
        language: Some(Language::German),
        ..Settings::default()
    };

    vde_words::settle(german.language);

    let mut german_app = app_on_by_type(openers, mimes);

    german_app.settings = german.clone();
    save("file-types-german-dark.png", german_app, &german, 1380);

    vde_words::settle(Some(Language::English));
}

#[test]
fn a_thousand_types_of_two_hundred_apps_are_laid_out_and_searched_quickly() {
    let entries = (0..200)
        .map(|app| {
            let opens: String = (0..40)
                .map(|at| format!("application/x-made-{:04};", (app * 37 + at * 11) % 1000))
                .collect();

            program(&format!("app-{app}"), &format!("App {app}"), &opens)
        })
        .collect();
    let openers = Openers::with(entries, &[]);

    let mut app = app_on_by_type(openers, Arc::new(Mimes::default()));

    for sought in ["", "app 19", "nothing of it"] {
        app.defaults.by_type.sought = sought.to_owned();

        let quickest = (0..5)
            .map(|_| {
                let start = Instant::now();
                let _groups = group_rows(&app);

                start.elapsed()
            })
            .min()
            .unwrap();

        assert!(quickest < Duration::from_millis(50), "{quickest:?}");
    }
}

#[test]
fn the_page_of_file_types_passes_the_window_check() {
    let (_fixture, openers, mimes) = rich_fixture("window-check");
    let settings = Settings::default();

    for sought in ["", "png", "zzz-none"] {
        let mut app = app_on_by_type(openers.clone(), Arc::clone(&mimes));

        app.defaults.by_type.sought = sought.to_owned();

        let mut window = Offscreen::of(app, &settings, Measure::like(1.0, 8.0, 17.0));

        window.is_sized(1060, 2400);
        window.check().assert_clean();
    }
}
