use vde_core::Edge;
use vde_toolkit::{
    Area, Element, Leaf, Quick, Setting, Tone,
    config::{
        Buttons, Glass, Hiding, Hours, OwnSign, Page, Panel as Taskbar, Part, Settings, Shows,
        StartLists,
    },
    sheet::{Body, Change, Group, Lies, Reach, Row, Sheet},
};
use vde_words::common;

use crate::{
    Message, Panel,
    arranging::{Asked, about_of, name_of},
    is_upright,
    menus::turns_to,
    words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Parts,
    Look,
    Behavior,
    Icons,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Parts, Self::Look, Self::Behavior, Self::Icons];

    fn name(self) -> &'static str {
        match self {
            Self::Parts => words::tab_parts(),
            Self::Look => words::tab_look(),
            Self::Behavior => words::tab_behavior(),
            Self::Icons => words::icons(),
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Parts => "edited parts",
            Self::Look => "edited look",
            Self::Behavior => "edited behavior",
            Self::Icons => "edited icons",
        }
    }
}

impl Panel {
    pub fn arranging_leaf(&self) -> Option<Leaf<Message>> {
        const WIDE: f32 = 520.0;
        const TALLEST: f32 = 680.0;
        const OF_A_PAGE: f32 = 480.0;
        const AROUND: f32 = 4.0;

        let arranging = self.arranging.as_ref()?;
        let shown = arranging.tab;

        let tabs = Tab::ALL
            .map(|tab| turns_to(tab.name(), tab == shown, Message::Parts(Asked::Turned(tab))))
            .into();

        let page = match shown {
            Tab::Parts => self.parts_to_edit(arranging.looked_at),
            Tab::Look => listed(self.looks()),
            Tab::Behavior => listed(self.behavior()),
            Tab::Icons => listed(self.icons()),
        };
        let view = Element::column(vec![
            Element::heading(words::customise_the_taskbar()),
            Element::with_one_mark("parts of editing", Element::row(tabs)),
            Quick::Arriving(
                shown.key(),
                shown as usize,
                Element::no_taller_than(OF_A_PAGE, shown.key(), page),
            )
            .into(),
            Element::answers(vec![
                Element::button(words::as_at_first(), Message::Parts(Asked::AsAtFirst)),
                Element::main_button(words::done(), Message::Parts(Asked::Done)),
            ]),
        ]);

        Some(Leaf {
            view: Element::around(AROUND, AROUND, view),
            wide: WIDE,
            tallest: TALLEST,
        })
    }

    fn parts_to_edit(&self, looked_at: Option<Part>) -> Element<Message> {
        const A_NAME_AND_A_LINE: f32 = 44.0;

        let told = match looked_at {
            Some(part) => Element::column(vec![
                Element::heading(name_of(part)),
                Element::prose(about_of(part), Tone::Faint),
            ]),
            None => Element::prose(words::point_at_a_part(), Tone::Faint),
        };
        let told = Area {
            least: A_NAME_AND_A_LINE,
            ..Area::of("what the part is", told)
        };
        let choices = looked_at
            .map(|part| self.choices_of(part))
            .filter(|rows| !rows.is_empty())
            .map(listed);

        let first = [
            Element::prose(words::how_to_arrange(), Tone::Faint),
            told.into(),
        ];

        Element::column(
            first
                .into_iter()
                .chain(choices)
                .chain([
                    Element::label(words::not_on_the_taskbar()),
                    self.parts_that_are_off(),
                ])
                .collect(),
        )
    }

    fn choices_of(&self, part: Part) -> Vec<Row<Message>> {
        let sheet = &mut Sheet::of(&self.settings);

        match part {
            Part::Start => vec![
                sheet.drops(
                    words::start_opens_with(),
                    "",
                    vec![
                        (
                            words::lists_pinned_first().to_owned(),
                            StartLists::PinnedFirst,
                        ),
                        (words::lists_all_first().to_owned(), StartLists::AllFirst),
                        (
                            words::lists_only_pinned().to_owned(),
                            StartLists::OnlyPinned,
                        ),
                        (words::lists_only_all().to_owned(), StartLists::OnlyAll),
                    ],
                    |settings| &mut settings.start.lists,
                ),
                pressed(
                    words::start_settings(),
                    Message::OpenTheSettings(Page::Start.id()),
                ),
            ],

            Part::Windows => self.choices_of_the_windows(sheet),

            Part::Signs => vec![pressed(
                words::icons_more(),
                Message::Parts(Asked::Turned(Tab::Icons)),
            )],

            Part::Day | Part::Time => vec![sheet.choice(
                words::clock_hours(),
                "",
                &[
                    (words::clock_hours_language(), Hours::Language),
                    (words::clock_hours_twelve(), Hours::Twelve),
                    (words::clock_hours_twenty_four(), Hours::TwentyFour),
                ],
                |settings| &mut settings.time.hours,
            )],

            _ => Vec::new(),
        }
    }

    fn choices_of_the_windows(&self, sheet: &mut Sheet<Message>) -> Vec<Row<Message>> {
        let shown_by = (!is_upright(&self.settings)).then(|| {
            sheet.choice(
                words::panel_show_windows_by(),
                "",
                &[
                    (words::icons(), Buttons::Icons),
                    (words::panel_names(), Buttons::Names),
                ],
                |settings| &mut settings.panel.buttons,
            )
        });
        let stacked = sheet.switch(words::panel_one_button(), "", |settings| {
            &mut settings.panel.is_stacked
        });
        let previews = sheet.switch(words::panel_previews(), "", |settings| {
            &mut settings.panel.shows_previews
        });
        let own = self.settings.panel.is_everywhere.then(|| {
            sheet.switch(words::panel_only_own_windows(), "", |settings| {
                &mut settings.panel.shows_only_its_windows
            })
        });

        shown_by
            .into_iter()
            .chain([stacked, previews])
            .chain(own)
            .collect()
    }

    fn looks(&self) -> Vec<Row<Message>> {
        let sheet = &mut Sheet::of(&self.settings);

        let (floats, is_see_through) = (self.settings.panel.floats, self.settings.glass.is_on);
        let edge = sheet.choice(
            words::panel_edge(),
            "",
            &[
                (words::edge_bottom(), Edge::Bottom),
                (words::edge_top(), Edge::Top),
                (words::edge_left(), Edge::Left),
                (words::edge_right(), Edge::Right),
            ],
            |settings| &mut settings.panel.edge,
        );
        let size = sheet.number(
            words::taskbar_size(),
            "",
            Reach {
                least: Taskbar::THINNEST,
                most: Taskbar::THICKEST,
                step: 1.0,
                unit: "px",
            },
            |settings| &mut settings.panel.thickness,
        );
        let floating = sheet.switch(words::taskbar_floats(), "", |settings| {
            &mut settings.panel.floats
        });
        let makes_way = floats.then(|| {
            sheet.switch(
                words::panel_makes_way(),
                words::panel_makes_way_about(),
                |settings| &mut settings.panel.makes_way,
            )
        });
        let glass = is_see_through.then(|| {
            sheet.switch(words::glass_on_the_taskbar(), "", |settings| {
                &mut settings.glass.taskbar
            })
        });
        let strength = (is_see_through && self.settings.glass.taskbar).then(|| {
            sheet.share(
                words::glass_strength(),
                "",
                Reach {
                    least: Glass::LEAST_SEEN_THROUGH,
                    most: Glass::MOST_SEEN_THROUGH,
                    step: 0.01,
                    unit: "%",
                },
                |settings| &mut settings.glass.see_through,
            )
        });

        [edge, size, floating]
            .into_iter()
            .chain(makes_way)
            .chain(glass)
            .chain(strength)
            .collect()
    }

    fn behavior(&self) -> Vec<Row<Message>> {
        let sheet = &mut Sheet::of(&self.settings);

        vec![
            sheet.choice(
                words::hide_by_itself(),
                "",
                &[
                    (words::panel_hides_never(), Hiding::Never),
                    (words::panel_hides_when_touched(), Hiding::WhenTouched),
                    (words::panel_hides_always(), Hiding::Always),
                ],
                |settings| &mut settings.panel.hides,
            ),
            sheet.switch(words::panel_every_screen(), "", |settings| {
                &mut settings.panel.is_everywhere
            }),
            sheet.switch(
                words::lock_the_taskbar(),
                words::panel_locked_about(),
                |settings| &mut settings.panel.is_locked,
            ),
        ]
    }

    fn icons(&self) -> Vec<Row<Message>> {
        let of_programs = self
            .shelf
            .all()
            .filter(|(emblem, _)| !emblem.id.is_empty())
            .map(|(emblem, _)| (emblem.id.as_str(), emblem.name.as_str()));
        let own = OwnSign::ALL.map(|sign| (sign.id(), name_of_a_sign(sign)));

        of_programs
            .chain(own)
            .map(|(id, name)| row_of_an_icon(&self.settings.panel, id, name))
            .collect()
    }
}

fn listed(rows: Vec<Row<Message>>) -> Element<Message> {
    Group {
        name: String::new(),
        body: Body::Rows(rows),
        lies: Lies::Ruled,
    }
    .view()
}

fn pressed(name: &str, means: Message) -> Row<Message> {
    Row::of(
        name,
        "",
        Element::setting(
            name,
            "",
            Setting::Press {
                text: common::open().to_owned(),
                means: Some(means),
            },
            None,
        ),
    )
}

fn row_of_an_icon(taskbar: &Taskbar, id: &str, name: &str) -> Row<Message> {
    let choices = [
        (words::panel_icon_always(), Shows::Always),
        (words::panel_icon_behind(), Shows::BehindTheArrow),
        (words::panel_icon_never(), Shows::Never),
    ];
    let shows = taskbar.shows(id);

    let control = Setting::Choice {
        chosen: choices.iter().position(|(_, known)| *known == shows),
        options: choices
            .map(|(text, shows)| {
                let id = id.to_owned();

                (
                    text.to_owned(),
                    Change::by(move |settings: &mut Settings| settings.panel.show(&id, shows))
                        .into(),
                )
            })
            .into(),
    };

    Row::of(name, "", Element::setting(name, "", control, None))
}

fn name_of_a_sign(sign: OwnSign) -> &'static str {
    match sign {
        OwnSign::Music => words::taskbar_shows_the_player(),
        OwnSign::Clipboard => words::part_clipboard(),
        OwnSign::Drives => words::panel_icon_drives(),
        OwnSign::Microphone => words::panel_icon_microphone(),
        OwnSign::LitScreen => words::panel_icon_lit_screen(),
        OwnSign::Bluetooth => common::bluetooth(),
        OwnSign::Network => common::network(),
        OwnSign::Sound => common::sound(),
        OwnSign::Power => words::panel_icon_power(),
        OwnSign::Notifications => common::notifications(),
    }
}
