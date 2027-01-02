use std::rc::Rc;

use vde_toolkit::{
    Button, Element, LineTint, Margin, Password, Quick, SecretTyping, Setting, Tone, Typing, Words,
    in_a_card::{self, CardRow},
    sheet::{Body, Group, Lies, Row},
    widgets::Icon,
};
use vde_words::common;

use crate::{Asked, Known, Listed, Opened, Services, Tried, page::Key, words};

const AROUND: f32 = 12.0;
const BETWEEN: f32 = 6.0;

impl Services {
    pub fn goes_back<M: From<Asked>>(&self) -> Option<M> {
        self.opened.as_ref().map(|_| Asked::Back.into())
    }

    pub fn head<M: From<Asked> + Clone + 'static>(&self) -> Option<Element<M>> {
        let opened = self.opened.as_ref()?;
        let name = match &opened.id {
            _ if !opened.last_good.name.is_empty() => &opened.last_good.name,
            Some(id) => id,
            None => (self.trade.named.add)(),
        };
        let save = Element::Button(Button {
            text: common::save().to_owned(),
            icon: None,
            is_main: true,
            means: opened.can_be_saved().then(|| M::from(Asked::Save)),
        });

        Some(in_a_card::back_head(
            Asked::Back.into(),
            words::back(),
            name,
            Some(save),
        ))
    }

    pub fn adding<M: From<Asked> + Clone + 'static>(&self) -> Group<M> {
        Group {
            name: String::new(),
            body: Body::Free(Box::new(Element::row(vec![
                in_a_card::acting(
                    "add a service",
                    Icon::Plus,
                    (self.trade.named.add)(),
                    M::from(Asked::Add),
                ),
                in_a_card::acting(
                    "import a service",
                    Icon::Folder,
                    words::import(),
                    M::from(Asked::Import),
                ),
                Element::Spread,
            ]))),
            lies: Lies::Ruled,
        }
    }

    pub fn list<M: From<Asked> + Clone + 'static>(&self) -> Group<M> {
        let named = self.trade.named;
        let listed = self.listed.as_deref().unwrap_or_default();

        let mut rows: Vec<Row<M>> = self
            .said
            .iter()
            .map(|why| Row::of("", "", trouble(AROUND, why)))
            .collect();

        if listed.is_empty() {
            let (name, about) = ((named.none)(), (named.none_about)());

            rows.push(Row::of(
                name,
                about,
                CardRow {
                    least: CardRow::<M>::TWO_LINES,
                    ..CardRow::of(
                        "no services",
                        vec![
                            in_a_card::sign(named.icon, Tone::Faint),
                            in_a_card::words(name, about),
                        ],
                    )
                }
                .view(),
            ));
        } else {
            rows.extend(listed.iter().map(|one| row_of(named.icon, one)));
        }

        Group {
            name: (named.all)().to_owned(),
            body: Body::Rows(rows),
            lies: Lies::InACard(None),
        }
    }

    pub fn page<M: From<Asked> + Clone + 'static>(&self) -> Vec<Group<M>> {
        let Some(opened) = &self.opened else {
            return Vec::new();
        };

        let mut rows = Vec::new();

        if !opened.last_good.name.is_empty() {
            rows.push(name_of(opened));
        }

        rows.extend(
            opened
                .last_good
                .secrets
                .iter()
                .map(|(name, label)| key_of(opened, name, label)),
        );

        if opened.last_good.can_be_tried {
            rows.push(trying(opened));
        }

        let card = |name: &str, body| Group {
            name: name.to_owned(),
            body,
            lies: Lies::InACard(None),
        };
        let ends = [
            Some(in_a_card::acting(
                "export the service",
                Icon::Upload,
                words::export(),
                M::from(Asked::Export),
            )),
            opened.id.as_ref().map(|_| {
                in_a_card::acting_with_danger(
                    "remove the service",
                    Icon::Trash,
                    words::remove(),
                    M::from(Asked::Remove),
                )
            }),
        ];

        let mut groups = Vec::new();

        if !rows.is_empty() {
            groups.push(card("", Body::Rows(rows)));
        }

        groups.push(card(words::file(), Body::Free(Box::new(file_of(opened)))));
        groups.push(Group {
            name: String::new(),
            body: Body::Free(Box::new(Element::row(
                ends.into_iter()
                    .flatten()
                    .chain([Element::Spread])
                    .collect(),
            ))),
            lies: Lies::Ruled,
        });
        groups
    }
}

fn row_of<M: From<Asked> + Clone + 'static>(icon: Icon, one: &Listed) -> Row<M> {
    let (about, tone) = match &one.checked {
        Err(_) => (words::has_a_flaw().to_owned(), Tone::Danger),
        Ok(checked) if one.lacks_a_key() => (
            format!("{} \u{b7} {}", checked.about, words::no_key()),
            Tone::Plain,
        ),
        Ok(checked) => (checked.about.clone(), Tone::Plain),
    };
    let needs_heed = one.checked.is_err() || one.lacks_a_key();

    let switch = Element::setting(
        "",
        "",
        Setting::Switch {
            is_on: one.is_on,
            turned: M::from(Asked::Turn(one.id.clone(), !one.is_on)),
        },
        None,
    )
    .called(one.name());

    let parts = [
        in_a_card::sign(icon, Tone::Faint),
        Element::Words(Words {
            name: one.name().to_owned(),
            about: about.clone(),
            ..Words::default()
        }),
    ]
    .into_iter()
    .chain(needs_heed.then(|| {
        in_a_card::sign(
            Icon::Warning,
            if tone == Tone::Danger {
                Tone::Danger
            } else {
                Tone::Warning
            },
        )
    }))
    .chain([switch, in_a_card::small_sign(Icon::Right, Tone::Faint)])
    .collect();

    let row = CardRow {
        least: CardRow::<M>::TWO_LINES,
        named: Some(one.name().to_owned()),
        means: Some(M::from(Asked::Open(one.id.clone()))),
        ..CardRow::of(format!("service {}", one.id), parts)
    };

    Row::of(one.name(), &about, row.view())
}

fn name_of<M: From<Asked> + Clone + 'static>(opened: &Opened) -> Row<M> {
    let name = common::name();
    let field = Typing {
        key: "name of the service".to_owned(),
        text: opened.last_good.name.clone(),
        unless_typed: String::new(),
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(|name| M::from(Asked::TypeName(name))),
        entered: None,
    };

    Row::of(
        name,
        "",
        Element::setting(name, "", Setting::Typed(field), None),
    )
}

fn key_of<M: From<Asked> + Clone + 'static>(opened: &Opened, name: &str, label: &str) -> Row<M> {
    let usual = Key::default();
    let key = opened.keys.get(name).unwrap_or(&usual);
    let hosts = opened.last_good.hosts.join(", ");

    let about = match key.known {
        Known::UntilTheAppCloses => words::key_until_closed().to_owned(),
        Known::Kept | Known::Missing => words::key_goes_to(hosts),
    };
    let field = Element::from(Quick::Password(Password {
        typing: SecretTyping {
            key: format!("secret {name}"),
            text: key.typed.clone().unwrap_or_default(),
            unless_typed: if key.known == Known::Missing {
                words::key_to_type().to_owned()
            } else {
                words::key_is_kept().to_owned()
            },
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            is_hidden: !key.is_shown,
            typed: {
                let name = name.to_owned();

                Rc::new(move |typed| M::from(Asked::TypeKey(name.clone(), typed)))
            },
            entered: opened.can_be_saved().then(|| M::from(Asked::Save)),
        },
        is_wrong: false,
        is_busy: false,
        show: Some(M::from(Asked::ShowKey(name.to_owned()))),
    }));

    Row::of(
        label,
        &about,
        Element::around(
            AROUND,
            10.0,
            Element::stacked(vec![
                Element::text(label),
                in_a_card::small(about.clone(), Tone::Faint),
                Element::gap(BETWEEN + 2.0),
                field,
            ]),
        ),
    )
}

fn trying<M: From<Asked> + Clone + 'static>(opened: &Opened) -> Row<M> {
    let (about, tone) = match &opened.tried {
        Tried::Not => (words::try_about().to_owned(), Tone::Faint),
        Tried::Working => (words::trying().to_owned(), Tone::Faint),
        Tried::Well => (words::tried_well().to_owned(), Tone::Success),
        Tried::Failed(why) => (why.clone(), Tone::Danger),
    };
    let can = opened.checked.is_ok() && opened.tried != Tried::Working;
    let button = in_a_card::button(
        "try the service",
        words::try_now(),
        (Tone::Plain, None),
        can.then(|| M::from(Asked::Try)),
    );

    Row::of(
        words::connection(),
        words::try_about(),
        Element::around(
            AROUND,
            8.0,
            Element::apart(
                12,
                vec![
                    Element::from(vde_toolkit::Area::of(
                        "how the try went",
                        Element::stacked(vec![
                            Element::text(words::connection()),
                            Element::Prose(vde_toolkit::Text {
                                text: about,
                                size: vde_toolkit::widgets::Size::Small,
                                tone,
                                is_bold: false,
                            }),
                        ]),
                    )),
                    button,
                ],
            ),
        ),
    )
}

fn file_of<M: From<Asked> + Clone + 'static>(opened: &Opened) -> Element<M> {
    const TALL: f32 = 320.0;

    let line = opened.line_of_the_flaw();
    let mut field = Element::lines(
        "file of the service",
        opened.document.snapshot(),
        TALL,
        |action| M::from(Asked::Write(action)),
    );

    if let Element::Editor(editor) = &mut field {
        editor.is_numbered = true;
        editor.wraps = true;
        editor.colouring.clone_from(&opened.colouring);
        editor.margin = Rc::new(Margin {
            tints: line
                .map(|line| (line..line + 1, LineTint::Wrong))
                .into_iter()
                .collect(),
            ..Margin::default()
        });
    }

    let told = opened.said.clone().or_else(|| {
        let flaw = opened.checked.as_ref().err()?;

        Some(match line {
            Some(line) => words::flaw_in_a_line(line + 1, &flaw.kind),
            None => flaw.kind.to_string(),
        })
    });

    let below = match told {
        Some(told) => trouble(0.0, &told),
        None => Element::around(0.0, 8.0, in_a_card::small(words::file_about(), Tone::Faint)),
    };

    Element::stacked(vec![field.called(words::file()), below])
}

fn trouble<M: 'static>(across: f32, why: &str) -> Element<M> {
    Element::around(
        across,
        8.0,
        Element::apart(
            8,
            vec![
                in_a_card::sign_of(15.0, Icon::Trouble, Tone::Danger),
                Element::prose(why, Tone::Danger),
            ],
        ),
    )
}
