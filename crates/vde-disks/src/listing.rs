use std::cmp::Ordering;

use crate::{
    bench::Seen,
    draft::Stretch,
    naming::{format_told, mounted_told, name_of},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Place,
    Name,
    Format,
    Mounted,
    Used,
    Free,
    Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub by: By,
    pub is_falling: bool,
}

impl By {
    const fn falls_first(self) -> bool {
        matches!(self, Self::Used | Self::Free | Self::Size)
    }
}

impl Order {
    pub fn pressed(self, by: By) -> Self {
        Self {
            is_falling: if by == self.by {
                !self.is_falling
            } else {
                by.falls_first()
            },
            by,
        }
    }

    pub fn sorts(self, all: &mut [Stretch<'_>], seen: &Seen) {
        let compared = |one: &Stretch<'_>, other: &Stretch<'_>| {
            let words = |told: fn(&Stretch<'_>) -> String| {
                let (one, other) = (told(one), told(other));

                one.is_empty()
                    .cmp(&other.is_empty())
                    .then_with(|| one.to_lowercase().cmp(&other.to_lowercase()))
            };

            match self.by {
                By::Place => one.start.cmp(&other.start),
                By::Name => words(name_of),
                By::Format => words(format_told),
                By::Mounted => words(mounted_told),
                By::Used => used_of(one, seen).cmp(&used_of(other, seen)),
                By::Free => free_of(one, seen).cmp(&free_of(other, seen)),
                By::Size => one.size.cmp(&other.size),
            }
        };

        all.sort_by(|one, other| {
            let by = compared(one, other);
            let turned = if self.is_falling { by.reverse() } else { by };

            turned.then_with(|| match self.by {
                By::Place => Ordering::Equal,
                _ => one.start.cmp(&other.start),
            })
        });
    }
}

pub fn used_of(stretch: &Stretch<'_>, seen: &Seen) -> Option<u64> {
    Some(seen.used.get(&stretch.part?.device)?.0)
}

pub fn free_of(stretch: &Stretch<'_>, seen: &Seen) -> Option<u64> {
    let (used, whole) = seen.used.get(&stretch.part?.device)?;
    let whole = if stretch.is_drafted {
        stretch.size
    } else {
        *whole
    };

    Some(whole.saturating_sub(*used))
}

#[cfg(test)]
mod tests {
    use super::{By, Order};
    use crate::{
        draft::stretches_of,
        naming::name_of,
        tests::{disk, seen},
    };

    fn sorted(order: Order) -> Vec<String> {
        let boreal = disk("Boreal");
        let mut all = stretches_of(&boreal, None);

        order.sorts(&mut all, &seen());
        all.iter().map(name_of).collect()
    }

    #[test]
    fn a_table_begins_as_the_drive_lies_and_turns_when_its_head_is_pressed_again() {
        let as_it_lies = ["Archive", "Vault", "Unallocated space"];
        let by_size = Order::default().pressed(By::Size);

        assert_eq!(sorted(Order::default()), as_it_lies);
        assert_eq!(sorted(by_size), as_it_lies);
        assert_eq!(
            sorted(by_size.pressed(By::Size)),
            ["Unallocated space", "Vault", "Archive"]
        );
        assert_eq!(
            sorted(Order::default().pressed(By::Name)),
            ["Archive", "Unallocated space", "Vault"]
        );
    }

    #[test]
    fn what_tells_nothing_comes_last() {
        let by_format = Order::default().pressed(By::Mounted);

        assert_eq!(sorted(by_format)[0], "Archive");
    }
}
