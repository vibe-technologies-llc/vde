use std::rc::Rc;

use vde_config::{StartPage, StartPart};
use vde_toolkit::{
    Area, BarButton, Drawn, Element, Leads, Many, Room, Text, Tone, Wide,
    launched::{AppTile, Best, Evenly, FoundRow, Launched},
    widgets::{Icon, Ink, Size},
};
use vde_words::common;

use crate::{
    App, Chosen, File, Hand, Item, Menu, PINNED, WITHOUT_A_SIDEBAR, leads_with, name_of_a_page,
    name_of_a_part, width_of, words,
};

const PAGE: &str = "page of the start menu";
const AROUND: f32 = 10.0;
const ROW: f32 = 34.0;
const BELOW_ALL: f32 = 10.0;
const LETTER: f32 = 26.0;
const BESIDE_A_NAME: f32 = 8.0;

struct Lettered {
    letter: Option<char>,
    begins: bool,
    from: usize,
    until: usize,
}

impl<M: Clone + 'static> Menu<'_, M> {
    pub(crate) fn page_shown(&self) -> Element<M> {
        let page = match self.page {
            StartPage::Pinned => self.page_of_the_parts(),
            StartPage::All => self.page_of_all_apps(),
            StartPage::Recent => self.page_of_recent_files(),
        };

        if !self.start.has_a_sidebar {
            return page;
        }

        let place = self
            .start
            .shown_pages()
            .iter()
            .position(|page| *page == self.page)
            .unwrap_or_default();

        Element::entry_of(PAGE, (place, key_of(self.page)), page)
    }

    fn titled(&self, title: Element<M>, command: Option<Element<M>>) -> Element<M> {
        const TALL: f32 = 52.0;
        const BESIDE: f32 = 10.0;

        let row = Element::apart(
            8,
            [title, Element::Spread]
                .into_iter()
                .chain(command)
                .collect(),
        );

        Area {
            least: TALL,
            ..Area::of(
                "head of the start menu",
                Element::with_room(
                    Room {
                        before: BESIDE,
                        after: BESIDE,
                        above: 0.0,
                        below: 3.0,
                    },
                    row,
                ),
            )
        }
        .into()
    }

    fn page_of_the_parts(&self) -> Element<M> {
        let parts = self.start.shown_parts();
        let first = leads_with(self.start);
        let is_titled = self.start.has_a_sidebar;

        let title = is_titled.then(|| {
            let named = self.placed_part(first, titled_by(name_of_a_part(first)));

            self.titled(named, None)
        });
        let parts: Vec<Element<M>> = parts
            .into_iter()
            .flat_map(|part| {
                let has_a_heading = if is_titled {
                    part != first
                } else {
                    part != StartPart::Pinned
                };
                let body = self.body_of(part, part == first);

                let heading = (has_a_heading && body.is_some()).then(|| self.heading_of(part));

                heading.into_iter().chain(body)
            })
            .collect();
        let body = Element::scrolled(
            "parts of the start menu",
            Element::with_room(
                Room {
                    before: AROUND,
                    after: AROUND,
                    above: 0.0,
                    below: BELOW_ALL,
                },
                Element::stacked(parts),
            ),
        );

        match title {
            Some(title) => Element::stacked(vec![title, body]),
            None => body,
        }
    }

    fn heading_of(&self, part: StartPart) -> Element<M> {
        let name = Element::with_room(
            Room {
                before: BESIDE_A_NAME,
                after: BESIDE_A_NAME,
                above: 6.0,
                below: 4.0,
            },
            Element::label(name_of_a_part(part)),
        );
        let named = self.placed_part(part, name);

        Element::with_room(
            Room {
                before: 0.0,
                after: 0.0,
                above: 4.0,
                below: 0.0,
            },
            Element::apart(0, vec![named, Element::Spread]),
        )
    }

    fn body_of(&self, part: StartPart, is_first: bool) -> Option<Element<M>> {
        const MOST_FILES: usize = 6;

        match part {
            StartPart::Pinned if self.pinned.is_empty() => {
                is_first.then(|| hint(words::pin_by_right_click()))
            }

            StartPart::Pinned => {
                let tiles = self.pinned.iter().map(|app| {
                    self.placed(&Chosen::App(app.id.clone()), PINNED, true, |hand| {
                        tile(app, hand)
                    })
                });

                Some(self.grid(tiles.collect()))
            }

            StartPart::MostUsed => {
                let tiles: Vec<Element<M>> = self
                    .most_used
                    .iter()
                    .map(|app| tile(app, self.hand(&Item::Found(app.id.clone()))))
                    .collect();

                (!tiles.is_empty()).then(|| self.grid(tiles))
            }

            StartPart::Recent => {
                let files: Vec<Element<M>> = self
                    .files
                    .iter()
                    .enumerate()
                    .take(MOST_FILES)
                    .map(|(place, file)| {
                        row_of_a_file(file, String::new(), self.hand(&Item::File(place)))
                    })
                    .collect();

                (!files.is_empty()).then(|| evenly((usize::MAX, 200.0 * self.share), 0.0, files))
            }
        }
    }

    fn grid(&self, tiles: Vec<Element<M>>) -> Element<M> {
        const LEAST: f32 = 80.0;

        evenly((usize::MAX, LEAST * self.share), 2.0, tiles)
    }

    fn page_of_all_apps(&self) -> Element<M> {
        const LEAST: f32 = 130.0;
        const BESIDE: f32 = 12.0;
        const BEFORE_THE_LETTER: f32 = 7.0;

        let wide = if self.start.has_a_sidebar {
            width_of(self.start) - WITHOUT_A_SIDEBAR as f32
        } else {
            width_of(self.start)
        };
        let columns = ((wide - 2.0 * BESIDE - LETTER) / (LEAST * self.share)).floor();
        let columns = (columns as usize).max(1);

        let (all, hands) = (Rc::clone(&self.all), Rc::clone(&self.hands));
        let rows: Rc<[Lettered]> = lettered(&all, columns).into();

        let many = Element::Many(Many {
            is_a_table: true,
            count: rows.len(),
            wide: None,
            tall: ROW * self.share.max(1.0),
            made: Rc::new(move |at| {
                let row = &rows[at];
                let apps = all[row.from..row.until].iter().map(|app| {
                    let hand = hands(&Item::Found(app.id.clone()));

                    row_of_an_app(app, String::new(), Vec::new(), hand)
                });

                Element::apart(
                    0,
                    vec![
                        letter_before(row.letter.filter(|_| row.begins)),
                        evenly((columns, 1.0), 0.0, filled(apps.collect(), columns)),
                    ],
                )
            }),
            picks: None,
            naming: None,
            named: None,
        });
        let list = Element::scrolled(
            "all apps",
            Element::with_room(
                Room {
                    before: BESIDE + BEFORE_THE_LETTER,
                    after: BESIDE,
                    above: 0.0,
                    below: BELOW_ALL,
                },
                many,
            ),
        );

        if self.start.has_a_sidebar {
            let title = self.titled(titled_by(name_of_a_page(StartPage::All)), None);

            Element::stacked(vec![title, list])
        } else {
            list
        }
    }

    fn page_of_recent_files(&self) -> Element<M> {
        let clear = (!self.files.is_empty()).then(|| {
            Element::BarButton(BarButton {
                icon: None,
                swatch: None,
                text: common::clear().to_owned(),
                is_chosen: false,
                is_main: false,
                is_small: true,
                leads: Leads::Nowhere,
                means: self.hand(&Item::ClearsTheFiles).means,
                menu: None,
            })
        });
        let title = self.titled(titled_by(name_of_a_page(StartPage::Recent)), clear);

        if self.files.is_empty() {
            let nothing = Element::Hollow(
                Icon::History,
                words::no_recent_files().to_owned(),
                words::no_recent_files_about().to_owned(),
            );

            return Element::stacked(vec![title, Element::scrolled("no recent files", nothing)]);
        }

        let mut rows = Vec::new();
        let mut day = None;

        for (place, file) in self.files.iter().enumerate() {
            if day != Some(&file.day) {
                day = Some(&file.day);
                rows.push(heading_of_a_day(&file.day));
            }

            let hand = self.hand(&Item::File(place));

            rows.push(row_of_a_file(file, file.about.clone(), hand));
        }

        let list = Element::scrolled(
            "recent files",
            Element::with_room(
                Room {
                    before: AROUND,
                    after: AROUND,
                    above: 0.0,
                    below: BELOW_ALL,
                },
                Element::stacked(rows),
            ),
        );

        Element::stacked(vec![title, list])
    }
}

const fn key_of(page: StartPage) -> &'static str {
    match page {
        StartPage::Pinned => "pinned",
        StartPage::All => "all",
        StartPage::Recent => "recent",
    }
}

fn titled_by<M>(name: &str) -> Element<M> {
    const ABOVE: f32 = 3.0;

    let title = Element::Text(Text {
        text: name.to_owned(),
        size: Size::Large,
        is_bold: true,
        ..Text::default()
    });

    Element::around(BESIDE_A_NAME, ABOVE, title)
}

pub fn pressed_name<M>(part: StartPart, name: Element<M>, means: M) -> Element<M> {
    Area {
        means: Some(means),
        wide: Wide::Snug,
        ..Area::of(Chosen::Part(part).to_string(), name)
    }
    .into()
}

fn hint<M>(text: &str) -> Element<M> {
    Element::with_room(
        Room {
            before: BESIDE_A_NAME,
            after: BESIDE_A_NAME,
            above: 2.0,
            below: 12.0,
        },
        Element::prose(text, Tone::Faint),
    )
}

fn heading_of_a_day<M>(day: &str) -> Element<M> {
    Element::with_room(
        Room {
            before: 9.0,
            after: 9.0,
            above: 8.0,
            below: 4.0,
        },
        Element::label(day),
    )
}

fn evenly<M>((most, least): (usize, f32), gap: f32, all: Vec<Element<M>>) -> Element<M> {
    Launched::Evenly(Evenly {
        most,
        least,
        gap,
        all,
    })
    .into()
}

fn filled<M>(mut all: Vec<Element<M>>, columns: usize) -> Vec<Element<M>> {
    while all.len() < columns {
        all.push(Element::gap(1.0));
    }

    all
}

fn tile<M>(app: &App, hand: Hand<M>) -> Element<M> {
    Launched::Tile(AppTile {
        name: app.name.clone(),
        icon: Icon::Window,
        picture: app.picture.clone(),
        means: hand.means,
        menu: hand.menu,
    })
    .into()
}

fn row_of_an_app<M>(app: &App, about: String, sought: Vec<String>, hand: Hand<M>) -> Element<M> {
    Launched::Row(FoundRow {
        icon: Icon::Window,
        picture: app.picture.clone(),
        name: app.name.clone(),
        sought,
        about,
        means: hand.means,
        menu: hand.menu,
    })
    .into()
}

fn row_of_a_file<M>(file: &File, about: String, hand: Hand<M>) -> Element<M> {
    let row: Element<M> = Launched::Row(FoundRow {
        icon: Icon::File,
        picture: file.picture.clone(),
        name: file.name.clone(),
        sought: Vec::new(),
        about,
        means: hand.means,
        menu: hand.menu,
    })
    .into();

    if file.told.is_empty() {
        row
    } else {
        row.told(file.told.clone())
    }
}

fn lettered(all: &[App], columns: usize) -> Vec<Lettered> {
    let mut rows: Vec<Lettered> = Vec::new();

    for (at, app) in all.iter().enumerate() {
        let letter = app.name.chars().next().map(initial);

        match rows.last_mut() {
            Some(row) if row.letter == letter && row.until - row.from < columns => row.until += 1,

            last => {
                let begins = last.is_none_or(|row| row.letter != letter);

                rows.push(Lettered {
                    letter,
                    begins,
                    from: at,
                    until: at + 1,
                });
            }
        }
    }

    rows
}

fn initial(letter: char) -> char {
    if letter.is_alphabetic() {
        letter.to_uppercase().next().unwrap_or(letter)
    } else {
        '#'
    }
}

fn letter_before<M>(letter: Option<char>) -> Element<M> {
    const WIDE: f32 = 19.0;
    const TALL: f32 = 18.0;

    let letter = letter.map(String::from).unwrap_or_default();

    Element::Drawn(Drawn {
        wide: Some(WIDE),
        tall: TALL,
        draw: Rc::new(move |within, on| {
            let ink = Ink::of(on.wear.accent_ink, on.wear.ground)
                .small()
                .bold_if(true);

            on.left(within, &letter, ink);
        }),
    })
}

pub fn found<M: Clone + 'static>(
    typed: &str,
    best: Option<Best<M>>,
    rows: Vec<FoundRow<M>>,
) -> Element<M> {
    let has_more = !rows.is_empty();
    let best = best.into_iter().flat_map(|best| {
        let below = has_more.then(|| Element::gap(AROUND));

        [Launched::Best(best).into()].into_iter().chain(below)
    });
    let rows = rows.into_iter().map(|row| Launched::Row(row).into());

    Element::scrolled(
        format!("found {typed}"),
        Element::around(AROUND, AROUND, Element::stacked(best.chain(rows).collect())),
    )
}

pub fn nothing_called_so<M>(text: String, about: String) -> Element<M> {
    Launched::Nothing(Icon::Search, text, about).into()
}

#[cfg(test)]
mod tests {
    use super::{App, lettered};

    #[test]
    fn apps_lie_in_rows_by_letter_and_a_letter_that_is_full_goes_on_below_without_its_name() {
        let apps: Vec<App> = ["Anki", "Ardour", "Archives", "Audacity", "Blender", "7-Zip"]
            .map(|name| App {
                id: name.to_owned(),
                name: name.to_owned(),
                picture: None,
            })
            .into();

        let rows: Vec<(Option<char>, bool, usize)> = lettered(&apps, 3)
            .into_iter()
            .map(|row| (row.letter, row.begins, row.until - row.from))
            .collect();

        assert_eq!(
            rows,
            [
                (Some('A'), true, 3),
                (Some('A'), false, 1),
                (Some('B'), true, 1),
                (Some('#'), true, 1),
            ]
        );
    }
}
