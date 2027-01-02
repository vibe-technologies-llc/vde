use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{
    bytes::Bytes,
    error::{Error, Result},
    item::{Attributes, Day, Id, Item},
};

pub const USUAL: &str = "login";
pub const UNKNOWN_PROGRAM: &str = "?";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Content {
    pub rings: Vec<Ring>,
    pub usual: String,
    pub rules: BTreeMap<String, Rule>,
    pub lately: VecDeque<Read>,
    pub own: BTreeMap<String, Bytes>,
    pub asks: Option<bool>,
    pub heed: Option<Heed>,
    pub saved: u64,
    pub vault: Bytes,
    next: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Ring {
    pub id: String,
    pub label: String,
    pub made: u64,
    pub changed: u64,
    pub by: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Heed {
    AnotherFileWasPutThere,
    FileOfTheDayBeforeWasUsed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Rule {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Outcome {
    #[default]
    Read,
    PersonSaidNo,
    IsSetToNever,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    Read,
    Ask,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub second: u64,
    pub day: Day,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Read {
    pub at: u64,
    pub program: String,
    pub item: Id,
    pub label: String,
    pub came_of_it: Outcome,
}

impl Ring {
    pub fn the_same_as(&self, item: &Item) -> Option<&Item> {
        self.items
            .iter()
            .find(|known| known.attributes == item.attributes)
    }
}

impl Default for Content {
    fn default() -> Self {
        Self::with_one_ring(USUAL)
    }
}

impl Content {
    pub fn with_one_ring(id: &str) -> Self {
        Self {
            rings: vec![Ring {
                id: id.to_owned(),
                ..Ring::default()
            }],
            usual: id.to_owned(),
            rules: BTreeMap::new(),
            lately: VecDeque::new(),
            own: BTreeMap::new(),
            asks: None,
            heed: None,
            saved: 0,
            vault: Bytes::default(),
            next: 1,
        }
    }

    pub fn items(&self) -> impl Iterator<Item = (&Ring, &Item)> {
        self.rings
            .iter()
            .flat_map(|ring| ring.items.iter().map(move |item| (ring, item)))
    }

    pub fn item(&self, id: Id) -> Result<&Item> {
        self.items()
            .map(|(_, item)| item)
            .find(|item| item.id == id)
            .ok_or(Error::NotKept { id: id.0 })
    }

    pub fn item_mut(&mut self, id: Id) -> Result<&mut Item> {
        self.rings
            .iter_mut()
            .flat_map(|ring| &mut ring.items)
            .find(|item| item.id == id)
            .ok_or(Error::NotKept { id: id.0 })
    }

    pub fn ring(&self, id: &str) -> Result<&Ring> {
        self.rings
            .iter()
            .find(|ring| ring.id == id)
            .ok_or_else(|| Error::NoRing {
                ring: id.to_owned(),
            })
    }

    pub fn ring_mut(&mut self, id: &str) -> Result<&mut Ring> {
        self.rings
            .iter_mut()
            .find(|ring| ring.id == id)
            .ok_or_else(|| Error::NoRing {
                ring: id.to_owned(),
            })
    }

    pub fn adds_a_ring(&mut self, label: String, by: String, now: u64) -> &Ring {
        let id = format!("ring{}", self.numbered().0);

        self.rings.push(Ring {
            id,
            label,
            made: now,
            changed: now,
            by,
            items: Vec::new(),
        });
        &self.rings[self.rings.len() - 1]
    }

    pub fn removes_the_ring(&mut self, id: &str) -> Result<Ring> {
        let at = self
            .rings
            .iter()
            .position(|ring| ring.id == id)
            .ok_or_else(|| Error::NoRing {
                ring: id.to_owned(),
            })?;
        let removed = self.rings.remove(at);

        if self.usual == id {
            self.usual.clear();
        }

        Ok(removed)
    }

    pub fn keeps(&mut self, ring: &str, item: Item, replaces: bool, now: u64) -> Result<Id> {
        let known = self
            .ring(ring)?
            .the_same_as(&item)
            .filter(|_| replaces)
            .map(|known| known.id);

        let id = match known {
            Some(id) => {
                self.renews(id, item, now)?;
                id
            }

            None => {
                let id = self.numbered();

                self.ring_mut(ring)?.items.push(Item {
                    id,
                    made: now,
                    changed: now,
                    ..item
                });
                id
            }
        };

        self.ring_mut(ring)?.changed = now;
        Ok(id)
    }

    pub fn renews(&mut self, id: Id, item: Item, now: u64) -> Result<()> {
        let known = self.item_mut(id)?;

        known.label = item.label;
        known.value = item.value;
        known.content = item.content;
        known.changed = now;

        for ring in &mut self.rings {
            if ring.items.iter().any(|item| item.id == id) {
                ring.changed = now;
            }
        }

        Ok(())
    }

    pub fn forgets(&mut self, id: Id, now: u64) -> Result<Item> {
        for ring in &mut self.rings {
            if let Some(at) = ring.items.iter().position(|item| item.id == id) {
                ring.changed = now;
                return Ok(ring.items.remove(at));
            }
        }

        Err(Error::NotKept { id: id.0 })
    }

    pub fn moves(&mut self, id: Id, to: &str, now: u64) -> Result<()> {
        self.ring(to)?;

        let item = self.forgets(id, now)?;
        let ring = self.ring_mut(to)?;

        ring.items.push(item);
        ring.changed = now;
        Ok(())
    }

    pub fn lacks(&self, other: &Self) -> usize {
        other
            .rings
            .iter()
            .map(|ring| {
                let there = self.the_same_ring_as(ring);

                ring.items
                    .iter()
                    .filter(|item| is_missing(there, item))
                    .count()
            })
            .sum()
    }

    pub fn takes_in(&mut self, other: Self, now: u64) -> usize {
        let mut taken = 0;

        for ring in other.rings {
            let there = self.the_same_ring_as(&ring);
            let missing: Vec<Item> = ring
                .items
                .into_iter()
                .filter(|item| is_missing(there, item))
                .collect();
            let to = match there {
                Some(known) => known.id.clone(),
                None => self.adds_a_ring(ring.label, ring.by, now).id.clone(),
            };

            for item in missing {
                if self.keeps(&to, item, false, now).is_ok() {
                    taken += 1;
                }
            }
        }

        for (program, own) in other.own {
            self.own.entry(program).or_insert(own);
        }

        for (program, rule) in other.rules {
            self.rules.entry(program).or_insert(rule);
        }

        taken
    }

    pub fn with_all<'a>(
        &'a self,
        wanted: &'a Attributes,
    ) -> impl Iterator<Item = (&'a Ring, &'a Item)> {
        self.items().filter(|(_, item)| item.has_all(wanted))
    }

    pub fn may(&self, program: &str, item: &Item) -> May {
        self.may_where(
            program,
            item.by == program || item.readers.contains_key(program),
        )
    }

    pub fn may_change(&self, program: &str, item: &Item) -> May {
        self.may_where(program, item.by == program)
    }

    fn may_where(&self, program: &str, is_theirs: bool) -> May {
        let rule = self.rules.get(program).copied().unwrap_or_default();

        match rule {
            Rule::Never => May::Never,
            _ if program == UNKNOWN_PROGRAM => May::Ask,
            Rule::Always => May::Read,
            Rule::Ask if is_theirs => May::Read,
            Rule::Ask => May::Ask,
        }
    }

    pub fn is_ruled(&mut self, program: String, rule: Rule) {
        let is_kept = match rule {
            Rule::Ask => false,
            Rule::Always => program != UNKNOWN_PROGRAM,
            Rule::Never => true,
        };

        if is_kept {
            self.rules.insert(program, rule);
        } else {
            self.rules.remove(&program);
        }
    }

    pub fn forgets_what_was_read(&mut self) {
        self.lately.clear();

        for item in self.rings.iter_mut().flat_map(|ring| &mut ring.items) {
            item.by_day.clear();
        }
    }

    pub fn has_moved(&mut self, program: &str, to: &str) {
        for ring in &mut self.rings {
            if ring.by == program {
                to.clone_into(&mut ring.by);
            }

            for item in &mut ring.items {
                if item.by == program {
                    to.clone_into(&mut item.by);
                }

                if let Some(since) = item.readers.remove(program) {
                    item.readers.entry(to.to_owned()).or_insert(since);
                }
            }
        }

        for read in self
            .lately
            .iter_mut()
            .filter(|read| read.program == program)
        {
            to.clone_into(&mut read.program);
        }

        if let Some(rule) = self.rules.remove(program) {
            self.rules.entry(to.to_owned()).or_insert(rule);
        }
    }

    pub fn was_asked_for(
        &mut self,
        id: Id,
        program: &str,
        came_of_it: Outcome,
        Moment { second: now, day }: Moment,
    ) -> Result<()> {
        const MOST: usize = 500;
        const THE_SAME_WITHIN: u64 = 60;

        let item = self.item_mut(id)?;

        if came_of_it == Outcome::Read {
            item.read = Some(now);
        }

        let label = item.label.clone();
        let is_known = self
            .lately
            .iter()
            .take_while(|read| now.saturating_sub(read.at) < THE_SAME_WITHIN)
            .any(|read| {
                read.item == id && read.program == program && read.came_of_it == came_of_it
            });

        if !is_known {
            self.item_mut(id)?.counts(came_of_it, day);
            self.lately.push_front(Read {
                at: now,
                program: program.to_owned(),
                item: id,
                label,
                came_of_it,
            });
            self.lately.truncate(MOST);
        }

        Ok(())
    }

    fn the_same_ring_as(&self, ring: &Ring) -> Option<&Ring> {
        self.rings.iter().find(|known| {
            known.id == ring.id && ring.id == USUAL
                || !ring.label.is_empty() && known.label == ring.label
        })
    }

    fn numbered(&mut self) -> Id {
        let id = Id(self.next);

        self.next += 1;
        id
    }
}

fn is_missing(from: Option<&Ring>, item: &Item) -> bool {
    from.is_none_or(|ring| ring.the_same_as(item).is_none())
}

#[cfg(test)]
mod tests {
    use super::{Content, May, Moment, Outcome, Rule, UNKNOWN_PROGRAM, USUAL};
    use crate::{
        bytes::Bytes,
        error::Error,
        item::{Attributes, Day, Id, Item, OnADay},
    };

    const fn at(second: u64) -> Moment {
        Moment {
            second,
            day: Day(20_000),
        }
    }

    fn attributes(user: &str) -> Attributes {
        [("server", "example.org"), ("user", user)]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into()
    }

    fn item(user: &str, value: &[u8]) -> Item {
        Item {
            attributes: attributes(user),
            value: Bytes::of(value),
            by: "/usr/bin/git".to_owned(),
            ..Item::default()
        }
    }

    #[test]
    fn an_item_takes_the_place_of_one_with_its_attributes_only_when_it_is_told_to() {
        let mut content = Content::default();

        let first = content.keeps(USUAL, item("ada", b"1"), true, 10).unwrap();
        let second = content.keeps(USUAL, item("ben", b"2"), true, 11).unwrap();
        let third = content.keeps(USUAL, item("ada", b"3"), false, 12).unwrap();

        assert_eq!(content.items().count(), 3);
        assert!(first != second && second != third);
        assert_eq!(
            content.keeps(USUAL, item("ben", b"4"), true, 13).unwrap(),
            second
        );

        let changed = content.item(second).unwrap();

        assert_eq!(changed.value.reveal(), b"4");
        assert_eq!((changed.made, changed.changed), (11, 13));
        assert_eq!(content.with_all(&attributes("ada")).count(), 2);
        assert_eq!(content.with_all(&Attributes::new()).count(), 3);
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let mut content = Content::default();

        let first = content.keeps(USUAL, item("ada", b"1"), true, 1).unwrap();

        content.forgets(first, 2).unwrap();

        let second = content.keeps(USUAL, item("ada", b"1"), true, 3).unwrap();

        assert_ne!(first, second);
        assert!(matches!(
            content.forgets(first, 4),
            Err(Error::NotKept { .. })
        ));
    }

    #[test]
    fn a_program_reads_its_own_and_what_it_was_allowed_and_a_rule_goes_before_both() {
        let mut content = Content::default();

        let id = content.keeps(USUAL, item("ada", b"1"), true, 1).unwrap();
        let may =
            |content: &Content, program: &str| content.may(program, content.item(id).unwrap());

        assert_eq!(may(&content, "/usr/bin/git"), May::Read);
        assert_eq!(may(&content, "/usr/bin/gh"), May::Ask);

        content
            .item_mut(id)
            .unwrap()
            .readers
            .insert("/usr/bin/gh".to_owned(), 2);

        assert_eq!(may(&content, "/usr/bin/gh"), May::Read);
        assert_eq!(
            content.may_change("/usr/bin/gh", content.item(id).unwrap()),
            May::Ask
        );

        content.rules.insert("/usr/bin/gh".to_owned(), Rule::Never);
        content
            .rules
            .insert("/usr/bin/kio".to_owned(), Rule::Always);

        assert_eq!(may(&content, "/usr/bin/gh"), May::Never);
        assert_eq!(may(&content, "/usr/bin/kio"), May::Read);
    }

    #[test]
    fn a_program_that_moved_reads_at_its_new_place_what_it_read_at_the_old_one() {
        const OLD: &str = "/usr/bin/git";
        const NEW: &str = "/opt/git/bin/git";

        let mut content = Content::default();

        let own = content.keeps(USUAL, item("ada", b"1"), true, 1).unwrap();
        let of_another = Item {
            by: "/usr/bin/gh".to_owned(),
            readers: [(OLD.to_owned(), 5)].into(),
            ..item("ben", b"2")
        };
        let allowed = content.keeps(USUAL, of_another, true, 2).unwrap();

        content.is_ruled("/usr/bin/gh".to_owned(), Rule::Never);
        content
            .was_asked_for(own, OLD, Outcome::Read, at(3))
            .unwrap();
        content.has_moved(OLD, NEW);

        for id in [own, allowed] {
            let item = content.item(id).unwrap();

            assert_eq!(content.may(NEW, item), May::Read);
            assert_eq!(content.may(OLD, item), May::Ask);
        }

        assert_eq!(content.lately[0].program, NEW);

        content.is_ruled(NEW.to_owned(), Rule::Always);
        content.has_moved(NEW, "/usr/bin/gh");

        assert_eq!(content.rules.get("/usr/bin/gh"), Some(&Rule::Never));
        assert!(!content.rules.contains_key(NEW));
    }

    #[test]
    fn a_program_that_cannot_be_told_is_nobody_and_is_asked_about_even_for_what_one_like_it_kept() {
        let mut content = Content::default();
        let kept = Item {
            by: UNKNOWN_PROGRAM.to_owned(),
            ..item("ada", b"1")
        };

        let id = content.keeps(USUAL, kept, true, 1).unwrap();
        let may = |content: &Content| content.may(UNKNOWN_PROGRAM, content.item(id).unwrap());

        assert_eq!(may(&content), May::Ask);

        content
            .item_mut(id)
            .unwrap()
            .readers
            .insert(UNKNOWN_PROGRAM.to_owned(), 2);
        content
            .rules
            .insert(UNKNOWN_PROGRAM.to_owned(), Rule::Always);

        assert_eq!(may(&content), May::Ask);

        content.is_ruled(UNKNOWN_PROGRAM.to_owned(), Rule::Always);

        assert!(content.rules.is_empty());

        content.is_ruled(UNKNOWN_PROGRAM.to_owned(), Rule::Never);

        assert_eq!(may(&content), May::Never);
    }

    #[test]
    fn what_was_read_is_told_once_a_minute_and_a_refusal_is_no_reading() {
        let mut content = Content::default();

        let id = content.keeps(USUAL, item("ada", b"1"), true, 1).unwrap();

        for (now, came_of_it) in [
            (100, Outcome::PersonSaidNo),
            (110, Outcome::Read),
            (120, Outcome::Read),
            (200, Outcome::Read),
        ] {
            content
                .was_asked_for(id, "/usr/bin/gh", came_of_it, at(now))
                .unwrap();
        }

        let lately: Vec<(u64, Outcome)> = content
            .lately
            .iter()
            .map(|read| (read.at, read.came_of_it))
            .collect();

        assert_eq!(
            lately,
            [
                (200, Outcome::Read),
                (110, Outcome::Read),
                (100, Outcome::PersonSaidNo)
            ]
        );
        assert_eq!(content.item(id).unwrap().read, Some(200));
        assert_eq!(
            content.item(id).unwrap().by_day,
            [OnADay {
                day: Day(20_000),
                reads: 2,
                refusals: 1,
            }]
        );
        assert!(
            content
                .was_asked_for(Id(99), "x", Outcome::Read, at(1))
                .is_err()
        );
    }

    #[test]
    fn what_was_read_is_counted_by_day_for_thirty_days_and_goes_along_with_its_entry() {
        const A_DAY: u64 = 24 * 60 * 60;

        let mut content = Content::default();

        let id = content.keeps(USUAL, item("ada", b"1"), true, 1).unwrap();
        let on = |day: u32| Moment {
            second: u64::from(day) * A_DAY,
            day: Day(day),
        };

        for day in [100, 101, 129, 130] {
            content
                .was_asked_for(id, "/usr/bin/gh", Outcome::Read, on(day))
                .unwrap();
        }

        let counted = |content: &Content| -> Vec<(u32, u32)> {
            content
                .item(id)
                .unwrap()
                .by_day
                .iter()
                .map(|on| (on.day.0, on.reads))
                .collect()
        };

        assert_eq!(counted(&content), [(101, 1), (129, 1), (130, 1)]);

        let work = content
            .adds_a_ring("Work".to_owned(), String::new(), 5)
            .id
            .clone();

        content.moves(id, &work, 6).unwrap();

        assert_eq!(counted(&content).len(), 3);

        content.forgets_what_was_read();

        assert!(counted(&content).is_empty() && content.lately.is_empty());
    }

    #[test]
    fn a_keyring_from_before_days_were_counted_opens_and_what_is_counted_is_numbers_alone() {
        let before = r#"{"rings":[{"id":"login","items":[{"id":7,"label":"Mail","read":5}]}]}"#;
        let mut content: Content = serde_json::from_str(before).unwrap();

        assert!(content.item(Id(7)).unwrap().by_day.is_empty());

        content
            .was_asked_for(Id(7), "/usr/bin/gh", Outcome::Read, at(9))
            .unwrap();

        let told = serde_json::to_string(&content).unwrap();

        assert!(told.contains(r#""by_day":[[20000,1,0]]"#), "{told}");
        assert_eq!(serde_json::from_str::<Content>(&told).unwrap(), content);
    }

    #[test]
    fn a_copy_brings_back_what_is_gone_and_leaves_what_is_there_as_it_is() {
        let mut content = Content::default();

        let kept = content.keeps(USUAL, item("ada", b"new"), true, 1).unwrap();
        let mut copy = Content::default();

        let work = copy
            .adds_a_ring("Work".to_owned(), "/usr/bin/git".to_owned(), 1)
            .id
            .clone();

        copy.keeps(USUAL, item("ada", b"old"), true, 1).unwrap();
        copy.keeps(USUAL, item("ben", b"2"), true, 1).unwrap();
        copy.keeps(&work, item("ada", b"3"), true, 1).unwrap();

        assert_eq!(content.lacks(&copy), 2);
        assert_eq!(content.takes_in(copy.clone(), 5), 2);
        assert_eq!(content.lacks(&copy), 0);
        assert_eq!(content.takes_in(copy, 6), 0);
        assert_eq!(content.item(kept).unwrap().value.reveal(), b"new");
        assert_eq!(content.rings.len(), 2);
        assert_eq!(content.rings[1].label, "Work");
        assert_eq!(content.rings[1].by, "/usr/bin/git");
    }

    #[test]
    fn two_entries_of_a_copy_that_are_found_alike_both_come_back_and_only_once() {
        let mut content = Content::default();
        let mut copy = Content::default();

        copy.keeps(USUAL, item("ada", b"1"), false, 1).unwrap();
        copy.keeps(USUAL, item("ada", b"2"), false, 1).unwrap();

        assert_eq!(content.lacks(&copy), 2);
        assert_eq!(content.takes_in(copy.clone(), 5), 2);
        assert_eq!(content.takes_in(copy, 6), 0);
    }

    #[test]
    fn a_ring_goes_with_all_it_holds_and_is_the_usual_one_no_more() {
        let mut content = Content::default();

        let work = content
            .adds_a_ring("Work".to_owned(), String::new(), 5)
            .id
            .clone();

        content.keeps(&work, item("ada", b"1"), true, 6).unwrap();
        content.usual = work.clone();

        assert_ne!(work, USUAL);
        assert_eq!(content.removes_the_ring(&work).unwrap().items.len(), 1);
        assert_eq!(content.usual, "");
        assert!(content.keeps(&work, item("ada", b"1"), true, 7).is_err());
    }
}
