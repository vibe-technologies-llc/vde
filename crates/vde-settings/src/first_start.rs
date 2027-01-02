#[cfg(test)]
mod tests;

use std::{
    io,
    process::{Child, Command},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use vde_config::{Clipboard, Console, Does, FirstStart, Page, Settings, StartPage};
use vde_core::{Chord, Edge, Key, Modifiers};
use vde_dates::Place;
use vde_start::name_of_a_page;
use vde_status::{Heeded, Tidings};
use vde_theme::{Appearance, Theme};
use vde_toolkit::{
    App, Area, Desk, Drawn, Element, Ground, Leaf, Place as Lies, Room, Setting, Text, Tone,
    Typing,
    config::Settings as Worn,
    in_a_card::{self, CardRow},
    widgets::{Icon, Size},
};
use vde_words::Language;

use crate::{
    Message, SettingsApp,
    error::Result,
    pages::{
        accent, appearance, defaults,
        keyboard::{self, LAYOUT},
        rest,
    },
    sheet::{Change, Row, Sheet, field, laid},
    words,
};

pub const ASKED_BY: &str = "--first-start";

type Used = (String, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Keyboard,
    Network,
    Look,
    Apps,
    Privacy,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Turn(Answer),
    Tried(String),
    FoldUp,
    Start,
}

pub struct Welcome {
    app: SettingsApp,
    opened: Option<Answer>,
    layouts_before: Vec<Used>,
    tried: String,
    has_asked_for_a_network: bool,
    tall: f32,
    has_started: Arc<AtomicBool>,
}

impl From<Asked> for Message {
    fn from(asked: Asked) -> Self {
        Self::FirstStart(asked)
    }
}

impl Answer {
    const ALL: [Self; 5] = [
        Self::Keyboard,
        Self::Network,
        Self::Look,
        Self::Apps,
        Self::Privacy,
    ];

    const fn icon(self) -> Icon {
        match self {
            Self::Keyboard => Icon::Keys,
            Self::Network => Icon::Strong,
            Self::Look => Icon::Palette,
            Self::Apps => Icon::Open,
            Self::Privacy => Icon::Shield,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Keyboard if Language::CAN_BE_CHOSEN => words::first_language_and_keyboard(),
            Self::Keyboard => words::first_keyboard(),
            Self::Network => Page::Network.name(),
            Self::Look => words::first_look(),
            Self::Apps => Page::Defaults.name(),
            Self::Privacy => words::first_privacy(),
        }
    }
}

impl Welcome {
    fn of(settings: Settings) -> Self {
        Self {
            layouts_before: settings.keyboard.layouts(),
            app: SettingsApp {
                settings,
                place: Place::of_the_time_zone(),
                is_kept: true,
                ..SettingsApp::default()
            },
            opened: None,
            tried: String::new(),
            has_asked_for_a_network: false,
            tall: f32::INFINITY,
            has_started: Arc::default(),
        }
    }

    fn asked(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Turn(answer) => {
                self.opened = Some(answer).filter(|answer| self.opened != Some(*answer));
            }

            Asked::Tried(text) => self.tried = text,

            Asked::FoldUp => {
                if self.opened.take().is_none() {
                    desk.close();
                }
            }

            Asked::Start => {
                self.has_started.store(true, Ordering::Release);
                desk.close();
            }
        }
    }

    fn minds_the_network(&mut self) {
        if self.needs_a_network() {
            if !self.has_asked_for_a_network && self.opened.is_none() {
                self.opened = Some(Answer::Network);
            }

            self.has_asked_for_a_network = true;
        } else if self.app.connections.is_joined() && self.has_asked_for_a_network {
            self.has_asked_for_a_network = false;
            self.opened = self.opened.filter(|answer| *answer != Answer::Network);
        }
    }

    fn needs_a_network(&self) -> bool {
        self.app.connections.could_join_a_network()
    }

    fn answers(&self) -> impl Iterator<Item = Answer> {
        let knows_the_network = self.app.connections.knows_the_network();

        Answer::ALL
            .into_iter()
            .filter(move |answer| *answer != Answer::Network || knows_the_network)
    }

    fn told(&self, answer: Answer) -> (String, Tone) {
        let told = match answer {
            Answer::Keyboard => self.languages_told(),

            Answer::Network => match self.app.connections.name_of_the_network() {
                Some("") => words::first_connected().to_owned(),
                Some(name) => name.to_owned(),
                None => return (words::first_not_connected().to_owned(), Tone::Warning),
            },

            Answer::Look => self.look_told(),
            Answer::Apps => apps_told(&defaults::names_worth_telling(&self.app)),
            Answer::Privacy => words::first_nothing_is_sent().to_owned(),
        };

        (told, Tone::Faint)
    }

    fn languages_told(&self) -> String {
        let layout = self
            .layouts_used()
            .first()
            .map(|layout| keyboard::name_of(layout, &self.app.choices.layouts));
        let spoken = Language::CAN_BE_CHOSEN.then(|| self.spoken().own_name().to_owned());

        spoken
            .into_iter()
            .chain(layout)
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn look_told(&self) -> String {
        let settings = &self.app.settings;
        let theme = if settings.day.follows {
            words::appearance_follow_day()
        } else if settings.appearance == Appearance::Dark {
            words::appearance_dark()
        } else {
            words::appearance_light()
        };

        match settings.panel.edge {
            Edge::Bottom => words::first_look_bottom(theme),
            Edge::Top => words::first_look_top(theme),
            Edge::Left => words::first_look_left(theme),
            Edge::Right => words::first_look_right(theme),
        }
    }

    fn spoken(&self) -> Language {
        self.app.settings.language.unwrap_or_else(vde_words::spoken)
    }

    fn row(&self, answer: Answer) -> Element<Message> {
        const TALL: f32 = 42.0;
        const BESIDE: f32 = 12.0;
        const BETWEEN: u16 = 12;
        const WIDEST_ANSWER: f32 = 330.0;

        let is_open = self.opened == Some(answer);
        let name = answer.name();
        let (told, tone) = self.told(answer);

        let (sign, named, caret) = if is_open {
            (Tone::Accent, in_a_card::bold_words(name, ""), Icon::Up)
        } else {
            (Tone::Faint, in_a_card::words(name, ""), Icon::Down)
        };

        let parts = vec![
            in_a_card::sign(answer.icon(), sign),
            named,
            Element::at_most(WIDEST_ANSWER, Element::toned(told.clone(), tone)),
            in_a_card::small_sign(caret, Tone::Faint),
        ];

        Element::from(Area {
            least: TALL,
            around: (BESIDE, 0.0),
            means: Some(Asked::Turn(answer).into()),
            ..Area::of(format!("answer {answer:?}"), Element::apart(BETWEEN, parts))
        })
        .called(format!("{name}, {told}"))
    }

    fn opened(&self, answer: Answer) -> Element<Message> {
        const UNDER_THE_NAMES: Room = Room {
            before: 42.0,
            after: 12.0,
            above: 4.0,
            below: 12.0,
        };

        let held = match answer {
            Answer::Keyboard => self.layouts(),
            Answer::Network => self.app.connections.view_of_the_network(),
            Answer::Look => self.looks(),
            Answer::Apps => on_a_card(&self.app, |_| defaults::worth_asking_for(&self.app)),
            Answer::Privacy => on_a_card(&self.app, privacy),
        };

        Element::gliding(
            format!("opened {answer:?}"),
            Element::with_room(UNDER_THE_NAMES, held),
        )
    }

    fn layouts(&self) -> Element<Message> {
        let used = self.layouts_used();
        let choices = self.layouts_offered(&used).into_iter().map(|layout| {
            let name = keyboard::name_of(&layout, &self.app.choices.layouts);
            let is_first = used.first() == Some(&layout);

            CardRow {
                named: Some(name.clone()),
                means: Some(Message::Change(keyboard::first(layout, used.clone()))),
                ..CardRow::of(
                    format!("layout {name}"),
                    vec![in_a_card::radio(is_first), in_a_card::words(name, "")],
                )
            }
            .view()
        });
        let another = CardRow {
            means: Some(Message::Ready),
            ..CardRow::of(
                "another layout",
                vec![
                    in_a_card::sign_of(16.0, Icon::Plus, Tone::Faint),
                    Element::toned(words::keyboard_add_layout(), Tone::Faint),
                    Element::Spread,
                ],
            )
        }
        .view()
        .raises(LAYOUT);

        let rows = self.languages().into_iter().chain(choices).chain([another]);

        Element::stacked(vec![
            in_a_card::card("layouts", rows.collect()),
            Element::gap(8.0),
            Element::Typing(Typing {
                entered: Some(Asked::Start.into()),
                ..field("tried", &self.tried, words::first_try_it(), |text| {
                    Asked::Tried(text).into()
                })
            }),
        ])
    }

    fn languages(&self) -> Option<Element<Message>> {
        Language::CAN_BE_CHOSEN.then(|| {
            let spoken = self.spoken();
            let options = Language::OFFERED
                .into_iter()
                .map(|language| {
                    let change = Change::by(move |settings| settings.language = Some(language));

                    (language.own_name().to_owned(), change.into())
                })
                .collect();
            let chosen = Language::OFFERED
                .iter()
                .position(|language| *language == spoken);

            in_a_card::setting(Element::setting(
                words::first_language(),
                "",
                Setting::Choice { options, chosen },
                None,
            ))
        })
    }

    fn layouts_used(&self) -> Vec<Used> {
        let own = self.app.settings.keyboard.layouts();

        if own.is_empty() {
            Console::here().layouts()
        } else {
            own
        }
    }

    fn layouts_offered(&self, used: &[Used]) -> Vec<Used> {
        const MOST: usize = 4;

        let of_the_person = self
            .app
            .settings
            .language
            .or_else(|| Language::of_a_locale(&vde_words::locale_for("LC_MESSAGES")))
            .unwrap_or_default();
        let guessed = match of_the_person {
            Language::English => ["us", "gb", "de", "pl"],
            Language::German => ["de", "at", "ch", "us"],
            Language::Polish => ["pl", "us", "gb", "de"],
            Language::Arabic => ["ara", "us", "gb", "de"],
        };
        let guessed = guessed.map(|layout| (layout.to_owned(), String::new()));
        let mut known = [used, &self.layouts_before].concat();

        known.sort();
        known.dedup();

        let others = known.iter().filter(|layout| !guessed.contains(layout));
        let mut offered: Vec<Used> = others.cloned().collect();

        for layout in guessed.iter() {
            if offered.len() < MOST || known.contains(layout) {
                offered.push(layout.clone());
            }
        }

        offered
    }

    fn looks(&self) -> Element<Message> {
        const TALL: f32 = 104.0;

        let edges = vec![
            (words::edge_bottom().to_owned(), Edge::Bottom),
            (words::edge_top().to_owned(), Edge::Top),
            (words::edge_left().to_owned(), Edge::Left),
            (words::edge_right().to_owned(), Edge::Right),
        ];

        Element::stacked(vec![
            appearance::looks_to_pick(&self.app, TALL),
            Element::gap(14.0),
            on_a_card(&self.app, |sheet| {
                vec![
                    accent::row(sheet, &self.app, accent::Offers::OfTheWallpaper),
                    sheet.drops(Page::Panel.name(), "", edges, |settings| {
                        &mut settings.panel.edge
                    }),
                ]
            }),
        ])
    }

    fn head(&self) -> Element<Message> {
        const AROUND: Room = Room {
            before: 24.0,
            after: 24.0,
            above: 24.0,
            below: 16.0,
        };

        let about = if self.needs_a_network() {
            words::first_only_the_network()
        } else {
            words::first_everything_is_ready()
        };

        Element::with_room(
            AROUND,
            Element::stacked(vec![
                Element::Text(Text {
                    text: words::first_welcome().to_owned(),
                    size: Size::Large,
                    tone: Tone::Plain,
                    is_bold: true,
                }),
                Element::gap(2.0),
                Element::toned(about, Tone::Faint),
            ]),
        )
    }

    fn rows(&self) -> Element<Message> {
        const AROUND: Room = Room {
            before: 12.0,
            after: 12.0,
            above: 6.0,
            below: 10.0,
        };
        const BESIDES_THE_ROWS: f32 = 200.0;

        let rows = self
            .answers()
            .flat_map(|answer| {
                let opened = (self.opened == Some(answer)).then(|| self.opened(answer));

                [Element::gliding(format!("{answer:?}"), self.row(answer))]
                    .into_iter()
                    .chain(opened)
            })
            .collect();
        let rows = Element::with_room(AROUND, Element::stacked(rows));

        Element::no_taller_than(self.tall - BESIDES_THE_ROWS, "answers", rows)
    }
}

fn apps_told(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, other] => words::first_two_apps(one, other),
        [one, other, more @ ..] => words::first_several_apps(more.len() as u64, one, other),
    }
}

fn on_a_card(app: &SettingsApp, rows: impl FnOnce(&mut Sheet) -> Vec<Row>) -> Element<Message> {
    let mut sheet = Sheet::of(&app.settings);

    let rows = rows(&mut sheet);

    sheet.card("", None, rows);
    laid(sheet.groups)
}

fn rule() -> Element<Message> {
    const THIN: f32 = 1.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: THIN,
        draw: Rc::new(|within, on| on.fill(within, on.wear.raised, 0.0)),
    })
}

fn privacy(sheet: &mut Sheet) -> Vec<Row> {
    vec![
        sheet.switch_between(
            words::first_key_clipboard(),
            words::first_clipboard_about(),
            (0, Clipboard::default().keeps),
            |settings| &mut settings.clipboard.keeps,
        ),
        sheet.switch(
            name_of_a_page(StartPage::Recent),
            words::first_recent_about(),
            |settings| &mut settings.start.recent_files,
        ),
        sheet.switch(
            words::first_sharing(),
            words::first_sharing_about(),
            |settings| &mut settings.captures.asks,
        ),
        rest::locks_with_the_screens(sheet),
    ]
}

impl App for Welcome {
    type Message = Message;

    fn title(&self) -> String {
        words::first_start().to_owned()
    }

    fn place(&self) -> Lies {
        Lies::Overlay
    }

    fn appearance(&self) -> Option<Appearance> {
        self.app.appearance()
    }

    fn theme(&self, desktop: Theme) -> Theme {
        self.app.theme(desktop)
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Err(error) = FirstStart::is_shown() {
            eprintln!("vde-settings: the first start will be shown again: {error}");
        }

        self.app.begin_for_the_first_start(desk);
    }

    fn settled(&mut self, settings: &Worn, desk: &mut Desk<Message>) {
        self.app.settled(settings, desk);
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let is_another = self.tall != height;

        self.tall = height;
        self.app.is_fitted(width, height) || is_another
    }

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 640.0;
        const FOOT: f32 = 54.0;
        const BESIDE: f32 = 24.0;

        let above = Element::from(Area {
            ground: Ground::AboveTheFoot,
            ..Area::of(
                "answers",
                Element::stacked(vec![self.head(), rule(), self.rows()]),
            )
        });
        let foot = Element::from(Area {
            least: FOOT,
            around: (BESIDE, 0.0),
            ..Area::of(
                "foot",
                Element::row(vec![
                    in_a_card::small(words::first_again(), Tone::Faint),
                    Element::Spread,
                    Element::main_button(words::first_begin(), Asked::Start.into()),
                ]),
            )
        });

        let card = Element::from(Area {
            ground: Ground::Window,
            ..Area::of("welcome", Element::stacked(vec![above, foot]))
        });

        Element::column(vec![
            Element::Spread,
            Element::row(vec![
                Element::Spread,
                Element::at_most(WIDE, card),
                Element::Spread,
            ]),
            Element::Spread,
        ])
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.app.leaf(name)
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        self.app.is_a_list(leaf)
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, desk: &mut Desk<Message>) {
        self.app.leaf_turned(name, is_open, desk);
    }

    fn commands(&self) -> Vec<vde_toolkit::Command<Message>> {
        let alone = |key| Chord::new(Modifiers::NONE, key);
        let fold_up = vde_toolkit::Command::new(
            Icon::Close,
            vde_words::common::close(),
            Asked::FoldUp.into(),
        )
        .on(alone(Key::Escape));
        let start =
            vde_toolkit::Command::new(Icon::Check, words::first_begin(), Asked::Start.into())
                .on(alone(Key::Enter));

        [fold_up]
            .into_iter()
            .chain((!self.needs_a_network()).then_some(start))
            .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::FirstStart(asked) => self.asked(asked, desk),
            message => self.app.update(message, desk),
        }

        self.minds_the_network();
    }
}

fn keys_worth_knowing(settings: &Settings) -> String {
    let first_of = |does| settings.keys.of(does).first().map(ToString::to_string);

    [
        (words::first_key_menu(), Some("Super".to_owned())),
        (words::first_key_clipboard(), first_of(Does::Clipboard)),
        (words::first_key_emoji(), first_of(Does::Emoji)),
        (words::first_key_picture(), first_of(Does::Picture)),
        (words::first_key_windows(), first_of(Does::ShowAllWindows)),
    ]
    .into_iter()
    .filter_map(|(name, keys)| Some(words::first_key_told(keys?, name)))
    .collect::<Vec<_>>()
    .join("\n")
}

fn tell_the_keys_worth_knowing() -> Result<()> {
    const SETTINGS: &str = "settings";

    let (heeds, heeded) = mpsc::channel();
    let tidings = Tidings {
        program: words::first_start().to_owned(),
        icon: "vde-settings".to_owned(),
        title: words::first_good_to_know().to_owned(),
        body: keys_worth_knowing(&Settings::load()?),
        ..Tidings::default()
    };

    tidings.told_with_answers(
        "vde-settings",
        vec![(SETTINGS, words::first_open_settings().to_owned())],
        move |answer| {
            let _ = heeds.send(answer);
        },
    );

    if let Ok(Heeded::Answered { .. } | Heeded::Pressed { .. }) = heeded.recv()
        && let Err(error) = the_settings()
            .and_then(|mut settings| settings.args(["--page", Page::Keyboard.id()]).spawn())
    {
        eprintln!("vde-settings: the settings did not open: {error}");
    }

    Ok(())
}

fn the_settings() -> io::Result<Command> {
    std::env::current_exe().map(Command::new)
}

pub fn show() -> Result<()> {
    let welcome = Welcome::of(Settings::load()?);
    let has_started = Arc::clone(&welcome.has_started);

    vde_toolkit::run(welcome)?;

    if has_started.load(Ordering::Acquire) {
        tell_the_keys_worth_knowing()?;
    }

    Ok(())
}

pub fn begin() -> io::Result<Child> {
    the_settings()?.arg(ASKED_BY).spawn()
}
