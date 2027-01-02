use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    ops::Range,
};

use vde_vault::{Day, Id, Item, Listed, Outcome, PASSING, Place, Read, Ring};

pub const NOBODY: [&str; 3] = ["", "?", "next to us"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub id: String,
    pub keeps: usize,
    pub may_read: usize,
    used: usize,
    latest: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Held<'a> {
    pub ring: &'a Ring,
    pub item: &'a Item,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    LastRead,
    Name,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    ring: usize,
    item: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
    WhatItSaved,
    WhatItMayRead,
    OfTheProgram(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub key: String,
    pub holds: Holds,
    pub rows: Vec<At>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub reads: Vec<u32>,
    pub refusals: Vec<u32>,
}

impl Held<'_> {
    pub fn place(self) -> Place {
        Place {
            ring: self.ring.id.clone(),
            item: self.item.id,
        }
    }

    pub fn is_at(self, place: &Place) -> bool {
        self.item.id == place.item && self.ring.id == place.ring
    }
}

impl At {
    pub fn held(self, listed: &Listed) -> Option<Held<'_>> {
        let ring = listed.rings.get(self.ring)?;
        let item = ring.items.get(self.item)?;

        Some(Held { ring, item })
    }
}

impl Order {
    fn puts_in_order(self, listed: &Listed, rows: &mut [At]) {
        let item = |at: &At| at.held(listed).map(|held| held.item);

        match self {
            Self::LastRead => rows.sort_by_key(|at| Reverse(item(at).and_then(|item| item.read))),
            Self::Modified => rows.sort_by_key(|at| Reverse(item(at).map(|item| item.changed))),

            Self::Name => {
                rows.sort_by_cached_key(|at| item(at).map(|item| item.label.to_lowercase()));
            }
        }
    }
}

impl Month {
    pub fn of(item: &Item, today: Day) -> Option<Self> {
        Self::of_all([item], today)
    }

    pub fn of_all<'a>(items: impl IntoIterator<Item = &'a Item>, today: Day) -> Option<Self> {
        let first = today.first_kept();
        let mut month = Self {
            reads: vec![0; Day::KEPT as usize],
            refusals: vec![0; Day::KEPT as usize],
        };

        for on in items.into_iter().flat_map(|item| &item.by_day) {
            let Some(at) = on.day.0.checked_sub(first.0).map(|at| at as usize) else {
                continue;
            };

            if let (Some(reads), Some(refusals)) =
                (month.reads.get_mut(at), month.refusals.get_mut(at))
            {
                *reads = reads.saturating_add(on.reads);
                *refusals = refusals.saturating_add(on.refusals);
            }
        }

        let has_any = month
            .reads
            .iter()
            .chain(&month.refusals)
            .any(|many| *many > 0);

        has_any.then_some(month)
    }

    pub fn softened(&self) -> Vec<f32> {
        const TIMES: usize = 2;

        let mut soft: Vec<f32> = self.reads.iter().map(|many| *many as f32).collect();

        for _ in 0..TIMES {
            soft = (0..soft.len())
                .map(|at| {
                    let before = soft[at.saturating_sub(1)];
                    let after = soft[(at + 1).min(soft.len() - 1)];

                    (before + 2.0 * soft[at] + after) / 4.0
                })
                .collect();
        }

        soft
    }
}

fn places_of<'a>(listed: &'a Listed, gone: &'a [Place]) -> impl Iterator<Item = (At, Held<'a>)> {
    listed
        .rings
        .iter()
        .enumerate()
        .flat_map(|(ring_at, ring)| {
            ring.items.iter().enumerate().map(move |(item_at, item)| {
                let at = At {
                    ring: ring_at,
                    item: item_at,
                };

                (at, Held { ring, item })
            })
        })
        .filter(|(_, held)| !gone.iter().any(|gone| held.is_at(gone)))
}

pub fn everything<'a>(listed: &'a Listed, gone: &'a [Place]) -> impl Iterator<Item = Held<'a>> {
    places_of(listed, gone).map(|(_, held)| held)
}

pub fn group_of_a_program(program: &str) -> String {
    format!("program:{program}")
}

pub fn by_program(
    listed: &Listed,
    gone: &[Place],
    order: Order,
    is_wanted: impl Fn(Held<'_>) -> bool,
) -> Vec<Group> {
    let mut all: Vec<Group> = programs(listed, gone)
        .into_iter()
        .filter(|program| program.keeps > 0)
        .map(|program| Group {
            key: group_of_a_program(&program.id),
            holds: Holds::OfTheProgram(program.id),
            rows: Vec::new(),
        })
        .collect();

    let places: HashMap<String, usize> = all
        .iter()
        .enumerate()
        .filter_map(|(at, group)| match &group.holds {
            Holds::OfTheProgram(program) => Some((program.clone(), at)),
            Holds::WhatItSaved | Holds::WhatItMayRead => None,
        })
        .collect();

    for (at, held) in places_of(listed, gone).filter(|(_, held)| is_wanted(*held)) {
        if let Some(group) = places.get(&held.item.by) {
            all[*group].rows.push(at);
        }
    }

    all.retain(|group| !group.rows.is_empty());

    for group in &mut all {
        order.puts_in_order(listed, &mut group.rows);
    }

    all
}

pub fn of_a_program(listed: &Listed, gone: &[Place], order: Order, program: &str) -> Vec<Group> {
    let group = |key: &str, holds, is_of_it: fn(&Item, &str) -> bool| {
        let mut rows: Vec<At> = places_of(listed, gone)
            .filter(|(_, held)| is_of_it(held.item, program))
            .map(|(at, _)| at)
            .collect();

        order.puts_in_order(listed, &mut rows);
        Group {
            key: key.to_owned(),
            holds,
            rows,
        }
    };
    let groups = [
        group("saved", Holds::WhatItSaved, |item, program| {
            item.by == program
        }),
        group("may-read", Holds::WhatItMayRead, |item, program| {
            item.by != program && item.readers.contains_key(program)
        }),
    ];

    groups
        .into_iter()
        .filter(|group| !group.rows.is_empty())
        .collect()
}

pub fn held<'a>(listed: &'a Listed, place: &Place) -> Option<Held<'a>> {
    let ring = listed.rings.iter().find(|ring| ring.id == place.ring)?;
    let item = ring.items.iter().find(|item| item.id == place.item)?;

    Some(Held { ring, item })
}

pub fn others_that_read(item: &Item) -> Vec<(&String, u64)> {
    let mut others: Vec<(&String, u64)> = item
        .readers
        .iter()
        .filter(|(reader, _)| **reader != item.by)
        .map(|(reader, since)| (reader, *since))
        .collect();

    others.sort_by_key(|(_, since)| *since);
    others
}

pub fn lately_held<'a>(listed: &'a Listed, gone: &[Place], id: Id) -> Option<Held<'a>> {
    listed
        .rings
        .iter()
        .filter(|ring| ring.id != PASSING)
        .flat_map(|ring| ring.items.iter().map(move |item| Held { ring, item }))
        .find(|held| held.item.id == id && !gone.contains(&held.place()))
}

pub fn is_about(listed: &Listed, gone: &[Place], read: &Read, program: &str) -> bool {
    read.program == program
        || lately_held(listed, gone, read.item).is_some_and(|held| held.item.by == program)
}

pub fn programs(listed: &Listed, gone: &[Place]) -> Vec<Program> {
    let mut all: BTreeMap<&str, Program> = BTreeMap::new();

    fn entered<'a, 'b>(all: &'b mut BTreeMap<&'a str, Program>, id: &'a str) -> &'b mut Program {
        all.entry(id).or_insert_with(|| Program {
            id: id.to_owned(),
            keeps: 0,
            may_read: 0,
            used: 0,
            latest: 0,
        })
    }

    for held in everything(listed, gone) {
        let program = entered(&mut all, &held.item.by);

        program.keeps += 1;
        program.latest = program.latest.max(held.item.changed);

        for reader in held.item.readers.keys().filter(|by| **by != held.item.by) {
            entered(&mut all, reader).may_read += 1;
        }
    }

    for held in gone.iter().filter_map(|place| held(listed, place)) {
        if let Some(program) = all.get_mut(held.item.by.as_str()) {
            program.latest = program.latest.max(held.item.changed);
        }
    }

    for read in &listed.lately {
        let program = entered(&mut all, &read.program);

        program.latest = program.latest.max(read.at);
        program.used += usize::from(read.came_of_it == Outcome::Read);
    }

    for name in listed.rules.keys().chain(&listed.asking) {
        entered(&mut all, name);
    }

    let mut all: Vec<Program> = all.into_values().collect();

    all.sort_by_cached_key(|program| {
        (
            program.keeps == 0,
            Reverse(program.used),
            Reverse(program.latest),
            program.id.to_lowercase(),
        )
    });
    all
}

pub fn part_found(text: &str, sought: &str) -> Option<Range<usize>> {
    let sought: Vec<char> = sought.chars().flat_map(char::to_lowercase).collect();

    if sought.is_empty() {
        return None;
    }

    text.char_indices().find_map(|(from, _)| {
        let mut left = sought.iter();

        let mut wanted = left.next();

        for (at, letter) in text[from..].char_indices() {
            for lower in letter.to_lowercase() {
                if wanted != Some(&lower) {
                    return None;
                }

                wanted = left.next();
            }

            if wanted.is_none() {
                return Some(from..from + at + letter.len_utf8());
            }
        }

        None
    })
}

pub fn is_found(held: Held<'_>, sought: &str, called: impl Fn(&str) -> String) -> bool {
    let holds = |text: &str| part_found(text, sought).is_some();

    holds(&held.item.label)
        || holds(&called(&held.item.by))
        || held
            .item
            .attributes
            .iter()
            .filter(|(name, _)| !is_of_the_machine(name))
            .any(|(name, value)| holds(name) || holds(value))
}

pub fn place_of_a_detail(name: &str) -> usize {
    const FIRST: [&str; 9] = [
        "user", "username", "account", "login", "server", "host", "domain", "port", "protocol",
    ];

    FIRST
        .iter()
        .position(|known| *known == name)
        .unwrap_or(FIRST.len())
}

pub fn called_detail(name: &str) -> String {
    let words = name.replace(['_', '-'], " ");
    let mut letters = words.chars();

    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

pub fn is_of_the_machine(attribute: &str) -> bool {
    attribute.starts_with("xdg:")
}

#[cfg(test)]
mod tests {
    use vde_vault::{Day, Id, Item, Listed, OnADay, Outcome, Read, Ring, Rule};

    use super::{
        Holds, Month, Order, by_program, everything, is_found, of_a_program, part_found, programs,
    };

    fn item(id: u64, label: &str, by: &str) -> Item {
        Item {
            id: Id(id),
            label: label.to_owned(),
            by: by.to_owned(),
            attributes: [("server".to_owned(), "imap.example.org".to_owned())].into(),
            ..Item::default()
        }
    }

    fn read(at: u64, program: &str, id: u64, came_of_it: Outcome) -> Read {
        Read {
            at,
            program: program.to_owned(),
            item: Id(id),
            label: String::new(),
            came_of_it,
        }
    }

    fn listed() -> Listed {
        Listed {
            rings: vec![Ring {
                id: "login".to_owned(),
                items: vec![
                    item(1, "Mail password", "/usr/bin/thunderbird"),
                    item(2, "Calendar", "/usr/bin/thunderbird"),
                    item(3, "Token for github.com", "/usr/bin/gh"),
                    item(4, "Wi-Fi", "/usr/bin/network"),
                ],
                ..Ring::default()
            }],
            lately: vec![
                read(90, "/usr/bin/firefox", 1, Outcome::PersonSaidNo),
                read(80, "/usr/bin/gh", 3, Outcome::Read),
                read(70, "/usr/bin/gh", 3, Outcome::Read),
                read(60, "/usr/bin/thunderbird", 1, Outcome::Read),
            ],
            rules: [("/usr/bin/discord".to_owned(), Rule::Never)].into(),
            ..Listed::default()
        }
    }

    #[test]
    fn programs_that_keep_something_come_first_and_among_them_the_most_used() {
        let order: Vec<(String, usize)> = programs(&listed(), &[])
            .into_iter()
            .map(|program| (program.id, program.keeps))
            .collect();

        assert_eq!(
            order,
            [
                ("/usr/bin/gh", 1),
                ("/usr/bin/thunderbird", 2),
                ("/usr/bin/network", 1),
                ("/usr/bin/firefox", 0),
                ("/usr/bin/discord", 0),
            ]
            .map(|(id, keeps)| (id.to_owned(), keeps))
        );
    }

    #[test]
    fn what_is_sought_is_found_in_names_programs_and_details_and_the_part_is_told() {
        let called = |program: &str| program.rsplit('/').next().unwrap_or_default().to_owned();
        let listed = listed();

        let names = |sought: &str| {
            everything(&listed, &[])
                .filter(|held| is_found(*held, sought, called))
                .map(|held| held.item.label.clone())
                .collect::<Vec<_>>()
        };

        assert_eq!(names("GIT"), ["Token for github.com"]);
        assert_eq!(names("thunder"), ["Mail password", "Calendar"]);
        assert_eq!(names("imap.example").len(), 4);
        assert!(names("gym").is_empty());
        assert_eq!(part_found("Token for GitHub", "git"), Some(10..13));
        assert_eq!(part_found("Überweisung", "über"), Some(0..5));
        assert_eq!(part_found("Mail", "mail box"), None);
        assert_eq!(part_found("Mail", ""), None);
    }

    #[test]
    fn what_is_kept_lies_below_its_program_in_the_order_that_is_chosen() {
        let mut listed = listed();

        let items = &mut listed.rings[0].items;

        items[0].read = Some(5);
        items[1].read = Some(9);
        items[1].readers = [("/usr/bin/gh".to_owned(), 1)].into();

        let told = |order| {
            let labels = |rows: &[super::At]| {
                rows.iter()
                    .filter_map(|at| at.held(&listed))
                    .map(|held| held.item.label.clone())
                    .collect::<Vec<_>>()
            };

            by_program(&listed, &[], order, |_| true)
                .iter()
                .map(|group| labels(&group.rows))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            told(Order::LastRead),
            [
                vec!["Token for github.com"],
                vec!["Calendar", "Mail password"],
                vec!["Wi-Fi"],
            ]
        );

        listed.rings[0].items[0].label = "A password".to_owned();

        let names = by_program(&listed, &[], Order::Name, |_| true);
        let first = names[1].rows[0].held(&listed).unwrap();

        assert_eq!(first.item.label, "A password");

        let of_gh = of_a_program(&listed, &[], Order::LastRead, "/usr/bin/gh");
        let holds: Vec<(&Holds, usize)> = of_gh
            .iter()
            .map(|group| (&group.holds, group.rows.len()))
            .collect();

        assert_eq!(
            holds,
            [(&Holds::WhatItSaved, 1), (&Holds::WhatItMayRead, 1)]
        );
    }

    #[test]
    fn a_month_ends_today_and_is_none_where_nothing_was_counted() {
        let today = Day(1000);
        let on = |day, reads, refusals| OnADay {
            day: Day(day),
            reads,
            refusals,
        };
        let item = Item {
            by_day: vec![on(970, 9, 0), on(971, 4, 0), on(1000, 2, 1), on(1001, 9, 9)],
            ..Item::default()
        };

        let month = Month::of(&item, today).unwrap();

        assert_eq!(
            (month.reads.len(), month.reads.iter().max()),
            (30, Some(&4))
        );

        let soft = month.softened();

        assert_eq!(soft.len(), 30);
        assert!(soft.iter().all(|many| (0.0..4.0).contains(many)));
        assert_eq!((month.reads[0], month.reads[29]), (4, 2));
        assert_eq!(month.refusals[29], 1);
        assert_eq!(Month::of(&Item::default(), today), None);
    }
}
