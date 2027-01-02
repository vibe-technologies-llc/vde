use vde_drives::{Deed, Disk, Holds, Part};
use vde_toolkit::{
    Area, Dialog, Element, Setting, Tone, Wide,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};

use crate::{
    app::{Disks, Message},
    bench::Errand,
    naming::{format_called, part_called, table_called},
    parts::{View, bar, button, fill, icon, in_two_lines, small, text},
    words,
};

const WIDE: f32 = 420.0;

pub fn properties(app: &Disks, disk: &Disk, part: &Part) -> Dialog<Message> {
    let at = match part.number {
        Some(number) => words::part_of(&disk.name, number),
        None => disk.name.clone(),
    };
    let named = Element::apart(
        14,
        vec![
            icon(Icon::Drive, 28.0, Tone::Faint),
            fill(
                "named",
                in_two_lines(
                    text(part_called(part), Size::Plain, Tone::Plain, true),
                    small(at, Tone::Faint),
                    (18.0, 16.0),
                ),
            ),
        ],
    );
    let mut all = vec![named, Element::gap(14.0)];

    if let Some((used, whole)) = app.seen.used.get(&part.device) {
        let share = *used as f32 / (*whole).max(1) as f32;
        let fullness = match share {
            0.97.. => Tone::Danger,
            0.9.. => Tone::Warning,
            _ => Tone::Plain,
        };

        all.extend([
            bar(6.0, share, Tone::Accent),
            Element::gap(8.0),
            told(words::used(), (sized(*used), fullness), None),
            told(
                words::free(),
                (sized(whole.saturating_sub(*used)), Tone::Plain),
                None,
            ),
        ]);
    }

    all.push(told(words::size(), (sized(part.size), Tone::Plain), None));
    all.push(Element::gap(8.0));
    all.push(told(words::format(), (format_of(part), Tone::Plain), None));

    if matches!(part.holds, Holds::Files(_)) {
        let at: Vec<String> = part.at.iter().map(|at| at.display().to_string()).collect();

        all.push(match at.first() {
            Some(first) => told(
                words::mounted_at(),
                (at.join("\n"), Tone::Plain),
                Some(first.clone()),
            ),
            None => told(
                words::mounted_at(),
                (words::not_mounted().to_owned(), Tone::Faint),
                None,
            ),
        });
    }

    let device = part.device.display().to_string();

    all.push(told(
        words::device(),
        (device.clone(), Tone::Plain),
        Some(device),
    ));
    all.push(told(
        words::encryption(),
        (
            if part.is_encrypted {
                words::encrypted().to_owned()
            } else {
                words::not_encrypted().to_owned()
            },
            Tone::Plain,
        ),
        None,
    ));
    all.push(told(
        words::table(),
        (
            disk.table
                .map_or_else(words::no_table, table_called)
                .to_owned(),
            Tone::Plain,
        ),
        None,
    ));
    all.extend(begins(app, disk, part));

    let answers = Element::answers(vec![button(
        None,
        common::close(),
        Some(Message::ShowsTheProperties(None)),
    )]);

    Dialog {
        title: words::properties().to_owned(),
        icon: Icon::Info,
        view: Element::column(vec![Element::stacked(all), answers]),
        wide: WIDE,
        tall: 0.0,
        closed: Message::ShowsTheProperties(None),
    }
}

fn format_of(part: &Part) -> String {
    match &part.holds {
        Holds::Files(format) | Holds::Other(format) => format_called(format),
        Holds::Swap { .. } => words::swap().to_owned(),
        Holds::Locked => words::locked().to_owned(),
        Holds::More(_) => words::more_parts().to_owned(),
        Holds::Nothing => words::holds_nothing().to_owned(),
    }
}

fn told(name: &str, (told, tone): (String, Tone), copied: Option<String>) -> View {
    const NAME: f32 = 130.0;

    let copies = copied.map(|text| {
        Element::from(Area {
            wide: Wide::Snug,
            around: (0.0, 5.0),
            means: Some(Message::CopiesWhatIsShown(text)),
            told: Some(common::copy().to_owned()),
            ..Area::of(
                format!("copies:{name}"),
                icon(Icon::Copy, 15.0, Tone::Faint),
            )
        })
    });
    let lines = told
        .lines()
        .map(|line| text(line, Size::Plain, tone, false))
        .collect();

    Area {
        least: 34.0,
        ..Area::of(
            format!("told:{name}"),
            Element::apart(
                12,
                [
                    Element::from(Area {
                        wide: Wide::Fixed(NAME),
                        told: Some(name.to_owned()),
                        ..Area::of(format!("name:{name}"), Element::toned(name, Tone::Faint))
                    }),
                    fill(format!("value:{name}"), Element::stacked(lines)),
                ]
                .into_iter()
                .chain(copies)
                .collect(),
            ),
        )
    }
    .into()
}

fn begins(app: &Disks, disk: &Disk, part: &Part) -> Option<View> {
    let can_be_turned = matches!(part.holds, Holds::Files(_))
        && part.can_begin_with_the_machine()
        && !part.is_of_the_machine()
        && !disk.is_plugged_in;

    if !can_be_turned {
        return None;
    }

    let is_on = part.begins.as_ref().is_some_and(|begins| begins.is_on);
    let turned = Message::Begins(Box::new(Errand::Does(Deed::BeginsAtStart(
        Box::new(part.clone()),
        !is_on,
    ))));

    let control = if app.turns_what_begins_at_start(disk, part, !is_on) {
        Setting::Turning {
            is_on: !is_on,
            turned,
        }
    } else {
        Setting::Switch { is_on, turned }
    };

    Some(Element::setting(
        words::begins_at_start(),
        "",
        control,
        None,
    ))
}
