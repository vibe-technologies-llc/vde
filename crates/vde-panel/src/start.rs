mod files;
#[cfg(test)]
mod tests;

use std::{env, path::PathBuf, rc::Rc};

use jiff::{Timestamp, ZonedDateTime, civil::Date};
use vde_dates::Dates;
use vde_programs::{Entry as Program, Used, own_folder};
use vde_search::{Does, Ending, Finding, Learned, Search, away_from};
use vde_start::{App, Chosen, File, Hand, Item, Kind, Menu, found, kinds, nothing_called_so};
use vde_status::{Leaving, Ongoing};
use vde_toolkit::{
    BarButton, Element, FieldEnd, Leads, Leaf, Menus, Shuffle, Text, Tone, Typing,
    config::{Settings, StartButton, StartPage, StartPart, StartPlace},
    launched::{Best, FoundRow},
    widgets::{Entry, Icon},
};
use vde_words::common;

pub use self::files::{FilePictures, Lately};
use crate::{Message, faces::Known, words};

pub const NAME: &str = "start";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    All,
    Apps,
    Actions,
    Files,
    Settings,
}

#[derive(Clone, Debug)]
pub struct Place {
    pub kind: StartPlace,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Typed(String),
    Shown(StartPage),
    Sorted(Sort),
    First,
    End(Option<Ending>),
    Learned(Learned),
    Used(Used),
    Lately(Vec<Lately>, Vec<Place>),
    Carried(String, Shuffle),
}

#[derive(Debug, Default)]
pub struct Start {
    programs: Rc<Vec<Known>>,
    apps: Rc<[App]>,
    used: Used,
    known: Vec<Program>,
    lately: Vec<Lately>,
    places: Vec<Place>,
    pub search: Search,
    pub pictures: FilePictures,
    page: Option<StartPage>,
    sort: Sort,
    ending: Option<Ending>,
    carried: Option<Vec<String>>,
}

struct Result {
    sort: Sort,
    icon: Icon,
    picture: Option<vde_core::Picture>,
    name: String,
    about: String,
    does: Message,
    program: Option<Program>,
    is_a_sum: bool,
}

impl Sort {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Apps,
        Self::Actions,
        Self::Files,
        Self::Settings,
    ];

    fn holds(self, other: Self) -> bool {
        self == Self::All || self == other
    }

    const fn icon(self) -> Icon {
        match self {
            Self::All => Icon::Start,
            Self::Apps => Icon::Window,
            Self::Actions => Icon::Command,
            Self::Files => Icon::File,
            Self::Settings => Icon::Settings,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::All => words::all_results(),
            Self::Apps => words::programs(),
            Self::Actions => words::to_do(),
            Self::Files => common::files(),
            Self::Settings => common::settings(),
        }
    }
}

impl Start {
    pub fn learn(&mut self, programs: Vec<Known>) {
        self.known = programs
            .iter()
            .filter_map(|known| known.entry.clone())
            .collect();
        self.apps = programs.iter().filter_map(app_of).collect();
        self.programs = Rc::new(programs);
    }

    pub fn begin(&mut self, told: impl Fn(Learned) + Clone + Send + 'static) {
        self.search.begin(told);
        self.page = None;
        self.sort = Sort::All;
        self.ending = None;
        self.carried = None;
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Used(used) => self.used = used,

            Asked::Lately(lately, places) => {
                self.lately = lately;
                self.places = places;
            }

            Asked::Typed(_) => {
                self.ending = None;
                self.sort = Sort::All;
            }

            Asked::Shown(page) => {
                self.search.clear();
                self.ending = None;
                self.page = Some(page);
            }

            Asked::Sorted(sort) => self.sort = sort,
            Asked::End(ending) => self.ending = ending,
            Asked::Learned(learned) => self.search.learn(learned),
            Asked::First | Asked::Carried(..) => {}
        }
    }

    pub fn first(&self) -> Option<Message> {
        self.results()
            .into_iter()
            .find(|result| self.sort.holds(result.sort))
            .map(|result| result.does)
    }

    pub fn carries(&mut self, settings: &Settings, app: &str, place: usize) {
        let pinned = self
            .carried
            .take()
            .unwrap_or_else(|| settings.start.pinned.clone());
        let shown: Vec<&str> = pinned
            .iter()
            .map(String::as_str)
            .filter(|id| self.own(id).is_some())
            .collect();

        self.carried = Some(moved_among_the_shown(&pinned, &shown, app, place));
    }

    pub const fn lets_go(&mut self) -> Option<Vec<String>> {
        self.carried.take()
    }

    pub fn leaf(&self, settings: &Settings, going_on: &[Ongoing], dates: &Dates) -> Leaf<Message> {
        let start = &settings.start;
        let pinned = self.carried.as_ref().unwrap_or(&start.pinned);
        let files = self.files(dates, &ZonedDateTime::now());

        let menu = Menu {
            start,
            page: self.page(settings),
            pinned: self.apps_called(pinned.iter().map(String::as_str)),
            most_used: if start.parts.contains(&StartPart::MostUsed) {
                self.apps_called(self.used.most(start.most_used as usize).into_iter())
            } else {
                Vec::new()
            },
            all: Rc::clone(&self.apps),
            files: &files,
            share: settings.text.share() as f32,
            can_leave: false,
            search: self.field(going_on, is_narrow(start)),
            power: self.power_button(),
            hands: self.hands(settings),
        };

        let view = if let Some(question) = self.question(going_on) {
            menu.with(menu.pages_and_folders(), question)
        } else if self.is_searching() {
            let results = self.results();

            menu.with(self.sorts(&results), self.found(results))
        } else {
            menu.view()
        };

        Leaf {
            view,
            wide: vde_start::width_of(start),
            tallest: start.size().1 as f32,
        }
    }

    pub fn turned(&self, settings: &Settings, by: isize) -> Option<Asked> {
        if self.is_searching() || !self.search.typed().is_empty() {
            return None;
        }

        let pages = settings.start.shown_pages();
        let now = self.page(settings);

        let place = pages.iter().position(|page| *page == now)?;

        pages
            .get(place.checked_add_signed(by)?)
            .map(|page| Asked::Shown(*page))
    }

    fn is_searching(&self) -> bool {
        self.search.is_going_on()
    }

    fn page(&self, settings: &Settings) -> StartPage {
        let start = &settings.start;

        if let Some(page) = self.page {
            return page;
        }

        let first = start.first_page();
        let has_nothing = first == StartPage::Pinned
            && !start.pinned.iter().any(|id| self.own(id).is_some())
            && start.shown_pages().contains(&StartPage::All);

        if has_nothing { StartPage::All } else { first }
    }

    fn apps_called<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Vec<App> {
        ids.filter_map(|id| self.apps.iter().find(|app| app.id == id).cloned())
            .collect()
    }

    fn files(&self, dates: &Dates, now: &ZonedDateTime) -> Vec<File> {
        self.lately
            .iter()
            .map(|lately| {
                let at = Timestamp::try_from(lately.when).map_or_else(
                    |_| now.clone(),
                    |at| at.to_zoned_datetime(now.time_zone().clone()),
                );
                let (day, told) = day_and_time(&at, now.date(), dates);

                File {
                    name: lately.file.name.clone(),
                    day,
                    about: format!("{} · {told}", lately.file.place),
                    told: lately.file.path.display().to_string(),
                    picture: lately.picture.clone(),
                }
            })
            .collect()
    }

    #[cfg(test)]
    pub fn menu_called(&self, id: &str, settings: &Settings) -> Option<Vec<Vec<Entry<Message>>>> {
        self.own(id).map(|program| menu_of(program, settings)())
    }

    pub fn own(&self, id: &str) -> Option<&Program> {
        self.known.iter().find(|entry| entry.id == id)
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

    fn field(&self, going_on: &[Ongoing], is_narrow: bool) -> Element<Message> {
        let hint = if is_narrow {
            common::search()
        } else {
            words::type_to_search()
        };

        let field = Element::Typing(Typing {
            key: NAME.to_owned(),
            text: self.search.typed().to_owned(),
            unless_typed: hint.to_owned(),
            icon: Some(Icon::Search),
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(|typed| Message::Start(Asked::Typed(typed))),
            entered: Some(self.entered(going_on)),
        });

        if self.search.typed().is_empty() {
            field
        } else {
            field.ended(FieldEnd::Clears(Message::Start(
                Asked::Typed(String::new()),
            )))
        }
    }

    fn hands(&self, settings: &Settings) -> vde_start::Hands<Message> {
        let programs = Rc::clone(&self.programs);
        let lately: Vec<PathBuf> = self
            .lately
            .iter()
            .map(|lately| lately.file.path.clone())
            .collect();
        let places = self.places.clone();
        let settings = Rc::new(settings.clone());

        let begins = move |id: &str| {
            let program = programs
                .iter()
                .filter_map(|known| known.entry.as_ref())
                .find(|entry| entry.id == id)?;

            Some((
                Message::Begin(Box::new(program.clone())),
                menu_of(program, &settings),
            ))
        };

        Rc::new(move |item| match item {
            Item::Of(chosen @ Chosen::Page(page)) => Hand {
                means: Some(Message::Start(Asked::Shown(*page))),
                menu: Some(hidden_or_set_up(chosen)),
                ..Hand::default()
            },

            Item::Of(chosen @ Chosen::Part(_)) => Hand {
                menu: Some(hidden_or_set_up(chosen)),
                ..Hand::default()
            },

            Item::Of(chosen @ Chosen::Button(button)) => Hand {
                means: Some(meant_by_a_button(*button)),
                menu: Some(hidden_or_set_up(chosen)),
                ..Hand::default()
            },

            Item::Of(chosen @ Chosen::Place(place)) => Hand {
                means: if *place == StartPlace::Settings {
                    Some(Message::OpenTheSettings(""))
                } else {
                    places
                        .iter()
                        .find(|known| known.kind == *place)
                        .map(|known| Message::OpenTheFile(known.path.clone()))
                },
                menu: Some(hidden_or_set_up(chosen)),
                ..Hand::default()
            },

            Item::Of(Chosen::App(id)) => {
                let app = id.clone();

                begins(id).map_or_else(Hand::default, |(means, menu)| Hand {
                    means: Some(means),
                    menu: Some(menu),
                    carried: Some(Rc::new(move |shuffle| {
                        Message::Start(Asked::Carried(app.clone(), shuffle))
                    })),
                    is_chosen: false,
                })
            }

            Item::Found(id) => begins(id).map_or_else(Hand::default, |(means, menu)| Hand {
                means: Some(means),
                menu: Some(menu),
                ..Hand::default()
            }),

            Item::File(place) => Hand {
                means: lately
                    .get(*place)
                    .map(|path| Message::OpenTheFile(path.clone())),
                ..Hand::default()
            },

            Item::ClearsTheFiles => Hand {
                means: Some(Message::ForgetRecentFiles),
                ..Hand::default()
            },

            Item::Anywhere => Hand {
                menu: Some(Rc::new(|| vec![vec![settings_of_start()]])),
                ..Hand::default()
            },
        })
    }

    fn results(&self) -> Vec<Result> {
        let sum = self.search.sum().map(|sum| Result {
            about: self.search.typed().trim().to_owned(),
            is_a_sum: true,
            ..self.result_of(sum, Sort::All)
        });
        let programs = self.sought().into_iter().filter_map(|place| {
            let known = &self.programs[place];
            let entry = known.entry.clone()?;

            Some(Result {
                sort: Sort::Apps,
                icon: Icon::Window,
                picture: known.picture.clone(),
                name: entry.name.clone(),
                about: entry.about.clone(),
                does: Message::Begin(Box::new(entry.clone())),
                program: Some(entry),
                is_a_sum: false,
            })
        });
        let mut others: Vec<Result> = self
            .search
            .found(&self.known)
            .into_iter()
            .map(|finding| {
                let sort = match finding.does {
                    Does::OpensAFile(_) => Sort::Files,
                    Does::OpensAPage(_) | Does::ShowsASetting(_) => Sort::Settings,
                    _ => Sort::Actions,
                };

                self.result_of(finding, sort)
            })
            .collect();

        others.sort_by_key(|result| Sort::ALL.iter().position(|sort| *sort == result.sort));
        sum.into_iter().chain(programs).chain(others).collect()
    }

    fn result_of(&self, finding: Finding, sort: Sort) -> Result {
        let picture = match &finding.does {
            Does::OpensAFile(path) => self.pictures.known_of(path),
            _ => None,
        };

        Result {
            sort,
            icon: finding.icon,
            picture,
            name: finding.text,
            about: finding.about,
            does: meant_by(finding.does),
            program: None,
            is_a_sum: false,
        }
    }

    fn sorts(&self, results: &[Result]) -> Element<Message> {
        let all = Sort::ALL
            .into_iter()
            .filter_map(|sort| {
                let count = results
                    .iter()
                    .filter(|result| sort.holds(result.sort))
                    .count();

                (count > 0 || sort == Sort::All).then(|| Kind {
                    icon: sort.icon(),
                    name: sort.name().to_owned(),
                    count,
                    is_chosen: sort == self.sort,
                    means: Message::Start(Asked::Sorted(sort)),
                })
            })
            .collect();

        kinds(all)
    }

    fn found(&self, results: Vec<Result>) -> Element<Message> {
        let mut results = results
            .into_iter()
            .filter(|result| self.sort.holds(result.sort));
        let typed = self.search.typed();

        let Some(best) = results.next() else {
            return nothing_called_so(
                words::nothing_called_that().to_owned(),
                words::nothing_found_for(typed.trim()),
            );
        };
        let sought = self.search.sought();

        found(
            &format!("{typed} {:?}", self.sort),
            Some(best.put_first()),
            results.map(|result| result.put_below(sought)).collect(),
        )
    }

    fn power_button(&self) -> Element<Message> {
        Element::BarButton(BarButton {
            icon: Some(Icon::Power),
            swatch: None,
            text: String::new(),
            is_chosen: false,
            is_main: false,
            is_small: false,
            leads: Leads::Nowhere,
            means: None,
            menu: Some(self.power()),
        })
        .told(words::power())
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

        let (last, others): (Vec<Leaving>, Vec<Leaving>) = possible
            .iter()
            .copied()
            .partition(|leaving| *leaving == Leaving::TurnOff);
        let asked = |all: Vec<Leaving>| {
            all.into_iter()
                .map(Ending::Machine)
                .map(|ending| {
                    entry(
                        ending.icon(),
                        ending.name(),
                        Message::Start(Asked::End(Some(ending))),
                    )
                })
                .collect::<Vec<_>>()
        };

        let all: Vec<Vec<Entry<Message>>> =
            [switches.into_iter().collect(), asked(others), asked(last)]
                .into_iter()
                .filter(|group: &Vec<_>| !group.is_empty())
                .collect();

        Rc::new(move || all.clone())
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
}

impl Result {
    fn put_first(self) -> Best<Message> {
        let actions = self.program.iter().flat_map(|program| {
            program.actions.iter().map(|action| {
                let done = Box::new(program.doing(action));

                (Icon::Plus, action.name.clone(), Message::Begin(done))
            })
        });
        let actions = actions.collect();

        Best {
            icon: self.icon,
            picture: self.picture,
            name: self.name,
            is_a_number: self.is_a_sum,
            about: self.about,
            key: if self.is_a_sum {
                common::copy()
            } else {
                words::enter_key()
            }
            .to_owned(),
            actions,
            means: Some(self.does),
            menu: None,
        }
    }

    fn put_below(self, sought: &[String]) -> FoundRow<Message> {
        FoundRow {
            icon: self.icon,
            picture: self.picture,
            name: self.name,
            sought: sought.to_vec(),
            about: if self.sort == Sort::Apps {
                words::one_app().to_owned()
            } else {
                self.about
            },
            means: Some(self.does),
            menu: None,
        }
    }
}

impl Place {
    pub fn all(wanted: &[StartPlace]) -> Vec<Self> {
        let of_the_person = |kind: &StartPlace| match kind {
            StartPlace::Home => env::home_dir(),
            StartPlace::Desktop => own_folder("XDG_DESKTOP_DIR", "Desktop"),
            StartPlace::Documents => own_folder("XDG_DOCUMENTS_DIR", "Documents"),
            StartPlace::Downloads => own_folder("XDG_DOWNLOAD_DIR", "Downloads"),
            StartPlace::Pictures => own_folder("XDG_PICTURES_DIR", "Pictures"),
            StartPlace::Music => own_folder("XDG_MUSIC_DIR", "Music"),
            StartPlace::Videos => own_folder("XDG_VIDEOS_DIR", "Videos"),
            StartPlace::Own(path) => Some(path.clone()),
            StartPlace::Settings => None,
        };

        wanted
            .iter()
            .filter_map(|kind| {
                let path = of_the_person(kind).filter(|path| path.is_dir())?;

                Some(Self {
                    kind: kind.clone(),
                    path,
                })
            })
            .collect()
    }
}

fn is_narrow(start: &vde_toolkit::config::Start) -> bool {
    const MOST_SIGNS: usize = 4;

    start.has_a_sidebar || start.shown_pages().len() + start.shown_buttons().count() > MOST_SIGNS
}

fn app_of(known: &Known) -> Option<App> {
    let entry = known.entry.as_ref()?;

    Some(App {
        id: entry.id.clone(),
        name: entry.name.clone(),
        picture: known.picture.clone(),
    })
}

fn day_and_time(at: &ZonedDateTime, today: Date, dates: &Dates) -> (String, String) {
    if at.date() == today {
        (common::today().to_owned(), dates.time(at.time()))
    } else if Some(at.date()) == today.yesterday().ok() {
        (common::yesterday().to_owned(), dates.time(at.time()))
    } else {
        (
            words::earlier().to_owned(),
            dates.day_and_month_in_short(at.date()),
        )
    }
}

fn moved_among_the_shown(all: &[String], shown: &[&str], app: &str, place: usize) -> Vec<String> {
    let next = shown.iter().filter(|id| **id != app).nth(place);
    let mut moved: Vec<String> = all.iter().filter(|id| *id != app).cloned().collect();

    let at = next
        .and_then(|next| moved.iter().position(|id| id == next))
        .unwrap_or(moved.len());

    moved.insert(at, app.to_owned());
    moved
}

fn meant_by_a_button(button: StartButton) -> Message {
    match button {
        StartButton::Lock => Message::Lock,
        StartButton::Settings => Message::OpenTheSettings(""),
        StartButton::LogOut => Message::Start(Asked::End(Some(Ending::LogOut))),
        StartButton::Power => Message::Start(Asked::End(Some(Ending::Machine(Leaving::TurnOff)))),
    }
}

fn hidden_or_set_up(chosen: &Chosen) -> Menus<Message> {
    let chosen = chosen.clone();

    Rc::new(move || {
        vec![vec![
            entry(
                Icon::EyeShut,
                words::hide_from_start(),
                Message::HideInStart(chosen.clone()),
            ),
            set_up(chosen.clone()),
        ]]
    })
}

fn settings_of_start() -> Entry<Message> {
    entry(
        Icon::Settings,
        words::start_settings(),
        Message::OpenTheSettings(vde_toolkit::config::Page::Start.id()),
    )
}

fn set_up(chosen: Chosen) -> Entry<Message> {
    entry(
        Icon::Settings,
        words::start_settings(),
        Message::SetUpStart(chosen),
    )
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

fn meant_by(does: Does) -> Message {
    match does {
        Does::Copies(text) => Message::Copy(text),
        Does::Locks => Message::Lock,
        Does::SwitchesPerson => Message::SwitchPerson,
        Does::PicksAColor => Message::Quick(crate::quick::Asked::PicksAColor),
        Does::Ends(ending) => Message::Start(Asked::End(Some(ending))),
        Does::Begins(program) => Message::Begin(program),
        Does::OpensAPage(page) => Message::OpenTheSettings(page.id()),
        Does::ShowsASetting(setting) => Message::ShowTheSetting(setting),
        Does::OpensAFile(path) => Message::OpenTheFile(path),
        Does::Runs(typed) => Message::RunTyped(typed),
    }
}

fn menu_of(program: &Program, settings: &Settings) -> Menus<Message> {
    let place = settings
        .start
        .pinned
        .iter()
        .position(|id| *id == program.id);
    let on_the_panel = settings.panel.pinned.contains(&program.id);
    let program = program.clone();

    Rc::new(move || {
        let actions = program
            .actions
            .iter()
            .map(|action| {
                let done = Box::new(program.doing(action));

                entry(Icon::Plus, &action.name, Message::Begin(done))
            })
            .collect();
        let pins = |text, is_pinned| {
            entry(
                if is_pinned { Icon::Pin } else { Icon::Close },
                text,
                Message::PinToTheMenu(program.id.clone(), is_pinned),
            )
        };
        let to_the_top = place.filter(|place| *place > 0).map(|_| {
            entry(
                Icon::Pin,
                words::keep_at_top(),
                Message::PinAtTheTop(program.id.clone()),
            )
        });
        let in_the_menu = place.is_none().then(|| pins(words::pin_to_start(), true));
        let of_the_taskbar = entry(
            Icon::Pin,
            if on_the_panel {
                words::take_off_panel()
            } else {
                words::keep_on_panel()
            },
            Message::Pin(program.id.clone(), !on_the_panel),
        );
        let out_of_the_menu = place
            .is_some()
            .then(|| pins(words::unpin_from_start(), false));

        let kept = to_the_top
            .into_iter()
            .chain(in_the_menu)
            .chain([of_the_taskbar])
            .chain(out_of_the_menu)
            .collect();

        [actions, kept, vec![set_up(Chosen::App(program.id.clone()))]]
            .into_iter()
            .filter(|entries: &Vec<_>| !entries.is_empty())
            .collect()
    })
}
