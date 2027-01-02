use std::{cell::RefCell, rc::Rc};

use vde_config::Page;
use vde_core::is_found_in;
use vde_toolkit::{
    Area, Element, Ground, Room, Tone, Wide,
    in_a_card::{self, CardRow},
    widgets::Icon,
};

use crate::{
    Message, SettingsApp,
    pages::{below_a_head, icon_of, macros, name_of_a_group, sheets_of, title_of},
    sheet::Row,
    words,
};

pub const TOP: &str = "top of what is found";

#[derive(Default)]
pub struct Finding {
    known: RefCell<Option<Rc<Known>>>,
}

struct Known {
    pages: Vec<KnownPage>,
    groups: Vec<KnownGroup>,
}

struct KnownPage {
    page: Page,
    name: String,
    about: String,
}

#[derive(Default)]
struct FoundPages {
    by_name: Vec<Page>,
    by_about: Vec<Page>,
}

struct KnownGroup {
    page: Page,
    name: String,
    words: String,
    rows: Vec<KnownRow>,
}

struct KnownRow {
    id: String,
    name: String,
    about: String,
    element: Element<Message>,
}

struct Found<'a> {
    group: &'a KnownGroup,
    rows: Vec<&'a KnownRow>,
    is_by_name: bool,
}

impl Finding {
    pub fn forget(&mut self) {
        *self.known.get_mut() = None;
    }

    fn known(&self, app: &SettingsApp) -> Rc<Known> {
        if let Some(known) = &*self.known.borrow() {
            return Rc::clone(known);
        }

        let known = Rc::new(Known::of(app));

        *self.known.borrow_mut() = Some(Rc::clone(&known));
        known
    }
}

impl Known {
    fn of(app: &SettingsApp) -> Self {
        let pages = Page::all()
            .map(|page| KnownPage {
                page,
                name: format!("{} {}", page.name(), page.id()).to_lowercase(),
                about: told_of(page).to_lowercase(),
            })
            .collect();

        Self {
            pages,
            groups: Page::all().flat_map(|page| groups_of(page, app)).collect(),
        }
    }

    fn pages_found(&self, sought: &[String]) -> FoundPages {
        let mut found = FoundPages::default();

        for known in &self.pages {
            let is_named = |word: &String| is_found_in(&known.name, word);

            if sought.iter().all(is_named) {
                found.by_name.push(known.page);
            } else if sought
                .iter()
                .all(|word| is_named(word) || is_found_in(&known.about, word))
            {
                found.by_about.push(known.page);
            }
        }

        found
    }

    fn found(&self, sought: &[String]) -> Vec<Found<'_>> {
        let mut found: Vec<Found<'_>> = self
            .groups
            .iter()
            .filter_map(|group| group.found(sought))
            .collect();

        found.sort_by_key(|found| !found.is_by_name);
        found
    }
}

impl KnownGroup {
    fn found(&self, sought: &[String]) -> Option<Found<'_>> {
        let (of_the_row, of_the_group): (Vec<&String>, Vec<&String>) = sought
            .iter()
            .partition(|word| !is_found_in(&self.words, word));
        let is_named = |row: &KnownRow| sought.iter().any(|word| is_found_in(&row.name, word));
        let tells_of = |row: &KnownRow, word: &str| {
            is_found_in(&row.name, word) || is_found_in(&row.about, word)
        };

        let rows: Vec<&KnownRow> = self
            .rows
            .iter()
            .filter(|row| {
                let is_told = of_the_row.iter().all(|word| tells_of(row, word));
                let says_any =
                    !of_the_row.is_empty() || of_the_group.iter().any(|word| tells_of(row, word));

                is_told && says_any
            })
            .collect();

        (!rows.is_empty()).then(|| Found {
            group: self,
            is_by_name: rows.iter().any(|row| is_named(row)),
            rows,
        })
    }

    fn told(&self) -> String {
        if self.name.is_empty() {
            self.page.name().to_owned()
        } else {
            format!("{} · {}", self.page.name(), self.name)
        }
    }
}

impl Found<'_> {
    fn view(&self, sought: &Rc<[String]>) -> Element<Message> {
        const BELOW_THE_HEAD: f32 = 6.0;

        let named = self.group.told();
        let rows: Vec<Element<Message>> = self
            .rows
            .iter()
            .map(|row| row.element.clone().sought(Rc::clone(sought)))
            .collect();
        Area::of(
            format!("found on {named}"),
            Element::stacked(vec![
                self.head(&named),
                Element::gap(BELOW_THE_HEAD),
                Element::Rows(rows),
            ]),
        )
        .into()
    }

    fn head(&self, named: &str) -> Element<Message> {
        const LINE: f32 = 20.0;
        const SIGN: f32 = 16.0;
        const AFTER_THE_SIGN: u16 = 10;
        const PRESSED_BEYOND_THE_EDGE: f32 = -6.0;

        let page = self.group.page;
        let first = self.rows[0].id.clone();

        let shows = Element::from(Area {
            wide: Wide::Snug,
            least: LINE,
            around: (-PRESSED_BEYOND_THE_EDGE, 0.0),
            means: Some(Message::ShowOnPage(page, first)),
            ..Area::of(
                format!("show {named} on its page"),
                Element::apart(
                    AFTER_THE_SIGN,
                    vec![
                        in_a_card::small(words::show_on_page(), Tone::Faint),
                        in_a_card::small_sign(Icon::Right, Tone::Faint),
                    ],
                ),
            )
        })
        .called(words::shows_on_page(named));
        let parts = vec![
            in_a_card::sign_of(SIGN, icon_of(page), Tone::Faint),
            Element::label(named),
            Element::Spread,
            shows,
        ];

        Element::with_room(
            Room {
                after: PRESSED_BEYOND_THE_EDGE,
                ..Room::default()
            },
            Area {
                least: LINE,
                ..Area::of(
                    format!("head of {named}"),
                    Element::apart(AFTER_THE_SIGN, parts),
                )
            }
            .into(),
        )
    }
}

pub fn view(app: &SettingsApp) -> Element<Message> {
    const BETWEEN: f32 = 18.0;

    let sought: Rc<[String]> = app.words_sought().into();
    let known = app.finding.known(app);

    let (FoundPages { by_name, by_about }, found) =
        (known.pages_found(&sought), known.found(&sought));

    if by_name.is_empty() && by_about.is_empty() && found.is_empty() {
        return nothing(app);
    }

    let card_of = |key: &str, pages: Vec<Page>| {
        let rows = pages.iter().map(|page| row_of(*page, &sought)).collect();

        (!pages.is_empty()).then(|| in_a_card::card(key, rows))
    };
    let parts: Vec<Element<Message>> = card_of("pages found by their name", by_name)
        .into_iter()
        .chain(found.iter().map(|found| found.view(&sought)))
        .chain(card_of("pages found by what they are about", by_about))
        .collect();
    let parted = parts
        .into_iter()
        .enumerate()
        .flat_map(|(place, part)| {
            (place > 0)
                .then(|| Element::gap(BETWEEN))
                .into_iter()
                .chain([part])
        })
        .collect();

    below_a_head(
        TOP,
        title_of(&words::results_for(app.sought.trim()), None),
        Element::stacked(parted),
    )
}

#[cfg(test)]
impl SettingsApp {
    pub fn finds(&self, page: Page) -> bool {
        let sought = self.words_sought();
        let known = self.finding.known(self);

        let FoundPages { by_name, by_about } = known.pages_found(&sought);

        by_name.contains(&page)
            || by_about.contains(&page)
            || known
                .found(&sought)
                .iter()
                .any(|found| found.group.page == page)
    }
}

pub fn first_found(app: &SettingsApp) -> Option<Message> {
    let sought = app.words_sought();

    if sought.is_empty() {
        return None;
    }

    let known = app.finding.known(app);
    let (pages, found) = (known.pages_found(&sought), known.found(&sought));
    let of_a_row = found
        .first()
        .map(|found| Message::ShowOnPage(found.group.page, found.rows[0].id.clone()));
    let turns_to = |page: &Page| Message::Turn(*page);

    pages
        .by_name
        .first()
        .map(turns_to)
        .or(of_a_row)
        .or_else(|| pages.by_about.first().map(turns_to))
}

fn told_of(page: Page) -> String {
    match page {
        Page::Macros => format!("{} {}", page.about(), macros::search_words()),
        _ => page.about().to_owned(),
    }
}

fn groups_of(page: Page, app: &SettingsApp) -> Vec<KnownGroup> {
    let mut groups: Vec<KnownGroup> = Vec::new();

    for (part, sheet) in sheets_of(page, app) {
        for group in sheet.groups {
            let name = name_of_a_group(&group.name, part).to_owned();
            let of_the_group = format!("{} {name}", page.id());

            let rows: Vec<KnownRow> = group
                .every_row()
                .into_iter()
                .map(|row| known_as(row, &name, &of_the_group))
                .collect();

            if rows.is_empty() {
                continue;
            }

            if let Some(same) = groups.iter_mut().find(|known| known.name == name) {
                same.rows.extend(rows);
                continue;
            }

            let of_the_part = part.map_or("", |part| part.name());

            groups.push(KnownGroup {
                page,
                words: format!("{} {of_the_part} {name}", page.name()).to_lowercase(),
                name,
                rows,
            });
        }
    }

    groups
}

fn known_as(row: Row, group: &str, told_apart_by: &str) -> KnownRow {
    KnownRow {
        id: format!("{group}\t{}", row.name),
        name: row.name.to_lowercase(),
        about: row.about.to_lowercase(),
        element: row.element.told_apart_by(told_apart_by),
    }
}

fn row_of(page: Page, sought: &Rc<[String]>) -> Element<Message> {
    CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(page.name().to_owned()),
        means: Some(Message::Turn(page)),
        ..CardRow::of(
            format!("found {}", page.id()),
            vec![
                in_a_card::sign(icon_of(page), Tone::Faint),
                in_a_card::words(page.name(), page.about()).sought(Rc::clone(sought)),
                in_a_card::small_sign(Icon::Right, Tone::Faint),
            ],
        )
    }
    .view()
}

fn nothing(app: &SettingsApp) -> Element<Message> {
    const LEAST: f32 = 240.0;
    const ABOVE_AND_BELOW: f32 = 76.0;
    const SIGN: f32 = 32.0;

    let tall = (app.window_rules.room.1 / app.settings.text.share().max(1.0) as f32
        - ABOVE_AND_BELOW)
        .max(LEAST);
    let about = words::nothing_matches(app.sought.trim());

    in_a_card::hollow(
        TOP,
        (Ground::Clear, tall),
        in_a_card::sign_of(SIGN, Icon::Search, Tone::Faint),
        (words::nothing_is_called_that(), &about),
    )
}
