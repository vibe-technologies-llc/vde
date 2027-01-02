use std::rc::Rc;

use vde_core::Picture;
use vde_toolkit::{
    Area, Drawn, Element, Menus, Room, Text, Tone, Typing, Way,
    page_head::{WITHIN_A_SIDE, side},
    widgets::{Icon, Rect, Size},
};
use vde_vault::PASSING;

use super::{FOLDED, SIDEBAR, grown, is_folded, reads::curve_of, sign_of_a_ring};
use crate::{
    app::{Keyring, Message, Page, SEARCH},
    model::{self, Month},
    parts::{
        View, colour_of, faint, fill, filled_bar, gap, icon, line, pictured, plain, sign_button,
        small, small_sign, stacked,
    },
    words,
};

const ROW: f32 = 34.0;
const SIGN: f32 = 18.0;
const ASIDE: f32 = 11.0;
const SMALL_LINE: f32 = 16.0;
const BESIDE_A_SIGN: Room = Room {
    before: ASIDE,
    after: 4.0,
    above: 0.0,
    below: 0.0,
};

struct Side {
    key: String,
    sign: View,
    name: String,
    end: Option<View>,
    is_chosen: bool,
    means: Message,
    menu: Option<Menus<Message>>,
    tall: f32,
}

pub fn bar(app: &Keyring) -> View {
    const WITHIN_WHEN_FOLDED: f32 = 6.0;

    let is_folded = is_folded(app.width);
    let sought = if is_folded {
        seeks()
    } else {
        search_field(app)
    };
    let list = Element::with_one_mark(
        "pages",
        Element::scrolled("sidebar", Element::close(entries(app))),
    );

    let (wide, within) = if is_folded {
        (FOLDED, WITHIN_WHEN_FOLDED)
    } else {
        (grown(SIDEBAR, app.text_share), WITHIN_A_SIDE)
    };

    side(
        (wide, within),
        sought,
        stacked(vec![list, gap(4.0), when_it_locks(app)]),
    )
}

pub fn search_field(app: &Keyring) -> View {
    let entered = app
        .is_searching()
        .then(|| app.in_hand())
        .flatten()
        .map_or(Message::Nothing, Message::Opens);
    let field = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.query.clone(),
        unless_typed: words::search_the_keyring().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Searched),
        entered: Some(entered),
    });

    if app.query.is_empty() {
        return field;
    }

    Element::row(vec![
        fill("search-field", field),
        sign_button(
            Icon::Close,
            words::clear_search(),
            Message::Searched(String::new()),
        ),
    ])
}

fn seeks() -> View {
    const SIDE: f32 = 16.0;
    const TALL: f32 = 34.0;
    const CLOSER_TO_THE_ROWS: f32 = 10.0;

    let field = Area {
        least: TALL,
        means: Some(Message::FindsChosen),
        told: Some(words::search_the_keyring().to_owned()),
        ..Area::of(
            "looks-for-something",
            Element::middle(icon(Icon::Search, SIDE, Tone::Faint)),
        )
    };

    Element::with_room(
        Room {
            below: -CLOSER_TO_THE_ROWS,
            ..Room::default()
        },
        field.into(),
    )
}

fn lately(app: &Keyring) -> View {
    const WIDE: f32 = 36.0;
    const TALL: f32 = 22.0;
    const TALL_OF_ITS_ROW: f32 = 46.0;

    let entry = named_page(
        app,
        ("lately", Icon::History, words::lately()),
        Page::Lately,
    );
    let month = is_folded(app.width)
        .then(|| {
            Month::of_all(
                model::everything(&app.listed, &app.gone).map(|held| held.item),
                app.times.today(),
            )
        })
        .flatten();
    let Some(month) = month else {
        return row(is_folded(app.width), entry);
    };

    row(
        true,
        Side {
            sign: Element::Drawn(Drawn {
                wide: Some(WIDE),
                tall: TALL,
                draw: curve_of(&month, app.curve_of_all.clone()),
            }),
            tall: TALL_OF_ITS_ROW,
            ..entry
        },
    )
}

fn entries(app: &Keyring) -> Vec<View> {
    let is_folded = is_folded(app.width);
    let programs = model::programs(&app.listed, &app.gone);
    let mut list = vec![
        row(
            is_folded,
            named_page(app, ("all", Icon::Rows, words::all_items()), Page::All),
        ),
        lately(app),
    ];

    if !programs.is_empty() {
        list.push(heading(is_folded, "programs", words::programs(), None));
    }

    for program in programs {
        let is_asking = app.listed.asking.as_ref() == Some(&program.id);
        let end = if is_asking {
            Some(small(words::asking(), Tone::Warning))
        } else {
            (program.keeps > 0).then(|| faint(vde_words::numbers().whole(program.keeps as u64)))
        };
        let sign = if is_asking && is_folded {
            with_a_dot(app.faces.small(&program.id).cloned())
        } else {
            pictured(app.faces.small(&program.id), Icon::Window, SIGN)
        };
        let entries = app.program_menu(&program.id);
        let page = Page::Program(program.id.clone());

        list.push(row(
            is_folded,
            Side {
                key: format!("side:program:{}", program.id),
                sign,
                name: app.faces.called(&program.id),
                end,
                is_chosen: is_shown(app, &page),
                means: Message::Goes(page),
                menu: Some(Rc::new(move || entries.clone())),
                tall: ROW,
            },
        ));
    }

    let adds = || {
        small_sign(
            "new-keyring",
            Icon::Plus,
            words::new_keyring(),
            Message::AsksForARing(Vec::new()),
        )
    };

    list.push(heading(
        is_folded,
        "keyrings",
        words::keyrings(),
        Some(adds()),
    ));

    for ring in &app.listed.rings {
        let page = Page::Ring(ring.id.clone());
        let is_chosen = is_shown(app, &page);
        let menu = (ring.id != PASSING).then(|| {
            let entries = app.ring_menu(&ring.id);

            Rc::new(move || entries.clone()) as Menus<Message>
        });

        list.push(row(
            is_folded,
            Side {
                key: format!("side:ring:{}", ring.id),
                sign: icon(sign_of_a_ring(&ring.id), SIGN, tone_of_a_sign(is_chosen)),
                name: app.called_ring(&ring.id),
                end: None,
                is_chosen,
                means: Message::Goes(page),
                menu,
                tall: ROW,
            },
        ));
    }

    if is_folded {
        list.push(Element::middle(adds()));
    }

    list
}

fn is_shown(app: &Keyring, page: &Page) -> bool {
    !app.is_searching() && app.page == *page
}

const fn tone_of_a_sign(is_chosen: bool) -> Tone {
    if is_chosen { Tone::Accent } else { Tone::Faint }
}

fn named_page(app: &Keyring, (key, sign, name): (&str, Icon, &str), page: Page) -> Side {
    let is_chosen = is_shown(app, &page);

    Side {
        key: format!("side:{key}"),
        sign: icon(sign, SIGN, tone_of_a_sign(is_chosen)),
        name: name.to_owned(),
        end: None,
        is_chosen,
        means: Message::Goes(page),
        menu: None,
        tall: ROW,
    }
}

fn heading(is_folded: bool, key: &str, name: &str, end: Option<View>) -> View {
    const TALL: f32 = 34.0;
    const ABOVE: f32 = 6.0;

    if is_folded {
        return Element::around(4.0, 6.0, line());
    }

    let name = fill(format!("{key}-name"), Element::label(name));

    Area {
        least: TALL,
        ..Area::of(
            format!("{key}-heading"),
            Element::with_room(
                Room {
                    above: ABOVE,
                    ..BESIDE_A_SIGN
                },
                Element::row([name].into_iter().chain(end).collect()),
            ),
        )
    }
    .into()
}

fn row(is_folded: bool, side: Side) -> View {
    const BETWEEN: u16 = 12;

    let Side {
        key,
        sign,
        name,
        end,
        is_chosen,
        means,
        menu,
        tall,
    } = side;

    let inner = if is_folded {
        Element::middle(sign)
    } else {
        let words = if is_chosen {
            Element::toned(name.clone(), Tone::Accent)
        } else {
            plain(name.clone())
        };

        Element::apart(
            BETWEEN,
            [sign, fill(format!("{key}:name"), words)]
                .into_iter()
                .chain(end)
                .collect(),
        )
    };

    Area {
        around: (if is_folded { 0.0 } else { ASIDE }, 0.0),
        least: tall,
        is_chosen,
        means: Some(means),
        menu,
        told: is_folded.then_some(name),
        ..Area::of(key, inner)
    }
    .into()
}

fn with_a_dot(picture: Option<Picture>) -> View {
    const DOT: f32 = 7.0;
    const BEYOND: f32 = 3.0;

    Element::Drawn(Drawn {
        wide: Some(SIGN),
        tall: SIGN,
        draw: Rc::new(move |rect, on| {
            let (dot, beyond) = (on.of(DOT), on.of(BEYOND));
            let warning = colour_of(Tone::Warning, on.wear);
            let side = on.of(SIGN);

            if let Some(picture) = &picture {
                on.picture_amid(rect, side, picture);
            } else {
                let (faint, behind) = (on.wear.faint, on.wear.bar);

                on.icon_within(rect, SIGN, Icon::Window, faint, behind);
            }

            on.fill(
                Rect::new(rect.right() + beyond - dot, rect.y - beyond, dot, dot),
                warning,
                dot / 2.0,
            );
        }),
    })
}

fn when_it_locks(app: &Keyring) -> View {
    const TALL: f32 = 46.0;
    const BELOW: f32 = 2.0;

    if is_folded(app.width) {
        return row(
            true,
            Side {
                key: "side:lock".to_owned(),
                sign: icon(Icon::Lock, SIGN, Tone::Faint),
                name: words::lock_now().to_owned(),
                end: None,
                is_chosen: false,
                means: Message::LocksNow,
                menu: None,
                tall: ROW,
            },
        );
    }

    let told = match &app.locks {
        Some(locks) => Element::Several(
            Way::Flush,
            vec![
                faint(words::locks_in(locks.minutes().max(1)))
                    .as_tall(SMALL_LINE * app.text_share.max(1.0)),
                gap(5.0),
                filled_bar(locks.share(), Tone::Success),
            ],
        ),
        None => Element::Text(Text {
            text: words::opened().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    };

    Area {
        least: TALL,
        ..Area::of(
            "when-it-locks",
            Element::with_room(
                Room {
                    below: BELOW,
                    ..BESIDE_A_SIGN
                },
                Element::apart(
                    12,
                    vec![
                        fill("locks-in", told),
                        sign_button(Icon::Lock, words::lock_now(), Message::LocksNow),
                    ],
                ),
            ),
        )
    }
    .into()
}
