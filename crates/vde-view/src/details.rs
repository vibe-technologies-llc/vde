use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use jiff::{ZonedDateTime, civil};
use vde_core::{Picture, Written};
use vde_dates::Dates;
use vde_picture::{Shot, Taken};
use vde_programs::Mimes;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Room, Text, Tone, Way, Wide,
    soft_graph::{self, Curve, SoftGraph},
    widgets::{self, Icon},
};
use vde_words::{numbers, sized};

use crate::{seen_as::plain_button, viewer::Message, words};

const BINS: usize = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    path: PathBuf,
    told: Vec<(String, String)>,
    spread: [f32; BINS],
}

#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub size: Option<(i32, i32)>,
    pub written: Option<Written>,
    pub small: Option<Picture>,
}

#[derive(Debug, Default)]
pub struct Details {
    facts: Option<Facts>,
    graph: soft_graph::Kept,
}

impl Facts {
    pub fn of(path: PathBuf, seen: &Seen, mimes: &Mimes, dates: &Dates) -> Self {
        const LARGE_ENOUGH: u32 = 160;

        let shot = vde_picture::shot(&path).unwrap_or_default();
        let about = fs::metadata(&path).ok();
        let kind = mimes.name_of(&mimes.of_a_file(&path));
        let weight = about.as_ref().map(|about| sized(about.len()));

        let file = [Some(kind), weight]
            .into_iter()
            .flatten()
            .filter(|told| !told.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let spread = match &seen.small {
            Some(small) => spread_of(&small.bytes),

            None => vde_picture::preview(&path, LARGE_ENOUGH, true)
                .map(|small| spread_of(&small.bytes))
                .unwrap_or_default(),
        };

        Self {
            told: told(&shot, seen, &file, dates),
            spread,
            path,
        }
    }

    pub fn is_of(&self, path: &Path) -> bool {
        self.path == path
    }
}

impl Details {
    pub fn learn(&mut self, facts: Facts) {
        self.facts = Some(facts);
    }

    pub fn pane(&self, wide: f32, path: &Path) -> Element<Message> {
        const WIDE: f32 = 272.0;
        const WIDEST_SHARE: f32 = 0.5;
        const INSIDE: Room = Room {
            before: 16.0,
            after: 16.0,
            above: 6.0,
            below: 16.0,
        };

        let mut parts = vec![heading(words::histogram())];

        if let Some(facts) = &self.facts {
            parts.push(self.histogram(facts));
            parts.push(Element::gap(10.0));

            if facts.path == path {
                parts.extend(facts.told.iter().map(|(name, told)| fact(name, told)));
            }
        }

        parts.push(Element::gap(10.0));
        parts.push(shows_in_the_folder());

        Element::from(Area {
            ground: Ground::Bar,
            wide: Wide::Fixed(WIDE.min(wide * WIDEST_SHARE)),
            is_from_the_top: true,
            ..Area::of(
                "details",
                Element::scrolled(
                    "details",
                    Element::with_room(INSIDE, Element::stacked(parts)),
                ),
            )
        })
    }

    fn histogram(&self, facts: &Facts) -> Element<Message> {
        const TALL: f32 = 64.0;
        const ABOVE: f32 = 1.25;

        let curve = Curve::through(
            facts
                .spread
                .iter()
                .enumerate()
                .map(|(at, share)| (at as f32 / (BINS - 1) as f32, *share)),
        );
        let graph = SoftGraph {
            most: (curve.highest() * ABOVE).max(f32::EPSILON),
            curve,
            ..SoftGraph::default()
        };
        let kept = self.graph.clone();

        Element::Drawn(Drawn {
            wide: None,
            tall: TALL,
            draw: Rc::new(move |rect, on| soft_graph::draw(&graph, rect, &kept, on)),
        })
    }
}

fn heading(text: &str) -> Element<Message> {
    Element::with_room(
        Room {
            above: 8.0,
            below: 8.0,
            ..Room::default()
        },
        Element::Text(Text {
            text: text.to_owned(),
            size: widgets::Size::Small,
            tone: Tone::Faint,
            is_bold: true,
        }),
    )
}

fn fact(name: &str, told: &str) -> Element<Message> {
    const NAMES: f32 = 96.0;
    const ABOVE: f32 = 5.0;

    Element::around(
        0.0,
        ABOVE,
        Element::Several(
            Way::Beside,
            vec![
                Element::Area(Box::new(Area {
                    wide: Wide::Fixed(NAMES),
                    ..Area::of(
                        format!("name of {name}"),
                        Element::CloseProse(Text {
                            text: name.to_owned(),
                            tone: Tone::Faint,
                            ..Text::default()
                        }),
                    )
                })),
                Element::CloseProse(Text {
                    text: told.to_owned(),
                    ..Text::default()
                }),
            ],
        ),
    )
}

fn shows_in_the_folder() -> Element<Message> {
    const OUTSIDE: f32 = -13.0;

    let button = plain_button(
        Some(Icon::FolderOpen),
        words::show_in_folder().to_owned(),
        Message::ShowInItsFolder,
    );

    Element::with_room(
        Room {
            before: OUTSIDE,
            ..Room::default()
        },
        Element::row(vec![button, Element::Spread]),
    )
}

fn spread_of(bytes: &[u8]) -> [f32; BINS] {
    let mut counted = [0.0_f32; BINS];

    for [blue, green, red, _] in bytes.as_chunks::<4>().0 {
        let light = (u32::from(*red) * 54 + u32::from(*green) * 183 + u32::from(*blue) * 19) >> 8;

        counted[(light as usize * BINS / 256).min(BINS - 1)] += 1.0;
    }

    let most = counted.iter().copied().fold(1.0, f32::max);
    let at = |place: usize| (counted[place.min(BINS - 1)] / most).sqrt();

    std::array::from_fn(|place| {
        (at(place.saturating_sub(1)) + 2.0 * at(place) + at(place + 1)) / 4.0
    })
}

fn colours_of(written: Written) -> String {
    vde_picture::name_of_the_colours(written)
        .unwrap_or_else(|| words::colors_of_its_own())
        .to_owned()
}

fn in_megapixels(across: i32, down: i32) -> String {
    const A_MILLION: f64 = 1e6;
    const WHOLE_FROM: f64 = 9.5;

    let millions = f64::from(across) * f64::from(down) / A_MILLION;

    if millions >= WHOLE_FROM {
        numbers().decimal(millions, 0)
    } else {
        numbers().shortest((millions * 10.0).round() / 10.0, 1)
    }
}

fn told(shot: &Shot, seen: &Seen, file: &str, dates: &Dates) -> Vec<(String, String)> {
    let tenths = |number: f64| numbers().shortest((number * 10.0).round() / 10.0, 1);
    let mut without_iso = shot.clone();

    without_iso.iso = None;

    [
        (
            words::fact_taken(),
            shot.taken.and_then(|taken| when(taken, dates)),
        ),
        (
            words::fact_size(),
            seen.size.map(|(across, down)| {
                words::size_and_megapixels(
                    down.to_string(),
                    in_megapixels(across, down),
                    across.to_string(),
                )
            }),
        ),
        (
            words::fact_file(),
            (!file.is_empty()).then(|| file.to_owned()),
        ),
        (words::fact_camera(), shot.camera()),
        (words::fact_lens(), shot.lens.clone()),
        (
            words::fact_exposure(),
            without_iso
                .exposed(tenths)
                .map(|told| told.replace(" · ", ", ")),
        ),
        (words::fact_iso(), shot.iso.map(|iso| iso.to_string())),
        (words::fact_colors(), seen.written.map(colours_of)),
    ]
    .into_iter()
    .filter_map(|(name, told)| Some((name.to_owned(), told?)))
    .collect()
}

fn when(taken: Taken, dates: &Dates) -> Option<String> {
    let day = civil::Date::new(
        i16::try_from(taken.year).ok()?,
        i8::try_from(taken.month).ok()?,
        i8::try_from(taken.day).ok()?,
    )
    .ok()?;
    let time = civil::Time::new(
        i8::try_from(taken.hour).ok()?,
        i8::try_from(taken.minute).ok()?,
        0,
        0,
    )
    .ok()?;
    let day_told = if day == ZonedDateTime::now().date() {
        vde_words::common::today().to_owned()
    } else {
        dates.date_in_full(day)
    };

    Some(words::date_at(day_told, dates.time(time)))
}

#[cfg(test)]
mod tests {
    use vde_dates::Dates;
    use vde_picture::{Shot, Taken};

    use super::{BINS, Seen, spread_of, told};

    #[test]
    fn only_what_is_known_is_told() {
        let dates = Dates::default();
        let mut shot = Shot::default();

        shot.iso = Some(200);
        shot.taken = Some(Taken {
            year: 2026,
            month: 8,
            day: 12,
            hour: 19,
            minute: 42,
        });

        let names = |shot: &Shot, size| {
            let seen = Seen {
                size,
                ..Seen::default()
            };

            told(shot, &seen, "", &dates)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };

        assert_eq!(names(&shot, Some((3, 2))), ["Taken", "Size", "ISO"]);
        assert!(names(&Shot::default(), None).is_empty());
    }

    #[test]
    fn the_histogram_rises_where_the_picture_is() {
        let dark = spread_of(&[10; 400]);
        let light = spread_of(&[250; 400]);

        assert!(dark[0] > 0.0 && dark[BINS - 1] < f32::EPSILON);
        assert!(light[BINS - 1] > 0.0 && light[0] < f32::EPSILON);
    }
}
