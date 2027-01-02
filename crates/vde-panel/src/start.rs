use std::{env, path::PathBuf, rc::Rc};

use vde_core::Picture;
use vde_programs::{Dress, Entry as Program, Group, Mimes, Shelf, Used, own_folder};
use vde_search::{Does, Ending, Finding, Learned, OwnFile, Search, away_from};
use vde_status::{Leaving, Ongoing};
use vde_toolkit::{
    BarButton, Drawn, Element, End, Item, Leads, Leaf, Many, Menus, Parted, Plate, Quick, Room,
    Text, Tone, Typing,
    config::{Page, Settings, StartButton, StartLists, StartPlace},
    sheet::Change,
    widgets::{Entry, Icon, Ink, Size},
};
use vde_words::common;

use crate::{Message, faces::Known, menus::turns_to, words};

pub const NAME: &str = "start";

const ASIDE: f32 = 8.0;
const ROW: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Pinned,
    All,
}

#[derive(Clone, Debug)]
pub struct Lately {
    pub file: OwnFile,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug)]
pub struct Place {
    pub kind: StartPlace,
    pub path: PathBuf,
}

impl Pane {
    const fn key(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Asked {
    Typed(String),
    Shown(Pane),
    First,
    End(Option<Ending>),
    Learned(Learned),
    Used(Used),
    Lately(Vec<Lately>, Vec<Place>),
}

#[derive(Debug, Default)]
pub struct Start {
    programs: Rc<Vec<Known>>,
    used: Used,
    known: Vec<Program>,
    lately: Vec<Lately>,
    places: Vec<Place>,
    pub search: Search,
    pane: Option<Pane>,
    ending: Option<Ending>,
}

impl Start {
    pub fn learn(&mut self, programs: Vec<Known>) {
        self.known = programs
            .iter()
            .filter_map(|known| known.entry.clone())
            .collect();
        self.programs = Rc::new(programs);
    }

    pub fn begin(&mut self, told: impl Fn(Learned) + Clone + Send + 'static) {
        self.search.begin(told);
        self.pane = None;
        self.ending = None;
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Used(used) => self.used = used,

            Asked::Lately(lately, places) => {
                self.lately = lately;
                self.places = places;
            }

            Asked::Typed(_) => self.ending = None,

            Asked::Shown(pane) => {
                self.search.clear();
                self.pane = Some(pane);
            }

            Asked::End(ending) => self.ending = ending,

            Asked::Learned(learned) => self.search.learn(learned),
            Asked::First => {}
        }
    }

    pub fn first(&self) -> Option<Message> {
        if let Some(sum) = self.search.sum() {
            return Some(meant_by(sum.does));
        }

        let program = self
            .sought()
            .first()
            .and_then(|place| self.programs[*place].entry.clone())
            .map(|entry| Message::Begin(Box::new(entry)));

        program.or_else(|| {
            Some(meant_by(
                self.search.found(&self.known).into_iter().next()?.does,
            ))
        })
    }

    pub fn leaf(&self, settings: &Settings, going_on: &[Ongoing]) -> Leaf<Message> {
        let (wide, tallest) = settings.start.size();
        let files_and_places = self.files_and_places(settings);
        let (body, beside) = if self.is_searching() {
            let (left, right) = self.found(settings);

            (
                left,
                right.or_else(|| files_and_places.map(|_| Element::Spread)),
            )
        } else {
            (self.programs_shown(settings), files_and_places)
        };

        Leaf {
            view: Element::parted(Parted {
                head: self.head(going_on),
                body,
                beside: self.question(going_on).or(beside),
                foot: self.foot(settings),
            }),
            wide: wide as f32,
            tallest: tallest as f32,
        }
    }

    pub fn turned(&self, settings: &Settings, by: isize) -> Option<Asked> {
        if self.is_searching() || !self.search.typed().is_empty() {
            return None;
        }

        let next = if (by > 0) == (settings.start.lists != StartLists::AllFirst) {
            Pane::All
        } else {
            Pane::Pinned
        };

        (has_both_lists(settings) && self.pane(settings) != next).then_some(Asked::Shown(next))
    }

    fn is_searching(&self) -> bool {
        self.search.is_going_on()
    }

    fn pane(&self, settings: &Settings) -> Pane {
        let is_bare = || self.pinned(settings).is_empty() && self.most_used(settings).is_empty();

        match settings.start.lists {
            StartLists::OnlyPinned => Pane::Pinned,
            StartLists::OnlyAll => Pane::All,
            StartLists::AllFirst => self.pane.unwrap_or(Pane::All),
            StartLists::PinnedFirst if self.pane.is_none() && is_bare() => Pane::All,
            StartLists::PinnedFirst => self.pane.unwrap_or(Pane::Pinned),
        }
    }

    fn placed<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Vec<usize> {
        ids.filter_map(|id| {
            self.programs
                .iter()
                .position(|known| known.entry.as_ref().is_some_and(|entry| entry.id == id))
        })
        .collect()
    }

    fn pinned(&self, settings: &Settings) -> Vec<usize> {
        self.placed(settings.start.pinned.iter().map(String::as_str))
    }

    fn most_used(&self, settings: &Settings) -> Vec<usize> {
        let most = self.used.most(settings.start.most_used as usize);

        self.placed(most.into_iter())
    }

    fn group_of(&self, place: usize) -> Option<Group> {
        self.programs[place].entry.as_ref().map(|entry| entry.group)
    }

    pub fn own(&self, id: &str) -> Option<&Program> {
        self.programs
            .iter()
            .filter_map(|known| known.entry.as_ref())
            .find(|entry| entry.id == id)
    }

    fn sought(&self) -> Vec<usize> {
        let mut found: Vec<(u32, f64, usize)> = self
            .programs
            .iter()
            .enumerate()
            .filter_map(|(place, known)| {
                let entry = known.entry.as_ref()?;

                Some((
                    away_from((&entry.name, &entry.about, &entry.id), self.search.sought())?,
                    -self.used.weight_of(&entry.id),
                    place,
                ))
            })
            .collect();

        found.sort_by(|one, other| {
            one.0
                .cmp(&other.0)
                .then(one.1.total_cmp(&other.1))
                .then(one.2.cmp(&other.2))
        });
        found.into_iter().map(|(_, _, place)| place).collect()
    }

    pub fn backs_out(&self) -> Option<Message> {
        let is_typed_into = !self.search.typed().is_empty();

        self.ending
            .map(|_| Asked::End(None))
            .or_else(|| is_typed_into.then(|| Asked::Typed(String::new())))
            .map(Message::Start)
    }

    fn entered(&self, going_on: &[Ongoing]) -> Message {
        self.ending
            .filter(|ending| {
                ending
                    .question_while(going_on, self.search.are_others_in())
                    .can_be_done
            })
            .map_or(Message::Start(Asked::First), Message::End)
    }

    fn head(&self, going_on: &[Ongoing]) -> Element<Message> {
        const AROUND: Room = Room {
            before: 12.0,
            after: 12.0,
            above: 10.0,
            below: 10.0,
        };

        Element::with_room(
            AROUND,
            Element::Typing(Typing {
                key: NAME.to_owned(),
                text: self.search.typed().to_owned(),
                unless_typed: words::type_to_search().to_owned(),
                icon: Some(Icon::Search),
                takes_the_keys: true,
                is_wide: true,
                selects: None,
                typed: Rc::new(|typed| Message::Start(Asked::Typed(typed))),
                entered: Some(self.entered(going_on)),
            }),
        )
    }

    fn programs_shown(&self, settings: &Settings) -> Element<Message> {
        let shown = self.pane(settings);
        let turns =
            |name: &str, pane| turns_to(name, shown == pane, Message::Start(Asked::Shown(pane)));
        let mut panes = vec![
            turns(words::pinned(), Pane::Pinned),
            turns(words::all_programs(), Pane::All),
        ];

        if settings.start.lists == StartLists::AllFirst {
            panes.reverse();
        }

        panes.push(Element::Spread);

        let switch = Element::with_room(
            Room {
                before: ASIDE,
                after: ASIDE,
                above: 10.0,
                below: 2.0,
            },
            Element::with_one_mark(
                "lists of programs",
                Element::close(vec![Element::row(panes)]),
            ),
        );

        let content = match shown {
            Pane::Pinned => self.kept(settings),

            Pane::All => {
                let all = (0..self.programs.len()).collect();

                scrolled("all", vec![self.lettered(all, settings)])
            }
        };

        if has_both_lists(settings) {
            let is_first = (shown == Pane::All) == (settings.start.lists == StartLists::AllFirst);

            Element::stacked(vec![
                switch,
                Quick::Arriving(shown.key(), usize::from(!is_first), content).into(),
            ])
        } else {
            content
        }
    }

    fn kept(&self, settings: &Settings) -> Element<Message> {
        let (pinned, most) = (self.pinned(settings), self.most_used(settings));
        let mut parts = Vec::new();

        if pinned.is_empty() {
            parts.push(Element::around(
                ASIDE,
                4.0,
                Element::prose(words::right_click_to_keep(), Tone::Faint),
            ));
        } else {
            parts.push(self.listed(pinned, settings));
        }

        if !most.is_empty() {
            parts.push(named(words::used_most()));
            parts.push(self.listed(most, settings));
        }

        scrolled("pinned", parts)
    }

    fn files_and_places(&self, settings: &Settings) -> Option<Element<Message>> {
        let mut parts = Vec::new();

        if !self.lately.is_empty() {
            parts.push(named(words::recent_files()));
            parts.push(Element::close(
                self.lately.iter().map(Lately::shown).collect(),
            ));
        }

        let places: Vec<Element<Message>> = settings
            .start
            .places
            .iter()
            .filter_map(|kind| Some(row_of_a_place(*kind, self.leads_to(*kind)?)))
            .collect();

        if !places.is_empty() {
            parts.push(named(words::places()));
            parts.push(Element::close(places));
        }

        (!parts.is_empty()).then(|| scrolled("files and places", parts))
    }

    fn leads_to(&self, kind: StartPlace) -> Option<Message> {
        if kind == StartPlace::Settings {
            return Some(Message::Begin(Box::new(self.own("vde-settings")?.clone())));
        }

        let place = self.places.iter().find(|place| place.kind == kind)?;

        Some(Message::OpenTheFile(place.path.clone()))
    }

    fn found(&self, settings: &Settings) -> (Element<Message>, Option<Element<Message>>) {
        let programs = self.sought();
        let sum = self.search.sum();

        let mut is_first = true;

        let mut is_led_to = move || std::mem::take(&mut is_first);

        let mut left = Vec::new();
        let mut done = Vec::new();
        let mut files = Vec::new();
        let mut pages = Vec::new();

        left.extend(sum.map(|sum| told_of(sum, is_led_to())));

        if !programs.is_empty() {
            left.push(named(words::programs()));
            left.push(Element::close(
                programs
                    .into_iter()
                    .map(|place| {
                        let known = &self.programs[place];

                        if is_led_to() {
                            plate(known, settings)
                        } else {
                            let group = self.group_of(place).unwrap_or_default();

                            item(known, group.name(), settings)
                        }
                    })
                    .collect(),
            ));
        }

        for finding in self.search.found(&self.known) {
            let kind = match finding.does {
                Does::OpensAFile(_) => &mut files,
                Does::OpensAPage(_) | Does::ShowsASetting(_) => &mut pages,
                _ => &mut done,
            };

            kind.push(told_of(finding, is_led_to()));
        }

        if !done.is_empty() {
            left.push(named(words::to_do()));
            left.push(Element::close(done));
        }

        let mut right = Vec::new();

        for (name, all) in [(common::files(), files), (common::settings(), pages)] {
            if !all.is_empty() {
                right.push(named(name));
                right.push(Element::close(all));
            }
        }

        if left.is_empty() {
            left.append(&mut right);
        }

        if left.is_empty() {
            left.push(Element::Hollow(
                Icon::Search,
                words::nothing_called_that().to_owned(),
                String::new(),
            ));
        }

        let typed = self.search.typed();

        (
            scrolled(&format!("found {typed}"), left),
            (!right.is_empty()).then(|| scrolled(&format!("found beside {typed}"), right)),
        )
    }

    fn listed(&self, places: Vec<usize>, settings: &Settings) -> Element<Message> {
        let share = settings.text.share() as f32;
        let programs = Rc::clone(&self.programs);
        let settings = Rc::new(settings.clone());

        Element::Many(Many {
            is_a_table: false,
            count: places.len(),
            wide: None,
            tall: ROW * share.max(1.0),
            made: Rc::new(move |at| item(&programs[places[at]], "", &settings)),
            picks: None,
            naming: None,
            named: None,
        })
    }

    fn lettered(&self, places: Vec<usize>, settings: &Settings) -> Element<Message> {
        let share = settings.text.share() as f32;
        let programs = Rc::clone(&self.programs);
        let settings = Rc::new(settings.clone());

        Element::Many(Many {
            is_a_table: false,
            count: places.len(),
            wide: None,
            tall: ROW * share.max(1.0),
            made: Rc::new(move |at| {
                let letter = |at: usize| programs[places[at]].name().map(initial);
                let is_new = at == 0 || letter(at - 1) != letter(at);

                let margin = margin(letter(at).filter(|_| is_new));

                Element::row(vec![margin, item(&programs[places[at]], "", &settings)])
            }),
            picks: None,
            naming: None,
            named: None,
        })
    }

    fn power(&self) -> Menus<Message> {
        const UNTIL_MORE_IS_KNOWN: [Leaving; 2] = [Leaving::Restart, Leaving::TurnOff];

        let possible = match self.search.ends() {
            [] => &UNTIL_MORE_IS_KNOWN,
            possible => possible,
        };
        let switches = self
            .search
            .may_switch_person()
            .then(|| entry(Icon::Person, common::switch_person(), Message::SwitchPerson));

        let ends = possible.iter().copied().map(Ending::Machine).map(|ending| {
            entry(
                ending.icon(),
                ending.name(),
                Message::Start(Asked::End(Some(ending))),
            )
        });
        let all: Vec<Entry<Message>> = switches.into_iter().chain(ends).collect();

        Rc::new(move || vec![all.clone()])
    }

    fn question(&self, going_on: &[Ongoing]) -> Option<Element<Message>> {
        let ending = self.ending?;
        let question = ending.question_while(going_on, self.search.are_others_in());

        let about =
            (!question.about.is_empty()).then(|| Element::prose(question.about, Tone::Faint));
        let refuses = if question.can_be_done {
            common::cancel()
        } else {
            common::close()
        };
        let ends = question
            .can_be_done
            .then(|| Element::main_button(ending.name(), Message::End(ending)));

        let answers = [Element::button(refuses, Message::Start(Asked::End(None)))]
            .into_iter()
            .chain(ends)
            .collect();

        let asks = Element::Prose(Text {
            text: question.asks,
            is_bold: true,
            ..Text::default()
        });
        let parts = [asks]
            .into_iter()
            .chain(about)
            .chain([Element::answers(answers)])
            .collect();

        Some(Element::scrolled(
            "question",
            Element::around(14.0, 14.0, Element::column(parts)),
        ))
    }

    fn foot(&self, settings: &Settings) -> Element<Message> {
        const AROUND: Room = Room {
            before: ASIDE,
            after: ASIDE,
            above: 6.0,
            below: 6.0,
        };

        let has = |button| settings.start.buttons.contains(&button);
        let power = Element::BarButton(BarButton {
            icon: Some(Icon::Power),
            swatch: None,
            text: words::power().to_owned(),
            is_chosen: false,
            is_main: false,
            is_small: true,
            leads: Leads::ToAList,
            means: None,
            menu: Some(self.power()),
        });
        let leaves = Message::Start(Asked::End(Some(Ending::LogOut)));

        let others = [
            (
                StartButton::Settings,
                Icon::Settings,
                common::settings(),
                Message::OpenTheSettings(""),
            ),
            (StartButton::Lock, Icon::Lock, common::lock(), Message::Lock),
            (
                StartButton::LogOut,
                Ending::LogOut.icon(),
                Ending::LogOut.name(),
                leaves,
            ),
        ]
        .into_iter()
        .filter(|(button, ..)| has(*button))
        .map(|(_, icon, told, means)| Element::icon(icon, Some(means)).told(told));

        Element::with_room(
            AROUND,
            Element::row([power, Element::Spread].into_iter().chain(others).collect()),
        )
    }
}

impl Lately {
    pub fn all(settings: &Settings) -> Vec<Self> {
        const MOST: usize = 5;
        const SIDES: [u32; 2] = [20, 48];

        if !settings.start.recent_files {
            return Vec::new();
        }

        let files = vde_search::used_lately(MOST);

        if files.is_empty() {
            return Vec::new();
        }

        let (mimes, mut icons) = (Mimes::load(), Shelf::default());
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == vde_toolkit::theme::Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };

        files
            .into_iter()
            .map(|file| {
                let mime = mimes.of_a_name(&file.name).unwrap_or("text/plain");

                let picture = mimes
                    .icons_of(mime)
                    .iter()
                    .find_map(|icon| icons.icons(&dress).drawn_for(None, icon, &SIDES));

                Self { file, picture }
            })
            .collect()
    }

    fn shown(&self) -> Element<Message> {
        row_of(
            Icon::File,
            self.picture.clone(),
            &self.file.name,
            Message::OpenTheFile(self.file.path.clone()),
        )
        .told(self.file.path.display().to_string())
    }
}

impl Place {
    pub fn all() -> Vec<Self> {
        let of_the_person = |kind| match kind {
            StartPlace::Home => env::home_dir(),
            StartPlace::Desktop => own_folder("XDG_DESKTOP_DIR", "Desktop"),
            StartPlace::Documents => own_folder("XDG_DOCUMENTS_DIR", "Documents"),
            StartPlace::Downloads => own_folder("XDG_DOWNLOAD_DIR", "Downloads"),
            StartPlace::Pictures => own_folder("XDG_PICTURES_DIR", "Pictures"),
            StartPlace::Music => own_folder("XDG_MUSIC_DIR", "Music"),
            StartPlace::Videos => own_folder("XDG_VIDEOS_DIR", "Videos"),
            StartPlace::Settings => None,
        };

        StartPlace::ALL
            .into_iter()
            .filter_map(|kind| {
                let path = of_the_person(kind).filter(|path| path.is_dir())?;

                Some(Self { kind, path })
            })
            .collect()
    }
}

fn told_about(kind: StartPlace) -> (Icon, &'static str) {
    match kind {
        StartPlace::Home => (Icon::House, words::home()),
        StartPlace::Desktop => (Icon::Screen, words::desktop()),
        StartPlace::Documents => (Icon::Page, words::documents()),
        StartPlace::Downloads => (Icon::Fetch, words::downloads()),
        StartPlace::Pictures => (Icon::Image, words::pictures()),
        StartPlace::Music => (Icon::Music, words::music()),
        StartPlace::Videos => (Icon::Strip, words::videos()),
        StartPlace::Settings => (Icon::Settings, common::settings()),
    }
}

fn row_of_a_place(kind: StartPlace, means: Message) -> Element<Message> {
    let (icon, name) = told_about(kind);
    let menu: Menus<Message> = Rc::new(move || {
        let without =
            Change::by(move |settings| settings.start.places.retain(|place| *place != kind));

        vec![vec![
            entry(Icon::EyeShut, words::hide_from_start(), without.into()),
            settings_of_start(),
        ]]
    });

    Element::Item(Item {
        icon: Some(icon),
        picture: None,
        text: name.to_owned(),
        tone: Tone::Plain,
        about: String::new(),
        is_chosen: false,
        means: Some(means),
        menu: Some(menu),
    })
}

fn settings_of_start() -> Entry<Message> {
    entry(
        Icon::Settings,
        words::start_settings(),
        Message::OpenTheSettings(Page::Start.id()),
    )
}

fn has_both_lists(settings: &Settings) -> bool {
    let lists = settings.start.lists;

    lists.has_pinned() && lists.has_all()
}

fn initial(name: &str) -> char {
    name.chars()
        .next()
        .filter(|letter| letter.is_alphabetic())
        .map_or('#', |letter| letter.to_uppercase().next().unwrap_or(letter))
}

fn margin(letter: Option<char>) -> Element<Message> {
    const WIDE: f32 = 18.0;

    let letter = letter.map(String::from).unwrap_or_default();

    Element::Drawn(Drawn {
        wide: Some(WIDE),
        tall: WIDE,
        draw: Rc::new(move |within, on| {
            let ink = Ink::of(on.wear.accent_ink, on.wear.ground).bold_if(true);

            on.middle(within, &letter, ink);
        }),
    })
}

fn named(name: &str) -> Element<Message> {
    Element::with_room(
        Room {
            before: ASIDE,
            after: ASIDE,
            above: 6.0,
            below: 0.0,
        },
        Element::Text(Text {
            text: name.to_owned(),
            size: Size::Small,
            is_bold: true,
            tone: Tone::Faint,
        }),
    )
}

fn row_of(icon: Icon, picture: Option<Picture>, text: &str, means: Message) -> Element<Message> {
    Element::Item(Item {
        icon: Some(icon),
        picture,
        text: text.to_owned(),
        tone: Tone::Plain,
        about: String::new(),
        is_chosen: false,
        means: Some(means),
        menu: None,
    })
}

fn scrolled(key: &str, parts: Vec<Element<Message>>) -> Element<Message> {
    const ABOVE_AND_BELOW: f32 = 4.0;

    let parts = Element::around(ASIDE, ABOVE_AND_BELOW, Element::column(parts));

    Element::scrolled(key, parts)
}

fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn told_of(finding: Finding, is_chosen: bool) -> Element<Message> {
    let says_its_heading = finding.about == common::settings();

    Element::Item(Item {
        icon: Some(finding.icon),
        picture: None,
        text: finding.text,
        tone: Tone::Plain,
        about: if says_its_heading {
            String::new()
        } else {
            finding.about
        },
        is_chosen,
        means: Some(meant_by(finding.does)),
        menu: None,
    })
}

fn meant_by(does: Does) -> Message {
    match does {
        Does::Copies(text) => Message::Copy(text),
        Does::Locks => Message::Lock,
        Does::SwitchesPerson => Message::SwitchPerson,
        Does::Ends(ending) => Message::Start(Asked::End(Some(ending))),
        Does::Begins(program) => Message::Begin(program),
        Does::OpensAPage(page) => Message::OpenTheSettings(page.id()),
        Does::ShowsASetting(setting) => Message::ShowTheSetting(setting),
        Does::OpensAFile(path) => Message::OpenTheFile(path),
        Does::Runs(typed) => Message::RunTyped(typed),
    }
}

fn item(known: &Known, about: &str, settings: &Settings) -> Element<Message> {
    let Some(entry) = &known.entry else {
        return Element::Spread;
    };

    Element::Item(Item {
        icon: Some(Icon::Window),
        picture: known.picture.clone(),
        text: entry.name.clone(),
        tone: Tone::Plain,
        about: about.to_owned(),
        is_chosen: false,
        means: Some(Message::Begin(Box::new(entry.clone()))),
        menu: Some(menu_of(entry, settings)),
    })
    .about_beside()
}

fn plate(known: &Known, settings: &Settings) -> Element<Message> {
    let Some(entry) = &known.entry else {
        return Element::Spread;
    };

    Element::Plate(Plate {
        picture: known.picture.clone(),
        about: entry.about.clone(),
        end: End::Nothing,
        is_chosen: true,
        means: Some(Message::Begin(Box::new(entry.clone()))),
        menu: Some(menu_of(entry, settings)),
        ..Plate::of(Icon::Window, &entry.name)
    })
}

fn menu_of(program: &Program, settings: &Settings) -> Menus<Message> {
    let is_in = |pinned: &[String]| pinned.contains(&program.id);
    let (in_the_menu, on_the_panel) =
        (is_in(&settings.start.pinned), is_in(&settings.panel.pinned));
    let program = program.clone();

    Rc::new(move || {
        let checked = |is_so| if is_so { Icon::Check } else { Icon::Blank };
        let open = vec![entry(
            Icon::Open,
            common::open(),
            Message::Begin(Box::new(program.clone())),
        )];
        let actions = program
            .actions
            .iter()
            .map(|action| {
                let done = Box::new(program.doing(action));

                entry(Icon::Plus, &action.name, Message::Begin(done))
            })
            .collect();
        let kept = vec![
            entry(
                checked(in_the_menu),
                words::keep_at_top(),
                Message::PinToTheMenu(program.id.clone(), !in_the_menu),
            ),
            entry(
                checked(on_the_panel),
                words::keep_on_panel(),
                Message::Pin(program.id.clone(), !on_the_panel),
            ),
        ];

        [open, actions, kept, vec![settings_of_start()]]
            .into_iter()
            .filter(|entries: &Vec<_>| !entries.is_empty())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_programs::{Action, Entry, Group, Kind};
    use vde_search::{Does, Ending, Finding, Learned, OwnFile};
    use vde_status::Leaving;
    use vde_toolkit::{
        Crew, Element, Offscreen,
        config::{Settings, StartButton},
        widgets::{Icon, Measure},
    };
    use vde_words::common;

    use super::{Asked, NAME, Pane, Start, menu_of, told_of};
    use crate::{Message, Panel, faces::Known, words};

    fn entry(name: &str, about: &str, group: Group) -> Entry {
        Entry {
            id: name.to_lowercase(),
            name: name.to_owned(),
            about: about.to_owned(),
            kind: Kind::Other,
            group,
            icon: None,
            window: None,
            command: name.to_lowercase(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn start_with(programs: &[(&str, &str, Group)]) -> Start {
        let mut start = Start::default();

        start.learn(
            programs
                .iter()
                .map(|(name, about, group)| Known {
                    entry: Some(entry(name, about, *group)),
                    picture: None,
                })
                .collect(),
        );
        start
    }

    fn names(start: &Start, places: Vec<usize>) -> Vec<&str> {
        places
            .into_iter()
            .filter_map(|place| start.programs[place].name())
            .collect()
    }

    fn typed(start: &mut Start, text: &str) {
        start.search.seek(text.to_owned(), |_| {});
        start.take(Asked::Typed(text.to_owned()));
    }

    fn file(name: &str) -> OwnFile {
        OwnFile {
            name: name.to_owned(),
            place: "Documents".to_owned(),
            path: format!("/home/alex/Documents/{name}").into(),
        }
    }

    #[test]
    fn another_person_is_offered_among_the_ways_of_leaving_only_where_there_may_be_one() {
        let mut start = Start::default();
        let is_offered = |start: &Start| {
            start.power()()
                .iter()
                .flatten()
                .any(|entry| entry.text == common::switch_person())
        };

        assert!(!is_offered(&start));

        start.take(Asked::Learned(Learned::MaySwitchPerson(true)));

        assert!(is_offered(&start));
    }

    #[test]
    fn power_is_at_the_foot_whatever_the_settings_say_and_before_more_is_known() {
        let mut start = Start::default();
        let mut settings = Settings::default();

        let is_there = |start: &Start, settings: &Settings| {
            format!("{:?}", start.foot(settings)).contains(words::power())
        };
        let ends = |start: &Start| -> Vec<String> {
            start.power()()
                .into_iter()
                .flatten()
                .map(|entry| entry.text)
                .collect()
        };
        let named = |ends: &[Leaving]| -> Vec<String> {
            ends.iter()
                .map(|end| Ending::Machine(*end).name().to_owned())
                .collect()
        };

        for buttons in [
            vec![],
            vec![StartButton::Lock, StartButton::LogOut],
            vec![StartButton::Power],
        ] {
            settings.start.buttons = buttons;

            assert!(is_there(&start, &settings), "{:?}", settings.start.buttons);
        }

        assert_eq!(ends(&start), named(&[Leaving::Restart, Leaving::TurnOff]));

        start.take(Asked::Learned(Learned::Ends(Leaving::ALL.to_vec())));

        assert_eq!(ends(&start), named(&Leaving::ALL));
    }

    #[test]
    fn programs_are_found_by_name_first_and_then_by_what_they_are() {
        let mut start = start_with(&[
            ("Web Browser", "Reads pages", Group::Internet),
            ("Files", "Browses folders", Group::System),
            ("Brow", "", Group::Other),
            ("Notes", "Writes text", Group::Tools),
        ]);

        typed(&mut start, "brow");

        assert_eq!(
            names(&start, start.sought()),
            ["Brow", "Web Browser", "Files"]
        );
        assert!(matches!(start.first(), Some(Message::Begin(program)) if program.name == "Brow"));

        typed(&mut start, "browser notes");

        assert!(start.first().is_none());
    }

    #[test]
    fn it_opens_on_what_is_pinned_and_else_on_all_programs() {
        let mut start = start_with(&[("Notes", "", Group::Tools)]);
        let mut settings = Settings::default();

        assert_eq!(start.pane(&settings), Pane::All);

        settings.start.pinned = vec!["notes".to_owned()];

        assert_eq!(start.pane(&settings), Pane::Pinned);

        start.take(Asked::Shown(Pane::All));

        assert_eq!(start.pane(&settings), Pane::All);
    }

    #[test]
    fn arrows_go_between_what_is_pinned_and_all_programs_until_something_is_typed() {
        let mut start = start_with(&[("Notes", "", Group::Tools), ("Chess", "", Group::Games)]);
        let mut settings = Settings::default();

        settings.start.pinned = vec!["notes".to_owned()];

        for (by, shown) in [
            (1, Some(Pane::All)),
            (1, None),
            (-1, Some(Pane::Pinned)),
            (-1, None),
        ] {
            let turned = start.turned(&settings, by);

            assert_eq!(
                turned.as_ref().map(|asked| match asked {
                    Asked::Shown(pane) => *pane,
                    _ => unreachable!(),
                }),
                shown
            );

            if let Some(turned) = turned {
                start.take(turned);
            }
        }

        typed(&mut start, "no");

        assert!(start.turned(&settings, 1).is_none());
    }

    #[test]
    fn files_and_settings_that_are_found_stand_beside_the_programs() {
        let mut start = start_with(&[("Filelight", "", Group::System)]);

        typed(&mut start, "fi");
        start.take(Asked::Learned(Learned::Files(vec![file("field notes.md")])));

        let (left, right) = start.found(&Settings::default());
        let (left, right) = (format!("{left:?}"), format!("{right:?}"));

        assert!(left.contains("Filelight") && !left.contains("field notes.md"));
        assert!(right.contains("field notes.md") && !right.contains("Filelight"));
    }

    #[test]
    fn what_is_found_without_a_program_stands_where_the_programs_would_and_nothing_says_no_results()
    {
        let mut start = start_with(&[("Notes", "", Group::Tools)]);

        typed(&mut start, "bluetooth");

        let (found, beside) = start.found(&Settings::default());
        let found = format!("{found:?}");

        assert!(found.contains("Bluetooth"));
        assert!(!found.contains(words::nothing_called_that()));
        assert!(beside.is_none());

        typed(&mut start, "zzzz");

        let (found, beside) = start.found(&Settings::default());

        assert!(format!("{found:?}").contains(words::nothing_called_that()));
        assert!(beside.is_none());
    }

    #[test]
    fn enter_opens_a_settings_page_or_a_file_where_no_program_is_called_so() {
        let mut start = start_with(&[("Notes", "", Group::Tools)]);

        typed(&mut start, "bluetooth");

        assert!(matches!(
            start.first(),
            Some(Message::OpenTheSettings("Bluetooth"))
        ));

        typed(&mut start, "firewood");
        start.take(Asked::Learned(Learned::Files(vec![file("firewood.ods")])));

        assert!(matches!(
            start.first(),
            Some(Message::OpenTheFile(path)) if path.ends_with("firewood.ods")
        ));

        typed(&mut start, "firewood list");

        assert!(start.first().is_none());
    }

    #[test]
    fn a_right_click_offers_what_else_the_program_does_and_checks_where_it_is_kept() {
        let mut browser = entry("Browser", "", Group::Internet);
        let mut settings = Settings::default();

        browser.actions = vec![Action {
            name: "New window".to_owned(),
            command: "browser --new-window".to_owned(),
        }];
        settings.start.pinned = vec!["browser".to_owned()];

        let menu = menu_of(&browser, &settings)();
        let said: Vec<Vec<(Icon, &str)>> = menu
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|entry| (entry.icon, entry.text.as_str()))
                    .collect()
            })
            .collect();

        assert_eq!(
            said,
            [
                vec![(Icon::Open, "Open")],
                vec![(Icon::Plus, "New window")],
                vec![(Icon::Check, "Pin to top"), (Icon::Blank, "Pin to taskbar"),],
                vec![(Icon::Settings, "Start menu settings")],
            ]
        );
        assert!(matches!(
            &menu[1][0].means,
            Message::Begin(program) if program.command == "browser --new-window"
        ));
    }

    #[test]
    fn enter_says_yes_to_a_question_and_escape_only_puts_it_away() {
        let mut start = Start::default();

        assert!(matches!(start.entered(&[]), Message::Start(Asked::First)));
        assert!(start.backs_out().is_none());

        start.take(Asked::End(Some(Ending::LogOut)));

        assert!(matches!(start.entered(&[]), Message::End(Ending::LogOut)));
        assert!(matches!(
            start.backs_out(),
            Some(Message::Start(Asked::End(None)))
        ));
    }

    #[test]
    fn escape_clears_what_was_typed_before_it_closes_the_menu() {
        let settings = Settings::default();
        let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
        let measure = Measure::like(1.0, 8.0, 17.0);
        let escape = KeyEvent::pressed(Key::Escape, Modifiers::NONE);

        let mut bar = Offscreen::of(panel, &settings, measure);

        bar.is_sized(900, 48);
        bar.raises_what_opens();
        bar.raises(NAME);
        bar.types(&KeyEvent {
            text: "q".to_owned(),
            ..KeyEvent::pressed(Key::Letter('q'), Modifiers::NONE)
        });

        assert_eq!(bar.app().start.search.typed(), "q");

        bar.types(&escape);

        assert_eq!(bar.app().start.search.typed(), "");
        assert!(bar.raised().is_some());

        bar.types(&KeyEvent {
            text: "w".to_owned(),
            ..KeyEvent::pressed(Key::Letter('w'), Modifiers::NONE)
        });

        assert_eq!(bar.app().start.search.typed(), "w");

        bar.types(&escape);
        bar.types(&escape);

        assert!(bar.raised().is_none());
    }

    #[test]
    fn a_page_of_the_settings_that_is_found_does_not_say_settings_twice() {
        let finding = |about: &str| Finding {
            icon: Icon::Settings,
            text: "Network".to_owned(),
            about: about.to_owned(),
            does: Does::Locks,
        };
        let about = |element| match element {
            Element::Item(item) => item.about,
            other => panic!("no row: {other:?}"),
        };

        assert_eq!(about(told_of(finding(common::settings()), false)), "");
        assert_eq!(about(told_of(finding("Wi-Fi"), false)), "Wi-Fi");
    }

    #[test]
    fn what_was_typed_and_which_list_was_shown_is_forgotten_when_it_closes() {
        let mut start = start_with(&[("Notes", "", Group::Tools)]);
        let settings = Settings::default();

        let before = start.pane(&settings);
        let other = if before == Pane::All {
            Pane::Pinned
        } else {
            Pane::All
        };

        start.take(Asked::Shown(other));
        start.search.seek("no".to_owned(), |_| {});

        assert_eq!(start.pane(&settings), other);

        start.begin(|_| {});

        assert_eq!(start.pane(&settings), before);
        assert!(start.search.typed().is_empty());
    }

    #[test]
    fn a_question_is_gone_when_the_menu_opens_anew() {
        let mut start = Start::default();

        start.take(Asked::End(Some(Ending::Machine(Leaving::Restart))));

        assert_eq!(start.ending, Some(Ending::Machine(Leaving::Restart)));

        start.begin(|_| {});

        assert_eq!(start.ending, None);
    }
}
