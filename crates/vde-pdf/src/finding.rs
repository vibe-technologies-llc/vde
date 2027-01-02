use std::collections::{BTreeMap, HashSet};

use vde_paged::{Hit, Needle};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sought {
    pub page: u32,
    pub place: usize,
}

#[derive(Debug, Default)]
pub struct Finding {
    pub is_open: bool,
    pub number: u64,
    pub needle: Needle,
    hits: BTreeMap<u32, Vec<Hit>>,
    done: HashSet<u32>,
    from: u32,
    pages: u32,
    pub now: Option<Sought>,
}

impl Finding {
    pub fn begins(&mut self, needle: Needle, from: u32, pages: u32) {
        *self = Self {
            is_open: self.is_open,
            number: self.number + 1,
            needle,
            from,
            pages,
            ..Self::default()
        };
    }

    pub fn is_seeking(&self) -> bool {
        !self.needle.text.trim().is_empty() && self.done.len() < self.pages as usize
    }

    pub fn count(&self) -> usize {
        self.hits.values().map(Vec::len).sum()
    }

    pub fn hit_pages(&self) -> impl Iterator<Item = u32> + '_ {
        self.hits.keys().copied()
    }

    pub fn current_page(&self) -> Option<u32> {
        self.now.as_ref().map(|now| now.page)
    }

    pub fn place(&self) -> Option<usize> {
        let now = self.now.as_ref()?;
        let before: usize = self
            .hits
            .range(..now.page)
            .map(|(_, hits)| hits.len())
            .sum();

        Some(before + now.place + 1)
    }

    pub fn hits_on(&self, page: u32) -> &[Hit] {
        self.hits.get(&page).map_or(&[], Vec::as_slice)
    }

    pub fn hit(&self) -> Option<(u32, Hit)> {
        let now = self.now.as_ref()?;

        Some((now.page, *self.hits_on(now.page).get(now.place)?))
    }

    pub fn is_answered(&mut self, number: u64, page: u32, hits: Vec<Hit>) -> bool {
        if number != self.number || page >= self.pages {
            return false;
        }

        self.done.insert(page);

        if !hits.is_empty() {
            self.hits.insert(page, hits);
        }

        if self.now.is_some() {
            return false;
        }

        let first = (self.from..self.pages)
            .chain(0..self.from)
            .take_while(|page| self.done.contains(page))
            .find(|page| self.hits.contains_key(page));

        self.now = first.map(|page| Sought { page, place: 0 });
        self.now.is_some()
    }

    pub fn steps(&mut self, is_forward: bool) -> bool {
        let Some(now) = &self.now else {
            return false;
        };
        let last_of = |hits: &Vec<Hit>| hits.len().saturating_sub(1);

        let next = if is_forward {
            if now.place + 1 < self.hits_on(now.page).len() {
                Some((now.page, now.place + 1))
            } else {
                self.hits
                    .range(now.page + 1..)
                    .next()
                    .or_else(|| self.hits.first_key_value())
                    .map(|(page, _)| (*page, 0))
            }
        } else if now.place > 0 {
            Some((now.page, now.place - 1))
        } else {
            self.hits
                .range(..now.page)
                .next_back()
                .or_else(|| self.hits.last_key_value())
                .map(|(page, hits)| (*page, last_of(hits)))
        };

        self.now = next.map(|(page, place)| Sought { page, place });
        self.now.is_some()
    }
}

#[cfg(test)]
mod tests {
    use vde_paged::Needle;

    use super::Finding;

    fn finding(from: u32) -> Finding {
        let mut finding = Finding::default();

        finding.begins(
            Needle {
                text: "quay".to_owned(),
                ..Needle::default()
            },
            from,
            4,
        );
        finding
    }

    #[test]
    fn the_first_hit_from_the_page_in_sight_is_gone_to_once_all_before_it_are_known() {
        let mut finding = finding(2);

        assert!(!finding.is_answered(1, 3, vec![(0, 4)]));
        assert!(!finding.is_answered(1, 0, vec![(0, 4)]));
        assert!(finding.is_answered(1, 2, Vec::new()));
        assert_eq!(finding.hit(), Some((3, (0, 4))));
        assert_eq!((finding.place(), finding.count()), (Some(2), 2));
        assert!(finding.is_seeking());
        assert!(!finding.is_answered(1, 1, Vec::new()));
        assert!(!finding.is_seeking());
        assert!(!finding.is_answered(0, 1, vec![(1, 2)]));
        assert_eq!(finding.count(), 2);
    }

    #[test]
    fn hits_are_gone_through_in_order_and_round_again() {
        let mut finding = finding(0);

        for (page, hits) in [vec![(0, 4), (8, 12)], vec![], vec![(3, 7)], vec![]]
            .into_iter()
            .enumerate()
        {
            finding.is_answered(1, page as u32, hits);
        }

        let mut places = Vec::new();

        for is_forward in [true, true, true, false, false] {
            finding.steps(is_forward);
            places.push(finding.place().unwrap());
        }

        assert_eq!(places, [2, 3, 1, 3, 2]);
    }
}
