use std::collections::{HashMap, HashSet};

use vde_core::Picture;
use vde_paged::{Cut, Tint};

const SMALL: u32 = 256;
const TALLEST_SMALL: u32 = 1024;

#[derive(Clone, Debug)]
struct Kept {
    cut: Cut,
    picture: Picture,
    used: u64,
}

#[derive(Debug, Default)]
pub struct Held {
    pages: HashMap<u32, Vec<Kept>>,
    bytes: usize,
    now: u64,
}

pub fn small_of((width, height): (f32, f32), page: u32, tint: Tint) -> Cut {
    let share = (SMALL as f32 / width).min(TALLEST_SMALL as f32 / height);
    let size = (
        ((width * share).round() as u32).max(1),
        ((height * share).round() as u32).max(1),
    );

    Cut {
        page,
        whole: size,
        from: (0, 0),
        size,
        tint,
    }
}

pub fn cuts_of(whole: (u32, u32), page: u32, tint: Tint) -> impl Iterator<Item = Cut> {
    const MOST_IN_ONE: u64 = 2_600_000;
    const LONGEST_IN_ONE: u32 = 2600;
    const SIDE: u32 = 1024;

    let (width, height) = whole;

    let is_in_one =
        u64::from(width) * u64::from(height) <= MOST_IN_ONE && width.max(height) <= LONGEST_IN_ONE;
    let (wide, tall) = if is_in_one { whole } else { (SIDE, SIDE) };

    (0..height.div_ceil(tall)).flat_map(move |down| {
        (0..width.div_ceil(wide)).map(move |across| {
            let from = (across * wide, down * tall);

            Cut {
                page,
                whole,
                from,
                size: (wide.min(width - from.0), tall.min(height - from.1)),
                tint,
            }
        })
    })
}

impl Held {
    pub fn keep(&mut self, cut: Cut, picture: Picture) {
        let kept = self.pages.entry(cut.page).or_default();

        if kept.iter().any(|known| known.cut == cut) {
            return;
        }

        self.bytes += cut.bytes();
        kept.push(Kept {
            cut,
            picture,
            used: self.now,
        });
    }

    pub fn has(&self, cut: &Cut) -> bool {
        self.pages
            .get(&cut.page)
            .is_some_and(|kept| kept.iter().any(|known| known.cut == *cut))
    }

    pub fn has_any_of(&self, page: u32) -> bool {
        self.pages.contains_key(&page)
    }

    pub fn picture(&self, cut: &Cut) -> Option<&Picture> {
        self.pages
            .get(&cut.page)?
            .iter()
            .find(|known| known.cut == *cut)
            .map(|known| &known.picture)
    }

    pub fn shown(&self, page: u32, whole: (u32, u32), tint: Tint) -> Vec<(Cut, Picture)> {
        let Some(kept) = self.pages.get(&page) else {
            return Vec::new();
        };
        let is_sharp = |cut: &Cut| cut.whole == whole && cut.tint == tint;
        let is_whole = cuts_of(whole, page, tint).all(|cut| self.has(&cut));

        let mut shown: Vec<&Kept> = kept
            .iter()
            .filter(|kept| is_sharp(&kept.cut) || !is_whole)
            .collect();
        let away = |cut: &Cut| (f64::from(cut.whole.0) / f64::from(whole.0)).ln().abs();

        shown.sort_by(|one, other| {
            is_sharp(&one.cut)
                .cmp(&is_sharp(&other.cut))
                .then((one.cut.tint == tint).cmp(&(other.cut.tint == tint)))
                .then(away(&other.cut).total_cmp(&away(&one.cut)))
        });
        shown
            .into_iter()
            .map(|kept| (kept.cut, kept.picture.clone()))
            .collect()
    }

    pub fn uses(&mut self, cuts: &HashSet<Cut>) {
        self.now += 1;

        let now = self.now;

        for cut in cuts {
            if let Some(kept) = self.pages.get_mut(&cut.page) {
                for known in kept.iter_mut().filter(|known| known.cut == *cut) {
                    known.used = now;
                }
            }
        }
    }

    pub fn lets_go_past(&mut self, most: usize, in_sight: &HashSet<u32>) {
        if self.bytes <= most {
            return;
        }

        let now = self.now;
        let mut ages: Vec<(bool, u64, Cut)> = self
            .pages
            .values()
            .flatten()
            .filter(|kept| kept.used < now)
            .map(|kept| (in_sight.contains(&kept.cut.page), kept.used, kept.cut))
            .collect();

        ages.sort_by_key(|(is_in_sight, used, _)| (*is_in_sight, *used));

        for (_, _, cut) in ages {
            if self.bytes <= most {
                break;
            }

            if let Some(kept) = self.pages.get_mut(&cut.page) {
                kept.retain(|known| known.cut != cut);
                self.bytes -= cut.bytes();

                if kept.is_empty() {
                    self.pages.remove(&cut.page);
                }
            }
        }
    }

    pub fn forget(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub const fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vde_core::{Picture, Pixels, Size};
    use vde_paged::{Cut, Tint};

    use super::{Held, cuts_of, small_of};

    fn picture(cut: &Cut) -> Picture {
        Picture::from(Pixels::clear(Size {
            width: cut.size.0 as i32,
            height: cut.size.1 as i32,
        }))
    }

    #[test]
    fn a_page_is_cut_into_pieces_that_cover_it_exactly_once() {
        for whole in [(1200, 1697), (3000, 4243), (10, 20_000)] {
            let area: u64 = cuts_of(whole, 0, Tint::AsWritten)
                .map(|cut| cut.bytes() as u64 / 4)
                .sum();

            assert_eq!(area, u64::from(whole.0) * u64::from(whole.1));
        }

        assert_eq!(cuts_of((1200, 1697), 0, Tint::AsWritten).count(), 1);
        assert_eq!(cuts_of((3000, 4243), 0, Tint::AsWritten).count(), 15);
    }

    #[test]
    fn what_is_sharp_lies_over_what_is_not_and_alone_once_it_is_whole() {
        let mut held = Held::default();
        let small = small_of((600.0, 800.0), 3, Tint::AsWritten);
        let before = cuts_of((900, 1200), 3, Tint::AsWritten).next().unwrap();
        let sharp: Vec<Cut> = cuts_of((3000, 4000), 3, Tint::AsWritten).collect();
        let order = |held: &Held| -> Vec<u32> {
            held.shown(3, (3000, 4000), Tint::AsWritten)
                .iter()
                .map(|(cut, _)| cut.whole.0)
                .collect()
        };

        for cut in [&sharp[0], &before, &small] {
            held.keep(*cut, picture(cut));
        }

        assert_eq!(order(&held), [256, 900, 3000]);

        for cut in &sharp {
            held.keep(*cut, picture(cut));
        }

        assert_eq!(order(&held), vec![3000; sharp.len()]);
    }

    #[test]
    fn the_pictures_not_used_for_longest_go_first_and_those_in_use_never() {
        let mut held = Held::default();
        let cuts: Vec<Cut> = (0..4)
            .map(|page| small_of((600.0, 800.0), page, Tint::AsWritten))
            .collect();

        for cut in &cuts {
            held.keep(*cut, picture(cut));
        }

        held.uses(&HashSet::from([cuts[1]]));
        held.uses(&HashSet::from([cuts[0], cuts[3]]));
        held.lets_go_past(3 * cuts[0].bytes(), &HashSet::new());

        assert!(!held.has(&cuts[2]));
        assert!(held.has(&cuts[1]));

        held.lets_go_past(0, &HashSet::new());

        assert_eq!(held.bytes(), 2 * cuts[0].bytes());
        assert!(held.has(&cuts[0]) && held.has(&cuts[3]));
    }
}
