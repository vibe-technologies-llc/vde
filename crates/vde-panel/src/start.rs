use std::{env, rc::Rc};

use vde_connections::heading;
use vde_core::Picture;
use vde_password::{People, picture_of};
use vde_programs::{Entry as Program, Group, Used};
use vde_search::{Does, Ending, Finding, Learned, Search, away_from};
use vde_status::Ongoing;
use vde_toolkit::{
    BarButton, Cell, Drawn, Element, End, Item, Leads, Leaf, Many, Menus, Plate, Railed, Room,
    Setting, Tone, Typing,
    config::{Arranged, Settings},
    widgets::{Entry, Icon, Ink, mixed},
};
use vde_words::common;

use crate::{Message, faces::Known, words};

pub const NAME: &str = "start";

const ASIDE: f32 = 12.0;
const ROW: f32 = 34.0;
const FACE: f32 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Pinned,
    All,
    Of(Group),
}

#[derive(Clone, Debug, Default)]
pub struct Who {
    pub called: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Typed(String),
    Shown(Pane),
    Power(bool),
    First,
    End(Option<Ending>),
    Learned(Learned),
    Used(Used),
    Who(Who),
}

#[derive(Debug, Default)]
pub struct Start {
    programs: Rc<Vec<Known>>,
    used: Used,
    who: Who,
    known: Vec<Program>,
    pub search: Search,
    pane: Option<Pane>,
    narrowed: Option<Group>,
    ending: Option<Ending>,
    shows_power: bool,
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
        self.narrowed = None;
        self.ending = None;
        self.shows_power = false;
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Used(used) => self.used = used,
            Asked::Who(who) => self.who = who,

            Asked::Typed(_) => {
                self.narrowed = None;
                self.shows_power = false;
            }

            Asked::Shown(pane) => {
                self.shows_power = false;

                match pane {
                    Pane::Of(group) if self.is_searching() => {
                        self.narrowed = (self.narrowed != Some(group)).then_some(group);
                    }

                    pane => {
                        self.search.clear();
                        self.narrowed = None;
                        self.pane = Some(pane);
                    }
                }
            }

            Asked::Power(shows_power) => self.shows_power = shows_power,

            Asked::End(ending) => {
                self.ending = ending;
                self.shows_power = false;
            }

            Asked::Learned(learned) => self.search.learn(learned),
            Asked::First => {}
        }
    }

    pub fn first(&self) -> Option<Message> {
        if let Some(sum) = self.sum() {
            return Some(meant_by(sum.does));
        }

        let program = self
            .found_programs()
            .first()
            .and_then(|place| self.programs[*place].entry.clone())
            .map(|entry| Message::Begin(Box::new(entry)));

        program.or_else(|| Some(meant_by(self.found_besides().into_iter().next()?.does)))
    }

    pub fn leaf(&self, settings: &Settings, today: String, going_on: &[Ongoing]) -> Leaf<Message> {
        let (wide, tallest) = settings.start.size();

        Leaf {
            view: Element::railed(Railed {
                rail: self.rail(settings),
                body: self.body(settings, today, going_on),
                rising: self.shows_power.then(|| self.power()),
            }),
            wide: wide as f32,
            tallest: tallest as f32,
        }
    }

    pub fn turned(&self, settings: &Settings, by: isize) -> Option<Asked> {
        if self.is_searching() || !self.search.typed().is_empty() {
            return None;
        }

        let panes: Vec<Pane> = [Pane::Pinned, Pane::All]
            .into_iter()
            .chain(self.kinds(settings).map(Pane::Of))
            .collect();
        let shown = self.pane(settings);

        let at = panes.iter().position(|pane| *pane == shown).unwrap_or(1);
        let next = at.saturating_add_signed(by).min(panes.len() - 1);

        Some(Asked::Shown(panes[next]))
    }

    fn kinds(&self, settings: &Settings) -> impl Iterator<Item = Group> {
        let shows_kinds = settings.start.shows_kinds;

        Group::ALL
            .into_iter()
            .filter(move |group| shows_kinds && !self.of_the_group(*group).is_empty())
    }

    fn is_searching(&self) -> bool {
        self.search.is_going_on()
    }

    fn pane(&self, settings: &Settings) -> Pane {
        let usual = || {
            if self.pinned(settings).is_empty() && self.most_used(settings).is_empty() {
                Pane::All
            } else {
                Pane::Pinned
            }
        };

        match self.pane {
            Some(Pane::Of(group)) if self.of_the_group(group).is_empty() => Pane::All,
            Some(pane) => pane,
            None => usual(),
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

    fn of_the_group(&self, group: Group) -> Vec<usize> {
        (0..self.programs.len())
            .filter(|place| self.group_of(*place) == Some(group))
            .collect()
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

    fn found_programs(&self) -> Vec<usize> {
        let mut found = self.sought();

        found.retain(|place| self.narrowed.is_none() || self.group_of(*place) == self.narrowed);
        found
    }

    fn sum(&self) -> Option<Finding> {
        self.search.sum().filter(|_| self.narrowed.is_none())
    }

    fn found_besides(&self) -> Vec<Finding> {
        if self.narrowed.is_some() {
            Vec::new()
        } else {
            self.search.found(&self.known)
        }
    }

    fn rail(&self, settings: &Settings) -> Element<Message> {
        const BESIDE_THE_PARTING: f32 = 7.0;

        let beside = Room {
            before: ASIDE,
            after: ASIDE,
            ..Room::default()
        };
        let is_searching = self.is_searching();
        let shown = self.pane(settings);
        let lit: Vec<Group> = if is_searching {
            self.sought()
                .into_iter()
                .filter_map(|place| self.group_of(place))
                .collect()
        } else {
            Vec::new()
        };

        let pane = |icon, name: &str, pane: Pane, is_lit: bool| {
            let is_chosen = match pane {
                Pane::Of(group) if is_searching => self.narrowed == Some(group),
                _ => !is_searching && shown == pane,
            };
            let means = is_lit.then_some(Message::Start(Asked::Shown(pane)));

            rail_button(icon, name, is_chosen, means)
        };

        let top = vec![
            pane(Icon::Pin, words::pinned(), Pane::Pinned, true),
            pane(Icon::Start, words::all_programs(), Pane::All, true),
        ];
        let kinds: Vec<Element<Message>> = self
            .kinds(settings)
            .map(|group| {
                let is_lit = !is_searching || lit.contains(&group);

                pane(sign_of(group), group.name(), Pane::Of(group), is_lit)
            })
            .collect();

        let begun = |icon, name: &str, id: &str| {
            let entry = self.own(id)?.clone();
            let means = Message::Begin(Box::new(entry));

            Some(rail_button(icon, name, false, Some(means)))
        };
        let power = rail_button(
            Icon::Power,
            words::power(),
            self.shows_power,
            Some(Message::Start(Asked::Power(!self.shows_power))),
        );

        let bottom = begun(Icon::Folder, common::files(), "vde-files")
            .into_iter()
            .chain(begun(Icon::Settings, common::settings(), "vde-settings"))
            .chain([power])
            .collect();

        let parting = (!kinds.is_empty())
            .then(|| Element::around(ASIDE, BESIDE_THE_PARTING, Element::Edge))
            .into_iter();
        let first = Room {
            above: ASIDE,
            ..beside
        };

        Element::stacked(
            std::iter::once(Element::with_room(first, Element::close(top)))
                .chain(parting)
                .chain([
                    Element::scrolled("rail", Element::with_room(beside, Element::close(kinds))),
                    Element::around(ASIDE, ASIDE, Element::close(bottom)),
                ])
                .collect(),
        )
    }

    fn body(&self, settings: &Settings, today: String, going_on: &[Ongoing]) -> Element<Message> {
        const ROUND_THE_FOOT: Room = Room {
            before: ASIDE,
            after: ASIDE - BESIDE_A_SIGN,
            above: 8.0,
            below: 8.0,
        };
        const BESIDE_A_SIGN: f32 = 7.0;

        let search = Element::Typing(Typing {
            key: "start".to_owned(),
            text: self.search.typed().to_owned(),
            unless_typed: words::type_to_search().to_owned(),
            icon: Some(Icon::Search),
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(|typed| Message::Start(Asked::Typed(typed))),
            entered: Some(Message::Start(Asked::First)),
        });
        let content = if self.is_searching() {
            self.found(settings)
        } else {
            match self.pane(settings) {
                Pane::Pinned => self.kept(settings),
                Pane::All => self.all(settings),
                Pane::Of(group) => self.kind(group, settings),
            }
        };

        Element::stacked(vec![
            Element::around(ASIDE, ASIDE, search),
            content,
            Element::Edge,
            Element::with_room(ROUND_THE_FOOT, self.foot(settings, today, going_on)),
        ])
    }

    fn kept(&self, settings: &Settings) -> Element<Message> {
        let (pinned, most) = (self.pinned(settings), self.most_used(settings));

        let title = if pinned.is_empty() && !most.is_empty() {
            words::used_most()
        } else {
            words::pinned()
        };
        let mut parts = Vec::new();

        if pinned.is_empty() && most.is_empty() {
            parts.push(Element::toned(words::right_click_to_keep(), Tone::Faint));
        }

        if !pinned.is_empty() {
            parts.push(self.arranged(pinned, settings));

            if !most.is_empty() {
                parts.push(heading(words::used_most()));
            }
        }

        if !most.is_empty() {
            let rows = most
                .into_iter()
                .map(|place| item(&self.programs[place], settings))
                .collect();

            parts.push(Element::column(rows));
        }

        Element::stacked(vec![
            titled(title, String::new(), settings),
            scrolled("pinned", parts),
        ])
    }

    fn all(&self, settings: &Settings) -> Element<Message> {
        let places: Vec<usize> = (0..self.programs.len()).collect();
        let count = places.len().to_string();

        let programs = match settings.start.arranged {
            Arranged::Grid => self.arranged(places, settings),
            Arranged::List => self.lettered(places, settings),
        };

        Element::stacked(vec![
            titled(words::all_programs(), count, settings),
            scrolled("all", vec![programs]),
        ])
    }

    fn kind(&self, group: Group, settings: &Settings) -> Element<Message> {
        let places = self.of_the_group(group);
        let count = words::program_count(places.len());

        let programs = match settings.start.arranged {
            Arranged::Grid => self.arranged(places, settings),
            Arranged::List => Element::column(
                places
                    .into_iter()
                    .map(|place| plate(&self.programs[place], false, End::Nothing, settings))
                    .collect(),
            ),
        };

        Element::stacked(vec![
            titled(group.name(), count, settings),
            scrolled(&format!("kind {group:?}"), vec![programs]),
        ])
    }

    fn found(&self, settings: &Settings) -> Element<Message> {
        let programs = self.found_programs();
        let (sum, others) = (self.sum(), self.found_besides());
        let title = Element::around(ASIDE, 0.0, Element::heading(words::results()));
        let key = format!("found {} {:?}", self.search.typed(), self.narrowed);

        if sum.is_none() && programs.is_empty() && others.is_empty() {
            let nothing = Element::toned(words::nothing_called_that(), Tone::Faint);

            return Element::stacked(vec![title, scrolled(&key, vec![nothing])]);
        }

        let (has_a_sum, has_programs) = (sum.is_some(), !programs.is_empty());
        let mut parts: Vec<Element<Message>> =
            sum.into_iter().map(|sum| told_of(sum, true)).collect();

        if has_programs {
            let plates = programs
                .into_iter()
                .enumerate()
                .map(|(order, place)| {
                    let group = self.group_of(place).unwrap_or_default();
                    let end = End::Told(group.name().to_owned());

                    plate(
                        &self.programs[place],
                        order == 0 && !has_a_sum,
                        end,
                        settings,
                    )
                })
                .collect();

            parts.push(Element::column(plates));
        }

        if !others.is_empty() {
            let rows = others
                .into_iter()
                .enumerate()
                .map(|(order, finding)| told_of(finding, order == 0 && !has_programs && !has_a_sum))
                .collect();

            if has_programs || has_a_sum {
                parts.push(heading(words::everything_else()));
            }

            parts.push(Element::column(rows));
        }

        Element::stacked(vec![title, scrolled(&key, parts)])
    }

    fn arranged(&self, places: Vec<usize>, settings: &Settings) -> Element<Message> {
        const WIDE: f32 = 96.0;
        const SIDE: f32 = 40.0;
        const AROUND: f32 = 22.0;
        const TWO_LINES: f32 = 40.0;

        let share = settings.text.share() as f32;
        let programs = Rc::clone(&self.programs);
        let settings = Rc::new(settings.clone());

        Element::Many(match settings.start.arranged {
            Arranged::Grid => Many {
                is_a_table: false,
                count: places.len(),
                wide: Some(WIDE),
                tall: SIDE + AROUND + TWO_LINES * share,
                made: Rc::new(move |at| cell(&programs[places[at]], SIDE, &settings)),
                picks: None,
                naming: None,
                named: None,
            },
            Arranged::List => Many {
                is_a_table: false,
                count: places.len(),
                wide: None,
                tall: ROW * share.max(1.0),
                made: Rc::new(move |at| item(&programs[places[at]], &settings)),
                picks: None,
                naming: None,
                named: None,
            },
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

                Element::row(vec![margin, item(&programs[places[at]], &settings)])
            }),
            picks: None,
            naming: None,
            named: None,
        })
    }

    fn power(&self) -> Element<Message> {
        let ending = |ending: Ending| {
            let means = Message::Start(Asked::End(Some(ending)));

            choice(ending.icon(), ending.name(), means)
        };
        let mut all = vec![
            choice(Icon::Lock, common::lock(), Message::Lock),
            ending(Ending::LogOut),
        ];

        if !self.search.ends().is_empty() {
            all.push(Element::Parting);
            all.extend(
                self.search
                    .ends()
                    .iter()
                    .copied()
                    .map(Ending::Machine)
                    .map(ending),
            );
        }

        Element::close(all)
    }

    fn foot(&self, settings: &Settings, today: String, going_on: &[Ongoing]) -> Element<Message> {
        const NARROW: u32 = 480;

        if let Some(ending) = self.ending {
            let question = ending.question_while(going_on);
            let is_narrow = settings.start.size().0 < NARROW || !question.can_be_done;

            let written = |text: String, tone| {
                if is_narrow {
                    Element::prose(text, tone)
                } else {
                    Element::toned(text, tone)
                }
            };
            let about = (!question.about.is_empty()).then(|| written(question.about, Tone::Faint));

            let asked = Element::close(
                about
                    .into_iter()
                    .chain([written(question.asks, Tone::Plain)])
                    .collect(),
            );

            let refuses = if question.can_be_done {
                words::no()
            } else {
                common::close()
            };
            let ends = question
                .can_be_done
                .then(|| Element::main_button(ending.name(), Message::End(ending)));

            let answers = [
                Element::Spread,
                Element::button(refuses, Message::Start(Asked::End(None))),
            ]
            .into_iter()
            .chain(ends);

            return if is_narrow {
                Element::column(vec![asked, Element::row(answers.collect())])
            } else {
                Element::row(std::iter::once(asked).chain(answers).collect())
            };
        }

        let person = if self.who.called.is_empty() {
            env::var("USER").unwrap_or_default()
        } else {
            self.who.called.clone()
        };
        let face = self.who.picture.clone().map_or_else(
            || avatar(initial(&person)),
            |picture| Element::Picture(picture, FACE),
        );

        Element::row(vec![
            face,
            Element::heading(person),
            Element::Spread,
            Element::toned(today, Tone::Faint),
            Element::icon(Icon::Lock, Some(Message::Lock)).told(common::lock()),
        ])
    }
}

impl Who {
    pub fn here() -> Self {
        const SIDE: u32 = 56;

        let me = match People::who_runs_this() {
            Ok(me) => me,

            Err(error) => {
                eprintln!("vde-panel: who is here is not known: {error}");
                return Self::default();
            }
        };
        let picture = picture_of(&me.name).and_then(|path| {
            vde_picture::made_small_outside(&path, SIDE, vde_picture::Cut::Round)
                .inspect_err(|error| {
                    eprintln!("vde-panel: the picture of who is here is not shown: {error}");
                })
                .ok()
                .map(Into::into)
        });

        Self {
            called: me.called,
            picture,
        }
    }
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

fn avatar(letter: char) -> Element<Message> {
    const TINTED: f32 = 0.2;

    let letter = String::from(letter);

    Element::Drawn(Drawn {
        wide: Some(FACE),
        tall: FACE,
        draw: Rc::new(move |within, on| {
            let side = on.of(FACE);
            let circle = within.centered(side, side);
            let ground = mixed(on.wear.ground, on.wear.accent, TINTED);
            let ink = Ink::of(on.wear.accent_ink, ground).bold_if(true);

            on.fill(circle, ground, side / 2.0);
            on.middle(circle, &letter, ink);
        }),
    })
}

fn rail_button(
    icon: Icon,
    name: &str,
    is_chosen: bool,
    means: Option<Message>,
) -> Element<Message> {
    Element::BarButton(BarButton {
        icon: Some(icon),
        swatch: None,
        text: String::new(),
        is_chosen,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means,
        menu: None,
    })
    .told(name)
}

fn titled(name: &str, note: String, settings: &Settings) -> Element<Message> {
    let arranged = [(Icon::Grid, Arranged::Grid), (Icon::Rows, Arranged::List)];
    let switch = Element::setting(
        "",
        "",
        Setting::Icons {
            chosen: arranged
                .iter()
                .position(|(_, one)| *one == settings.start.arranged),
            options: arranged
                .into_iter()
                .map(|(icon, one)| (icon, Message::Arrange(one)))
                .collect(),
        },
        None,
    );

    Element::around(
        ASIDE,
        0.0,
        Element::row(vec![
            Element::heading(name),
            Element::toned(note, Tone::Faint),
            Element::Spread,
            switch,
        ]),
    )
}

fn scrolled(key: &str, parts: Vec<Element<Message>>) -> Element<Message> {
    const ABOVE_AND_BELOW: f32 = 4.0;

    let parts = Element::around(ASIDE, ABOVE_AND_BELOW, Element::column(parts));

    Element::scrolled(key, parts)
}

fn choice(icon: Icon, text: &str, means: Message) -> Element<Message> {
    Element::Entry(entry(icon, text, means))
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
    Element::Item(Item {
        icon: Some(finding.icon),
        picture: None,
        text: finding.text,
        tone: Tone::Plain,
        about: finding.about,
        is_chosen,
        means: Some(meant_by(finding.does)),
        menu: None,
    })
}

fn meant_by(does: Does) -> Message {
    match does {
        Does::Copies(text) => Message::Copy(text),
        Does::Locks => Message::Lock,
        Does::Ends(ending) => Message::Start(Asked::End(Some(ending))),
        Does::Begins(program) => Message::Begin(program),
        Does::OpensAPage(page) => Message::OpenTheSettings(page.id()),
        Does::ShowsASetting(setting) => Message::ShowTheSetting(setting),
        Does::OpensAFile(path) => Message::OpenTheFile(path),
        Does::Runs(typed) => Message::RunTyped(typed),
    }
}

fn cell(known: &Known, side: f32, settings: &Settings) -> Element<Message> {
    let Some(entry) = &known.entry else {
        return Element::Spread;
    };

    Element::Cell(Cell {
        name: entry.name.clone(),
        icon: Icon::Window,
        picture: known.picture.clone(),
        side,
        tone: Tone::Plain,
        is_chosen: false,
        means: Some(Message::Begin(Box::new(entry.clone()))),
        menu: Some(menu_of(entry, settings)),
    })
}

fn item(known: &Known, settings: &Settings) -> Element<Message> {
    let Some(entry) = &known.entry else {
        return Element::Spread;
    };

    Element::Item(Item {
        icon: Some(Icon::Window),
        picture: known.picture.clone(),
        text: entry.name.clone(),
        tone: Tone::Plain,
        about: entry.about.clone(),
        is_chosen: false,
        means: Some(Message::Begin(Box::new(entry.clone()))),
        menu: Some(menu_of(entry, settings)),
    })
    .about_beside()
}

fn plate(
    known: &Known,
    is_chosen: bool,
    end: End<Message>,
    settings: &Settings,
) -> Element<Message> {
    let Some(entry) = &known.entry else {
        return Element::Spread;
    };

    Element::Plate(Plate {
        picture: known.picture.clone(),
        about: entry.about.clone(),
        end,
        is_chosen,
        means: Some(Message::Begin(Box::new(entry.clone()))),
        menu: Some(menu_of(entry, settings)),
        ..Plate::of(Icon::Window, &entry.name)
    })
}

const fn sign_of(group: Group) -> Icon {
    match group {
        Group::Internet => Icon::Globe,
        Group::Office => Icon::Page,
        Group::Pictures => Icon::Image,
        Group::Media => Icon::Music,
        Group::Games => Icon::Games,
        Group::Building => Icon::Code,
        Group::Learning => Icon::Font,
        Group::Tools => Icon::Sliders,
        Group::System => Icon::Settings,
        Group::Other => Icon::Window,
    }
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

        [open, actions, kept]
            .into_iter()
            .filter(|entries: &Vec<_>| !entries.is_empty())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Size};
    use vde_programs::{Action, Entry, Group, Kind};
    use vde_search::{Does, Ending, Learned, OwnFile};
    use vde_status::Leaving;
    use vde_toolkit::{config::Settings, widgets::Icon};

    use super::{Asked, Pane, Start, Who, menu_of};
    use crate::{Message, faces::Known};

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
    fn the_foot_names_who_is_here_and_shows_their_picture_once_it_is_read() {
        let mut start = Start::default();
        let foot = |start: &Start| {
            format!(
                "{:?}",
                start.foot(&Settings::default(), "today".to_owned(), &[])
            )
        };

        assert!(!foot(&start).contains("Picture("));

        start.take(Asked::Who(Who {
            called: "Ada Nowak".to_owned(),
            picture: Some(
                Pixels::clear(Size {
                    width: 2,
                    height: 2,
                })
                .into(),
            ),
        }));

        assert!(foot(&start).contains("Ada Nowak"));
        assert!(foot(&start).contains("Picture("));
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
            names(&start, start.found_programs()),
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

        start.take(Asked::Shown(Pane::Of(Group::Tools)));

        assert_eq!(start.pane(&settings), Pane::Of(Group::Tools));

        start.take(Asked::Shown(Pane::Of(Group::Games)));

        assert_eq!(start.pane(&settings), Pane::All);
    }

    #[test]
    fn arrows_go_through_the_rail_and_stop_at_its_ends_until_something_is_typed() {
        let mut start = start_with(&[("Notes", "", Group::Tools), ("Chess", "", Group::Games)]);
        let settings = Settings::default();
        let mut shown = Vec::new();

        for by in [1, 1, 1, -1, -1, -1, -1] {
            let turned = start.turned(&settings, by).unwrap();

            start.take(turned);
            shown.push(start.pane(&settings));
        }

        let kinds: Vec<Pane> = start.kinds(&settings).map(Pane::Of).collect();

        assert_eq!(kinds.len(), 2);
        assert_eq!(
            shown,
            [
                kinds[0],
                kinds[1],
                kinds[1],
                kinds[0],
                Pane::All,
                Pane::Pinned,
                Pane::Pinned
            ]
        );

        typed(&mut start, "no");

        assert!(start.turned(&settings, 1).is_none());
    }

    #[test]
    fn a_kind_narrows_what_is_sought_and_another_page_ends_the_search() {
        let mut start = start_with(&[
            ("Filelight", "", Group::System),
            ("Firefox", "", Group::Internet),
        ]);

        typed(&mut start, "fi");
        start.take(Asked::Learned(Learned::Files(vec![file("field notes.md")])));
        start.take(Asked::Shown(Pane::Of(Group::Internet)));

        assert_eq!(names(&start, start.found_programs()), ["Firefox"]);
        assert!(start.found_besides().is_empty());

        start.take(Asked::Shown(Pane::Of(Group::Internet)));

        assert_eq!(start.found_programs().len(), 2);
        assert!(
            start
                .found_besides()
                .iter()
                .any(|finding| matches!(finding.does, Does::OpensAFile(_)))
        );

        start.take(Asked::Shown(Pane::All));

        assert!(!start.is_searching());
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
                vec![
                    (Icon::Check, "Keep at the top"),
                    (Icon::Blank, "Keep on the taskbar"),
                ],
            ]
        );
        assert!(matches!(
            &menu[1][0].means,
            Message::Begin(program) if program.command == "browser --new-window"
        ));
    }

    #[test]
    fn a_question_puts_the_power_choices_away_and_is_gone_when_the_menu_opens_anew() {
        let mut start = Start::default();

        start.take(Asked::Power(true));
        start.take(Asked::End(Some(Ending::Machine(Leaving::Restart))));

        assert!(!start.shows_power);
        assert_eq!(start.ending, Some(Ending::Machine(Leaving::Restart)));

        start.begin(|_| {});

        assert_eq!(start.ending, None);
    }
}
