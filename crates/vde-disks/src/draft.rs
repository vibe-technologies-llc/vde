use vde_drives::{Disk, Free, Holds, Part, Piece};

use crate::{
    asking::{Asks, Moving, Resizing},
    sizing::Sizing,
};

pub const BETWEEN: f32 = 2.0;
const LEAST: f32 = 34.0;
const NEAR: f32 = 14.0;

#[derive(Clone, Debug)]
pub enum Draft {
    Resizes(Resizing),
    Moves(Moving),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch<'a> {
    pub start: u64,
    pub size: u64,
    pub part: Option<&'a Part>,
    pub is_inside: bool,
    pub is_drafted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    pub left: f32,
    pub wide: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub all: Vec<Laid>,
    least: f32,
    bytes_across: f64,
}

impl Draft {
    pub const fn part(&self) -> &Part {
        match self {
            Self::Resizes(resizing) => &resizing.part,
            Self::Moves(moving) => &moving.part,
        }
    }

    pub const fn sizing(&self) -> &Sizing {
        match self {
            Self::Resizes(resizing) => &resizing.sizing,
            Self::Moves(moving) => &moving.before,
        }
    }

    pub fn with(&self, sizing: Sizing) -> Self {
        match self {
            Self::Resizes(resizing) => Self::Resizes(Resizing {
                sizing,
                ..resizing.clone()
            }),

            Self::Moves(moving) => Self::Moves(Moving {
                before: sizing,
                ..moving.clone()
            }),
        }
    }

    pub fn of_what_is_asked(asks: &Asks) -> Option<Self> {
        match asks {
            Asks::Resizes(resizing) => Some(Self::Resizes(resizing.clone())),
            Asks::Moves(moving) => Some(Self::Moves(moving.clone())),
            _ => None,
        }
    }

    pub fn asks(&self) -> Asks {
        match self {
            Self::Resizes(resizing) => Asks::Resizes(resizing.clone()),
            Self::Moves(moving) => Asks::Moves(moving.clone()),
        }
    }

    pub fn changes_something(&self) -> bool {
        match self {
            Self::Resizes(resizing) => resizing
                .sizing
                .size()
                .is_some_and(|size| size != resizing.part.size),
            Self::Moves(moving) => moving.planned().is_some(),
        }
    }

    pub fn still_holds_on(&self, disk: &Disk) -> bool {
        let part = self.part();

        disk.parts().into_iter().any(|known| {
            (&known.device, known.start, known.size, &known.at)
                == (&part.device, part.start, part.size, &part.at)
        })
    }

    fn sized(&self) -> u64 {
        let sizing = self.sizing();

        sizing.now().clamp(sizing.least, sizing.most)
    }

    fn laid_among<'a>(&self, all: &[Stretch<'a>]) -> Vec<Stretch<'a>> {
        let Some(at) = all.iter().position(|stretch| {
            stretch
                .part
                .is_some_and(|part| part.device == self.part().device)
        }) else {
            return all.to_vec();
        };
        let is_free = |at: Option<usize>| {
            at.and_then(|at| all.get(at))
                .filter(|stretch| stretch.part.is_none())
        };

        let (before, after) = (is_free(at.checked_sub(1)), is_free(Some(at + 1)));
        let part = all[at];
        let free = |start, size| Stretch {
            start,
            size,
            part: None,
            is_inside: part.is_inside,
            is_drafted: true,
        };

        match self {
            Self::Resizes(_) => {
                let size = self.sized();
                let behind = part.size + after.map_or(0, |free| free.size);
                let first = all[..at].iter().copied();
                let rest = all[at + 1 + usize::from(after.is_some())..].iter().copied();

                first
                    .chain([
                        Stretch {
                            size,
                            is_drafted: true,
                            ..part
                        },
                        free(part.start + size, behind.saturating_sub(size)),
                    ])
                    .chain(rest)
                    .collect()
            }

            Self::Moves(moving) => {
                let skipped = self.sized();
                let around = before.map_or(0, |free| free.size) + after.map_or(0, |free| free.size);
                let start = moving.first + skipped;
                let first = all[..at - usize::from(before.is_some())].iter().copied();
                let rest = all[at + 1 + usize::from(after.is_some())..].iter().copied();

                first
                    .chain([
                        free(moving.first, skipped),
                        Stretch {
                            start,
                            is_drafted: true,
                            ..part
                        },
                        free(start + part.size, around.saturating_sub(skipped)),
                    ])
                    .chain(rest)
                    .collect()
            }
        }
    }

    pub fn edge_within(&self, disk: &Disk, wide: f32) -> Option<f32> {
        let all = stretches_of(disk, Some(self));
        let layout = Layout::of(&all, wide);
        let at = self.place_among(&all)?;

        let laid = layout.all.get(at)?;

        Some(match self {
            Self::Resizes(_) => laid.left + laid.wide,
            Self::Moves(_) => laid.left,
        })
    }

    fn place_among(&self, all: &[Stretch<'_>]) -> Option<usize> {
        all.iter().position(|stretch| {
            stretch
                .part
                .is_some_and(|part| part.device == self.part().device)
        })
    }

    pub fn is_held_at(&self, disk: &Disk, x: f32, wide: f32) -> bool {
        let all = stretches_of(disk, Some(self));
        let layout = Layout::of(&all, wide);

        let Some(laid) = self.place_among(&all).and_then(|at| layout.all.get(at)) else {
            return false;
        };

        match self {
            Self::Resizes(_) => (x - laid.left - laid.wide).abs() <= NEAR,
            Self::Moves(_) => (laid.left..laid.left + laid.wide).contains(&x),
        }
    }

    pub fn dragged_to(&self, disk: &Disk, edge: f32, wide: f32) -> Option<Self> {
        let all = stretches_of(disk, Some(self));
        let layout = Layout::of(&all, wide);
        let at = self.place_among(&all)?;

        let across = match self {
            Self::Resizes(_) => edge - layout.all.get(at)?.left - layout.least,
            Self::Moves(_) => edge - layout.all.get(at.checked_sub(1)?)?.left - BETWEEN,
        };
        let bytes = f64::from(across.max(0.0)) * layout.bytes_across;

        Some(self.with(self.sizing().stepped_to(bytes)))
    }
}

impl<'a> Stretch<'a> {
    pub const fn is_free(&self) -> bool {
        self.part.is_none()
    }

    pub const fn piece(&self) -> Option<Free> {
        match self.part {
            Some(_) => None,
            None => Some(Free {
                start: self.start,
                size: self.size,
                is_inside: self.is_inside,
            }),
        }
    }
}

impl Layout {
    pub fn true_to_scale(all: &[Stretch<'_>], whole: u64, wide: f32) -> Self {
        const LEAST: f32 = 1.0;

        let bytes_across = whole.max(1) as f64 / f64::from(wide.max(1.0));
        let across = |bytes: u64| (bytes as f64 / bytes_across) as f32;
        let last = all.len().saturating_sub(1);

        let laid = all
            .iter()
            .enumerate()
            .map(|(place, stretch)| {
                let between = if place == last { 0.0 } else { BETWEEN };

                Laid {
                    left: across(stretch.start),
                    wide: (across(stretch.size) - between).max(LEAST),
                }
            })
            .collect();

        Self {
            all: laid,
            least: 0.0,
            bytes_across,
        }
    }

    pub fn of(all: &[Stretch<'_>], wide: f32) -> Self {
        let gives_way = |stretch: &Stretch<'_>| stretch.is_drafted && stretch.is_free();
        let gaps = BETWEEN * all.len().saturating_sub(1) as f32;
        let room = (wide - gaps).max(1.0);

        let firm = all.iter().filter(|stretch| !gives_way(stretch)).count();
        let least = LEAST.min(room / firm.max(1) as f32);

        let spare = f64::from((room - least * firm as f32).max(0.0));
        let whole: f64 = all.iter().map(|stretch| stretch.size as f64).sum();

        let mut left = 0.0;

        let laid = all
            .iter()
            .map(|stretch| {
                let shared = (spare * stretch.size as f64 / whole.max(1.0)) as f32;
                let wide = shared + if gives_way(stretch) { 0.0 } else { least };
                let laid = Laid { left, wide };

                left += wide + BETWEEN;
                laid
            })
            .collect();

        Self {
            all: laid,
            least,
            bytes_across: whole / spare.max(1.0),
        }
    }
}

pub fn stretches_of<'a>(disk: &'a Disk, draft: Option<&Draft>) -> Vec<Stretch<'a>> {
    fn gathered<'a>(pieces: &'a [Piece], into: &mut Vec<Stretch<'a>>) {
        for piece in pieces {
            match piece {
                Piece::Free(free) => into.push(Stretch {
                    start: free.start,
                    size: free.size,
                    part: None,
                    is_inside: free.is_inside,
                    is_drafted: false,
                }),

                Piece::Part(part) => match &part.holds {
                    Holds::More(inner) => gathered(inner, into),

                    _ => into.push(Stretch {
                        start: part.start,
                        size: part.size,
                        part: Some(part),
                        is_inside: false,
                        is_drafted: false,
                    }),
                },
            }
        }
    }

    let mut all = Vec::new();

    gathered(&disk.pieces, &mut all);

    match draft {
        Some(draft) => draft.laid_among(&all),
        None => all,
    }
}

#[cfg(test)]
mod tests {
    use vde_drives::{Free, Piece};

    use super::{Draft, Layout, stretches_of};
    use crate::{
        asking::{Moving, Resizing},
        tests::{GIGABYTE, closed, disk, part_of, seen},
    };

    const WIDE: f32 = 736.0;

    fn resizing() -> Draft {
        let archive = closed(part_of("Boreal", 0));

        Draft::Resizes(Resizing::of(&archive, &seen()).unwrap())
    }

    fn moving() -> Draft {
        Draft::Moves(Moving::of(&disk("Boreal"), &part_of("Boreal", 1), None).unwrap())
    }

    #[test]
    fn what_lies_on_a_drive_fills_its_strip_and_the_smallest_can_still_be_hit() {
        for name in ["Norden", "Boreal", "Pocket"] {
            let disk = disk(name);
            let layout = Layout::of(&stretches_of(&disk, None), WIDE);
            let last = layout.all.last().unwrap();

            assert!((last.left + last.wide - WIDE).abs() < 0.5);
            assert!(layout.all.iter().all(|laid| laid.wide >= 34.0));
        }
    }

    #[test]
    fn the_edge_that_is_dragged_stays_where_it_was_let_go() {
        let boreal = disk("Boreal");

        for draft in [resizing(), moving()] {
            let edge = draft.edge_within(&boreal, WIDE).unwrap();
            let away = match draft {
                Draft::Resizes(_) => edge - 60.0,
                Draft::Moves(_) => edge + 40.0,
            };
            let dragged = draft.dragged_to(&boreal, away, WIDE).unwrap();

            assert!((dragged.edge_within(&boreal, WIDE).unwrap() - away).abs() < 1.0);
            assert!(dragged.changes_something());
            assert!(!draft.changes_something());
        }
    }

    #[test]
    fn a_part_is_never_dragged_past_what_it_holds_or_into_another() {
        let boreal = disk("Boreal");
        let draft = resizing();

        for (edge, bound) in [(0.0, draft.sizing().least), (WIDE, draft.sizing().most)] {
            let dragged = draft.dragged_to(&boreal, edge, WIDE).unwrap();

            assert_eq!(dragged.sizing().size(), Some(bound));
        }
    }

    #[test]
    fn what_a_draft_shows_adds_up_to_the_same_drive() {
        let boreal = disk("Boreal");
        let whole = |draft: Option<&Draft>| -> u64 {
            stretches_of(&boreal, draft)
                .iter()
                .map(|stretch| stretch.size)
                .sum()
        };

        for draft in [resizing(), moving()] {
            let dragged = draft.dragged_to(&boreal, 300.0, WIDE).unwrap();

            assert_eq!(whole(Some(&dragged)), whole(None));
        }
    }

    #[test]
    fn a_draft_is_over_once_its_part_is_no_longer_what_it_was() {
        let mut boreal = disk("Boreal");
        let draft = moving();

        assert!(draft.still_holds_on(&boreal));

        boreal.pieces[1] = Piece::Free(Free {
            start: 3001 * GIGABYTE,
            size: 999 * GIGABYTE,
            is_inside: false,
        });

        assert!(!draft.still_holds_on(&boreal));
    }
}
