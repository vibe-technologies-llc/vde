use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    process,
};

use vde_config::{
    Kinds, Large, Lock, OnDesktop, OpensAs, OpensAt, Page, Reads, Rule, Ruled, Settings,
};
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Pixels, Size};
use vde_picture::write_a_png;
use vde_programs::Entry;
use vde_theme::{Appearance, Theme};
use vde_toolkit::{
    App, Command, Desk, Element, Heeded, Input, Leaf, Offscreen,
    render::Renderer,
    wayland::{self, Pointed, PointerButton},
    widgets::{Measure, Rect as Within},
};
use vde_words::Language;

use super::{
    Asked, CHOOSING, Edit, Id, MORE, OPENING, Running, Thing,
    running::{self, Sighting},
    says,
    view::{key_of_the_sign, name_of},
};
use crate::{Message, SettingsApp, pages::screens::Known, words};

const PICTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures/rules");
const FIREFOX: &str = "org.mozilla.firefox";
const LONG: &str = "A program with a name that goes on and on and on until nobody reads it";

fn square([red, green, blue]: [u8; 3]) -> Picture {
    const SIDE: i32 = 48;
    const CUT: i32 = 10;

    let bytes = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let is_inside = x.min(SIDE - 1 - x) + y.min(SIDE - 1 - y) >= CUT;

            if is_inside {
                [blue, green, red, 255]
            } else {
                [0; 4]
            }
        })
        .collect();

    Picture::from(Pixels {
        size: Size {
            width: SIDE,
            height: SIDE,
        },
        bytes,
    })
}

const PROGRAMS: [(&str, &str, [u8; 3]); 9] = [
    ("org.example.calculator", "Calculator", [0x8c, 0x4a, 0x4a]),
    ("discord", "Discord", [0x58, 0x65, 0xc8]),
    (FIREFOX, "Firefox", [0xd9, 0x66, 0x2c]),
    ("org.example.gimp", LONG, [0x75, 0x6c, 0x66]),
    ("org.keepassxc.KeePassXC", "KeePassXC", [0x4f, 0x7a, 0x38]),
    ("mpv", "mpv", [0x6b, 0x36, 0x7a]),
    ("spotify", "Spotify", [0x2e, 0x9e, 0x6a]),
    ("steam", "Steam", [0x2b, 0x4c, 0x70]),
    ("org.example.terminal", "Terminal", [0x2b, 0x2b, 0x33]),
];

fn programs() -> Vec<Entry> {
    PROGRAMS
        .into_iter()
        .map(|(id, name, _)| Entry {
            id: id.to_owned(),
            icon: Some(id.to_owned()),
            ..Entry::of_a_command(name.to_owned(), id.to_owned())
        })
        .collect()
}

fn rule(program: &str, ruled: Ruled) -> Rule {
    Rule {
        program: program.to_owned(),
        ruled,
        ..Rule::default()
    }
}

fn six_rules() -> Vec<Rule> {
    vec![
        rule(
            "spotify",
            Ruled {
                desktop: Some(OnDesktop::One(3)),
                takes_the_keyboard: Some(false),
                ..Ruled::default()
            },
        ),
        Rule {
            title: "Picture-in-Picture".to_owned(),
            title_reads: Reads::Exactly,
            ..rule(
                FIREFOX,
                Ruled {
                    stays_on_top: Some(true),
                    desktop: Some(OnDesktop::All),
                    size: Some(Large {
                        width: 480,
                        height: 270,
                    }),
                    ..Ruled::default()
                },
            )
        },
        rule(
            "org.keepassxc.KeePassXC",
            Ruled {
                opens_at: Some(OpensAt::TheMiddle),
                hidden_from_captures: Some(true),
                ..Ruled::default()
            },
        ),
        Rule {
            windows: Kinds::Main,
            ..rule(
                "steam",
                Ruled {
                    desktop: Some(OnDesktop::One(4)),
                    opens_as: Some(OpensAs::Maximized),
                    ..Ruled::default()
                },
            )
        },
        Rule {
            is_on: false,
            ..rule(
                "discord",
                Ruled {
                    screen: Some("DP-1".to_owned()),
                    opens_as: Some(OpensAs::LeftHalf),
                    ..Ruled::default()
                },
            )
        },
        rule(
            "mpv",
            Ruled {
                opens_as: Some(OpensAs::FullScreen),
                keeps_awake: Some(true),
                ..Ruled::default()
            },
        ),
    ]
}

fn everything() -> Ruled {
    Ruled {
        opens_as: Some(OpensAs::RightHalf),
        opens_at: Some(OpensAt::Place { x: 320, y: 140 }),
        size: Some(Large {
            width: 1200,
            height: 800,
        }),
        screen: Some("DP-1".to_owned()),
        desktop: Some(OnDesktop::One(3)),
        takes_the_keyboard: Some(false),
        stays_on_top: Some(true),
        in_the_taskbar: Some(false),
        in_the_switcher: Some(false),
        title_bar: Some(vde_config::Bar::Never),
        opacity: Some(85),
        opacity_unused: Some(70),
        animated: Some(false),
        comes_forward: Some(false),
        gets_all_keys: Some(true),
        keeps_awake: Some(true),
        hidden_from_captures: Some(true),
        variable_refresh: Some(vde_config::Allowed::Never),
        tearing: Some(vde_config::Allowed::Always),
    }
}

fn running(program: &str, title: &str) -> Running {
    Running {
        identifier: format!("{program} {title}"),
        program: program.to_owned(),
        title: title.to_owned(),
        desktop: Some(3),
        screen: "HDMI-A-1".to_owned(),
        area: Some(vde_core::Rect::new(320, 140, 1280, 800)),
    }
}

fn screens() -> Vec<Known> {
    vec![
        Known::made_up("DP-1", "LG 27GP850"),
        Known::made_up("HDMI-A-1", "DELL U2723QE"),
    ]
}

fn app(settings: Settings) -> SettingsApp {
    let mut app = SettingsApp {
        page: Page::WindowRules,
        settings,
        ..SettingsApp::default()
    };

    app.shortcuts.programs = programs();

    for (id, _, colour) in PROGRAMS {
        app.faces.knows(id, square(colour));
    }

    app.screens.here = screens();
    app.window_rules.running = vec![
        running(FIREFOX, "Picture-in-Picture"),
        running("org.example.terminal", "~/notes"),
        running("steam", "Library"),
    ];
    app.window_rules.follow(&app.settings.rules);
    app
}

fn with(rules: Vec<Rule>) -> Settings {
    let mut settings = Settings {
        rules,
        ..Settings::default()
    };

    settings.desks.count = 4;
    settings
}

struct Stage(SettingsApp);

impl App for Stage {
    type Message = Message;

    fn title(&self) -> String {
        self.0.title()
    }

    fn appearance(&self) -> Option<Appearance> {
        self.0.appearance()
    }

    fn page(&self) -> String {
        self.0.page()
    }

    fn view(&self) -> Element<Message> {
        self.0.view()
    }

    fn theme(&self, desktop: Theme) -> Theme {
        self.0.theme(desktop)
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.0.update(message, desk);
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        room: Within,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        self.0.hears(input, room, measure, desk)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        self.0.commands()
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.0.leaf(name)
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        self.0.is_a_list(leaf)
    }

    fn leaf_opens_above(&self, leaf: &str) -> bool {
        self.0.leaf_opens_above(leaf)
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, desk: &mut Desk<Message>) {
        self.0.leaf_turned(name, is_open, desk);
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        self.0.is_fitted(width, height)
    }
}

fn staged(settings: &Settings, measure: Measure) -> Offscreen<Stage> {
    Offscreen::of(Stage(app(settings.clone())), settings, measure)
}

fn window(rules: Vec<Rule>) -> Offscreen<Stage> {
    let settings = with(rules);
    let measure = Measure::like(1.0, 8.0, 17.0);

    let mut window = staged(&settings, measure);

    window.is_sized(1060, 760);
    window
}

fn id(window: &Offscreen<Stage>, place: usize) -> Id {
    window.app().0.window_rules.ids[place]
}

fn rules(window: &Offscreen<Stage>) -> &[Rule] {
    &window.app().0.settings.rules
}

fn programs_of(window: &Offscreen<Stage>) -> Vec<&str> {
    rules(window)
        .iter()
        .map(|rule| rule.program.as_str())
        .collect()
}

fn asks(window: &mut Offscreen<Stage>, asked: Asked) {
    window.says(Message::WindowRules(asked));
}

fn lies(window: &Offscreen<Stage>, area: &str) -> Within {
    window
        .lies_where(area)
        .unwrap_or_else(|| panic!("nothing lies at {area}"))
}

fn moves_to(window: &mut Offscreen<Stage>, at: (f32, f32)) {
    let (x, y) = window.on_the_surface(at);

    window.points(Pointed::Moved { x, y });
}

fn presses_at(window: &mut Offscreen<Stage>, at: (f32, f32)) {
    moves_to(window, at);
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

fn presses(window: &mut Offscreen<Stage>, area: &str) {
    let at = lies(window, area);

    presses_at(window, (at.x + at.width / 3.0, at.y + at.height / 2.0));
}

fn strikes(window: &mut Offscreen<Stage>, key: Key, held: Modifiers) {
    window.types(&KeyEvent::pressed(key, held));
}

#[test]
fn a_rule_says_what_it_does_in_one_line_in_the_order_of_the_design() {
    let said = says::sentence(&everything(), &screens());

    assert_eq!(
        said,
        "Always on top · Desktop 3 · On LG 27GP850 (DP-1) · Right half · At 320, 140 · 1200 × 800 · \
         Opens in background · Hidden from taskbar · Hidden from Alt+Tab · No title bar · \
         Opacity 85 % · 70 % when inactive · No animations · Cannot steal focus · \
         Captures all shortcuts · Keeps screen on · Hidden from screenshots · VRR off · \
         Tearing allowed"
    );
    assert_eq!(
        says::sentence(&six_rules()[0].ruled, &screens()),
        "Opens on desktop 3 · Opens in background"
    );
    assert_eq!(says::screen_of("DP-9", &screens()), "DP-9, not connected");
    assert_eq!(says::screen_of("DP-9", &[]), "DP-9");
}

#[test]
fn a_press_on_a_rule_opens_it_in_place_and_a_second_press_closes_it() {
    let mut window = window(six_rules());

    let firefox = id(&window, 1);

    presses(&mut window, &firefox.key());

    assert_eq!(window.app().0.window_rules.open(), Some(firefox));
    assert!(window.lies_where(&key_of_the_sign(Thing::Size)).is_some());

    presses(&mut window, &firefox.key());

    assert_eq!(window.app().0.window_rules.open(), None);
    assert_eq!(window.lies_where(&key_of_the_sign(Thing::Size)), None);
}

#[test]
fn the_switch_of_a_rule_turns_it_off_and_leaves_it_closed() {
    let mut window = window(six_rules());

    let row = lies(&window, &id(&window, 0).key());

    presses_at(
        &mut window,
        (
            row.right() - 16.0 - 14.0 - 12.0 - 21.0,
            row.y + row.height / 2.0,
        ),
    );

    assert!(!rules(&window)[0].is_on);
    assert_eq!(window.app().0.window_rules.open(), None);
}

#[test]
fn a_thing_is_added_from_what_is_offered_and_its_cross_takes_it_out_again() {
    let mut window = window(six_rules());

    let spotify = id(&window, 0);

    asks(&mut window, Asked::Open(spotify));
    asks(&mut window, Asked::Add(spotify, Thing::Size));

    assert_eq!(
        rules(&window)[0].ruled.size,
        Some(Large {
            width: 800,
            height: 600
        })
    );

    presses(&mut window, &key_of_the_sign(Thing::Size));

    assert_eq!(rules(&window)[0].ruled.size, None);
    assert_eq!(window.app().0.window_rules.open(), Some(spotify));
}

#[test]
fn a_thing_added_starts_as_the_window_of_the_program_is_now() {
    let mut window = window(vec![rule(FIREFOX, Ruled::default())]);

    let firefox = id(&window, 0);

    for thing in [Thing::Desktop, Thing::Size, Thing::Place, Thing::Screen] {
        asks(&mut window, Asked::Add(firefox, thing));
    }

    assert_eq!(
        rules(&window)[0].ruled,
        Ruled {
            desktop: Some(OnDesktop::One(3)),
            size: Some(Large {
                width: 1280,
                height: 800
            }),
            opens_at: Some(OpensAt::Place { x: 320, y: 140 }),
            screen: Some("HDMI-A-1".to_owned()),
            ..Ruled::default()
        }
    );
}

#[test]
fn what_is_typed_and_slid_is_kept_back_until_the_person_is_done() {
    let mut window = window(six_rules());

    let spotify = id(&window, 0);

    asks(&mut window, Asked::Open(spotify));

    for title in ["M", "Mi", "Mini"] {
        asks(
            &mut window,
            Asked::Write(spotify, Edit::new(|rule| rule.title = title.to_owned())),
        );
    }

    assert_eq!(rules(&window)[0].title, "Mini");
    assert!(window.app().0.window_rules.waiting.is_some());

    asks(&mut window, Asked::Open(spotify));

    assert!(window.app().0.window_rules.waiting.is_none());
    assert_eq!(rules(&window)[0].title, "Mini");
}

#[test]
fn what_was_written_by_hand_is_still_there_after_the_page_changed_the_rules() {
    let folder = env::temp_dir().join(format!("vde-settings-rules-{}", process::id()));
    let path = folder.join("settings.toml");
    let by_hand = "# for the music\n[[rules]]\nprogram = \"spotify\"\nof-the-future = 1\n\n\
                   # the browser\n[[rules]]\nprogram = \"org.mozilla.firefox\" # mine\n";

    fs::create_dir_all(&folder).unwrap();
    fs::write(&path, by_hand).unwrap();

    let settings = Settings::read(&path).unwrap();
    let mut desk = Desk::default();
    let mut app = app(settings);
    let kept = path.clone();

    app.keep_by(move || Lock::on(&kept), &desk);

    let (spotify, firefox) = (app.window_rules.ids[0], app.window_rules.ids[1]);

    app.window_rules_asked(Asked::Add(firefox, Thing::OnTop), &mut desk);
    app.window_rules_asked(
        Asked::Write(spotify, Edit::new(|rule| rule.title = "Mini".to_owned())),
        &mut desk,
    );
    app.commit_the_rule(&mut desk);
    app.window_rules_asked(
        Asked::Carry(firefox, vde_toolkit::Shuffle::To(0)),
        &mut desk,
    );
    app.window_rules_asked(
        Asked::Carry(firefox, vde_toolkit::Shuffle::LetGo),
        &mut desk,
    );
    drop(app.keeper.take());

    let text = fs::read_to_string(&path).unwrap();
    let written = Settings::read(&path).unwrap();
    let at = |said: &str| {
        text.find(said)
            .unwrap_or_else(|| panic!("{said} in {text}"))
    };

    assert!(at("# the browser") < at("# for the music"), "{text}");
    assert!(text.contains("of-the-future = 1"), "{text}");
    assert!(text.contains("\"org.mozilla.firefox\" # mine"), "{text}");
    assert_eq!(written.rules[0].ruled.stays_on_top, Some(true));
    assert_eq!(written.rules[1].title, "Mini");

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_rule_is_turned_moved_and_deleted_by_keys_and_the_delete_is_taken_back() {
    let mut window = window(six_rules());

    let spotify = id(&window, 0);

    asks(&mut window, Asked::Open(spotify));
    strikes(&mut window, Key::Escape, Modifiers::NONE);

    assert_eq!(window.app().0.window_rules.open(), None);

    strikes(&mut window, Key::Letter(' '), Modifiers::NONE);

    assert!(!rules(&window)[0].is_on);

    strikes(&mut window, Key::Down, Modifiers::ALT);

    assert_eq!(programs_of(&window)[..2], [FIREFOX, "spotify"]);

    strikes(&mut window, Key::Up, Modifiers::NONE);
    strikes(&mut window, Key::Letter(' '), Modifiers::NONE);

    assert!(!rules(&window)[0].is_on);

    strikes(&mut window, Key::Delete, Modifiers::NONE);

    assert_eq!(rules(&window).len(), 5);
    assert_eq!(programs_of(&window)[0], "spotify");

    asks(&mut window, Asked::Undo);

    assert_eq!(rules(&window).len(), 6);
    assert_eq!(programs_of(&window)[..2], [FIREFOX, "spotify"]);
}

#[test]
fn a_rule_that_is_dragged_past_another_is_written_where_it_is_let_go() {
    let mut window = window(six_rules());

    let first = lies(&window, &id(&window, 0).key());
    let third = lies(&window, &id(&window, 2).key());
    let across = first.x + first.width / 3.0;

    moves_to(&mut window, (across, first.y + first.height / 2.0));
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });

    for y in [first.y + 40.0, third.y + third.height - 4.0] {
        moves_to(&mut window, (across, y));
    }

    assert!(window.app().0.window_rules.carried.is_some());

    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert!(window.app().0.window_rules.carried.is_none());
    assert_eq!(
        programs_of(&window)[..3],
        [FIREFOX, "org.keepassxc.KeePassXC", "spotify"]
    );
    assert_eq!(window.app().0.window_rules.open(), None);
}

#[test]
fn a_rule_dragged_below_what_is_seen_goes_on_down_the_list() {
    let many = (0..40)
        .map(|number| rule(&format!("program {number}"), everything()))
        .collect();
    let mut window = window(many);

    let first = lies(&window, &id(&window, 0).key());
    let across = first.x + first.width / 3.0;

    moves_to(&mut window, (across, first.y + first.height / 2.0));
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    moves_to(&mut window, (across, 900.0));

    for tick in 1..=400 {
        window.waits(std::time::Duration::from_millis(20 * tick));
    }

    window.points(Pointed::Released {
        button: PointerButton::Left,
    });

    assert_eq!(rules(&window).last().unwrap().program, "program 0");
    assert_eq!(rules(&window)[0].program, "program 1");
}

#[test]
fn where_the_open_windows_are_not_told_none_is_offered_to_be_picked() {
    let mut window = window(Vec::new());
    let reads = |window: &mut Offscreen<Stage>, words: &str| {
        window.reads_aloud().iter().any(|read| read == words)
    };
    let withheld = running::sighting(Err(wayland::Error::NotOffered {
        interface: "vde_lookout_v1",
    }));

    assert!(reads(&mut window, words::rules_pick()));

    asks(&mut window, Asked::Looked(withheld));

    assert!(window.app().0.window_rules.running.is_empty());
    assert!(!reads(&mut window, words::rules_pick()));
    assert!(reads(&mut window, words::rules_windows_unseen()));

    asks(&mut window, Asked::Looked(Sighting::Windows(Vec::new())));

    assert!(reads(&mut window, words::rules_pick()));
    assert!(!reads(&mut window, words::rules_windows_unseen()));
}

#[test]
fn a_new_rule_goes_to_the_end_and_one_the_program_already_has_is_opened_instead() {
    let mut window = window(six_rules());

    asks(
        &mut window,
        Asked::New("org.example.terminal".to_owned(), None),
    );

    assert_eq!(rules(&window).len(), 7);
    assert_eq!(programs_of(&window)[6], "org.example.terminal");
    assert_eq!(window.app().0.window_rules.open(), Some(id(&window, 6)));

    asks(&mut window, Asked::New("Spotify".to_owned(), None));

    assert_eq!(rules(&window).len(), 7);
    assert_eq!(window.app().0.window_rules.open(), Some(id(&window, 0)));

    asks(&mut window, Asked::New(FIREFOX.to_owned(), None));

    assert_eq!(rules(&window).len(), 8);
}

#[test]
fn the_rules_asked_for_from_a_window_are_opened_with_what_it_has_now_and_nothing_set() {
    let mut window = window(Vec::new());
    let wanted = format!("{FIREFOX} Picture-in-Picture");

    window.app_mut().0.window_rules.wanted = Some(wanted);

    let open = window.app().0.window_rules.running.clone();

    asks(&mut window, Asked::Looked(Sighting::Windows(open)));

    assert_eq!(programs_of(&window), [FIREFOX]);
    assert!(rules(&window)[0].ruled.is_empty());
    assert_eq!(window.app().0.window_rules.open(), Some(id(&window, 0)));
    assert!(window.app().0.window_rules.as_it_is.is_some());
}

#[test]
fn a_program_that_is_gone_keeps_its_name_and_is_not_taken_for_gone_before_the_programs_are_known() {
    let mut app = app(with(vec![rule("org.example.gone", Ruled::default())]));

    assert_eq!(name_of(&app, "org.example.gone"), "org.example.gone");
    assert_eq!(name_of(&app, "discord.desktop"), "Discord");

    app.shortcuts.programs.clear();

    assert_eq!(name_of(&app, "discord"), "discord");
}

#[test]
fn a_number_typed_for_a_size_is_taken_once_it_is_large_enough() {
    let mut window = window(six_rules());

    let firefox = id(&window, 1);
    let width = |window: &Offscreen<Stage>| rules(window)[1].ruled.size.map(|size| size.width);

    asks(&mut window, Asked::Open(firefox));

    for (text, expected) in [("6", 480), ("64", 480), ("640", 640), ("640x", 640)] {
        asks(&mut window, Asked::Type(super::WIDTH, text.to_owned()));

        assert_eq!(width(&window), Some(expected), "{text}");
    }
}

#[test]
fn control_and_n_opens_the_choice_of_a_program_and_typing_and_enter_take_one() {
    let mut window = window(six_rules());

    window.raises_what_opens();
    strikes(&mut window, Key::Letter('n'), Modifiers::CONTROL);

    assert!(window.raised().is_some());

    for letter in "term".chars() {
        window.types(&KeyEvent {
            text: letter.to_string(),
            ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
        });
    }

    strikes(&mut window, Key::Enter, Modifiers::NONE);

    assert_eq!(programs_of(&window).last(), Some(&"org.example.terminal"));
    assert_eq!(window.raised(), None);
}

#[test]
fn every_state_of_the_page_is_reached_by_keys_and_nothing_on_it_is_without_words() {
    let states: [(&str, Vec<Rule>, Option<usize>); 3] = [
        ("closed", six_rules(), None),
        ("open", vec![rule(FIREFOX, everything())], Some(0)),
        (
            "nothing set",
            vec![rule(FIREFOX, Ruled::default())],
            Some(0),
        ),
    ];

    for (name, rules, open) in states {
        let settings = with(rules);
        let measure = Measure::like(1.0, 8.0, 17.0);

        let mut window = staged(&settings, measure);

        window.is_sized(1100, 2600);

        if let Some(open) = open {
            let open = id(&window, open);

            asks(&mut window, Asked::Open(open));
        }

        let walked = window.walks_by_keys();

        assert_eq!(walked.nameless, Vec::<String>::new(), "{name}");
        assert_eq!(walked.unreached, Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_hundred_rules_are_shown_and_one_opened_far_down_is_scrolled_into_view() {
    let many = (0..100)
        .map(|number| rule(&format!("program {number}"), everything()))
        .collect();
    let mut window = window(many);

    let last = id(&window, 99);

    asks(&mut window, Asked::Open(last));
    window.waits(std::time::Duration::from_secs(1));

    let row = lies(&window, &last.key());

    assert!(row.y >= 0.0 && row.bottom() <= 760.0, "{row:?}");
}

#[test]
fn nothing_on_the_page_is_wider_than_a_window_of_six_hundred_and_forty() {
    let long = Rule {
        title: LONG.to_owned(),
        ..rule("org.example.gimp", everything())
    };
    let mut window = window(vec![long]);

    window.is_sized(640, 1600);

    let first = id(&window, 0);

    asks(&mut window, Asked::Open(first));

    for thing in Thing::ALL {
        let cross = lies(&window, &key_of_the_sign(thing));

        assert!(
            cross.right() <= 640.0 && cross.x >= 236.0,
            "{thing:?} {cross:?}"
        );
    }
}

fn keeps(renderer: &Renderer, window: &mut Offscreen<Stage>, name: &str) {
    let pixels = window.pictured(renderer).unwrap();
    let path = PathBuf::from(PICTURES).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(path).unwrap()).unwrap();

    if let Some(pixels) = window.pictured_raised(renderer).unwrap() {
        let path = PathBuf::from(PICTURES).join(format!("{name}-popup.png"));

        write_a_png(&pixels, File::create(path).unwrap()).unwrap();
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_page_of_the_window_rules_is_drawn_in_every_state() {
    fs::create_dir_all(PICTURES).unwrap();

    let renderer = Renderer::open(None).unwrap();

    for (look, appearance, language, width) in [
        ("dark", Appearance::Dark, Language::English, 1060),
        ("light", Appearance::Light, Language::English, 1060),
        ("narrow", Appearance::Dark, Language::English, 640),
        ("right-to-left", Appearance::Dark, Language::Arabic, 1060),
    ] {
        let drawn = |rules: Vec<Rule>, height: u32| {
            let mut settings = with(rules);

            settings.appearance = appearance;
            settings.language = Some(language);
            vde_words::settle(settings.language);

            let measure = Offscreen::<Stage>::measure_of(&renderer, &settings);
            let mut window = staged(&settings, measure);

            window.is_sized(width, height);
            window.raises_what_opens();
            window
        };
        let keep = |window: &mut Offscreen<Stage>, state: &str| {
            keeps(&renderer, window, &format!("{look}-{state}"));
        };

        let mut window = drawn(six_rules(), 760);

        keep(&mut window, "list");

        let row = lies(&window, &id(&window, 2).key());

        moves_to(
            &mut window,
            (row.x + row.width / 2.0, row.y + row.height / 2.0),
        );
        keep(&mut window, "pointed");

        window.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        });
        moves_to(
            &mut window,
            (row.x + row.width / 2.0, row.y + row.height * 2.2),
        );
        keep(&mut window, "dragged");

        let mut window = drawn(six_rules(), 760);

        let firefox = id(&window, 1);

        asks(&mut window, Asked::Open(firefox));
        keep(&mut window, "open");

        window.says(Message::WindowRules(Asked::Choose));
        keep(&mut window, "choose");
        strikes(&mut window, Key::Escape, Modifiers::NONE);

        presses_at_the_leaf(&mut window, MORE);
        keep(&mut window, "more");

        let mut window = drawn(vec![rule("spotify", Ruled::default())], 760);

        let open = window.app().0.window_rules.running.clone();

        window.app_mut().0.window_rules.wanted = Some(open[1].identifier.clone());
        asks(&mut window, Asked::Looked(Sighting::Windows(open)));
        keep(&mut window, "from-window");

        let mut window = drawn(six_rules(), 760);

        asks(&mut window, Asked::Looked(Sighting::Withheld));
        keep(&mut window, "unseen");

        window.says(Message::WindowRules(Asked::Choose));
        keep(&mut window, "unseen-choose");

        let mut window = drawn(Vec::new(), 760);

        asks(&mut window, Asked::Looked(Sighting::Withheld));
        keep(&mut window, "unseen-empty");

        let mut window = drawn(vec![rule(FIREFOX, everything())], 1500);

        let open = id(&window, 0);

        asks(&mut window, Asked::Open(open));
        keep(&mut window, "everything");

        presses_at_the_leaf(&mut window, OPENING);
        keep(&mut window, "opens-as");

        let states = vec![
            Rule {
                title: LONG.to_owned(),
                ..rule("org.example.gimp", everything())
            },
            rule("org.example.gone", Ruled::default()),
            Rule {
                windows: Kinds::Dialogs,
                ..rule(
                    "mpv",
                    Ruled {
                        screen: Some("DP-9".to_owned()),
                        ..Ruled::default()
                    },
                )
            },
            rule("steam", Ruled::default()),
        ];
        let mut window = drawn(states, 760);

        let last = id(&window, 3);

        asks(&mut window, Asked::Delete(last));
        keep(&mut window, "states");

        let mut window = drawn(Vec::new(), 760);

        keep(&mut window, "empty");

        window.says(Message::WindowRules(Asked::Choose));
        keep(&mut window, "empty-choose");
    }

    vde_words::settle(Some(Language::English));
}

fn presses_at_the_leaf(window: &mut Offscreen<Stage>, leaf: &'static str) {
    window.raises(leaf);

    if leaf == MORE {
        window.says(Message::WindowRules(Asked::Point(Thing::Black)));
    }
}

#[test]
fn a_press_on_add_setting_opens_the_list_of_settings() {
    let settings = with(vec![rule("mpv", Ruled::default())]);
    let mut window = staged(&settings, Measure::like(1.0, 8.0, 17.0));

    window.is_sized(1000, 700);
    window.raises_what_opens();

    let first = id(&window, 0);

    asks(&mut window, Asked::Open(first));

    assert_eq!(window.raised(), None);

    presses(&mut window, "window rule add");

    assert!(window.raised().is_some());
}

#[test]
fn the_page_is_named_window_rules_and_has_a_new_rule_on_control_and_n() {
    let app = app(with(Vec::new()));
    let chords: Vec<Option<Chord>> = app
        .commands()
        .into_iter()
        .map(|command| command.chord)
        .collect();

    assert_eq!(app.page(), "Window rules");
    assert_eq!(
        chords,
        [Some(Chord::new(Modifiers::CONTROL, Key::Letter('n')))]
    );
    assert!(app.leaf_opens_above(MORE));
    assert!(!app.leaf_opens_above(CHOOSING));
}
