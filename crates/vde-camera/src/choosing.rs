use vde_core::Size;
use vde_stream::{Mode, Packing};

use crate::kept::OfACamera;

pub fn sizes_of(modes: &[Mode]) -> Vec<Size> {
    let mut sizes: Vec<Size> = modes.iter().map(|mode| mode.size).collect();

    sizes.sort_by_key(|size| (-area_of(*size), -size.width));
    sizes.dedup();
    sizes
}

pub fn rates_of(modes: &[Mode], size: Size) -> Vec<u32> {
    let mut rates: Vec<u32> = modes
        .iter()
        .filter(|mode| mode.size == size)
        .map(|mode| mode.rate.a_second())
        .collect();

    rates.sort_unstable_by(|one, other| other.cmp(one));
    rates.dedup();
    rates
}

pub fn chosen_mode(modes: &[Mode], kept: &OfACamera) -> Option<Mode> {
    const SMOOTH: u32 = 30;
    const MOST_WIDE: i32 = 1920;
    const MOST_TALL: i32 = 1080;

    let sizes = sizes_of(modes);
    let as_kept = kept.size.and_then(|[width, height]| {
        sizes
            .iter()
            .find(|size| (size.width, size.height) == (width, height))
    });
    let smooth = sizes.iter().find(|size| {
        size.width <= MOST_WIDE
            && size.height <= MOST_TALL
            && rates_of(modes, **size)
                .first()
                .is_some_and(|rate| *rate >= SMOOTH)
    });

    let size = *as_kept.or(smooth).or_else(|| sizes.first())?;

    let rates = rates_of(modes, size);
    let as_kept = kept.rate.filter(|rate| rates.contains(rate));
    let usual = rates.iter().copied().find(|rate| *rate <= SMOOTH);

    let rate = as_kept.or(usual).or_else(|| rates.last().copied())?;

    modes
        .iter()
        .filter(|mode| mode.size == size && mode.rate.a_second() == rate)
        .min_by_key(|mode| match mode.packing {
            Packing::Yuy2 => 0,
            Packing::Nv12 => 1,
            Packing::Mjpeg => 2,
        })
        .copied()
}

fn area_of(size: Size) -> i64 {
    i64::from(size.width) * i64::from(size.height)
}

#[cfg(test)]
mod tests {
    use vde_core::Size;
    use vde_stream::{Mode, Packing, Rate};

    use super::{chosen_mode, rates_of, sizes_of};
    use crate::kept::OfACamera;

    fn mode(packing: Packing, width: i32, height: i32, count: u32) -> Mode {
        Mode {
            packing,
            size: Size { width, height },
            rate: Rate { count, seconds: 1 },
        }
    }

    fn usual_camera() -> Vec<Mode> {
        vec![
            mode(Packing::Yuy2, 640, 480, 30),
            mode(Packing::Yuy2, 1920, 1080, 5),
            mode(Packing::Mjpeg, 1920, 1080, 30),
            mode(Packing::Mjpeg, 1280, 720, 60),
            mode(Packing::Mjpeg, 1280, 720, 30),
            mode(Packing::Yuy2, 640, 480, 15),
            mode(Packing::Mjpeg, 3840, 2160, 30),
            mode(Packing::Mjpeg, 640, 480, 30),
        ]
    }

    #[test]
    fn the_sizes_are_listed_from_the_largest_and_each_with_its_own_rates() {
        let sizes: Vec<i32> = sizes_of(&usual_camera())
            .iter()
            .map(|size| size.width)
            .collect();
        let of_720 = Size {
            width: 1280,
            height: 720,
        };

        assert_eq!(sizes, [3840, 1920, 1280, 640]);
        assert_eq!(rates_of(&usual_camera(), of_720), [60, 30]);
    }

    #[test]
    fn a_camera_not_used_before_is_shown_large_and_smooth_but_not_larger_than_a_screen() {
        let chosen = chosen_mode(&usual_camera(), &OfACamera::default());

        assert_eq!(chosen, Some(mode(Packing::Mjpeg, 1920, 1080, 30)));
    }

    #[test]
    fn what_was_chosen_before_is_taken_again_and_unpacked_pictures_are_liked_better() {
        let kept = OfACamera {
            size: Some([640, 480]),
            rate: Some(30),
            ..OfACamera::default()
        };

        assert_eq!(
            chosen_mode(&usual_camera(), &kept),
            Some(mode(Packing::Yuy2, 640, 480, 30))
        );
    }

    #[test]
    fn what_a_camera_no_longer_offers_is_not_asked_of_it() {
        let kept = OfACamera {
            size: Some([1024, 768]),
            rate: Some(90),
            ..OfACamera::default()
        };

        assert_eq!(
            chosen_mode(&usual_camera(), &kept),
            Some(mode(Packing::Mjpeg, 1920, 1080, 30))
        );
        assert_eq!(chosen_mode(&[], &kept), None);
    }
}
