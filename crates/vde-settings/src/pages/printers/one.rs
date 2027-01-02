use std::rc::Rc;

use vde_core::Rgb;
use vde_printing::{
    Activity, Choice, Chosen, Hold, Job, JobState, Level, Printer, Stuff, Subject, Supply,
};
use vde_theme::{contrast, mixed};
use vde_toolkit::{
    Area, Drawn, Drops, Element, Setting, Tone, Typing,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};
use vde_words::common;
use vde_work::PrintingErrand;

use super::{
    Asked, Concern, Deed, ForMe, Printers, chosen_for_everyone, does, for_everyone, message, said,
};
use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

const AROUND: f32 = 12.0;

pub fn fill(sheet: &mut Sheet, page: &Printers, printer: &Printer, is_narrow: bool) {
    sheet.free("", standing(page, printer, is_narrow));

    if !printer.supplies.is_empty() {
        sheet.headed(
            said::group_of_the_supplies(&printer.supplies),
            None,
            in_a_card::card("supplies", vec![supplies(&printer.supplies)]),
        );
    }

    let jobs = jobs(page, printer);

    if !jobs.is_empty() {
        sheet.card(words::printers_jobs(), None, jobs);
    }

    let mut mine = choices(printer, |choices| for_me(page, printer, choices));

    mine.push(my_default(page, printer));
    sheet.card(words::printers_choices(), None, mine);

    sheet.card("", None, vec![name(page, printer)]);
    sheet.card("", None, of_everyone(page, printer));
}

pub fn in_a_row(name: &str, about: &str, control: Setting<Message>, undo: Option<Message>) -> Row {
    Row::of(
        name,
        about,
        set_in_a_row(name, Element::setting(name, about, control, undo)),
    )
}

fn in_a_row_of_everyone(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(
        name,
        about,
        set_in_a_row(
            &format!("{name} of everyone"),
            Element::setting(name, about, control, None),
        ),
    )
}

fn set_in_a_row(key: &str, element: Element<Message>) -> Element<Message> {
    Area {
        least: CardRow::<Message>::TWO_LINES,
        ..Area::of(format!("row of {key}"), in_a_card::setting(element))
    }
    .into()
}

fn standing(page: &Printers, printer: &Printer, is_narrow: bool) -> Element<Message> {
    const BETWEEN: f32 = 12.0;
    const LONGEST_MESSAGE: usize = 240;

    let name = || printer.name.clone();

    let is_paused = printer.activity == Activity::Stopped;
    let is_turned = page.awaited(&Concern::Pausing(name())).is_some();

    let pauses = in_a_card::button(
        "pause or go on",
        if is_paused {
            words::printers_resume()
        } else {
            words::printers_pause()
        },
        (Tone::Plain, None),
        (!is_turned).then(|| {
            for_everyone(if is_paused {
                PrintingErrand::GoOn { name: name() }
            } else {
                PrintingErrand::Pause { name: name() }
            })
        }),
    );

    let is_sent = page.awaited(&Concern::TestPage(name())).is_some();
    let prints = in_a_card::button(
        "print a test page",
        if is_sent {
            words::printers_sending()
        } else {
            words::printers_print_test_page()
        },
        (Tone::Plain, None),
        (!is_sent && printer.takes_jobs).then(|| {
            does(Deed::TestPage {
                name: name(),
                document: words::printers_test_page().to_owned(),
            })
        }),
    );

    let about = [printer.place.as_ref(), printer.model.as_ref()]
        .into_iter()
        .flatten()
        .filter(|part| **part != printer.called)
        .map(|part| said::shortened(part))
        .collect::<Vec<_>>()
        .join(" · ");
    let named = vec![
        in_a_card::dot(Icon::Printer, printer.activity == Activity::Printing),
        in_a_card::bold_words(said::activity(printer), about),
    ];

    let mut parts = if is_narrow {
        vec![
            Element::apart(12, named),
            Element::gap(BETWEEN),
            Element::apart(8, vec![prints, pauses]),
        ]
    } else {
        vec![Element::apart(
            12,
            named.into_iter().chain([prints, pauses]).collect(),
        )]
    };
    let troubles = said::troubles(printer);

    for trouble in &troubles {
        parts.extend([
            Element::gap(BETWEEN),
            Element::apart(
                12,
                vec![
                    in_a_card::sign(Icon::Warning, trouble.tone),
                    Element::prose(&trouble.told, trouble.tone),
                ],
            ),
        ]);
    }

    let message = printer
        .said
        .as_deref()
        .map(str::trim)
        .filter(|said| !said.is_empty() && (is_paused || !troubles.is_empty()));

    if let Some(message) = message {
        parts.extend([
            Element::gap(BETWEEN),
            Element::prose(
                words::printers_says(said::cut_at(message, LONGEST_MESSAGE)),
                Tone::Faint,
            ),
        ]);
    }

    in_a_card::card(
        "how the printer is",
        vec![Element::around(AROUND, AROUND, Element::stacked(parts))],
    )
}

fn supplies(all: &[Supply]) -> Element<Message> {
    const MOST_IN_A_LINE: usize = 4;
    const LEAST: f32 = 150.0;

    Element::around(
        AROUND,
        AROUND,
        Element::Wrapped(
            all.len().clamp(1, MOST_IN_A_LINE),
            LEAST,
            all.iter().enumerate().map(supply).collect(),
        ),
    )
}

fn supply((at, supply): (usize, &Supply)) -> Element<Message> {
    const ABOVE_THE_BAR: f32 = 6.0;

    let tone = if supply.wants_care {
        Tone::Warning
    } else {
        Tone::Faint
    };
    let name = said::name_of_a_supply(supply);

    let parts = vec![
        in_a_card::words(name, ""),
        in_a_card::small(said::level(supply), tone),
        Element::gap(ABOVE_THE_BAR),
        bar(supply),
    ];

    Area::of(format!("supply {at}"), Element::stacked(parts)).into()
}

fn bar(supply: &Supply) -> Element<Message> {
    const TALL: f32 = 8.0;
    const SEEN: f32 = 2.0;
    const GROUND: f32 = 0.14;
    const LEAST_SEEN: f32 = 4.0;

    let share = match supply.level {
        Level::Percent(share) => f32::from(share) / 100.0,
        Level::SomeLeft | Level::Unknown => 0.0,
    };
    let colours: Vec<Rgb> = supply
        .colours
        .iter()
        .map(|colour| Rgb::new(colour.red, colour.green, colour.blue))
        .collect();
    let is_waste = supply.stuff == Stuff::Waste;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let round = rect.height / 2.0;
            let track = mixed(wear.raised, wear.text, GROUND);

            on.fill(rect, track, round);

            if share <= 0.0 {
                return;
            }

            let colours = match colours.as_slice() {
                [] => &[wear.accent][..],
                _ if is_waste => &[wear.faint][..],
                all => all,
            };
            let filled = vde_toolkit::widgets::Rect {
                width: (rect.width * share).max(on.of(LEAST_SEEN)),
                ..rect
            };

            let each = filled.width / colours.len() as f32;
            let outer = on.clip_within(filled);

            for (at, colour) in colours.iter().enumerate() {
                let part = vde_toolkit::widgets::Rect {
                    x: filled.x + each * at as f32,
                    width: each,
                    ..filled
                };

                on.fill(part, *colour, if colours.len() == 1 { round } else { 0.0 });
            }

            on.clip_to(outer);

            if colours.iter().any(|colour| contrast(*colour, track) < SEEN) {
                let line = on.of(1.0);

                on.border(filled, wear.faint, round, line);
            }
        }),
    })
}

fn jobs(page: &Printers, printer: &Printer) -> Vec<Row> {
    const MOST: usize = 50;

    let all: Vec<&Job> = page
        .seen
        .iter()
        .flat_map(|seen| &seen.jobs)
        .filter(|job| job.printer.eq_ignore_ascii_case(&printer.name))
        .collect();
    let more = all.len().saturating_sub(MOST);

    let more = (more > 0).then(|| {
        let told = words::printers_jobs_more(more);
        let row = CardRow::of("more jobs", vec![in_a_card::small(&told, Tone::Faint)]);

        Row::of("", "", row.view())
    });

    all.into_iter()
        .take(MOST)
        .map(|job| row_of_a_job(page, job))
        .chain(more)
        .collect()
}

fn row_of_a_job(page: &Printers, job: &Job) -> Row {
    let number = job.number;
    let (document, state) = (said::document(job), said::job(job));
    let short = said::shortened(&document);

    let awaited = page.awaited(&Concern::Job(number));
    let is_cancelled = awaited == Some(&Deed::ForEveryone(PrintingErrand::CancelJob(number)));
    let about = if is_cancelled {
        words::printers_job_cancelling().to_owned()
    } else {
        state
    };

    let pressed = |icon: Icon, told: String, errand: PrintingErrand| {
        let means = awaited.is_none().then(|| for_everyone(errand));

        Element::icon(icon, means).told(told)
    };
    let holds = match &job.state {
        JobState::Waiting => Some(pressed(
            Icon::Pause,
            words::printers_job_hold(&short),
            PrintingErrand::HoldJob(number),
        )),

        JobState::Held(Hold::UntilReleased | Hold::Until(_)) => Some(pressed(
            Icon::Play,
            words::printers_job_release(&short),
            PrintingErrand::ReleaseJob(number),
        )),

        _ => None,
    };
    let cancels = pressed(
        Icon::Close,
        words::printers_job_cancel(&short),
        PrintingErrand::CancelJob(number),
    );

    let parts = [
        in_a_card::sign(Icon::File, Tone::Faint),
        in_a_card::words(&document, &about),
    ]
    .into_iter()
    .chain(holds)
    .chain([cancels])
    .collect();
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        ..CardRow::of(format!("job {number}"), parts)
    };

    Row::of(&document, &about, row.view())
}

struct Shown {
    about: Subject,
    offered: Vec<Chosen>,
    loaded: Vec<Chosen>,
    of_everyone: Option<Chosen>,
    mine: Option<Chosen>,
}

impl Shown {
    fn of<T: Clone>(about: Subject, choice: &Choice<T>, kind: fn(T) -> Chosen) -> Option<Self> {
        choice.is_offered().then(|| Self {
            about,
            offered: choice.offered.iter().cloned().map(kind).collect(),
            loaded: Vec::new(),
            of_everyone: choice.of_everyone.clone().map(kind),
            mine: choice.mine.clone().map(kind),
        })
    }

    fn drops(&self, now: Option<&Chosen>, means: impl Fn(&Chosen) -> Deed) -> Setting<Message> {
        let text = now.map_or_else(|| words::printers_not_chosen().to_owned(), said::chosen);
        let (loaded, others): (Vec<&Chosen>, Vec<&Chosen>) = self
            .offered
            .iter()
            .partition(|one| self.loaded.contains(one));

        let entry = |one: &Chosen, about: &str| Entry {
            means: does(means(one)),
            icon: if now == Some(one) {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: said::chosen(one),
            about: about.to_owned(),
            chords: Vec::new(),
            marked: None,
        };
        let entries: Vec<Vec<Entry<Message>>> =
            [(loaded, words::printers_paper_loaded()), (others, "")]
                .into_iter()
                .filter(|(all, _)| !all.is_empty())
                .map(|(all, about)| all.into_iter().map(|one| entry(one, about)).collect())
                .collect();

        Setting::Drops {
            text,
            drops: Drops::Menu(Rc::new(move || entries.clone())),
        }
    }
}

fn choices(printer: &Printer, row: impl Fn(&Shown) -> Row) -> Vec<Row> {
    let choices = &printer.choices;

    let paper = Shown::of(Subject::Paper, &choices.paper, Chosen::Paper).map(|paper| Shown {
        loaded: choices
            .paper_loaded
            .iter()
            .cloned()
            .map(Chosen::Paper)
            .collect(),
        ..paper
    });

    [
        paper,
        Shown::of(Subject::Sides, &choices.sides, Chosen::Sides),
        Shown::of(Subject::Colour, &choices.colour, Chosen::Colour),
        Shown::of(Subject::Quality, &choices.quality, Chosen::Quality),
        Shown::of(Subject::Tray, &choices.tray, Chosen::Tray),
    ]
    .iter()
    .flatten()
    .map(row)
    .collect()
}

fn for_me(page: &Printers, printer: &Printer, shown: &Shown) -> Row {
    let name = &printer.name;

    let mine = match page.awaited(&Concern::MyChoice(name.clone(), shown.about)) {
        Some(Deed::ForMe(ForMe::Choose(_, chosen))) => Some(chosen),
        Some(Deed::ForMe(ForMe::Forget(..))) => None,
        _ => shown.mine.as_ref(),
    };
    let undo = mine
        .is_some()
        .then(|| does(Deed::ForMe(ForMe::Forget(name.clone(), shown.about))));

    in_a_row(
        said::subject(shown.about),
        "",
        shown.drops(mine.or(shown.of_everyone.as_ref()), |chosen| {
            Deed::ForMe(ForMe::Choose(name.clone(), chosen.clone()))
        }),
        undo,
    )
}

fn my_default(page: &Printers, printer: &Printer) -> Row {
    let name = &printer.name;

    let is_default = match page.awaited(&Concern::MyDefault) {
        Some(Deed::ForMe(ForMe::MakeDefault(wished))) => wished == name,
        Some(Deed::ForMe(ForMe::ForgetDefault)) => printer.is_default_of_everyone,
        _ => printer.is_default,
    };
    let undo = (is_default && !printer.is_default_of_everyone)
        .then(|| does(Deed::ForMe(ForMe::ForgetDefault)));

    in_a_row(
        words::printers_default_printer(),
        "",
        if is_default {
            Setting::Told(words::printers_is_default().to_owned())
        } else {
            Setting::Press {
                text: words::printers_set_as_default().to_owned(),
                means: Some(does(Deed::ForMe(ForMe::MakeDefault(name.clone())))),
            }
        },
        undo,
    )
}

fn name(page: &Printers, printer: &Printer) -> Row {
    let is_kept = page
        .awaited(&Concern::Naming(printer.name.clone()))
        .is_some();
    let keeps = page
        .renaming()
        .filter(|_| !is_kept)
        .map(|_| message(Asked::KeepName));

    let field = Setting::Typed(Typing {
        key: "name of the printer".to_owned(),
        text: page
            .typed_name
            .clone()
            .unwrap_or_else(|| printer.called.clone()),
        unless_typed: String::new(),
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(|name| message(Asked::TypeName(name))),
        entered: keeps.clone(),
    });
    let setting = Element::setting(common::name(), "", field, None);
    let element = match keeps {
        Some(keeps) => Element::row(vec![setting, Element::button(common::save(), keeps)]),
        None => setting,
    };

    Row::of(common::name(), "", set_in_a_row(common::name(), element))
}

fn of_everyone(page: &Printers, printer: &Printer) -> Vec<Row> {
    let name = &printer.name;
    let folds = Setting::Folds {
        is_open: page.shows_everyone,
        turned: message(Asked::UnfoldForEveryone),
    };

    let mut rows = vec![in_a_row(
        words::printers_for_everyone(),
        words::printers_for_everyone_about(),
        folds,
        None,
    )];

    if !page.shows_everyone {
        return rows;
    }

    rows.extend(choices(printer, |shown| {
        let wished = match page.awaited(&Concern::Choice(name.clone(), shown.about)) {
            Some(Deed::ForEveryone(PrintingErrand::ChooseForEveryone { choice, .. })) => {
                shown.offered.iter().find(|one| *choice == (*one).into())
            }

            _ => None,
        };

        in_a_row_of_everyone(
            said::subject(shown.about),
            "",
            shown.drops(wished.or(shown.of_everyone.as_ref()), |chosen| {
                chosen_for_everyone(name, chosen)
            }),
        )
    }));

    let makes_default = PrintingErrand::UsualForEveryone { name: name.clone() };
    let is_default = match page.awaited(&Concern::Default) {
        Some(wished) => *wished == Deed::ForEveryone(makes_default.clone()),
        None => printer.is_default_of_everyone,
    };

    let default = if is_default {
        Setting::Told(words::printers_is_default().to_owned())
    } else {
        Setting::Press {
            text: words::printers_set_as_default().to_owned(),
            means: Some(for_everyone(makes_default)),
        }
    };

    let takes = match page.awaited(&Concern::Taking(name.clone())) {
        Some(Deed::ForEveryone(PrintingErrand::TakeJobs { takes, .. })) => (*takes, true),
        _ => (printer.takes_jobs, false),
    };
    let turned = for_everyone(PrintingErrand::TakeJobs {
        name: name.clone(),
        takes: !takes.0,
    });

    let takes = match takes {
        (is_on, true) => Setting::Turning { is_on, turned },
        (is_on, false) => Setting::Switch { is_on, turned },
    };

    rows.extend([
        in_a_row_of_everyone(words::printers_default_printer(), "", default),
        in_a_row_of_everyone(
            words::printers_accepts_jobs(),
            words::printers_accepts_jobs_about(),
            takes,
        ),
    ]);
    rows
}
