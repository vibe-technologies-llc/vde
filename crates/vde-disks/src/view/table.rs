use std::rc::Rc;

use vde_drives::Disk;
use vde_toolkit::{
    Area, Drawn, Element, Head, Tone,
    widgets::{Ink, Rect},
};
use vde_words::sized;

use super::strip::menu_of;
use crate::{
    app::{Disks, Message},
    draft::Stretch,
    listing::{By, free_of, used_of},
    naming::{format_told, lock_of, mounted_told, name_of},
    parts::{View, colour_of},
    words,
};

#[derive(Clone, Copy)]
struct Column {
    by: By,
    wide: f32,
}

struct Cell {
    text: String,
    tone: Tone,
    is_bold: bool,
    is_at_the_end: bool,
    wide: f32,
}

impl Column {
    fn all_of(app: &Disks) -> Vec<Self> {
        const NAME: f32 = 180.0;
        const FIRST_TO_GO: [By; 4] = [By::Mounted, By::Free, By::Format, By::Used];

        let mut all: Vec<Self> = [
            (By::Format, 92.0),
            (By::Mounted, 138.0),
            (By::Used, 80.0),
            (By::Free, 80.0),
            (By::Size, 80.0),
        ]
        .into_iter()
        .map(|(by, wide)| Self {
            wide: app.as_wide_as_its_text(wide),
            by,
        })
        .collect();
        let room = app.room() + 2.0 * super::WITHIN_THE_BAR - number(app) - NAME;

        for by in FIRST_TO_GO {
            let taken: f32 = all.iter().map(|column| column.wide).sum();

            if taken > room {
                all.retain(|column| column.by != by);
            }
        }

        all
    }

    const fn is_at_the_end(self) -> bool {
        matches!(self.by, By::Used | By::Free | By::Size)
    }
}

pub fn view(app: &Disks, disk: &Disk) -> (View, View) {
    let columns = Column::all_of(app);
    let mut stretches = app.stretches(disk);
    let chosen = app.stretch(disk).map(|stretch| stretch.start);

    app.order.sorts(&mut stretches, &app.seen);

    let rows = stretches
        .iter()
        .flat_map(|stretch| {
            let is_chosen = chosen == Some(stretch.start);

            [
                row(app, disk, stretch, &columns, is_chosen),
                Element::gap(1.0),
            ]
        })
        .collect();

    (
        heads(app, disk, &columns),
        Element::around(
            0.0,
            4.0,
            Element::with_one_mark(format!("rows of {}", disk.id()), Element::stacked(rows)),
        ),
    )
}

fn heads(app: &Disks, disk: &Disk, columns: &[Column]) -> View {
    let head = |by: By, wide, is_at_the_end| Head {
        text: named(by).to_owned(),
        wide,
        is_at_the_end,
        inset: 0.0,
        is_falling: (app.order.by == by).then_some(app.order.is_falling),
        total: total_of(app, disk, by),
        total_tone: Tone::Plain,
        means: Message::Sorts(app.order.pressed(by)),
        resized: None,
        menu: None,
    };
    let all = [
        head(By::Place, Some(number(app)), false),
        head(By::Name, None, false),
    ]
    .into_iter()
    .chain(
        columns
            .iter()
            .map(|column| head(column.by, Some(column.wide), column.is_at_the_end())),
    )
    .collect();

    Element::Heads(all).framed_by_what_holds_it()
}

fn number(app: &Disks) -> f32 {
    const WIDE: f32 = 52.0;

    app.as_wide_as_its_text(WIDE)
}

fn named(by: By) -> &'static str {
    match by {
        By::Place => words::number(),
        By::Name => words::new_name(),
        By::Format => words::format(),
        By::Mounted => words::mounted_at(),
        By::Used => words::used(),
        By::Free => words::free(),
        By::Size => words::size(),
    }
}

fn total_of(app: &Disks, disk: &Disk, by: By) -> Option<String> {
    let (used, _) = app.used_of(disk).unzip();

    match by {
        By::Used => used.map(sized),

        By::Free => {
            let free: u64 = app
                .stretches(disk)
                .iter()
                .filter_map(|stretch| {
                    if stretch.is_free() {
                        Some(stretch.size)
                    } else {
                        free_of(stretch, &app.seen)
                    }
                })
                .sum();

            used.map(|_| sized(free))
        }

        By::Size => Some(sized(disk.size)),
        By::Place | By::Name | By::Format | By::Mounted => None,
    }
}

fn row(
    app: &Disks,
    disk: &Disk,
    stretch: &Stretch<'_>,
    columns: &[Column],
    is_chosen: bool,
) -> View {
    const TALL: f32 = 31.0;
    const WITHIN: f32 = 11.0;
    const LOCK: f32 = 14.0;
    const BETWEEN: f32 = 8.0;

    let is_drafted = stretch.is_drafted;
    let toned = |tone| match tone {
        Tone::Plain | Tone::Faint if is_chosen || is_drafted => Tone::Accent,
        tone => tone,
    };
    let number = stretch
        .part
        .and_then(|part| part.number)
        .map_or_else(String::new, |number| number.to_string());
    let name = name_of(stretch);
    let lock = stretch.part.and_then(lock_of);
    let name_tone = toned(if stretch.is_free() {
        Tone::Faint
    } else {
        Tone::Plain
    });
    let number_tone = toned(Tone::Faint);
    let wide_before = self::number(app);

    let cells: Vec<Cell> = columns
        .iter()
        .map(|column| {
            let (text, tone, is_bold) = told(app, stretch, column.by);

            Cell {
                text,
                tone: toned(tone),
                is_bold,
                is_at_the_end: column.is_at_the_end(),
                wide: column.wide,
            }
        })
        .collect();
    let said = [number.as_str(), name.as_str()]
        .into_iter()
        .chain(cells.iter().map(|cell| cell.text.as_str()))
        .filter(|told| !told.is_empty())
        .collect::<Vec<_>>()
        .join(", ");

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let (within, behind) = (on.of(WITHIN), on.wear.ground);
            let inside = |left: f32, wide: f32| Rect {
                x: left + within,
                width: (wide - 2.0 * within).max(0.0),
                ..rect
            };
            let taken: f32 = cells.iter().map(|cell| on.of(cell.wide)).sum();
            let led = on.of(wide_before);

            let quiet = colour_of(number_tone, on.wear);
            let number_rect = inside(rect.x, led);
            let number_ink = Ink::of(quiet, behind);

            on.left(number_rect, &number, number_ink);
            on.tell_if_cut(number_rect, &number, number_ink);

            let mut room = inside(rect.x + led, rect.width - led - taken);
            let ink = colour_of(name_tone, on.wear);
            let (side, between) = (on.of(LOCK), on.of(BETWEEN));

            if lock.is_some() {
                room.width = (room.width - side - between).max(0.0);
            }

            let name_ink = Ink::of(ink, behind);
            let written = on.left(room, &name, name_ink);

            on.tell_if_cut(room, &name, name_ink);

            if let Some(sign) = lock {
                let at = Rect {
                    x: room.x + written + between,
                    width: side,
                    ..rect
                };

                on.icon_within(at, LOCK, sign, quiet, behind);
            }

            let mut left = rect.right() - taken;

            for cell in &cells {
                let wide = on.of(cell.wide);
                let cell_rect = inside(left, wide);
                let ink = Ink::of(colour_of(cell.tone, on.wear), behind).bold_if(cell.is_bold);

                if cell.is_at_the_end {
                    on.right(cell_rect, &cell.text, ink);
                } else {
                    on.left(cell_rect, &cell.text, ink);
                }

                on.tell_if_cut(cell_rect, &cell.text, ink);
                left += wide;
            }
        }),
    })
    .spoken(said);

    Area {
        least: TALL,
        is_chosen,
        means: app
            .draft
            .is_none()
            .then(|| Message::ChoosesPiece(stretch.start)),
        menu: app.draft.is_none().then(|| menu_of(app, disk, stretch)),
        ..Area::of(format!("row:{}", stretch.start), drawn)
    }
    .into()
}

fn told(app: &Disks, stretch: &Stretch<'_>, by: By) -> (String, Tone, bool) {
    const NEARLY_FULL: f64 = 0.9;
    const FULL: f64 = 0.97;

    let used = used_of(stretch, &app.seen);
    let share = used.unwrap_or_default() as f64 / stretch.size.max(1) as f64;

    let (fullness, is_full) = if share >= FULL {
        (Tone::Danger, true)
    } else if share >= NEARLY_FULL {
        (Tone::Warning, false)
    } else {
        (Tone::Plain, false)
    };

    match by {
        By::Place | By::Name => (String::new(), Tone::Plain, false),
        By::Format => (format_told(stretch), Tone::Plain, false),

        By::Mounted => {
            let is_mounted = stretch.part.is_some_and(|part| !part.at.is_empty());

            (
                mounted_told(stretch),
                if is_mounted { Tone::Plain } else { Tone::Faint },
                false,
            )
        }

        By::Used => (used.map_or_else(String::new, sized), fullness, is_full),

        By::Free => (
            free_of(stretch, &app.seen).map_or_else(String::new, sized),
            if fullness == Tone::Plain {
                Tone::Plain
            } else {
                Tone::Faint
            },
            false,
        ),

        By::Size => (sized(stretch.size), Tone::Plain, false),
    }
}
