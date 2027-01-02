use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Ground, Menus, Password, Quick, Room, SecretTyping, Text, Tone, Typing,
    Way, Wide,
    widgets::{Icon, Size},
};
use vde_vault::{Item, Place};

use super::{INSIDE, reads::curve_of};
use crate::{
    app::{
        CLIPBOARD_KEEPS, Editing, Keyring, Message, NEW_NAME, NEW_SECRET, first_button_key,
        row_key, seconds_left,
    },
    model::{self, Held, Month, NOBODY},
    parts::{
        AROUND_QUIET, View, beyond_the_edge, bold, button, faint, fill, fixed, gap, in_two_lines,
        main_button, opens_a_menu, pictured, plain, prose, quiet, quiet_words, running_bar,
        sign_button, small, stacked,
    },
    times::date_of,
    words,
};

const HIDDEN: &str = "••••••••••••••••";
const READER: f32 = 20.0;
const SMALL_LINE: f32 = 16.0;

pub fn beside_the_list(app: &Keyring, in_hand: Option<&Place>, wide: f32) -> Option<View> {
    const BESIDE: f32 = 14.0;

    let (key, parts) = if app.chosen.is_empty() {
        let place = in_hand?;

        (row_key(place), about(app, place)?)
    } else {
        ("several".to_owned(), about_several(app))
    };
    let room = Room {
        before: BESIDE,
        after: BESIDE,
        above: BESIDE,
        below: BESIDE,
    };

    Some(
        Area {
            ground: Ground::Bar,
            wide: Wide::Fixed(wide),
            ..Area::of(
                "pane",
                Element::scrolled(
                    format!("pane of {key}"),
                    Element::with_room(room, stacked(parts)),
                ),
            )
        }
        .into(),
    )
}

pub fn as_a_page(app: &Keyring, place: &Place) -> View {
    const TALL: f32 = 44.0;

    let back = Area {
        around: (8.0, 0.0),
        least: TALL,
        ..Area::of(
            "back-to-the-list",
            Element::row(vec![
                sign_button(Icon::Back, words::back(), Message::GoesBack),
                Element::Spread,
            ]),
        )
    };
    let room = Room {
        before: INSIDE,
        after: INSIDE,
        above: 0.0,
        below: INSIDE,
    };
    let parts = about(app, place).unwrap_or_default();

    Element::page(stacked(vec![
        back.into(),
        Element::scrolled(
            format!("page of {}", row_key(place)),
            Element::with_room(room, stacked(parts)),
        ),
    ]))
}

pub fn moves_and_removes(app: &Keyring) -> Vec<View> {
    let moves = (!app.rings_to_move_to(&app.chosen).is_empty()).then(|| {
        quiet(
            "move-chosen",
            (Icon::Exchange, Tone::Plain),
            words::move_to_another_keyring(),
            Message::OffersToMove(app.chosen.clone()),
        )
    });

    moves
        .into_iter()
        .chain([quiet(
            "remove-chosen",
            (Icon::Trash, Tone::Danger),
            words::remove(),
            Message::Removes(app.chosen.clone()),
        )])
        .collect()
}

fn about_several(app: &Keyring) -> Vec<View> {
    const TALL: f32 = 32.0;
    const PICTURE: f32 = 18.0;

    let named = app
        .chosen
        .iter()
        .filter_map(|place| model::held(&app.listed, place))
        .map(|held| {
            let key = format!("chosen:{}", row_key(&held.place()));

            Area {
                least: TALL,
                ..Area::of(
                    key.clone(),
                    Element::row(vec![
                        pictured(app.faces.small(&held.item.by), Icon::Window, PICTURE),
                        fill(format!("{key}:name"), plain(held.item.label.clone())),
                    ]),
                )
            }
            .into()
        });
    let does = moves_and_removes(app)
        .into_iter()
        .map(|does| beyond_the_edge(Element::row(vec![does, Element::Spread])));

    [
        bold(words::chosen_count(app.chosen.len() as u64)).as_tall(24.0 * app.text_share.max(1.0)),
        gap(10.0),
    ]
    .into_iter()
    .chain(named)
    .chain([gap(10.0)])
    .chain(does)
    .collect()
}

fn about(app: &Keyring, place: &Place) -> Option<Vec<View>> {
    let held = model::held(&app.listed, place)?;
    let mut all = vec![head(app, held), gap(14.0)];

    all.extend(the_secret(app, held));
    all.extend(details(app, held.item));
    all.extend(who_reads(app, held));
    all.extend(by_day(app, held.item));
    Some(all)
}

fn head(app: &Keyring, held: Held<'_>) -> View {
    const PICTURE: f32 = 32.0;
    const BEYOND_THE_EDGE: f32 = 9.0;
    const ABOVE_THE_NAME: f32 = 7.0;

    let place = held.place();
    let by = if NOBODY.contains(&held.item.by.as_str()) {
        words::unknown_program().to_owned()
    } else {
        app.faces.called(&held.item.by)
    };
    let about = faint(format!("{by} · {}", app.called_ring(&held.ring.id)))
        .as_tall(SMALL_LINE * app.text_share.max(1.0));
    let picture = pictured(app.faces.large(&held.item.by), Icon::Window, PICTURE);

    if let Some(Editing::Name {
        place: edited,
        name,
    }) = &app.editing
        && *edited == place
    {
        let field = Element::Typing(Typing {
            key: NEW_NAME.to_owned(),
            text: name.clone(),
            unless_typed: words::item_name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(name.len()),
            typed: Rc::new(Message::Renamed),
            entered: Some(Message::KeepsTheName),
        });

        return stacked(vec![
            Element::beside(vec![picture, fill("new-name-field", field)]),
            gap(8.0),
            Element::answers(vec![
                button(vde_words::common::cancel(), Some(Message::Leaves)),
                main_button(
                    vde_words::common::rename(),
                    (!name.trim().is_empty()).then_some(Message::KeepsTheName),
                ),
            ]),
        ]);
    }

    let name = Element::CloseProse(Text {
        text: held.item.label.clone(),
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: true,
    });
    let entries = app.entry_menu(&place);
    let menu: Menus<Message> = Rc::new(move || entries.clone());
    Element::beside(vec![
        picture,
        fill("name-of-it", stacked(vec![name, about])),
        Element::with_room(
            Room {
                after: -BEYOND_THE_EDGE,
                above: -ABOVE_THE_NAME,
                ..Room::default()
            },
            opens_a_menu(Icon::More, words::more(), menu),
        ),
    ])
}

fn the_secret(app: &Keyring, held: Held<'_>) -> Vec<View> {
    const LEAST: f32 = 24.0;

    let place = held.place();

    if let Some(Editing::Value {
        place: edited,
        typed,
        is_hidden,
    }) = &app.editing
        && *edited == place
    {
        return vec![
            change_form(app, held.item, typed.clone(), *is_hidden),
            gap(10.0),
        ];
    }

    let shown = app
        .shown
        .as_ref()
        .filter(|(shown, _)| *shown == place)
        .map(|(_, value)| value);
    let value = match shown {
        Some(value) => match value.as_text() {
            Some(text) => letter_by_letter(text).hushed(words::shown_but_not_told()),
            None => prose(words::not_text(), Size::Small, Tone::Faint),
        },
        None => Element::Text(Text {
            text: HIDDEN.to_owned(),
            size: Size::Fixed,
            tone: Tone::Plain,
            is_bold: false,
        }),
    };
    let (sign, show) = if shown.is_some() {
        (Icon::EyeShut, words::hide())
    } else {
        (Icon::Eye, words::show())
    };

    let until = app
        .clipboard_until
        .filter(|_| app.copied.as_ref() == Some(&place));
    let (copy_sign, copy) = if until.is_some() {
        ((Icon::Check, Tone::Accent), words::copied())
    } else {
        ((Icon::Copy, Tone::Plain), vde_words::common::copy())
    };

    let does = Element::Flowing(
        2.0,
        vec![
            quiet(
                first_button_key(&place),
                copy_sign,
                copy,
                Message::Copies(place.clone()),
            ),
            quiet(
                "show-it",
                (sign, Tone::Plain),
                show,
                Message::Shows(place.clone()),
            ),
            quiet(
                "change-it",
                (Icon::Edit, Tone::Plain),
                words::change(),
                Message::Changes(place),
            ),
        ],
    );
    let value = Area {
        least: LEAST,
        ..Area::of("the-secret", value)
    };

    let mut all = vec![value.into(), gap(6.0), beyond_the_edge(does), gap(10.0)];

    all.extend(until.map(|until| {
        let left = seconds_left(until, std::time::Instant::now());
        let words = Element::apart(
            6,
            vec![
                fill(
                    "copied-time",
                    Element::CloseProse(Text {
                        text: words::leaves_the_clipboard(left),
                        size: Size::Small,
                        tone: Tone::Faint,
                        is_bold: false,
                    }),
                ),
                Area {
                    wide: Wide::Snug,
                    least: 24.0,
                    means: Some(Message::ClearsTheClipboard),
                    ..Area::of("clear-now", small(words::clear_now(), Tone::Plain))
                }
                .into(),
            ],
        );
        let as_tall_as_its_words = Room {
            above: -4.0,
            below: -4.0,
            ..Room::default()
        };

        stacked(vec![
            Element::with_room(as_tall_as_its_words, words),
            gap(5.0),
            running_bar(until, CLIPBOARD_KEEPS),
            gap(12.0),
        ])
    }));
    all
}

fn letter_by_letter(text: &str) -> View {
    const MOST: usize = 4096;

    let tone_of = |letter: char| {
        if letter.is_numeric() {
            Tone::Accent
        } else if letter.is_alphabetic() || letter.is_whitespace() {
            Tone::Plain
        } else {
            Tone::Warning
        }
    };
    let alone = |letter: char| {
        Element::Text(Text {
            text: letter.to_string(),
            size: Size::Fixed,
            tone: tone_of(letter),
            is_bold: false,
        })
    };
    let is_cut = text.chars().nth(MOST).is_some();
    let shown = text
        .char_indices()
        .nth(MOST)
        .map_or(text, |(at, _)| &text[..at]);

    let mut lines: Vec<View> = shown
        .lines()
        .map(|line| match line {
            "" => gap(8.0),
            line => Element::Flowing(0.0, line.chars().map(alone).collect()),
        })
        .collect();

    if is_cut {
        lines.push(faint("…"));
    }

    Element::Several(Way::Flush, lines)
}

fn change_form(app: &Keyring, item: &Item, typed: vde_core::Secret, is_hidden: bool) -> View {
    let can_be_saved = !typed.is_empty();
    let field = Element::Quick(Box::new(Quick::Password(Password {
        typing: SecretTyping {
            key: NEW_SECRET.to_owned(),
            text: typed,
            unless_typed: words::new_secret().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden,
            typed: Rc::new(Message::Typed),
            entered: can_be_saved.then_some(Message::Saves),
        },
        is_wrong: false,
        is_busy: false,
        show: Some(Message::ShowsWhatIsTyped),
    })));
    let mut all = vec![field, gap(6.0)];

    if !NOBODY.contains(&item.by.as_str()) {
        all.push(prose(
            words::will_use_this(app.faces.called(&item.by)),
            Size::Small,
            Tone::Faint,
        ));
        all.push(gap(8.0));
    }

    all.push(Element::answers(vec![
        button(vde_words::common::cancel(), Some(Message::Leaves)),
        main_button(
            vde_words::common::save(),
            can_be_saved.then_some(Message::Saves),
        ),
    ]));
    stacked(all)
}

fn heading(app: &Keyring, name: &str, below: f32) -> [View; 3] {
    let name = Element::label(name).as_tall(SMALL_LINE * app.text_share.max(1.0));

    [gap(16.0), name, gap(below)]
}

fn details(app: &Keyring, item: &Item) -> Vec<View> {
    let mut attributes: Vec<(&String, &String)> = item
        .attributes
        .iter()
        .filter(|(name, value)| !model::is_of_the_machine(name) && !value.is_empty())
        .collect();

    attributes.sort_by_key(|(name, _)| model::place_of_a_detail(name));

    let modified = (item.changed != item.made && item.changed > 0).then(|| {
        detail(
            app,
            "modified",
            words::last_modified(),
            &app.times.day(item.changed),
        )
    });

    attributes
        .into_iter()
        .map(|(name, value)| detail(app, name, &model::called_detail(name), value))
        .chain(modified)
        .collect()
}

fn detail(app: &Keyring, key: &str, name: &str, value: &str) -> View {
    const TALL: f32 = 26.0;
    const NAMES: f32 = 64.0;

    let value = Area {
        told: Some(value.to_owned()),
        means: Some(Message::Nothing),
        ..Area::of(format!("detail:{key}"), plain(value))
    };

    Area {
        least: TALL,
        ..Area::of(
            format!("detail-row:{key}"),
            Element::row(vec![
                fixed(
                    format!("detail-name:{key}"),
                    NAMES * app.text_share.max(1.0),
                    Element::toned(name, Tone::Faint),
                ),
                value.into(),
            ]),
        )
    }
    .into()
}

fn who_reads(app: &Keyring, held: Held<'_>) -> Vec<View> {
    let place = held.place();
    let item = held.item;
    let saved_it = (!NOBODY.contains(&item.by.as_str())).then(|| {
        reader(
            app,
            &item.by,
            words::saved_it(app.times.day(item.made)),
            None,
        )
    });

    let others = model::others_that_read(item)
        .into_iter()
        .map(|(by, since)| {
            let revokes = quiet_words(
                format!("revoke:{by}"),
                words::take_back(),
                Tone::Plain,
                Message::TakesBack(place.clone(), by.clone()),
            );

            reader(
                app,
                by,
                words::allowed_since(app.times.day(since)),
                Some(revokes),
            )
        });
    let rows: Vec<View> = saved_it.into_iter().chain(others).collect();

    if rows.is_empty() {
        return rows;
    }

    heading(app, words::also_read_by(), 4.0)
        .into_iter()
        .chain(rows)
        .collect()
}

fn reader(app: &Keyring, program: &str, about: String, end: Option<View>) -> View {
    const TALL: f32 = 42.0;

    let words = in_two_lines(
        plain(app.faces.called(program)),
        faint(about),
        app.text_share,
    );
    let room = Room {
        after: if end.is_some() { -AROUND_QUIET } else { 0.0 },
        ..Room::default()
    };

    Area {
        least: TALL,
        ..Area::of(
            format!("reader:{program}"),
            Element::with_room(
                room,
                Element::row(
                    [
                        pictured(app.faces.small(program), Icon::Window, READER),
                        fill(format!("reader-words:{program}"), words),
                    ]
                    .into_iter()
                    .chain(end)
                    .collect(),
                ),
            ),
        )
    }
    .into()
}

fn by_day(app: &Keyring, item: &Item) -> Vec<View> {
    const TALL: f32 = 48.0;

    let today = app.times.today();
    let Some(month) = Month::of(item, today) else {
        return Vec::new();
    };
    let many: u64 = month.reads.iter().copied().map(u64::from).sum();
    let blocked: u64 = month.refusals.iter().copied().map(u64::from).sum();

    let told = [
        Some(words::read_times(many)),
        (blocked > 0).then(|| words::blocked_times(blocked)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");

    let curve = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: curve_of(&month, app.curve.clone()),
    })
    .told(told);
    let first = app
        .times
        .dates
        .day_and_month_in_short(date_of(today.first_kept()));
    let axis = Element::row(vec![
        faint(first),
        Element::Spread,
        faint(vde_words::common::today()),
    ])
    .as_tall(SMALL_LINE * app.text_share.max(1.0));

    heading(app, words::read_in_the_last_days(), 8.0)
        .into_iter()
        .chain([curve, gap(5.0), axis])
        .collect()
}
