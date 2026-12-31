use std::rc::Rc;

use jiff::{Timestamp, civil::Date};
use vde_toolkit::{
    Area, Element, Ground, Menus, Ruled, Tone, Typing, Way, Wide,
    widgets::{Entry, Icon, Size},
};
use vde_words::common;

use super::{View, sign, written};
use crate::{
    app::{ACTIVE, Calculator, LINE, MISTAKE, Message, Mode},
    sheet::{Reading, Sum},
    words,
};

const AROUND_A_SUM: (f32, f32) = (14.0, 4.0);
const AROUND_AN_ANSWER: (f32, f32) = (10.0, 4.0);
const TALL_AS_A_LINE: f32 = 38.0;
const TALL_AS_A_HEADING: f32 = 28.0;

pub fn lines(app: &Calculator, key: &str) -> View {
    let rail = app.rail();
    let rows = if app.sought.is_some() {
        found(app, rail)
    } else {
        kept(app, rail)
    };

    if rows.is_empty() {
        let nothing = Element::Hollow(
            Icon::Search,
            words::nothing_found().to_owned(),
            words::nothing_found_about().to_owned(),
        );

        return Element::scrolled(key, nothing);
    }

    let sheet = Element::ruled(rail, Element::stacked(rows));

    Element::scrolled(key, sheet)
}

pub fn size_of_figures(mode: Mode) -> Size {
    match mode {
        Mode::Programmer => Size::Fixed,
        Mode::Sheet | Mode::Units => Size::Plain,
    }
}

fn kept(app: &Calculator, rail: f32) -> Vec<View> {
    let book = app.book();
    let today = app.now.date();

    let mut rows = Vec::new();
    let mut headed = None;

    let is_headed = app.mode == Mode::Sheet;

    for (place, sum) in book.sums.iter().enumerate().skip(book.cleared) {
        if is_headed {
            head(app, rail, day_of(app, sum), &mut headed, &mut rows);
        }

        if book.edited() == Some(place) {
            rows.extend(active(app, rail));
        } else {
            rows.push(past(app, rail, place, sum));
        }
    }

    if book.edited().is_none() {
        if is_headed {
            head(app, rail, today, &mut headed, &mut rows);
        }

        rows.extend(active(app, rail));
    }

    rows
}

fn found(app: &Calculator, rail: f32) -> Vec<View> {
    let mut rows = Vec::new();
    let mut headed = None;

    for place in app.found() {
        let Some(sum) = app.book().sums.get(place) else {
            continue;
        };

        head(app, rail, day_of(app, sum), &mut headed, &mut rows);
        rows.push(past(app, rail, place, sum));
    }

    rows
}

fn day_of(app: &Calculator, sum: &Sum) -> Date {
    let second = i64::try_from(sum.at).unwrap_or_default();

    Timestamp::from_second(second)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(app.now.time_zone().clone())
        .date()
}

fn head(app: &Calculator, rail: f32, day: Date, headed: &mut Option<Date>, rows: &mut Vec<View>) {
    if *headed == Some(day) {
        return;
    }

    *headed = Some(day);

    let today = app.now.date();

    let name = if day == today {
        common::today().to_owned()
    } else if Some(day) == today.yesterday().ok() {
        common::yesterday().to_owned()
    } else if day.year() == today.year() {
        app.dates.day(day)
    } else {
        app.dates.date(day)
    };

    let heading = Area {
        ground: Ground::Ruled(Ruled::Page),
        around: AROUND_A_SUM,
        least: TALL_AS_A_HEADING,
        ..Area::of(format!("day:{day}"), Element::label(name))
    };
    let beside = Area {
        ground: Ground::Ruled(Ruled::Rail),
        wide: Wide::Fixed(rail),
        ..Area::of(format!("beside:{day}"), Element::gap(0.0))
    };

    rows.push(Element::Several(
        Way::Joined,
        vec![heading.into(), beside.into()],
    ));
}

fn past(app: &Calculator, rail: f32, place: usize, sum: &Sum) -> View {
    let size = size_of_figures(app.mode);
    let shown = app.shown_answer(sum);

    let typed = Area {
        ground: Ground::Ruled(Ruled::Page),
        around: AROUND_A_SUM,
        least: TALL_AS_A_LINE,
        means: Some(Message::Edits(place)),
        menu: Some(menu_of_a_line(app, place, shown.is_some())),
        told: Some(words::change_sum(&sum.typed)),
        ..Area::of(
            format!("sum:{place}"),
            written(sum.typed.as_str(), size, Tone::Plain, false),
        )
    };

    let mut beside = vec![Element::Spread];

    if app.pointed == Some(place)
        && let Some(answer) = &sum.answer
    {
        let copy =
            Element::icon(Icon::Copy, Some(Message::Nothing)).told(words::copy_this_answer());

        beside.push(Element::Copies(
            app.copy_of(answer, sum.written),
            Box::new(copy),
        ));
    }

    beside.extend(
        shown
            .as_ref()
            .map(|shown| written(shown.as_str(), size, Tone::Plain, true)),
    );

    let answer = Area {
        ground: Ground::Ruled(Ruled::Rail),
        wide: Wide::Fixed(rail),
        around: AROUND_AN_ANSWER,
        least: TALL_AS_A_LINE,
        means: shown.as_ref().map(|_| Message::Inserts(place)),
        menu: Some(menu_of_a_line(app, place, shown.is_some())),
        told: shown.as_ref().map(words::insert_answer),
        ..Area::of(format!("answer:{place}"), Element::row(beside))
    };
    let row = Element::Several(Way::Joined, vec![typed.into(), answer.into()]);

    Element::gliding(
        format!("line:{place}"),
        Element::LookedAt(
            Rc::new(move |is_pointed| Message::PointedAt(place, is_pointed)),
            Box::new(row),
        ),
    )
}

fn menu_of_a_line(app: &Calculator, place: usize, is_answered: bool) -> Menus<Message> {
    let is_searched_for = app.sought.is_some();
    let entry = |icon, text: &str, means| Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };

    let mut of_the_answer = Vec::new();

    if is_answered {
        of_the_answer.extend([
            entry(Icon::Copy, words::copy_answer(), Message::Copies(place)),
            entry(
                Icon::Undo,
                words::insert_answer_here(),
                Message::Inserts(place),
            ),
        ]);
    }

    of_the_answer.push(entry(Icon::Edit, words::change(), Message::Edits(place)));

    let mut groups = vec![of_the_answer];

    if !is_searched_for {
        groups.push(vec![entry(
            Icon::Trash,
            words::remove(),
            Message::Removes(place),
        )]);
    }

    Rc::new(move || groups.clone())
}

fn active(app: &Calculator, rail: f32) -> Vec<View> {
    let size = size_of_figures(app.mode);
    let is_wrong = matches!(app.live, Reading::Mistake(_));
    let shown = app.live_answer();

    let field = Element::Typing(Typing {
        key: LINE.to_owned(),
        text: app.book().line().to_owned(),
        unless_typed: words::type_a_sum().to_owned(),
        icon: None,
        takes_the_keys: app.sought.is_none(),
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Typed),
        entered: Some(Message::Entered),
    });

    let ground = |usual, when_wrong| Ground::Ruled(if is_wrong { when_wrong } else { usual });
    let typed = Area {
        ground: ground(Ruled::Written, Ruled::Wrong),
        around: AROUND_A_SUM,
        least: TALL_AS_A_LINE,
        ..Area::of(ACTIVE, field.framed_by_what_holds_it())
    };

    let mut beside = vec![Element::Spread];

    beside.extend(
        shown
            .as_ref()
            .map(|shown| written(shown.as_str(), size, Tone::Accent, true)),
    );

    let answer = Area {
        ground: ground(Ruled::Rail, Ruled::BesideTheWrong),
        wide: Wide::Fixed(rail),
        around: AROUND_AN_ANSWER,
        least: TALL_AS_A_LINE,
        is_chosen: shown.is_some(),
        ..Area::of("live", Element::row(beside))
    };

    let row = Element::Several(Way::Joined, vec![typed.into(), answer.into()]);
    let mut rows = vec![Element::gliding("active line", row)];

    if let Reading::Mistake(trouble) = &app.live {
        let said = Element::row(vec![
            sign(Icon::Trouble, Tone::Danger),
            Element::prose(words_for(trouble, app.book().line()), Tone::Danger),
        ]);
        let mistake = Area {
            ground: Ground::Ruled(Ruled::Page),
            around: (6.0, 4.0),
            least: TALL_AS_A_HEADING,
            ..Area::of(MISTAKE, said)
        };

        rows.push(Element::gliding("mistake", mistake.into()));
    }

    rows
}

pub fn words_for(trouble: &vde_sums::Trouble, typed: &str) -> String {
    use vde_sums::Trouble;

    let word = typed.get(trouble.at()).unwrap_or_default().trim();

    match trouble {
        Trouble::Empty { .. } | Trouble::MissingNumber { .. } => words::missing_number().to_owned(),
        Trouble::TooLong { .. } => words::too_long().to_owned(),
        Trouble::TooDeep { .. } => words::too_deep().to_owned(),
        Trouble::UnknownSign { sign, .. } => words::unknown_sign(sign),
        Trouble::UnknownWord { .. } => words::unknown_word(word),
        Trouble::Digits { .. } => words::no_number(word),
        Trouble::Unexpected { .. } => words::unexpected(word),
        Trouble::MissingUnit { .. } => words::missing_unit().to_owned(),
        Trouble::Arguments { wanted, .. } => words::takes_numbers(*wanted as u64),
        Trouble::DividedByZero { .. } => words::divided_by_zero().to_owned(),
        Trouble::OutOfRange { .. } => words::out_of_range().to_owned(),
        Trouble::TooMuchWork { .. } => words::too_much_work().to_owned(),
        Trouble::Undefined { .. } => words::undefined().to_owned(),
        Trouble::NotWhole { .. } => words::not_whole().to_owned(),
        Trouble::NotAShare { .. } => words::not_a_share().to_owned(),
        Trouble::MixedKinds { .. } => words::mixed_kinds().to_owned(),
        Trouble::NoSuchKind { .. } => words::no_such_kind().to_owned(),
        Trouble::NotPlain { .. } => words::not_plain().to_owned(),
        Trouble::TooWide { bits, .. } => words::too_wide(bits),
    }
}
