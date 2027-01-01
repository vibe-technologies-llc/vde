use std::{collections::VecDeque, rc::Rc};

use vde_color::Conversion;
use vde_core::DmaBuf;

use crate::outside::kms::{Level, Pipeline};

pub struct Planned<Through = Pipeline> {
    pub number: u64,
    pub through: Rc<Through>,
}

struct Known<Through> {
    level: Level,
    conversion: Conversion,
    bits: u32,
    recoloured: Option<Planned<Through>>,
}

pub struct Plans<Through = Pipeline> {
    planned: VecDeque<Known<Through>>,
    last_number: u64,
}

pub enum Way {
    AsWritten,
    Recoloured(Planned),
}

impl<Through> Clone for Planned<Through> {
    fn clone(&self) -> Self {
        Self {
            number: self.number,
            through: Rc::clone(&self.through),
        }
    }
}

impl<Through> Default for Plans<Through> {
    fn default() -> Self {
        Self {
            planned: VecDeque::new(),
            last_number: 0,
        }
    }
}

impl<Through> Plans<Through> {
    const MOST: usize = 16;

    pub fn for_the(
        &mut self,
        level: Level,
        conversion: Conversion,
        bits: u32,
        plan: impl FnOnce(&Conversion) -> Option<Through>,
    ) -> Option<Planned<Through>> {
        let known = self.planned.iter().position(|planned| {
            planned.level == level && planned.bits == bits && planned.conversion == conversion
        });

        let planned = known
            .and_then(|at| self.planned.remove(at))
            .unwrap_or_else(|| {
                let number = self.last_number + 1;
                let recoloured = plan(&conversion).map(|through| Planned {
                    number,
                    through: Rc::new(through),
                });

                self.last_number = number;
                Known {
                    level,
                    conversion,
                    bits,
                    recoloured,
                }
            });
        let recoloured = planned.recoloured.clone();

        self.planned.truncate(Self::MOST - 1);
        self.planned.push_front(planned);
        recoloured
    }
}

impl Way {
    pub fn recoloured(self) -> Option<Planned> {
        match self {
            Self::AsWritten => None,
            Self::Recoloured(recoloured) => Some(recoloured),
        }
    }

    pub const fn as_recoloured(&self) -> Option<&Planned> {
        match self {
            Self::AsWritten => None,
            Self::Recoloured(recoloured) => Some(recoloured),
        }
    }

    pub const fn takes(&self, format: u32) -> bool {
        match self {
            Self::AsWritten => true,
            Self::Recoloured(_) => !goes_past_the_ends(format),
        }
    }
}

const fn goes_past_the_ends(format: u32) -> bool {
    matches!(
        DmaBuf::opaque(format),
        DmaBuf::XRGB16161616F | DmaBuf::XBGR16161616F
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use vde_color::{Conversion, Described, Display, Primaries};
    use vde_core::DmaBuf;

    use super::{Planned, Plans, goes_past_the_ends};
    use crate::outside::kms::Level;

    fn onto(primaries: Primaries) -> Conversion {
        Conversion::between(&Described::SRGB, &Display::srgb(primaries)).unwrap()
    }

    fn number_of(recoloured: Option<Planned<()>>) -> Option<u64> {
        recoloured.map(|recoloured| recoloured.number)
    }

    #[test]
    fn a_plan_is_made_once_for_each_plane_depth_and_change_of_colours() {
        let many = Cell::new(0);
        let plan = |_: &Conversion| {
            many.set(many.get() + 1);
            Some(())
        };
        let mut plans = Plans::default();

        let mut numbered = |level, primaries, bits| {
            number_of(plans.for_the(level, onto(primaries), bits, plan)).unwrap()
        };

        let first = numbered(Level::Screen, Primaries::DISPLAY_P3, 8);

        let others = [
            numbered(Level::Above, Primaries::DISPLAY_P3, 8),
            numbered(Level::Screen, Primaries::BT2020, 8),
            numbered(Level::Screen, Primaries::DISPLAY_P3, 10),
        ];

        assert!(!others.contains(&first));
        assert_eq!(numbered(Level::Screen, Primaries::DISPLAY_P3, 8), first);
        assert_eq!(many.get(), 4);
    }

    #[test]
    fn what_cannot_be_planned_is_not_planned_again() {
        let many = Cell::new(0);
        let mut plans = Plans::<()>::default();

        for _ in 0..3 {
            let refused = plans.for_the(Level::Screen, onto(Primaries::BT2020), 8, |_| {
                many.set(many.get() + 1);
                None
            });

            assert!(number_of(refused).is_none());
        }

        assert_eq!(many.get(), 1);
    }

    #[test]
    fn only_so_many_plans_are_kept() {
        let mut plans = Plans::default();

        for bits in 0..100 {
            plans.for_the(Level::Above, onto(Primaries::BT2020), bits, |_| Some(()));
        }

        assert_eq!(plans.planned.len(), Plans::<()>::MOST);
    }

    #[test]
    fn a_picture_in_half_floats_goes_past_what_a_curve_takes() {
        assert!(goes_past_the_ends(DmaBuf::XRGB16161616F));
        assert!(goes_past_the_ends(DmaBuf::ABGR16161616F));
        assert!(!goes_past_the_ends(DmaBuf::XRGB8888));
        assert!(!goes_past_the_ends(DmaBuf::XBGR2101010));
    }
}
