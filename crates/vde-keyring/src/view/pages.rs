use std::rc::Rc;

use vde_toolkit::{
    Area, Choice, Element, Gathered, Ground, Menus, Password, Quick, SecretTyping, Setting, Tone,
    Typing, Way, Wide,
    widgets::{Icon, Size},
};
use vde_vault::{Item, Outcome, PASSING, Place, Read, Rule};

use crate::{
    app::{
        Editing, Keyring, Message, NEW_NAME, NEW_SECRET, RING_NAME, first_button_key, name_of,
        rest_time, row_key,
    },
    looking::place_of,
    model::{self, Held, NOBODY},
    parts::{
        View, bold, button, card, dangerous, faint, fill, fixed, gap, icon, large, main_button,
        name_with_a_mark, padded, pictured, plain, prose, sign_button, signed_button, small,
        stacked,
    },
    view::is_stacked,
    words,
};

const RIGHT: f32 = 300.0;
const DETAIL_NAME: f32 = 96.0;
const HEAD_SIGN: f32 = 44.0;
const PLAIN_SIGN: f32 = 30.0;
const HIDDEN: &str = "••••••••••••••••";
const BESIDE_A_ROW: f32 = 12.0;
const AROUND_A_WELL: f32 = 4.0;

fn head(sign: View, name: String, about: String, end: Option<View>) -> View {
    let mut all = vec![
        sign,
        fill(
            "head-words",
            stacked(vec![large(name), prose(about, Size::Small, Tone::Faint)]),
        ),
    ];

    all.extend(end);
    padded("head", (0.0, 0.0), HEAD_SIGN + 2.0, Element::row(all))
}

fn heading(key: &str, text: &str) -> View {
    padded(
        format!("heading:{key}"),
        (2.0, 0.0),
        22.0,
        Element::label(text),
    )
}

fn section(key: &str, name: &str, rows: Vec<View>) -> Vec<View> {
    vec![heading(key, name), card(format!("card:{key}"), rows)]
}

fn row(key: impl Into<String>, least: f32, all: Vec<View>) -> View {
    padded(key, (BESIDE_A_ROW, 5.0), least, Element::row(all))
}

fn two_lines(key: impl Into<String>, first: View, second: View) -> View {
    fill(key, stacked(vec![first, second]))
}

fn known(app: &Keyring, program: &str) -> String {
    app.faces.called(program)
}

fn sign_of(app: &Keyring, program: &str, side: f32) -> View {
    let picture = if side > PLAIN_SIGN {
        app.faces.large(program)
    } else {
        app.faces.small(program)
    };

    pictured(picture, Icon::Window, side)
}

pub fn program(app: &Keyring, program: &str) -> View {
    let kept = model::kept_by(&app.listed, &app.gone, program);
    let allowed = model::allowed_to(&app.listed, &app.gone, program);

    let about = match (kept.len(), allowed.len()) {
        (0, 0) => words::keeps_nothing().to_owned(),
        (0, many) => words::keeps_nothing_and_may_read(many as u64),
        (many, _) => words::keeps_things(many as u64),
    };
    let mut left = Vec::new();

    if !kept.is_empty() {
        left.push(heading("kept", words::what_it_keeps()));
        left.push(entries(app, &kept));
    }

    if !allowed.is_empty() {
        let rows = allowed
            .iter()
            .map(|held| (row_key(&held.place()), allowed_row(app, program, *held)))
            .collect();

        left.push(gliding_section("allowed", words::allowed_for_good(), rows));
    }

    if kept.is_empty() {
        let reads = model::lately_of(&app.listed, program);

        if !reads.is_empty() {
            let rows = reads
                .iter()
                .enumerate()
                .map(|(place, read)| own_read_row(app, place, read))
                .collect();

            left.extend(section("its-lately", words::lately(), rows));
        }
    }

    let mut right = Vec::new();

    if !NOBODY.contains(&program) {
        right.extend(rules(app, program));
        right.extend(section(
            "place",
            words::place_of_the_app(),
            vec![place_row(app, program)],
        ));
    }

    if !kept.is_empty() {
        let came = model::who_came_for(&app.listed, &app.gone, program);
        let rows = if came.is_empty() {
            vec![row("nobody-came", 34.0, vec![faint(words::nobody_came())])]
        } else {
            came.iter()
                .take(8)
                .enumerate()
                .map(|(place, read)| came_row(app, place, read))
                .collect()
        };

        right.extend(section("came", words::who_came_for_its_things(), rows));
    }

    let left = fill("left-column", Element::column(left));
    let columns = if right.is_empty() {
        left
    } else if is_stacked(app.width) {
        Element::column(vec![left, fill("right-column", Element::column(right))])
    } else {
        Element::Several(
            Way::Beside,
            vec![left, fixed("right-column", RIGHT, Element::column(right))],
        )
    };

    Element::column(vec![
        head(
            sign_of(app, program, HEAD_SIGN),
            known(app, program),
            about,
            None,
        ),
        columns,
    ])
}

fn rules(app: &Keyring, program: &str) -> Vec<View> {
    let now = app.listed.rules.get(program).copied().unwrap_or_default();
    let all = [
        (words::ask(), Rule::Ask),
        (words::always(), Rule::Always),
        (words::never(), Rule::Never),
    ];
    let choices = all
        .iter()
        .map(|&(text, rule)| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: Message::Rules(program.to_owned(), rule),
        })
        .collect();

    let chosen = all.iter().position(|(_, rule)| *rule == now);
    let well = Area {
        ground: Ground::Well,
        around: (3.0, 3.0),
        ..Area::of("rule-well", Element::Choices(choices, chosen))
    };
    let inner = stacked(vec![
        prose(words::when_it_wants_to_read(), Size::Plain, Tone::Plain),
        gap(8.0),
        well.into(),
        gap(8.0),
        prose(words::what_the_rules_mean(), Size::Small, Tone::Faint),
    ]);

    vec![
        heading("rules", words::what_it_may_read()),
        card(
            "card:rules",
            vec![padded(
                "rule-inside",
                (BESIDE_A_ROW, BESIDE_A_ROW),
                0.0,
                inner,
            )],
        ),
    ]
}

fn place_row(app: &Keyring, program: &str) -> View {
    let change = button(
        words::change_the_place(),
        Some(Message::OffersNewPlaces(program.to_owned())),
    );
    let told = stacked(vec![
        prose(place_of(program), Size::Small, Tone::Plain),
        gap(4.0),
        prose(
            words::place_of_the_app_about(known(app, program)),
            Size::Small,
            Tone::Faint,
        ),
        gap(8.0),
        Element::answers(vec![change]),
    ]);

    padded("place-inside", (BESIDE_A_ROW, BESIDE_A_ROW), 0.0, told)
}

fn gathered(rows: Vec<(String, View)>) -> View {
    Element::Gathering(
        rows.into_iter()
            .map(|(key, head)| Gathered {
                key,
                head,
                below: None,
            })
            .collect(),
    )
}

fn gliding_section(key: &str, name: &str, rows: Vec<(String, View)>) -> View {
    Element::gliding(
        format!("section:{key}"),
        Element::column(vec![heading(key, name), gathered(rows)]),
    )
}

fn entries(app: &Keyring, kept: &[Held<'_>]) -> View {
    let one = |held: &Held<'_>| {
        let place = held.place();
        let is_open = app.open.as_ref() == Some(&place);

        Gathered {
            key: row_key(&place),
            head: if is_open {
                open_head(app, *held)
            } else {
                closed_entry(app, *held)
            },
            below: is_open.then(|| below_an_open_entry(app, *held)),
        }
    };

    Element::Gathering(kept.iter().map(one).collect())
}

fn menu_of(app: &Keyring, place: &Place) -> Menus<Message> {
    let entries = app.entry_menu(place);

    Rc::new(move || entries.clone())
}

fn closed_entry(app: &Keyring, held: Held<'_>) -> View {
    let place = held.place();
    let key = row_key(&place);
    let is_chosen = app.chosen.contains(&place);
    let name = if is_chosen {
        Element::Text(vde_toolkit::Text {
            text: held.item.label.clone(),
            size: Size::Plain,
            tone: Tone::Accent,
            is_bold: true,
        })
    } else {
        plain(held.item.label.clone())
    };
    let mut all = vec![two_lines(
        format!("{key}:words"),
        name,
        faint(app.times.read_line(held.item.read)),
    )];

    if is_chosen {
        all.push(icon(Icon::Check, 14.0, Tone::Accent));
    } else if app.chosen.is_empty() {
        all.push(sign_button(
            Icon::Copy,
            words::copy_secret(),
            Message::Copies(place.clone()),
        ));
        all.push(sign_button(
            Icon::Down,
            words::unfold(),
            Message::Unfolds(place.clone()),
        ));
    }

    Area {
        around: (BESIDE_A_ROW, 5.0),
        least: 48.0,
        is_chosen,
        means: Some(Message::Pressed(place.clone())),
        menu: Some(menu_of(app, &place)),
        told: Some(held.item.label.clone()),
        ..Area::of(key, Element::row(all))
    }
    .into()
}

fn entry_line(app: &Keyring, held: Held<'_>) -> String {
    let ring = app.called_ring(&held.ring.id);
    let changed = app.times.day(held.item.changed);

    match held.item.read {
        Some(read) => words::entry_line(changed, app.times.when(read), ring),
        None => words::entry_line_unread(changed, ring),
    }
}

fn open_head(app: &Keyring, held: Held<'_>) -> View {
    let place = held.place();
    let key = row_key(&place);

    if let Some(Editing::Name {
        place: edited,
        name,
    }) = &app.editing
        && *edited == place
    {
        let field = Element::Typing(Typing {
            key: NEW_NAME.to_owned(),
            text: name.clone(),
            unless_typed: words::keyring_name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: Some(name.len()),
            typed: Rc::new(Message::Renamed),
            entered: Some(Message::KeepsTheName),
        });

        return row(
            key,
            52.0,
            vec![
                fill("new-name-field", field),
                sign_button(Icon::Check, words::keep_the_name(), Message::KeepsTheName),
                sign_button(Icon::Close, words::leave_the_name(), Message::Leaves),
            ],
        );
    }

    let words = stacked(vec![
        bold(held.item.label.clone()),
        prose(entry_line(app, held), Size::Small, Tone::Faint),
    ]);
    let more = Area {
        wide: Wide::Fixed(28.0),
        least: 28.0,
        menu: Some(menu_of(app, &place)),
        told: Some(words::more().to_owned()),
        ..Area::of(
            format!("{key}:more"),
            Element::middle(icon(Icon::More, 14.0, Tone::Plain)),
        )
    };

    let all = vec![
        fill(format!("{key}:words"), words),
        sign_button(
            Icon::Pencil,
            words::rename_entry(),
            Message::Renames(place.clone()),
        ),
        more.into(),
        sign_button(Icon::Up, words::fold(), Message::Folds),
    ];

    Area {
        around: (BESIDE_A_ROW, 6.0),
        least: 52.0,
        means: Some(Message::Pressed(place.clone())),
        menu: Some(menu_of(app, &place)),
        told: Some(held.item.label.clone()),
        ..Area::of(key, Element::row(all))
    }
    .into()
}

fn secret_line(app: &Keyring, held: Held<'_>) -> View {
    let place = held.place();

    if let Some(Editing::Value {
        place: edited,
        typed,
        is_hidden,
    }) = &app.editing
        && *edited == place
    {
        return change_form(app, held.item, typed.clone(), *is_hidden);
    }

    let shown = app
        .shown
        .as_ref()
        .filter(|(shown, _)| *shown == place)
        .map(|(_, value)| value);
    let value = match shown {
        Some(value) => match value.as_text() {
            Some(text) => prose(text, Size::Code, Tone::Plain).hushed(words::shown_but_not_told()),
            None => prose(words::not_text(), Size::Small, Tone::Faint),
        },
        None => small(HIDDEN, Tone::Plain),
    };
    let (sign, told) = if shown.is_some() {
        (Icon::EyeShut, words::hide_secret())
    } else {
        (Icon::Eye, words::show_secret())
    };

    let show = Area {
        ground: Ground::Button,
        wide: Wide::Fixed(28.0),
        least: 28.0,
        means: Some(Message::Shows(place.clone())),
        told: Some(told.to_owned()),
        ..Area::of(
            first_button_key(&place),
            Element::middle(icon(sign, 14.0, Tone::Plain)),
        )
    };
    let words = two_lines("secret-words", faint(words::secret()), value);

    let buttons = vec![
        show.into(),
        button(words::change(), Some(Message::Changes(place.clone()))),
        signed_button(
            Icon::Copy,
            vde_words::common::copy(),
            Message::Copies(place),
            true,
        ),
    ];
    let (inner, above_and_below) = if is_stacked(app.width) {
        let inner = stacked(vec![words, gap(6.0), Element::answers(buttons)]);

        (inner, BESIDE_A_ROW - AROUND_A_WELL)
    } else {
        let inner = Element::row(std::iter::once(words).chain(buttons).collect());

        (inner, 4.0)
    };

    let well = Area {
        ground: Ground::Well,
        around: (BESIDE_A_ROW - AROUND_A_WELL, above_and_below),
        least: 44.0,
        ..Area::of("secret-well", inner)
    };

    padded(
        "secret-around",
        (AROUND_A_WELL, AROUND_A_WELL),
        0.0,
        well.into(),
    )
}

fn change_form(app: &Keyring, item: &Item, typed: vde_core::Secret, is_hidden: bool) -> View {
    let can_be_saved = !typed.is_empty();
    let field = Element::Quick(Box::new(Quick::Password(Password {
        typing: SecretTyping {
            key: NEW_SECRET.to_owned(),
            text: typed,
            unless_typed: String::new(),
            icon: Some(Icon::Lock),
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
    let mut all = vec![faint(words::new_secret()), gap(4.0), field, gap(4.0)];

    if !NOBODY.contains(&item.by.as_str()) {
        all.push(prose(
            words::will_use_this(known(app, &item.by)),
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

    let well = Area {
        ground: Ground::Well,
        around: (BESIDE_A_ROW - AROUND_A_WELL, 8.0),
        ..Area::of("change-well", stacked(all))
    };

    padded(
        "change-around",
        (AROUND_A_WELL, AROUND_A_WELL),
        0.0,
        well.into(),
    )
}

fn below_an_open_entry(app: &Keyring, held: Held<'_>) -> Vec<(String, View)> {
    let place = held.place();
    let item = held.item;
    let mut all = vec![("secret".to_owned(), secret_line(app, held))];
    let details: Vec<View> = item
        .attributes
        .iter()
        .filter(|(name, _)| !model::is_of_the_machine(name))
        .map(|(name, value)| detail(app, name, value))
        .collect();

    if !details.is_empty() {
        let details = padded("details", (0.0, 4.0), 0.0, stacked(details));

        all.push(("details".to_owned(), details));
    }

    let readers: Vec<(&String, u64)> = item
        .readers
        .iter()
        .filter(|(by, _)| **by != item.by)
        .map(|(by, since)| (by, *since))
        .collect();

    if !readers.is_empty() {
        let rows = readers
            .iter()
            .enumerate()
            .map(|(at, (program, since))| reader_row(app, &place, at, program, *since))
            .collect();

        let readers = padded("readers", (0.0, 2.0), 0.0, stacked(rows));

        all.push(("readers".to_owned(), readers));
    }

    let made = if NOBODY.contains(&item.by.as_str()) {
        fill("made", gap(1.0))
    } else {
        fill(
            "made",
            prose(
                words::made_by(known(app, &item.by), app.times.day(item.made)),
                Size::Small,
                Tone::Faint,
            ),
        )
    };

    let last = row(
        "made-row",
        52.0,
        vec![
            made,
            dangerous(
                "remove-entry",
                Icon::Trash,
                words::remove(),
                Message::Removes(vec![place]),
            ),
        ],
    );

    all.push(("made".to_owned(), last));
    all
}

fn detail(app: &Keyring, name: &str, value: &str) -> View {
    let wide = if is_stacked(app.width) {
        DETAIL_NAME * 0.75
    } else {
        DETAIL_NAME
    };
    let value = Area {
        told: Some(value.to_owned()),
        means: Some(Message::Nothing),
        ..Area::of(format!("detail:{name}"), plain(value))
    };

    padded(
        format!("detail-row:{name}"),
        (BESIDE_A_ROW, 0.0),
        28.0,
        Element::row(vec![
            fixed(format!("detail-name:{name}"), wide, faint(name)),
            value.into(),
        ]),
    )
}

fn reader_row(app: &Keyring, place: &Place, at: usize, program: &str, since: u64) -> View {
    let heading = if at == 0 { words::also_read_by() } else { "" };
    let mut all = Vec::new();

    if !is_stacked(app.width) {
        all.push(fixed(
            format!("also:{at}"),
            DETAIL_NAME,
            prose(heading, Size::Small, Tone::Faint),
        ));
    }

    all.push(sign_of(app, program, 20.0));
    all.push(two_lines(
        format!("reader:{program}"),
        plain(known(app, program)),
        faint(words::allowed_since(app.times.day(since))),
    ));
    all.push(button(
        words::take_back(),
        Some(Message::TakesBack(place.clone(), program.to_owned())),
    ));
    row(format!("reader-row:{program}"), 40.0, all)
}

fn allowed_row(app: &Keyring, program: &str, held: Held<'_>) -> View {
    let place = held.place();
    let since = held.item.readers.get(program).copied().unwrap_or_default();
    let when = app.times.day(since);
    let about = if NOBODY.contains(&held.item.by.as_str()) {
        words::allowed_since(when)
    } else {
        words::kept_by_and_allowed(known(app, &held.item.by), when)
    };

    row(
        format!("allowed:{}", row_key(&place)),
        48.0,
        vec![
            sign_of(app, &held.item.by, 20.0),
            two_lines(
                format!("allowed-words:{}", row_key(&place)),
                plain(held.item.label.clone()),
                faint(about),
            ),
            button(
                words::take_back(),
                Some(Message::TakesBack(place, program.to_owned())),
            ),
        ],
    )
}

fn refusal(key: String, came_of_it: Outcome) -> Option<View> {
    let text = match came_of_it {
        Outcome::Read => return None,
        Outcome::PersonSaidNo => words::you_said_no(),
        Outcome::IsSetToNever => words::set_to_never(),
    };

    Some(
        Area {
            wide: Wide::Snug,
            ..Area::of(
                key,
                Element::row(vec![
                    icon(Icon::Prohibited, 14.0, Tone::Warning),
                    small(text, Tone::Warning),
                ]),
            )
        }
        .into(),
    )
}

fn own_read_row(app: &Keyring, at: usize, read: &Read) -> View {
    let mut all = vec![two_lines(
        format!("own-read:{at}"),
        plain(read.label.clone()),
        faint(app.times.with_a_comma(read.at)),
    )];

    all.extend(refusal(format!("own-refusal:{at}"), read.came_of_it));
    row(format!("own-read-row:{at}"), 48.0, all)
}

fn came_row(app: &Keyring, at: usize, read: &Read) -> View {
    let who = known(app, &read.program);
    let told = if read.came_of_it == Outcome::Read {
        words::read_one(who)
    } else {
        words::asked_for_one(who)
    };
    let mut lines = vec![plain(told), faint(app.times.with_a_comma(read.at))];

    lines.extend(match read.came_of_it {
        Outcome::Read => None,
        Outcome::PersonSaidNo => Some(small(words::you_said_no(), Tone::Warning)),
        Outcome::IsSetToNever => Some(small(words::set_to_never(), Tone::Warning)),
    });

    row(
        format!("came-row:{at}"),
        48.0,
        vec![
            sign_of(app, &read.program, 18.0),
            fill(format!("came-words:{at}"), stacked(lines)),
        ],
    )
}

pub fn lately(app: &Keyring) -> View {
    const WIDE_CHOICE: f32 = 190.0;

    let choices = [(words::all(), false), (words::refused(), true)]
        .into_iter()
        .map(|(text, only_the_refused)| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: Message::Filters(only_the_refused),
        })
        .collect();
    let well = Area {
        ground: Ground::Well,
        wide: Wide::Fixed(WIDE_CHOICE),
        around: (3.0, 3.0),
        ..Area::of(
            "filter-well",
            Element::Choices(choices, Some(usize::from(app.shows_only_the_refused))),
        )
    };
    let mut all = vec![head(
        icon(Icon::History, PLAIN_SIGN, Tone::Faint),
        words::lately().to_owned(),
        words::which_read_what().to_owned(),
        Some(well.into()),
    )];
    let mut day = None;
    let mut rows = Vec::new();
    let shown = app
        .listed
        .lately
        .iter()
        .filter(|read| !app.shows_only_the_refused || read.came_of_it != Outcome::Read);

    for (at, read) in shown.enumerate() {
        let date = app.times.date(read.at);

        if day != Some(date) {
            if let Some(day) = day {
                all.extend(section(
                    &format!("day:{day}"),
                    &app.times.heading(day),
                    std::mem::take(&mut rows),
                ));
            }

            day = Some(date);
        }

        rows.push(lately_row(app, at, read));
    }

    match day {
        Some(day) => all.extend(section(
            &format!("day:{day}"),
            &app.times.heading(day),
            rows,
        )),
        None => all.push(Element::Hollow(
            Icon::History,
            if app.shows_only_the_refused {
                words::nothing_refused().to_owned()
            } else {
                words::nothing_was_asked().to_owned()
            },
            if app.shows_only_the_refused {
                String::new()
            } else {
                words::nothing_was_asked_about().to_owned()
            },
        )),
    }

    Element::column(all)
}

fn lately_row(app: &Keyring, at: usize, read: &Read) -> View {
    let who = known(app, &read.program);
    let told = if read.came_of_it == Outcome::Read {
        words::read_by(who)
    } else {
        words::program_asked(who)
    };
    let mut all = vec![
        fixed(
            format!("lately-time:{at}"),
            56.0,
            faint(app.times.clock(read.at)),
        ),
        sign_of(app, &read.program, 18.0),
        two_lines(
            format!("lately-words:{at}"),
            plain(read.label.clone()),
            faint(told),
        ),
    ];

    all.extend(refusal(format!("lately-refusal:{at}"), read.came_of_it));

    let means = model::lately_held(&app.listed, &app.gone, read.item)
        .map(|held| Message::Unfolds(held.place()));

    Area {
        around: (BESIDE_A_ROW, 5.0),
        least: 48.0,
        means,
        told: Some(read.label.clone()),
        ..Area::of(format!("lately-row:{at}"), Element::row(all))
    }
    .into()
}

pub fn ring(app: &Keyring, ring: &str) -> View {
    let many = app
        .listed
        .rings
        .iter()
        .find(|known| known.id == ring)
        .map_or(0, |known| known.items.len()) as u64;
    let is_passing = ring == PASSING;
    let is_usual = ring == app.usual_ring();

    let about = if is_usual {
        words::the_usual_keyring(many)
    } else {
        words::a_keyring(many)
    };
    let sign = if is_passing {
        Icon::Hourglass
    } else {
        Icon::Key
    };

    let mut all = vec![head(
        icon(sign, PLAIN_SIGN, Tone::Faint),
        app.called_ring(ring),
        about,
        None,
    )];

    if is_passing {
        all.push(prose(words::gone_at_log_out(), Size::Plain, Tone::Faint));
    }

    all.extend(section(
        "every",
        words::for_every_keyring(),
        for_every_keyring(app),
    ));

    if !is_passing {
        all.extend(section(
            "this",
            words::this_keyring(),
            vec![name_of_the_ring(app, ring), usual_switch(ring, is_usual)],
        ));
        all.push(Element::answers(vec![dangerous(
            "remove-ring",
            Icon::Trash,
            words::remove_keyring(),
            Message::AsksToRemoveTheRing(ring.to_owned()),
        )]));
        all.extend(own_keys(app));
    }

    Element::column(all)
}

fn own_keys(app: &Keyring) -> Option<View> {
    let rows: Vec<(String, View)> = app
        .listed
        .own
        .iter()
        .map(|program| (program.clone(), own_key_row(app, program)))
        .collect();

    (!rows.is_empty()).then(|| gliding_section("own-keys", words::own_keys(), rows))
}

fn own_key_row(app: &Keyring, program: &str) -> View {
    row(
        format!("own-key:{program}"),
        48.0,
        vec![
            sign_of(app, program, 20.0),
            two_lines(
                format!("own-key-words:{program}"),
                plain(known(app, program)),
                faint(words::own_keys_about()),
            ),
            button(
                words::forget_ellipsis(),
                Some(Message::AsksToForgetTheOwn(program.to_owned())),
            ),
        ],
    )
}

fn setting_row(key: &str, setting: View) -> View {
    padded(key, (BESIDE_A_ROW, 6.0), 46.0, setting)
}

fn for_every_keyring(app: &Keyring) -> Vec<View> {
    let locks = app.settings.locks_with_the_screen;
    let rest_times = app.rest_times_menu();
    let drops: Menus<Message> = Rc::new(move || rest_times.clone());
    let copies = vec![
        button(words::save_ellipsis(), Some(Message::AsksToSaveACopy)),
        button(words::bring_back_ellipsis(), Some(Message::AsksToBringBack)),
    ];
    let copy_words = stacked(vec![
        plain(words::a_locked_copy()),
        prose(words::a_locked_copy_about(), Size::Small, Tone::Faint),
    ]);

    let copy = if is_stacked(app.width) {
        stacked(vec![copy_words, gap(6.0), Element::answers(copies)])
    } else {
        Element::row(
            std::iter::once(fill("copy-words", copy_words))
                .chain(copies)
                .collect(),
        )
    };

    let from_another = |desktop| {
        let name = name_of(desktop);

        padded(
            format!("from-{name}"),
            (BESIDE_A_ROW, 8.0),
            50.0,
            Element::row(vec![
                two_lines(
                    format!("from-{name}-words"),
                    plain(words::keeps_passwords_too(name)),
                    prose(words::stays_as_it_is(name), Size::Small, Tone::Faint),
                ),
                button(
                    words::bring_over_ellipsis(),
                    Some(Message::AsksToBringOver(desktop)),
                ),
            ]),
        )
    };

    let mut all = vec![
        row(
            "opens-at-sign-in",
            50.0,
            vec![two_lines(
                "opens-words",
                plain(words::opens_when_you_sign_in()),
                faint(words::with_the_password_of_this_computer()),
            )],
        ),
        setting_row(
            "locks-with-screen",
            Element::setting(
                words::lock_with_the_screen(),
                "",
                Setting::Switch {
                    is_on: locks,
                    turned: Message::LocksWithTheScreen(!locks),
                },
                None,
            ),
        ),
        setting_row(
            "locks-after",
            Element::setting(
                words::lock_after_resting(),
                words::when_nothing_was_touched(),
                Setting::Drops {
                    text: rest_time(app.settings.locks_after),
                    drops: vde_toolkit::Drops::Menu(drops),
                },
                None,
            ),
        ),
        padded("locked-copy", (BESIDE_A_ROW, 8.0), 50.0, copy),
    ];

    all.extend(app.others_that_keep().into_iter().map(from_another));
    all
}

fn name_of_the_ring(app: &Keyring, ring: &str) -> View {
    let text = app.called_ring(ring);

    setting_row(
        "ring-name-row",
        Element::setting(
            vde_words::common::name(),
            "",
            Setting::Typed(Typing {
                key: RING_NAME.to_owned(),
                text,
                unless_typed: words::keyring_name().to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: false,
                selects: None,
                typed: Rc::new(Message::RingNamed),
                entered: Some(Message::NamesTheRing(ring.to_owned())),
            }),
            None,
        ),
    )
}

fn usual_switch(ring: &str, is_usual: bool) -> View {
    let turned = if is_usual {
        Message::Nothing
    } else {
        Message::MakesUsual(ring.to_owned())
    };

    setting_row(
        "usual-row",
        Element::setting(
            words::usual_keyring(),
            words::programs_keep_new_things_here(),
            Setting::Switch {
                is_on: is_usual,
                turned,
            },
            None,
        ),
    )
}

pub fn search(app: &Keyring) -> View {
    let found = app.found();

    if found.is_empty() {
        return Element::column(vec![Element::Hollow(
            Icon::Search,
            words::nothing_called(&app.query),
            words::searched_everywhere().to_owned(),
        )]);
    }

    let mut rings: Vec<&str> = found.iter().map(|held| held.ring.id.as_str()).collect();

    rings.dedup();

    let within = match rings.as_slice() {
        [ring] => words::found_in_one(app.called_ring(ring)),
        [first, second] => words::found_in_two(app.called_ring(first), app.called_ring(second)),
        _ => words::found_in_several().to_owned(),
    };
    let rows = found
        .iter()
        .map(|held| (row_key(&held.place()), found_row(app, *held)))
        .collect();

    Element::column(vec![
        head(
            icon(Icon::Search, PLAIN_SIGN, Tone::Faint),
            words::found_count(found.len() as u64),
            within,
            None,
        ),
        gathered(rows),
    ])
}

fn found_row(app: &Keyring, held: Held<'_>) -> View {
    let place = held.place();
    let key = row_key(&place);
    let is_chosen = app.chosen.contains(&place);
    let marked = model::part_found(&held.item.label, &app.query);
    let program = known(app, &held.item.by);
    let about = format!("{program} · {}", app.called_ring(&held.ring.id));

    let mut all = vec![
        sign_of(app, &held.item.by, 20.0),
        two_lines(
            format!("{key}:words"),
            name_with_a_mark(held.item.label.clone(), marked, is_chosen),
            faint(about),
        ),
    ];

    if is_chosen {
        all.push(icon(Icon::Check, 14.0, Tone::Accent));
    } else {
        all.push(sign_button(
            Icon::Copy,
            words::copy_secret(),
            Message::Copies(place.clone()),
        ));
    }

    Area {
        around: (BESIDE_A_ROW, 5.0),
        least: 48.0,
        is_chosen,
        means: Some(Message::Pressed(place.clone())),
        menu: Some(menu_of(app, &place)),
        told: Some(held.item.label.clone()),
        ..Area::of(key, Element::row(all))
    }
    .into()
}
