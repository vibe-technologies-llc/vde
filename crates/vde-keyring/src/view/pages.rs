use std::rc::Rc;

use vde_toolkit::{
    Area, BarButton, Choice, Element, Leads, Menus, Room, Setting, Text, Tone, Typing, Way,
    page_head::{AROUND, BESIDE_THE_WORDS, PageHead, Quiet, Search},
    widgets::{Icon, Size},
};
use vde_vault::{PASSING, Rule};

use super::{INSIDE, Seen, heeds, list, room_of_the_list, side};
use crate::{
    app::{Keyring, Message, Page, RING_NAME, name_of, rest_time},
    looking::place_of,
    model::NOBODY,
    parts::{
        AROUND_QUIET, View, button, centred, faint, fill, fixed, gap, icon, in_two_lines, padded,
        pictured, plain, prose, quiet_words, spring, stacked,
    },
    words,
};

const PICTURE: f32 = 24.0;
const ONE_LINE: f32 = 38.0;
const TWO_LINES: f32 = 48.0;
const BEFORE_THE_BUTTONS: f32 = 15.0;

pub fn shown(app: &Keyring, seen: &Seen) -> View {
    if app.is_searching() {
        return found(app, seen);
    }

    match &app.page {
        Page::All => everything(app, seen),
        Page::Lately => lately(app),
        Page::Program(program) => of_a_program(app, program, seen),
        Page::Ring(ring) => of_a_ring(app, ring),
    }
}

fn below_its_head(app: &Keyring, head: View, rest: Vec<View>) -> View {
    let heeds = heeds(app)
        .into_iter()
        .map(|heed| Element::with_room(beside(8.0), heed));

    stacked([head].into_iter().chain(heeds).chain(rest).collect())
}

fn with_a_search(app: &Keyring, head: PageHead<Message>) -> PageHead<Message> {
    const LEAST: f32 = 440.0;

    head.searched(Search {
        field: side::search(app),
        begins: Message::FindsChosen,
        is_begun: app.is_finding || app.is_searching(),
        has_room: room_of_the_list(app) >= LEAST * app.text_share.max(1.0),
    })
}

const fn beside(below: f32) -> Room {
    Room {
        before: INSIDE,
        after: INSIDE,
        above: 0.0,
        below,
    }
}

fn quiet_menu(key: &'static str, sign: Icon, told: &str, menu: Menus<Message>) -> View {
    Quiet {
        has_words: false,
        menu: Some(menu),
        ..Quiet::of(key, sign, told, None)
    }
    .element()
}

fn more(app: &Keyring) -> View {
    let entries = app.main_menu();

    quiet_menu(
        "more",
        Icon::More,
        words::more(),
        Rc::new(move || entries.clone()),
    )
}

fn sorts(app: &Keyring) -> View {
    let entries = app.order_menu();

    quiet_menu(
        "sorts",
        Icon::Sort,
        words::sort_by(),
        Rc::new(move || entries.clone()),
    )
}

fn everything(app: &Keyring, seen: &Seen) -> View {
    if app.has_nothing() {
        let head = PageHead::of(words::all_items(), vec![more(app)]).element();

        return below_its_head(app, head, vec![nothing_saved(app)]);
    }

    let head = PageHead::of(words::all_items(), vec![sorts(app), more(app)]);
    let head = with_a_search(app, head).element();

    below_its_head(app, head, vec![list::of_items(app, seen)])
}

fn in_the_middle(all: Vec<View>) -> View {
    const HIGHER_THAN_THE_MIDDLE: f32 = 60.0;

    stacked(
        [spring()]
            .into_iter()
            .chain(all)
            .chain([spring(), gap(HIGHER_THAN_THE_MIDDLE)])
            .collect(),
    )
}

fn nothing_here(sign: Icon, title: impl Into<String>, about: impl Into<String>) -> Vec<View> {
    const SIGN: f32 = 32.0;

    vec![
        Element::middle(icon(sign, SIGN, Tone::Faint)),
        gap(10.0),
        centred(title, Size::Plain, Tone::Plain, true),
        gap(1.0),
        centred(about, Size::Plain, Tone::Faint, false),
    ]
}

fn side_by_side(buttons: Vec<View>) -> View {
    Element::row(
        [Element::Spread]
            .into_iter()
            .chain(buttons)
            .chain([Element::Spread])
            .collect(),
    )
}

fn nothing_saved(app: &Keyring) -> View {
    let restores = button(
        words::bring_back_a_saved_copy(),
        Some(Message::AsksToBringBack),
    );
    let imports = app.others_that_keep().into_iter().map(|desktop| {
        button(
            words::import_from_ellipsis(name_of(desktop)),
            Some(Message::AsksToBringOver(desktop)),
        )
    });

    let mut all = nothing_here(
        Icon::Key,
        words::nothing_kept_title(),
        words::nothing_kept_about(),
    );

    all.extend([
        gap(BEFORE_THE_BUTTONS),
        side_by_side([restores].into_iter().chain(imports).collect()),
    ]);
    in_the_middle(all)
}

fn found(app: &Keyring, seen: &Seen) -> View {
    let many: usize = seen.groups.iter().map(|group| group.rows.len()).sum();
    let head = PageHead::of(words::found_count(many as u64), vec![sorts(app), more(app)]);
    let head = with_a_search(app, head).element();

    let rest = if app.is_searching() && many == 0 {
        in_the_middle(nothing_here(
            Icon::Search,
            words::nothing_called(&app.query),
            words::searched_everywhere(),
        ))
    } else {
        list::of_items(app, seen)
    };

    below_its_head(app, head, vec![rest])
}

fn of_a_program(app: &Keyring, program: &str, seen: &Seen) -> View {
    const BESIDE_ITS_NAME: f32 = AROUND - 9.0;

    let entries = app.program_menu(program);
    let more = quiet_menu(
        "more-of-the-app",
        Icon::More,
        words::more(),
        Rc::new(move || entries.clone()),
    );
    let head = PageHead {
        before: vec![Element::with_room(
            Room {
                before: BESIDE_ITS_NAME,
                ..Room::default()
            },
            pictured(app.faces.large(program), Icon::Window, PICTURE),
        )],
        ..PageHead::of(app.faces.called(program), vec![more])
    };
    let mut rest = Vec::new();

    if !NOBODY.contains(&program) {
        rest.push(Element::with_room(
            beside(0.0),
            stacked(vec![rule_of(app, program), location_of(app, program)]),
        ));
    }

    rest.push(if seen.groups.is_empty() {
        let mut all = nothing_here(
            Icon::Key,
            words::nothing_kept_title(),
            words::keeps_nothing_about(app.faces.called(program)),
        );

        all.extend([
            gap(BEFORE_THE_BUTTONS),
            side_by_side(vec![button(
                words::show_recent_access(),
                Some(Message::ShowsWhatItAsked(program.to_owned())),
            )]),
        ]);
        in_the_middle(all)
    } else {
        list::of_items(app, seen)
    });
    below_its_head(app, with_a_search(app, head).element(), rest)
}

fn rule_of(app: &Keyring, program: &str) -> View {
    let now = app.listed.rules.get(program).copied().unwrap_or_default();
    let all = [
        (words::ask(), Rule::Ask),
        (words::always(), Rule::Always),
        (words::never(), Rule::Never),
    ];
    let options = all
        .iter()
        .map(|&(text, rule)| (text.to_owned(), Message::Rules(program.to_owned(), rule)))
        .collect();

    setting(
        "other-items",
        Element::setting(
            words::what_it_may_read(),
            "",
            Setting::Choice {
                options,
                chosen: all.iter().position(|(_, rule)| *rule == now),
            },
            None,
        )
        .told(words::what_the_rules_mean()),
    )
}

fn location_of(app: &Keyring, program: &str) -> View {
    let place = place_of(program);
    let words = Area {
        told: Some(place.clone()),
        means: Some(Message::Nothing),
        ..Area::of(
            "location:words",
            in_two_lines(
                plain(words::place_of_the_app()),
                faint(place),
                app.text_share,
            ),
        )
    };
    let changes = button(
        words::change_the_place(),
        Some(Message::OffersNewPlaces(program.to_owned())),
    );

    padded(
        "location",
        (0.0, 4.0),
        TWO_LINES,
        Element::row(vec![words.into(), changes]),
    )
}

fn setting(key: &str, setting: View) -> View {
    padded(key, (0.0, 2.0), ONE_LINE, setting)
}

fn told_setting(app: &Keyring, key: &str, setting: View) -> View {
    const GROWS_BY: f32 = 30.0;

    let grown = TWO_LINES + (app.text_share - 1.0).max(0.0) * GROWS_BY;

    padded(key, (0.0, 0.0), TWO_LINES, setting.as_tall(grown))
}

fn row_of_words(app: &Keyring, key: &str, (name, about): (&str, String), end: Vec<View>) -> View {
    let words = vec![
        plain(name).as_tall(18.0 * app.text_share.max(1.0)),
        Element::CloseProse(Text {
            text: about,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ];
    let words = fill(format!("{key}:words"), stacked(words));

    padded(
        key,
        (0.0, 4.0),
        TWO_LINES,
        Element::row([words].into_iter().chain(end).collect()),
    )
}

fn lately(app: &Keyring) -> View {
    const WIDEST: f32 = 400.0;
    const BETWEEN_THE_ANSWERS: f32 = 4.0;
    const AFTER_THE_ANSWERS: f32 = BESIDE_THE_WORDS - 2.0;

    let choices = [(words::all(), false), (words::refused(), true)]
        .into_iter()
        .map(|(text, only_the_refused)| Choice {
            text: text.to_owned(),
            tone: Tone::Plain,
            means: Message::Filters(only_the_refused),
        })
        .collect();
    let chosen = usize::from(app.shows_only_the_refused);
    let entries = app.programs_menu();
    let of_whom = app
        .lately_of
        .as_ref()
        .map_or_else(|| words::all_apps().to_owned(), |it| app.faces.called(it));

    let whose = Element::BarButton(BarButton {
        icon: None,
        swatch: None,
        text: of_whom,
        is_chosen: false,
        is_main: false,
        is_small: false,
        leads: Leads::ToAList,
        means: None,
        menu: Some(Rc::new(move || entries.clone())),
    });

    let head = PageHead::of(
        words::lately(),
        vec![
            whose,
            fixed("before-the-answers", BETWEEN_THE_ANSWERS, gap(1.0)),
            Element::at_most(WIDEST, Element::Segmented(choices, Some(chosen))),
            fixed("after-the-answers", AFTER_THE_ANSWERS, gap(1.0)),
        ],
    );
    let list = list::of_what_was_asked(app).unwrap_or_else(|| {
        let (title, about) = if app.shows_only_the_refused {
            (words::nothing_refused(), "")
        } else {
            (words::nothing_was_asked(), words::nothing_was_asked_about())
        };

        in_the_middle(nothing_here(Icon::History, title, about))
    });

    below_its_head(app, with_a_search(app, head).element(), vec![list])
}

fn of_a_ring(app: &Keyring, ring: &str) -> View {
    let is_passing = ring == PASSING;
    let removes = (!is_passing).then(|| {
        Quiet {
            tone: Tone::Danger,
            ..Quiet::of(
                "remove-ring",
                Icon::Trash,
                words::remove_keyring(),
                Some(Message::AsksToRemoveTheRing(ring.to_owned())),
            )
        }
        .element()
    });
    let head = PageHead::of(app.called_ring(ring), removes.into_iter().collect());
    let head = with_a_search(app, head).element();
    let mut all = Vec::new();

    if is_passing {
        all.push(prose(words::gone_at_log_out(), Size::Plain, Tone::Faint));
        all.push(gap(14.0));
    } else {
        all.extend([
            Element::label(words::this_keyring()),
            gap(4.0),
            name_of_the_ring(app, ring),
            usual_switch(app, ring, ring == app.usual_ring()),
            gap(14.0),
        ]);
    }

    all.extend([Element::label(words::for_every_keyring()), gap(4.0)]);
    all.extend(for_every_keyring(app));
    all.extend(own_keys(app));

    let scrolled = Element::scrolled(
        format!("settings of {ring}"),
        Element::with_room(beside(INSIDE), Element::Several(Way::Flush, all)),
    );

    Element::page(below_its_head(app, head, vec![scrolled]))
}

fn own_keys(app: &Keyring) -> Vec<View> {
    let rows = app.listed.own.iter().map(|program| {
        let key = format!("own-key:{program}");

        padded(
            key.clone(),
            (0.0, 4.0),
            ONE_LINE,
            Element::row(vec![
                pictured(app.faces.small(program), Icon::Window, 20.0),
                fill(format!("{key}:name"), plain(app.faces.called(program))),
                Element::with_room(
                    Room {
                        after: -AROUND_QUIET,
                        ..Room::default()
                    },
                    quiet_words(
                        format!("{key}:delete"),
                        words::forget_ellipsis(),
                        Tone::Danger,
                        Message::AsksToForgetTheOwn(program.clone()),
                    ),
                ),
            ]),
        )
        .told(words::own_keys_about())
    });
    let rows: Vec<View> = rows.collect();

    if rows.is_empty() {
        return rows;
    }

    [gap(14.0), Element::label(words::own_keys()), gap(4.0)]
        .into_iter()
        .chain(rows)
        .collect()
}

fn for_every_keyring(app: &Keyring) -> Vec<View> {
    let locks = app.settings.locks_with_the_screen;
    let asks = app.listed.asks;
    let rest_times = app.rest_times_menu();
    let drops: Menus<Message> = Rc::new(move || rest_times.clone());
    let imports = app.others_that_keep().into_iter().map(|desktop| {
        let name = name_of(desktop);

        row_of_words(
            app,
            &format!("from-{name}"),
            (
                &words::keeps_passwords_too(name),
                words::stays_as_it_is(name),
            ),
            vec![button(
                words::bring_over_ellipsis(),
                Some(Message::AsksToBringOver(desktop)),
            )],
        )
    });

    [
        row_of_words(
            app,
            "opens-at-sign-in",
            (
                words::opens_when_you_sign_in(),
                words::with_the_password_of_this_computer().to_owned(),
            ),
            Vec::new(),
        ),
        setting(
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
        told_setting(
            app,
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
        setting(
            "asks-before-reading",
            Element::setting(
                words::ask_before_programs_read(),
                "",
                Setting::Switch {
                    is_on: asks,
                    turned: Message::AsksBeforeReading(!asks),
                },
                None,
            ),
        ),
        row_of_words(
            app,
            "locked-copy",
            (
                words::a_locked_copy(),
                words::a_locked_copy_about().to_owned(),
            ),
            vec![
                button(words::save_ellipsis(), Some(Message::AsksToSaveACopy)),
                button(words::bring_back_ellipsis(), Some(Message::AsksToBringBack)),
            ],
        ),
    ]
    .into_iter()
    .chain(imports)
    .collect()
}

fn name_of_the_ring(app: &Keyring, ring: &str) -> View {
    setting(
        "ring-name-row",
        Element::setting(
            vde_words::common::name(),
            "",
            Setting::Typed(Typing {
                key: RING_NAME.to_owned(),
                text: app.called_ring(ring),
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

fn usual_switch(app: &Keyring, ring: &str, is_usual: bool) -> View {
    let turned = if is_usual {
        Message::Nothing
    } else {
        Message::MakesUsual(ring.to_owned())
    };

    told_setting(
        app,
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
