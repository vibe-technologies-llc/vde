use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use vde_picture::write_a_png;
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    Offscreen,
    config::Settings,
    document::{Action, Selection},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::Shape,
};

use crate::{
    app::{Editor, Message, Submenu},
    pictures::opened,
    recent::Lately,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/editor");
const PROGRAM: &str = include_str!("../assets/scenes/timetable.rs.txt");
const NOTES: &str = include_str!("../assets/scenes/festival.md");
const CARGO: &str = include_str!("../assets/scenes/cargo.txt");
const BYTES: &[u8] = b"Abfahrten im Winter\n\nF\xe4hre \x84Nordsj\xf6\x93 f\xe4hrt t\xe4glich \
                       au\xdfer sonntags.\nF\xfcr Fahrr\xe4der 2 \x80, Kinder unter sechs frei.\n\
                       M\xf6wen bitte nicht f\xfcttern!\n";

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f64,
    size: (u32, u32),
}

const USUAL: Look = Look {
    name: "scene-dark",
    appearance: Appearance::Dark,
    text: 1.0,
    size: (900, 660),
};

struct Stage<'a> {
    look: Look,
    folder: PathBuf,
    renderer: &'a Renderer,
}

struct Scene<'a> {
    stage: &'a Stage<'a>,
    window: Offscreen<Editor>,
}

impl Stage<'_> {
    fn holds(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.folder.join(name);

        fs::write(&path, text).unwrap();
        path
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings {
            appearance: self.look.appearance,
            ..Settings::default()
        };

        settings.text.size = self.look.text;
        settings
    }

    fn scene(&self, mut editor: Editor) -> Scene<'_> {
        let settings = self.settings();
        let measure = Offscreen::<Editor>::measure_of(self.renderer, &settings);
        let (width, height) = self.look.size;
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: None,
            is_on_dark: self.look.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };
        let icon = |side| vde_programs::icon_of(own_icons::EDITOR, &dress, side);
        let drawn = Message::Drawn(icon(32), icon(96));

        editor.remembered_at = None;
        editor.recent_at = None;

        let mut scene = Scene {
            stage: self,
            window: Offscreen::of(editor, &settings, measure),
        };

        scene.window.is_sized(width, height);
        scene.says(drawn);
        scene
    }

    fn edited(&self) -> Scene<'_> {
        let saved = PROGRAM
            .replace(
                "    pub ferry: String,\n    pub pier: Pier,\n    pub seats: u16,\n",
                "",
            )
            .replace("minute >= 24 * 60", "minute > 1440")
            .replace(
                "    // The low pier",
                "    // It stands still in winter.\n    // The low pier",
            );
        let path = self.holds("timetable.rs", &saved);
        let others = [
            self.holds("festival.md", NOTES),
            self.holds("Cargo.toml", CARGO),
        ];
        let mut scene = self.scene(opened(&path));

        let tab = scene.window.app().focused();

        scene.says(Message::Dropped(others.into()));
        scene.says(Message::Dropped(vec![path]));
        scene.says(Message::Edit(tab, Action::SelectAll));
        scene.says(Message::Edit(tab, Action::Type(PROGRAM.to_owned())));
        scene.selects("use std", 0, 0);
        scene.selects("24 * 60 {", "24 * 60 {".len(), 0);
        scene
    }

    fn read(&self, name: &str, text: impl AsRef<[u8]>) -> Scene<'_> {
        let path = self.holds(name, text);

        self.scene(opened(&path))
    }
}

impl Scene<'_> {
    fn says(&mut self, message: Message) {
        self.window.says(message);

        loop {
            let app = self.window.app_mut();
            let mut jobs = std::mem::take(&mut app.jobs);

            jobs.extend(app.pictures_to_ask_for());

            if jobs.is_empty() {
                return;
            }

            for message in jobs.into_iter().filter_map(|job| job.done(None)) {
                self.window.says(message);
            }
        }
    }

    fn text(&self) -> String {
        let text = self.window.app().sheet().document.text();

        text.slice(0..text.len())
    }

    fn selects(&mut self, from: &str, after: usize, length: usize) {
        let at = self.text().find(from).unwrap() + after;
        let tab = self.window.app().focused();

        self.says(Message::Edit(
            tab,
            Action::Select {
                selection: Selection {
                    anchor: at,
                    head: at + length,
                },
                follows: true,
            },
        ));
    }

    fn presses(&mut self, button: PointerButton, (x, y): (f32, f32)) {
        let (x, y) = self.window.on_the_surface((x, y));

        self.window.points(Pointed::Moved { x, y });
        self.window.points(Pointed::Pressed { button, at: 0 });
        self.window.points(Pointed::Released { button });
    }

    fn place_of(&self, words: &str) -> (f32, f32) {
        self.window
            .shapes()
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Text { x, y, text, .. } if text.as_str() == words => {
                    Some((x + 6.0, y + 6.0))
                }

                _ => None,
            })
            .unwrap_or_else(|| panic!("{words} is not there"))
    }

    fn taken_as(mut self, name: &str) {
        let pixels = self.window.pictured(self.stage.renderer).unwrap();
        let into = Path::new(INTO).join(format!("{}-{name}.png", self.stage.look.name));

        write_a_png(&pixels, File::create(into).unwrap()).unwrap();
    }
}

fn lately() -> Vec<Lately> {
    [
        ("timetable.rs", "tidewatch/src", "Today, 14:20"),
        ("festival.md", "Documents", "Today, 11:02"),
        ("Packing list.txt", "Documents", "Yesterday, 18:41"),
        ("poster.css", "Websites/harbour", "Yesterday, 09:15"),
        ("tides-2026.csv", "Documents/Harbour", "29 December"),
        ("backup.sh", "Scripts", "21 December"),
        ("stations.json", "tidewatch/data", "19 December"),
    ]
    .map(|(name, folder, when)| {
        let path = PathBuf::from("/nowhere").join(name);
        let picture =
            crate::recent::pictures_of([path.as_path()].into_iter(), 36, &Settings::default());

        Lately {
            path,
            name: name.to_owned(),
            folder: folder.to_owned(),
            when: when.to_owned(),
            picture: picture.into_iter().next().flatten(),
        }
    })
    .into()
}

fn full() -> String {
    let first = "The first ferry leaves the east pier at 5:40 and crosses before the mist lifts, \
                 which is why the crew asks everybody with a bicycle to be there early\n\
                 湖の北岸は静かです。最初のフェリーは朝五時四十分に東の桟橋を出ます。\n\
                 Первый паром отходит от восточного причала в 5:40.\n\
                 العبارة الأولى تغادر الرصيف الشرقي في الساعة 5:40 صباحًا\n\n";
    let rows: String = (1..4200)
        .map(|nth| {
            format!(
                "{nth:04};Skagerrak;east;{};220;\"runs until October\"\n",
                340 + nth
            )
        })
        .collect();

    format!("{first}{rows}").replace('\n', "\r\n")
}

fn taken(look: Look) {
    let folder = std::env::temp_dir().join(format!("vde-editor-scenes-{}", look.name));

    fs::create_dir_all(INTO).unwrap();
    fs::create_dir_all(&folder).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();
    let stage = Stage {
        look,
        folder: folder.clone(),
        renderer: &renderer,
    };

    stage.edited().taken_as("at-rest");

    let mut scene = stage.edited();

    let tab = scene.window.app().focused();

    scene.says(Message::ShowChange(tab, 24));
    scene.taken_as("since-last-saved");

    let mut scene = stage.edited();
    let theirs = PROGRAM
        .replace("24 * 60 {", "LAST_MINUTE || self.is_winter {")
        .replace("Ok(())", "self.log();\n        Ok(())");

    stage.holds("timetable.rs", &theirs);
    scene.says(Message::Changed(folder.clone()));
    scene.taken_as("changed-on-disk");

    let mut scene = stage.edited();

    scene.says(Message::Save);
    scene.says(Message::Seek("departure".to_owned()));
    scene.selects(".filter(|(minute, ", 0, 0);
    scene.says(Message::Find);
    scene.says(Message::WholeWords(true));
    scene.says(Message::Seek("departure".to_owned()));
    scene.taken_as("find");

    let mut scene = stage.edited();

    scene.says(Message::Save);
    scene.selects(".filter(|(minute, ", 0, 0);
    scene.says(Message::Replace);
    scene.says(Message::WholeWords(true));
    scene.says(Message::Seek("departure".to_owned()));
    scene.says(Message::With("sailing".to_owned()));
    scene.taken_as("replace");

    let mut scene = stage.edited();

    let place = scene.place_of("Rust");

    scene.presses(PointerButton::Left, place);
    scene.taken_as("language");

    let mut scene = stage.edited();

    let languages = crate::view::menus::submenu(scene.window.app(), Submenu::Languages);

    scene.window.offers(languages);
    scene.taken_as("languages");

    let mut scene = stage.edited();

    scene.selects("self.departures.range", 0, 58);

    let (x, y) = match stage.look.name {
        "scene-large" => (300.0, 640.0),
        _ => (344.0, 450.0),
    };

    scene.presses(PointerButton::Right, (x, y));
    scene.taken_as("right-click");

    let mut scene = stage.read("festival.md", NOTES);

    scene.selects("if it rains", 11, 0);
    scene.taken_as("notes");

    let mut editor = Editor::opening(Vec::new());

    editor.lately = lately();
    stage.scene(editor).taken_as("nothing-open");
    stage
        .scene(Editor::opening(Vec::new()))
        .taken_as("nothing-recent");
    stage.read("winter.txt", BYTES).taken_as("encoding");

    let mut scene = stage.edited();

    scene.says(Message::CloseTheTab);
    scene.taken_as("unsaved");

    let mut scene = stage.edited();

    scene.says(Message::Own(vde_toolkit::OwnAsked::Open));
    scene.taken_as("settings");

    let mut scene = stage.read("departures.csv", full());
    let others = (0..12)
        .map(|nth| stage.holds(&format!("gauge readings {nth}.log"), "1\n"))
        .collect();

    scene.says(Message::Dropped(others));
    scene.says(Message::Dropped(vec![stage.folder.join("departures.csv")]));
    scene.selects("0002;", 4, 0);
    scene.taken_as("very-full");

    fs::remove_dir_all(&folder).unwrap();
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_is_dark() {
    taken(USUAL);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_it_is_light() {
    taken(Look {
        name: "scene-light",
        appearance: Appearance::Light,
        ..USUAL
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_while_its_text_is_large() {
    taken(Look {
        name: "scene-large",
        text: 1.5,
        ..USUAL
    });
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_is_drawn_to_look_at_in_a_narrow_window() {
    taken(Look {
        name: "scene-narrow",
        size: (600, 600),
        ..USUAL
    });
}
