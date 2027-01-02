use vde_core::Rgb;
use vde_toolkit::widgets::{Ink, Rect, Sketch};

use crate::naming::Resource;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heat {
    #[default]
    Rests,
    Light,
    Heavy,
    VeryHeavy,
}

impl Heat {
    pub fn of(resource: Resource, amount: f32, whole_memory: u64) -> Self {
        const MEGABYTES: f32 = 1e6;

        let (heavy, very_heavy) = match resource {
            Resource::Processor => (0.05, 0.4),
            Resource::Memory => (whole_memory as f32 * 0.05, whole_memory as f32 * 0.2),
            Resource::Graphics => (0.1, 0.6),
            Resource::Disk => (5.0 * MEGABYTES, 150.0 * MEGABYTES),
            Resource::Network => (4.0 * MEGABYTES, 60.0 * MEGABYTES),
        };

        if resource.told_if_any(amount).is_empty() {
            Self::Rests
        } else if amount >= very_heavy {
            Self::VeryHeavy
        } else if amount >= heavy {
            Self::Heavy
        } else {
            Self::Light
        }
    }
}

pub fn draw_a_number(told: &str, heat: Heat, cell: Rect, behind: Rgb, on: &mut Sketch<'_>) {
    const BESIDE: f32 = 3.0;

    let ink = match heat {
        Heat::Rests => on.wear.faint,
        Heat::Light => on.wear.text,
        Heat::Heavy => on.wear.warning,
        Heat::VeryHeavy => on.wear.danger,
    };
    let room = Rect {
        width: cell.width - on.of(BESIDE),
        ..cell
    };

    on.right(
        room,
        told,
        Ink::of(ink, behind).bold_if(heat == Heat::VeryHeavy),
    );
}

#[cfg(test)]
mod tests {
    use super::Heat;
    use crate::naming::Resource;

    #[test]
    fn memory_is_heavy_by_its_share_of_what_the_computer_has() {
        let of = |amount| Heat::of(Resource::Memory, amount, 32_000_000_000);

        assert_eq!(of(0.0), Heat::Rests);
        assert_eq!(of(4e8), Heat::Light);
        assert_eq!(of(2e9), Heat::Heavy);
        assert_eq!(of(9e9), Heat::VeryHeavy);
        assert_eq!(
            Heat::of(Resource::Memory, 9e9, 128_000_000_000),
            Heat::Heavy
        );
    }

    #[test]
    fn what_hardly_works_rests() {
        for (resource, amount, heat) in [
            (Resource::Processor, 0.0001, Heat::Rests),
            (Resource::Processor, 0.046, Heat::Light),
            (Resource::Processor, 0.15, Heat::Heavy),
            (Resource::Graphics, 0.71, Heat::VeryHeavy),
            (Resource::Disk, 900.0, Heat::Rests),
            (Resource::Disk, 412e6, Heat::VeryHeavy),
            (Resource::Network, 45e6, Heat::Heavy),
        ] {
            assert_eq!(Heat::of(resource, amount, 0), heat, "{resource:?} {amount}");
        }
    }
}
