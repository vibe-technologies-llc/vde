use std::{
    io,
    process::{Child, Command},
    rc::Rc,
};

use vde_config::{Console, Does, FirstStart, Settings};
use vde_core::{Chord, Edge, Key, Modifiers};
use vde_dates::Place;
use vde_theme::{Appearance, Theme};
use vde_toolkit::{
    App, Area, Desk, Drawn, Element, Leaf, Place as Lies, Shown, Sign, Tone, Typing, Wide,
    config::Settings as Worn,
    widgets::{Along, Glider, Icon, Rect, draw_chords},
};
use vde_words::Language;

use crate::{
    Message, SettingsApp,
    error::Result,
    large,
    pages::{
        accent, appearance,
        keyboard::{self, LAYOUT},
    },
    sheet::{Change, Row, Sheet},
    words,
};

pub const ASKED_BY: &str = "--first-start";

type Used = (String, String);

const ROW: f32 = 38.0;
const BESIDE_A_ROW: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Language,
    Keyboard,
    Look,
    Taskbar,
    Network,
    End,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Back,
    Next,
    Skip,
    Tried(String),
}

pub struct Welcome {
    app: SettingsApp,
    step: Step,
    before: Settings,
    tried: String,
    asks_for_a_network: bool,
}

impl From<Asked> for Message {
    fn from(asked: Asked) -> Self {
        Self::FirstStart(asked)
    }
}

impl Step {
    const ALL: [Self; 6] = [
        Self::Language,
        Self::Keyboard,
        Self::Look,
        Self::Taskbar,
        Self::Network,
        Self::End,
    ];

    fn is_asked(self, asks_for_a_network: bool) -> bool {
        match self {
            Self::Language => Language::CAN_BE_CHOSEN,
            Self::Network => asks_for_a_network,
            Self::Keyboard | Self::Look | Self::Taskbar | Self::End => true,
        }
    }

    fn first() -> Self {
        if Self::Language.is_asked(false) {
            Self::Language
        } else {
            Self::Keyboard
        }
    }

    fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Language => (words::first_language(), words::first_language_about()),
            Self::Keyboard => (words::first_keyboard(), words::first_keyboard_about()),
            Self::Look => (words::first_look(), words::first_look_about()),
            Self::Taskbar => (words::first_taskbar(), words::first_taskbar_about()),
            Self::Network => (words::first_network(), words::first_network_about()),
            Self::End => (words::first_end(), words::first_end_about()),
        }
    }

    fn put_back(self, before: &Settings) -> Option<Change> {
        let before = before.clone();

        Some(match self {
            Self::Language => Change::by(move |settings| settings.language = before.language),

            Self::Keyboard => {
                Change::by(move |settings| settings.keyboard = before.keyboard.clone())
            }

            Self::Look => Change::by(move |settings| {
                settings.appearance = before.appearance;
                settings.day = before.day;
                settings.accent = before.accent;
                settings.wallpaper.accent = before.wallpaper.accent;
            }),

            Self::Taskbar => Change::by(move |settings| settings.panel = before.panel.clone()),
            Self::Network | Self::End => return None,
        })
    }
}

impl Welcome {
    fn of(settings: Settings) -> Self {
        Self {
            before: settings.clone(),
            app: SettingsApp {
                settings,
                place: Place::of_the_time_zone(),
                is_kept: true,
                ..SettingsApp::default()
            },
            step: Step::first(),
            tried: String::new(),
            asks_for_a_network: false,
        }
    }

    fn steps(&self) -> impl DoubleEndedIterator<Item = Step> + Clone {
        let asks_for_a_network = self.asks_for_a_network;

        Step::ALL
            .into_iter()
            .filter(move |step| step.is_asked(asks_for_a_network))
    }

    fn turn(&mut self, step: Option<Step>) {
        if let Some(step) = step {
            self.step = step;
            self.before = self.app.settings.clone();
        }
    }

    fn goes_back(&mut self, desk: &mut Desk<Message>) {
        let before = self.steps().take_while(|step| *step != self.step).last();

        if before.is_none() {
            desk.close();
        }

        self.turn(before);
    }

    fn goes_on(&mut self, desk: &mut Desk<Message>) {
        let next = self.steps().skip_while(|step| *step != self.step).nth(1);

        if next.is_none() {
            desk.close();
        }

        self.turn(next);
    }

    fn asked(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Back => self.goes_back(desk),
            Asked::Next => self.goes_on(desk),
            Asked::Tried(text) => self.tried = text,

            Asked::Skip => {
                if self.app.settings != self.before
                    && let Some(change) = self.step.put_back(&self.before)
                {
                    self.app.update(Message::Change(change), desk);
                }

                self.goes_on(desk);
            }
        }
    }

    fn body(&self) -> Element<Message> {
        match self.step {
            Step::Language => self.languages(),
            Step::Keyboard => self.layouts(),
            Step::Look => self.looks(),
            Step::Taskbar => self.taskbar(),

            Step::Network => {
                const TALLEST: f32 = 270.0;

                let view = self.app.connections.view_of_the_network();

                Element::no_taller_than(TALLEST, "networks", view)
            }

            Step::End => self.keys_worth_knowing(),
        }
    }

    fn languages(&self) -> Element<Message> {
        let spoken = self.app.settings.language.unwrap_or_else(vde_words::spoken);

        Element::stacked(
            Language::OFFERED
                .into_iter()
                .map(|language| {
                    let change = Change::by(move |settings| settings.language = Some(language));

                    chosen_from(
                        language.own_name(),
                        None,
                        language == spoken,
                        Message::Change(change),
                    )
                })
                .collect(),
        )
    }

    fn layouts(&self) -> Element<Message> {
        let used = self.layouts_used();
        let mut rows: Vec<Element<Message>> = self
            .layouts_offered(&used)
            .into_iter()
            .map(|layout| {
                let name = keyboard::name_of(&layout, &self.app.choices.layouts);
                let is_first = used.first() == Some(&layout);

                chosen_from(
                    &name,
                    Some(Icon::Keys),
                    is_first,
                    Message::Change(keyboard::first(layout, used.clone())),
                )
            })
            .collect();

        rows.push(
            Element::from(Area {
                least: ROW,
                around: (BESIDE_A_ROW, 0.0),
                means: Some(Message::Ready),
                ..Area::of(
                    "another-layout",
                    Element::row(vec![
                        Element::icon(Icon::Plus, None),
                        Element::toned(words::keyboard_add_layout(), Tone::Faint),
                    ]),
                )
            })
            .raises(LAYOUT),
        );

        Element::column(vec![
            Element::stacked(rows),
            Element::around(BESIDE_A_ROW, 0.0, self.a_field_to_try()),
        ])
    }

    fn a_field_to_try(&self) -> Element<Message> {
        Element::Typing(Typing {
            key: "tried".to_owned(),
            text: self.tried.clone(),
            unless_typed: words::first_try_it().to_owned(),
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(|text| Asked::Tried(text).into()),
            entered: Some(Asked::Next.into()),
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
        let mut known = [used, &self.before.keyboard.layouts()].concat();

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
        let mut sheet = Sheet::of(&self.app.settings);

        let rows = vec![accent::row(&mut sheet, &self.app, accent::Offers::OfTheWallpaper).element];

        Element::column(vec![
            Element::around(BESIDE_A_ROW, 0.0, appearance::looks(&self.app.settings)),
            Element::around(BESIDE_A_ROW, 0.0, Element::Rows(rows)),
        ])
    }

    fn taskbar(&self) -> Element<Message> {
        const TALL: f32 = 70.0;

        let mut sheet = Sheet::of(&self.app.settings);
        let is_on_dark = self.app.settings.appearance == Appearance::Dark;
        let now = self.app.settings.panel.edge;

        let edges = [
            (words::edge_bottom(), Edge::Bottom),
            (words::edge_top(), Edge::Top),
            (words::edge_left(), Edge::Left),
            (words::edge_right(), Edge::Right),
        ]
        .map(|(name, edge)| {
            let change = Change::by(move |settings| settings.panel.edge = edge);

            Element::Shown(Shown {
                name: name.to_owned(),
                tall: TALL,
                draw: appearance::desk_with_its_bar(edge, is_on_dark),
                is_chosen: edge == now,
                is_open: false,
                means: Some(Message::Change(change)),
                menu: None,
            })
        });
        let shown = [
            (words::icons(), vde_config::Buttons::Icons),
            (
                words::panel_name_of_the_active(),
                vde_config::Buttons::OnlyTheActive,
            ),
            (words::panel_names(), vde_config::Buttons::Names),
        ];
        let is_upright = matches!(now, Edge::Left | Edge::Right);
        let floats = sheet.switch(
            words::panel_floats(),
            words::panel_floats_about(),
            |settings| &mut settings.panel.floats,
        );

        let shown_by = (!is_upright).then(|| {
            sheet.choice(words::panel_show_windows_by(), "", &shown, |settings| {
                &mut settings.panel.buttons
            })
        });
        let rows = [Some(floats), shown_by]
            .into_iter()
            .flatten()
            .map(|row: Row| row.element)
            .collect();

        Element::column(vec![
            Element::around(BESIDE_A_ROW, 0.0, Element::row(edges.into())),
            Element::around(BESIDE_A_ROW, 0.0, Element::Rows(rows)),
        ])
    }

    fn keys_worth_knowing(&self) -> Element<Message> {
        let keys = &self.app.settings.keys;
        let first_of = |does| keys.of(does).first().map(ToString::to_string);

        let mut rows: Vec<Element<Message>> = [
            (words::first_key_menu(), Some("super".to_owned())),
            (words::first_key_clipboard(), first_of(Does::Clipboard)),
            (words::first_key_emoji(), first_of(Does::Emoji)),
            (words::first_key_picture(), first_of(Does::Picture)),
            (words::first_key_windows(), first_of(Does::ShowAllWindows)),
        ]
        .into_iter()
        .filter_map(|(name, chord)| Some(told_with_its_keys(name, chord?)))
        .collect();

        rows.push(Element::around(
            BESIDE_A_ROW,
            14.0,
            Element::prose(words::first_again(), Tone::Faint),
        ));
        Element::stacked(rows)
    }

    fn can_be_gone_on_from(&self) -> bool {
        self.step != Step::Network || self.app.connections.is_joined()
    }

    fn foot(&self) -> Element<Message> {
        const AT_EACH_SIDE: f32 = 186.0;
        const TALL: f32 = 36.0;

        let is_at_the_end = self.step == Step::End;
        let goes_back = (self.step != Step::first()).then(|| Element::Quiet {
            text: words::first_back().to_owned(),
            means: Some(Asked::Back.into()),
            is_small: false,
        });
        let side = |key: &str, inner| {
            Element::from(Area {
                wide: Wide::Fixed(AT_EACH_SIDE),
                ..Area::of(key, inner)
            })
        };
        let answers = if is_at_the_end {
            vec![Element::main_button(
                words::first_begin(),
                Asked::Next.into(),
            )]
        } else {
            let skips = Element::button(words::first_skip(), Asked::Skip.into());
            let goes_on = self
                .can_be_gone_on_from()
                .then(|| Element::main_button(words::first_next(), Asked::Next.into()));

            [skips].into_iter().chain(goes_on).collect()
        };

        let foot = Element::row(vec![
            side("foot-before", Element::row(goes_back.into_iter().collect())),
            self.dots(),
            side("foot-after", Element::answers(answers)),
        ]);

        Element::from(Area {
            least: TALL,
            ..Area::of("foot", foot)
        })
    }

    fn dots(&self) -> Element<Message> {
        const TALL: f32 = 28.0;
        const DOT: f32 = 6.0;
        const LONG: f32 = 18.0;
        const BETWEEN: f32 = 6.0;

        let now = self.steps().position(|step| step == self.step);
        let many = self.steps().count();

        Element::Drawn(Drawn {
            wide: None,
            tall: TALL,
            draw: Rc::new(move |within, on| {
                let (dot, long, between) = (on.of(DOT), on.of(LONG), on.of(BETWEEN));

                let whole = dot * (many - 1) as f32 + long + between * (many - 1) as f32;
                let mut left = (within.x + (within.width - whole) / 2.0).round();

                let mut lit = None;

                for place in 0..many {
                    let is_now = now == Some(place);
                    let is_behind = now.is_some_and(|now| place < now);
                    let width = if is_now { long } else { dot };
                    let ink = if is_behind {
                        on.wear.faint
                    } else {
                        on.wear.line
                    };
                    let rect = Rect::new(
                        left,
                        (within.y + (within.height - dot) / 2.0).round(),
                        width,
                        dot,
                    );

                    if is_now {
                        lit = Some(rect);
                    } else {
                        on.fill(rect, ink, dot / 2.0);
                    }

                    left += width + between;
                }

                if let Some(lit) = lit {
                    let accent = on.wear.accent;

                    on.gliding(Glider::Section, Along::Across, lit, accent, dot / 2.0);
                }
            }),
        })
    }
}

fn chosen_from(
    name: &str,
    icon: Option<Icon>,
    is_chosen: bool,
    means: Message,
) -> Element<Message> {
    let sign = icon.map(|icon| Element::icon(icon, None));
    let tick = is_chosen.then(|| Element::Sign(Sign::of(Icon::Check)));

    Element::from(Area {
        least: ROW,
        around: (BESIDE_A_ROW, 0.0),
        is_chosen,
        means: Some(means),
        ..Area::of(
            format!("first-start:{name}"),
            Element::row(
                sign.into_iter()
                    .chain([Element::text(name), Element::Spread])
                    .chain(tick)
                    .collect(),
            ),
        )
    })
}

fn told_with_its_keys(name: &str, chord: String) -> Element<Message> {
    const ROOM_FOR_KEYS: f32 = 150.0;
    const RADIUS: f32 = 5.0;

    let keys = Element::Drawn(Drawn {
        wide: Some(ROOM_FOR_KEYS),
        tall: ROW,
        draw: Rc::new(move |within, on| {
            let (behind, radius) = (on.wear.line, on.of(RADIUS));

            draw_chords(&[&chord], within, behind, radius, on);
        }),
    });

    Element::around(
        BESIDE_A_ROW,
        0.0,
        Element::row(vec![Element::text(name), Element::Spread, keys]),
    )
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

    fn page(&self) -> String {
        format!("{:?}", self.step)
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

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 520.0;
        const TALL_BODY: f32 = 296.0;

        let (title, about) = self.step.title();

        let head = Element::stacked(vec![
            large(title),
            Element::gap(4.0),
            Element::prose(about, Tone::Faint),
        ]);
        let body = Element::from(Area {
            least: TALL_BODY,
            is_from_the_top: true,
            ..Area::of(format!("body:{:?}", self.step), self.body())
        });

        let page = Element::tab_of(
            "steps",
            (self.step as usize, format!("{:?}", self.step)),
            Element::column(vec![Element::around(BESIDE_A_ROW, 8.0, head), body]),
        );
        let card = Element::card(Element::column(vec![page, self.foot()]));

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

        vec![
            vde_toolkit::Command::new(Icon::Undo, words::first_back(), Asked::Back.into())
                .on(alone(Key::Escape)),
            vde_toolkit::Command::new(Icon::Check, words::first_next(), Asked::Next.into())
                .on(alone(Key::Enter)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::FirstStart(asked) => self.asked(asked, desk),
            message => self.app.update(message, desk),
        }

        if self.step < Step::Network {
            self.asks_for_a_network = self.app.connections.could_join_a_network();
        }
    }
}

pub fn show() -> Result<()> {
    Ok(vde_toolkit::run(Welcome::of(Settings::load()?))?)
}

pub fn begin() -> io::Result<Child> {
    Command::new(std::env::current_exe()?).arg(ASKED_BY).spawn()
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        path::Path,
        time::Duration,
    };

    use vde_config::Settings;
    use vde_core::Edge;
    use vde_picture::write_a_png;
    use vde_theme::Appearance;
    use vde_toolkit::{App, Desk, Offscreen, Wish, render::Renderer};
    use vde_words::Language;

    use super::{Asked, Step, Welcome};
    use crate::{Message, sheet::Change};

    fn welcome(settings: Settings) -> (Welcome, Desk<Message>) {
        (Welcome::of(settings), Desk::default())
    }

    fn used(name: &str) -> (String, String) {
        (name.to_owned(), String::new())
    }

    #[test]
    fn it_goes_through_its_pages_and_then_closes_and_asks_for_a_network_only_where_there_is_none() {
        for asks_for_a_network in [false, true] {
            let (mut welcome, mut desk) = welcome(Settings::default());
            let mut seen = vec![welcome.step];

            while desk.wishes().is_empty() {
                welcome.asks_for_a_network = asks_for_a_network;
                welcome.goes_on(&mut desk);
                seen.push(welcome.step);
            }

            seen.dedup();

            assert_eq!(seen.contains(&Step::Network), asks_for_a_network);
            assert_eq!(seen.last(), Some(&Step::End));
            assert_eq!(seen.len(), welcome.steps().count());
            assert_eq!(desk.wishes(), [Wish::Close]);
        }
    }

    #[test]
    fn a_language_is_asked_for_only_while_there_is_more_than_one() {
        let (welcome, _) = welcome(Settings::default());

        assert_eq!(
            welcome.steps().any(|step| step == Step::Language),
            Language::CAN_BE_CHOSEN
        );
        assert_eq!(welcome.steps().next(), Some(welcome.step));
    }

    #[test]
    fn going_back_keeps_what_was_chosen_and_closes_from_the_first_page() {
        let (mut welcome, mut desk) = welcome(Settings::default());
        let to_the_left = Change::by(|settings| settings.panel.edge = Edge::Left);

        welcome.turn(Some(Step::Taskbar));
        welcome.update(Message::Change(to_the_left), &mut desk);

        for step in [Step::Look, Step::Keyboard] {
            welcome.update(Asked::Back.into(), &mut desk);

            assert_eq!(welcome.step, step);
        }

        assert_eq!(welcome.app.settings.panel.edge, Edge::Left);
        assert!(desk.wishes().is_empty());

        welcome.update(Asked::Back.into(), &mut desk);

        assert_eq!(desk.wishes(), [Wish::Close]);
    }

    #[test]
    fn what_is_skipped_is_as_it_was_and_what_was_chosen_before_it_stays() {
        let (mut welcome, mut desk) = welcome(Settings::default());
        let was = welcome.app.settings.clone();
        let changes = [
            Change::by(|settings| settings.keyboard.layout = Some("pl".to_owned())),
            Change::by(|settings| settings.appearance = Appearance::Light),
            Change::by(|settings| settings.panel.edge = Edge::Top),
        ];

        for change in changes {
            welcome.update(Message::Change(change), &mut desk);

            assert_ne!(welcome.app.settings, was);

            welcome.update(Asked::Skip.into(), &mut desk);

            assert_eq!(welcome.app.settings, was);
        }

        let (mut welcome, _) = self::welcome(Settings::default());
        let to_polish = Change::by(|settings| settings.keyboard.layout = Some("pl".to_owned()));

        welcome.update(Message::Change(to_polish), &mut desk);
        welcome.update(Asked::Next.into(), &mut desk);
        welcome.update(Asked::Skip.into(), &mut desk);

        assert_eq!(welcome.app.settings.keyboard.layout.as_deref(), Some("pl"));
    }

    #[test]
    fn the_layouts_offered_go_by_the_language_hold_all_that_are_used_and_stay_where_they_are() {
        let german = Settings {
            language: Some(Language::German),
            ..Settings::default()
        };
        let (welcome, _) = welcome(german);
        let offered = welcome.layouts_offered(&[used("it")]);

        assert_eq!(offered[..2], [used("it"), used("de")]);
        assert_eq!(offered.len(), 4);
        assert_eq!(welcome.layouts_offered(&[used("de"), used("it")]), offered);

        let mut started_with_italian = welcome;

        started_with_italian.before.keyboard.layout = Some("it".to_owned());

        assert_eq!(started_with_italian.layouts_offered(&[used("de")]), offered);

        let many = ["us", "it", "fr", "es", "pt"].map(used);
        let offered = started_with_italian.layouts_offered(&many);

        assert!(many.iter().all(|layout| offered.contains(layout)));
    }

    #[test]
    fn a_network_can_only_be_gone_on_from_once_there_is_one() {
        let (mut welcome, _) = welcome(Settings::default());

        assert!(welcome.can_be_gone_on_from());

        welcome.turn(Some(Step::Network));

        assert!(!welcome.can_be_gone_on_from());
    }

    #[test]
    #[ignore = "draws with a graphics card and is looked at by a person"]
    fn every_step_is_drawn_to_look_at() {
        const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

        fs::create_dir_all(INTO).unwrap();

        let renderer = Renderer::open_to_draw().unwrap();

        for (look, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            for step in Step::ALL {
                let settings = Settings {
                    appearance,
                    ..Settings::default()
                };
                let app = Welcome {
                    step,
                    asks_for_a_network: true,
                    ..Welcome::of(settings.clone())
                };
                let measure = Offscreen::<Welcome>::measure_of(&renderer, &settings);

                let mut window = Offscreen::of(app, &settings, measure);

                window.waits(Duration::from_secs(1));

                let pixels = window.pictured(&renderer).unwrap();
                let path = Path::new(INTO).join(format!("{look}-first-start-{step:?}.png"));

                write_a_png(&pixels, File::create(path).unwrap()).unwrap();
            }
        }
    }
}
