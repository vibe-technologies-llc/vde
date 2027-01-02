use std::{iter, rc::Rc};

use jiff::ZonedDateTime;
use vde_config::{OwnSign, Panel, Part, Shows, taskbar::DesksLook};
use vde_core::Picture;
use vde_dates::Dates;
use vde_programs::Entry;
use vde_taskbar::{
    Chosen, Own, Song, clock, icon_of, icon_of_an_own, icon_of_the_arrow, is_upright, music,
    name_of, name_of_an_own, own_tile, pressed, running, shows_the_title_of,
};
use vde_toolkit::{
    Block, DeskTile, Desktops, Dock, Docked, Element, Half, Knob, Model, OnAMap, Shuffle, Sign,
    Small, THE_PARTS, THE_PROGRAMS, Tile, Told, Tone, widgets::Icon,
};

use super::arranging::{Arranging, Asked, is_behind_the_arrow};
use crate::{Message, SettingsApp, pages::appearance::wall_that_hangs, words};

const OPENS_NOTHING: &str = "preview of the taskbar";

struct App<'a> {
    id: String,
    entry: Option<&'a Entry>,
}

pub struct Preview<'a> {
    app: &'a SettingsApp,
    arranging: &'a Arranging,
    taskbar: &'a Panel,
    now: ZonedDateTime,
}

impl<'a> Preview<'a> {
    pub fn of(app: &'a SettingsApp, now: ZonedDateTime) -> Self {
        Self {
            app,
            arranging: &app.taskbar,
            taskbar: app.taskbar.shown(&app.settings.panel),
            now,
        }
    }

    pub fn view(&self) -> Element<Message> {
        self.model().into()
    }

    pub fn model(&self) -> Model<Message> {
        const ROUND: f32 = 10.0;

        let wall = wall_that_hangs(self.app);
        let glass = &self.app.settings.glass;
        let parts = self
            .taskbar
            .items()
            .into_iter()
            .filter(|part| self.is_seen(*part))
            .flat_map(|part| self.blocks_of(part))
            .collect();

        Model {
            dock: Dock {
                thick: self.taskbar.thick() as f32,
                edge: self.taskbar.edge,
                parts,
            },
            behind: Rc::new(move |rect, on| {
                let radius = on.of(ROUND);

                on.fill(rect, on.wear.floor, radius);

                if let Some(wall) = &wall {
                    wall.draw(rect, on);
                }
            }),
            floats: self.taskbar.floats,
            leaf: None,
            shown_through: if glass.is_on && glass.taskbar {
                glass.see_through as f32
            } else {
                0.0
            },
        }
    }

    fn is_seen(&self, part: Part) -> bool {
        let is_in_hand =
            self.arranging.is_coming(part) || self.arranging.chosen == Some(Chosen::Item(part));

        is_in_hand
            || match part {
                Part::Clipboard => !is_behind_the_arrow(self.taskbar),
                Part::Keyboard => self.app.settings.keyboard.layouts().len() > 1,
                _ => true,
            }
    }

    fn blocks_of(&self, part: Part) -> Vec<Docked<Message>> {
        let chosen = self.arranging.chosen.as_ref();
        let item = Chosen::Item(part);

        let is_chosen = chosen == Some(&item);
        let is_coming =
            self.arranging.is_coming(part) && !self.app.settings.panel.items().contains(&part);

        if part == Part::Windows
            && !is_chosen
            && !self.arranging.is_coming(part)
            && !self.taskbar.pinned.is_empty()
        {
            return self.blocks_of_the_apps(chosen);
        }

        let inner = self.item(part);
        let inner = if part.is_a_space() {
            Vec::new()
        } else if inner.is_empty() {
            vec![stands_for(part)]
        } else {
            inner
        };
        let what = item.clone();

        vec![Docked::Block(Box::new(Block {
            key: item.to_string(),
            name: self.name_of_the_item(part),
            group: THE_PARTS,
            stands_among: None,
            inner,
            is_a_space: part.is_a_space(),
            is_coming,
            is_chosen,
            pressed: Message::Taskbar(Asked::Choose(item)),
            carried: Rc::new(move |shuffle| {
                Message::Taskbar(Asked::Carried(what.clone(), shuffle))
            }),
        }))]
    }

    fn blocks_of_the_apps(&self, chosen: Option<&Chosen>) -> Vec<Docked<Message>> {
        let apps = self.apps();
        let count = apps.len();

        apps.into_iter()
            .enumerate()
            .map(|(place, app)| {
                let what = Chosen::App(app.id.clone());
                let carried = what.clone();

                Docked::Block(Box::new(Block {
                    key: what.to_string(),
                    name: name_of_an_app(&app.id, app.entry),
                    group: THE_PROGRAMS,
                    stands_among: (place == 0).then_some(THE_PARTS),
                    inner: vec![self.tile_of(&app, (place, count))],
                    is_a_space: false,
                    is_coming: false,
                    is_chosen: chosen == Some(&what),
                    pressed: Message::Taskbar(Asked::Choose(what)),
                    carried: Rc::new(move |shuffle: Shuffle| {
                        Message::Taskbar(Asked::Carried(carried.clone(), shuffle))
                    }),
                }))
            })
            .collect()
    }

    fn item(&self, part: Part) -> Vec<Docked<Message>> {
        match part {
            Part::Start => vec![Docked::Knob(Knob {
                icon: Icon::Start,
                told: String::new(),
                leaf: OPENS_NOTHING,
                menu: None,
            })],

            Part::Desks => vec![self.desks()],
            Part::Space | Part::SecondSpace | Part::Spacer(_) => vec![Docked::Space],
            Part::Line | Part::Separator(_) => vec![Docked::Parting],
            Part::Signs => self.tray(),
            Part::Status => vec![self.status()],
            Part::Day | Part::Time => vec![self.clock()],
            Part::Own(number) => self.own(number).into_iter().collect(),

            Part::Windows => {
                let apps = self.apps();
                let count = apps.len();

                apps.iter()
                    .enumerate()
                    .map(|(place, app)| self.tile_of(app, (place, count)))
                    .collect()
            }

            Part::Progress => vec![running(
                self.taskbar.progress_look,
                (String::new(), vde_connections::sound::percent(0.62)),
                self.arranging.pace.graph(),
                OPENS_NOTHING,
                None,
            )],

            Part::Player => {
                let song = Song {
                    title: words::taskbar_a_song().to_owned(),
                    cover: None,
                    is_playing: true,
                    has_a_previous: true,
                    has_a_next: true,
                };

                vec![Docked::Music(Box::new(music(
                    song,
                    &self.taskbar.player,
                    OPENS_NOTHING,
                    |_| choosing(part),
                )))]
            }

            Part::Keyboard => self.keyboard().into_iter().collect(),

            Part::Clipboard if is_behind_the_arrow(self.taskbar) => Vec::new(),

            Part::Search
            | Part::ShowTheDesktop
            | Part::AllWindows
            | Part::StaysLit
            | Part::Clipboard => {
                vec![pressed(part, &part.to_string(), "", choosing(part), None)]
            }
        }
    }

    fn apps(&self) -> Vec<App<'a>> {
        const INSTEAD: [&str; 4] = ["vde-files", "vde-terminal", "vde-editor", "vde-settings"];

        let named = |id: &str| App {
            id: id.to_owned(),
            entry: self.app.program(id),
        };

        if self.taskbar.pinned.is_empty() {
            INSTEAD.map(named).into()
        } else {
            self.taskbar.pinned.iter().map(|id| named(id)).collect()
        }
    }

    fn tile_of(&self, app: &App<'_>, (place, count): (usize, usize)) -> Docked<Message> {
        const NEW_ONES: u32 = 4;

        let taskbar = self.taskbar;
        let own = taskbar.own_apps.get(&app.id);
        let name = own
            .and_then(|own| own.name.clone())
            .unwrap_or_else(|| name_of_an_app(&app.id, app.entry));
        let is_active = place == 1.min(count - 1);
        let windows = match place {
            _ if is_active => 2,
            0 | 4 | 5 => 1,
            _ => 0,
        };
        let has_a_badge = own
            .and_then(|own| own.has_a_badge)
            .unwrap_or(taskbar.apps.has_badges);

        Docked::Program(Box::new(Tile {
            key: app.id.clone(),
            name: name.clone(),
            title: name,
            shows_its_name: windows > 0
                && !is_upright(taskbar)
                && shows_the_title_of(taskbar, &app.id, is_active),
            icon: Icon::Window,
            picture: own
                .and_then(|own| self.app.faces.named(own.icon.as_deref()?))
                .or_else(|| self.app.faces.of(app.entry)),
            windows: (0..windows).map(|window| window.to_string()).collect(),
            is_chosen: is_active,
            is_put_away: false,
            is_beginning: false,
            asks_to_be_seen: false,
            is_hung: false,
            count: (place == 4.min(count - 1) && !is_active && has_a_badge).then_some(NEW_ONES),
            percent: None,
            means: None,
            another: None,
            menu: None,
            shuffled: None,
            peek: None,
        }))
    }

    fn desks(&self) -> Docked<Message> {
        const WINDOWS: [&[(f32, f32, f32, f32)]; 2] = [
            &[(0.08, 0.1, 0.46, 0.58), (0.38, 0.28, 0.5, 0.6)],
            &[(0.04, 0.06, 0.4, 0.74), (0.5, 0.14, 0.44, 0.6)],
        ];

        let all = WINDOWS
            .into_iter()
            .enumerate()
            .map(|(desk, windows)| DeskTile {
                name: (desk + 1).to_string(),
                windows: windows
                    .iter()
                    .enumerate()
                    .map(|(place, (left, top, wide, tall))| OnAMap {
                        left: *left,
                        top: *top,
                        wide: *wide,
                        tall: *tall,
                        is_active: desk == 0 && place == 1,
                    })
                    .collect(),
                is_shown: desk == 0,
                asks_to_be_seen: false,
                means: choosing(Part::Desks),
            });

        Docked::Desks(Box::new(Desktops {
            all: all.collect(),
            are_maps: self.taskbar.desks_look == DesksLook::Maps,
            menu: None,
        }))
    }

    fn tray(&self) -> Vec<Docked<Message>> {
        let taskbar = self.taskbar;
        let remembered = self.app.remembered.iter();

        let shown = remembered
            .clone()
            .filter(|known| taskbar.shows(&known.seen.id) == Shows::Always)
            .map(|known| {
                small(
                    &known.seen.id,
                    Sign {
                        picture: known.picture.clone(),
                        ..Sign::of(Icon::Window)
                    },
                )
            });
        let arrow = icon_of_the_arrow(taskbar.edge, taskbar.tray.unfolds_in_the_bar, false);
        iter::once(small("arrow", Sign::of(arrow)))
            .chain(shown)
            .collect()
    }

    fn status(&self) -> Docked<Message> {
        let taskbar = self.taskbar;
        let battery = if taskbar.tray.tells_the_battery {
            vde_connections::sound::percent(0.8)
        } else {
            String::new()
        };

        let signs: Vec<Told<Message>> = [
            (OwnSign::Network, Sign::of(Icon::Strong)),
            (OwnSign::Sound, Sign::of(Icon::Loud)),
            (
                OwnSign::Power,
                Sign {
                    text: battery,
                    ..Sign::of(Icon::Half)
                },
            ),
        ]
        .into_iter()
        .filter(|(sign, _)| taskbar.shows(sign.id()) == Shows::Always)
        .map(|(_, sign)| Told::Sign(sign, String::new()))
        .collect();
        let signs = if signs.is_empty() {
            vec![Told::Sign(Sign::of(Icon::Sliders), String::new())]
        } else {
            signs
        };

        Docked::Half(Box::new(Half {
            key: "status".to_owned(),
            leaf: OPENS_NOTHING,
            parts: signs,
            menu: None,
        }))
    }

    fn clock(&self) -> Docked<Message> {
        const MISSED: &str = "3";

        let dates = Dates::of_the_person(self.app.settings.time.hours);
        let shows_what_waits = self.taskbar.shows(OwnSign::Notifications.id()) == Shows::Always;
        let missed = shows_what_waits.then(|| Told::Count {
            text: MISSED.to_owned(),
            told: String::new(),
            is_quiet: false,
        });
        let lines = clock(self.taskbar, &dates, &self.now);

        Docked::Half(Box::new(Half {
            key: "clock".to_owned(),
            leaf: OPENS_NOTHING,
            parts: iter::once(Told::Lines(Box::new(lines)))
                .chain(missed)
                .collect(),
            menu: None,
        }))
    }

    fn keyboard(&self) -> Option<Docked<Message>> {
        let layouts = self.app.settings.keyboard.layouts();
        let (first, _) = layouts.first()?;

        Some(small(
            "keyboard",
            Sign {
                text: first.to_uppercase(),
                ..Sign::of(Icon::Blank)
            },
        ))
    }

    fn own(&self, number: u8) -> Option<Docked<Message>> {
        let item = self.taskbar.own_item(number)?;
        let entry = self.app.program(&item.opens);

        let picture = Some(icon_of_an_own(item))
            .filter(|icon| !icon.is_empty())
            .and_then(|icon| self.app.faces.named(icon))
            .or_else(|| self.app.faces.of(Some(entry?)));
        let own = Own {
            name: name_of_an_own(item, entry.map(|entry| entry.name.as_str())),
            picture,
            means: choosing(Part::Own(number)),
            menu: None,
        };

        Some(own_tile(item, is_upright(self.taskbar), own))
    }

    pub fn name_of_the_item(&self, part: Part) -> String {
        let Part::Own(number) = part else {
            return name_of(part).to_owned();
        };

        self.taskbar.own_item(number).map_or_else(
            || name_of(part).to_owned(),
            |item| {
                let entry = self.app.program(&item.opens);

                name_of_an_own(item, entry.map(|entry| entry.name.as_str()))
            },
        )
    }

    pub fn what_can_be_added(&self) -> Vec<Part> {
        const ALWAYS_OFFERED: [Part; 11] = [
            Part::Player,
            Part::Search,
            Part::ShowTheDesktop,
            Part::AllWindows,
            Part::StaysLit,
            Part::Clipboard,
            Part::Keyboard,
            Part::Progress,
            Part::Desks,
            Part::Signs,
            Part::Status,
        ];
        const ALSO: [Part; 3] = [Part::Start, Part::Windows, Part::Time];

        let taskbar = &self.app.settings.panel;
        let items = taskbar.items();
        let is_there = |part: &Part| items.contains(part) && self.is_seen(*part);

        ALWAYS_OFFERED
            .into_iter()
            .chain(ALSO)
            .filter(|part| !is_there(part))
            .chain(Part::another_space(&items))
            .chain(Part::another_line(&items))
            .collect()
    }

    pub fn picture_of(&self, program: &str) -> Option<Picture> {
        let own = self.taskbar.own_apps.get(program);

        own.and_then(|own| self.app.faces.named(own.icon.as_deref()?))
            .or_else(|| self.app.faces.of(self.app.program(program)))
    }
}

impl SettingsApp {
    pub fn program(&self, id: &str) -> Option<&Entry> {
        self.shortcuts.programs.iter().find(|entry| entry.id == id)
    }
}

pub fn name_of_an_app(id: &str, entry: Option<&Entry>) -> String {
    entry.map_or_else(|| id.to_owned(), |entry| entry.name.clone())
}

const fn choosing(part: Part) -> Message {
    Message::Taskbar(Asked::Choose(Chosen::Item(part)))
}

fn small(key: &str, sign: Sign<Message>) -> Docked<Message> {
    Docked::Small(Box::new(Small {
        key: key.to_owned(),
        sign: Sign {
            tone: Tone::Plain,
            ..sign
        },
        told: String::new(),
        leaf: None,
        order: None,
    }))
}

fn stands_for(part: Part) -> Docked<Message> {
    Docked::Small(Box::new(Small {
        key: format!("stands for {part}"),
        sign: Sign {
            tone: Tone::Faint,
            ..Sign::of(icon_of(part))
        },
        told: name_of(part).to_owned(),
        leaf: None,
        order: None,
    }))
}
