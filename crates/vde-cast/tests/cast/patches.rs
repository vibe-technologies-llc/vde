use vde_color::{Primaries, Transfer};
use vde_stream::{
    Colours, Corners, Curve, Matrix, Picture, Pixel, Range,
    stand_ins::{Consumer, Daemon, Wanted},
};

use crate::{
    Film, What,
    compositor::{
        BRIGHTEST_NITS, Compositor, PART, Patch, SEE_THROUGH, SIDE, WHITE_NITS, half_of, patches,
    },
    joins, until,
};

pub struct Look {
    pub pixel: Pixel,
    pub colours: Colours,
    pub pipewire_numbers: [u32; 5],
}

pub const PQ: Look = Look {
    pixel: Pixel::Xrgb210,
    colours: Colours::PQ,
    pipewire_numbers: [80, 7, 14, 1, 1],
};
pub const LINEAR: Look = Look {
    pixel: Pixel::RgbaF16,
    colours: Colours::LINEAR,
    pipewire_numbers: [78, 7, 1, 1, 1],
};
const P3: Look = Look {
    pixel: Pixel::Xrgb210,
    colours: Colours::P3,
    pipewire_numbers: [80, 11, 7, 1, 1],
};
pub const BGRA: Look = Look {
    pixel: Pixel::Bgra,
    colours: Colours::SRGB,
    pipewire_numbers: [12, 1, 7, 1, 1],
};
const BGRX: Look = Look {
    pixel: Pixel::Bgrx,
    colours: Colours::SRGB,
    pipewire_numbers: [8, 1, 7, 1, 1],
};

pub struct Arrived {
    pub told: Picture,
    pub white: f64,
    pub bytes: Vec<u8>,
    pub stride: usize,
}

struct Code {
    signal: [f64; 3],
    alpha: f64,
}

pub struct Truth {
    pub light: [f64; 3],
    pub alpha: f64,
}

pub fn waits_for_a_picture(viewer: &mut Consumer, look: &Look) -> (usize, f64) {
    let &Look {
        pixel,
        colours,
        pipewire_numbers,
    } = look;
    let mut shown = None;

    until(viewer, "a picture", |viewer| {
        assert_eq!(viewer.refusal(), None, "{pixel:?} {colours:?} was refused");

        shown = shown.or_else(|| {
            let handed = viewer.has_pictures().then(|| viewer.handed());

            handed.and_then(|handed| handed.first().copied())
        });
        shown.is_some() && viewer.prop("vde.white-nits").is_some()
    });

    let nits = |name| viewer.prop(name).unwrap().parse::<u32>().unwrap();

    assert_eq!(
        (nits("vde.white-nits"), nits("vde.brightest-nits")),
        (WHITE_NITS, BRIGHTEST_NITS)
    );
    assert_eq!(
        viewer.numbers_told(),
        Some(pipewire_numbers),
        "{pixel:?} {colours:?}"
    );
    (shown.unwrap(), f64::from(nits("vde.white-nits")))
}

fn arrived(daemon: &Daemon, compositor: &Compositor, what: What, look: &Look) -> Arrived {
    let wanted = Wanted {
        pixel: look.pixel,
        colours: Some(look.colours),
        takes_it_from_the_gpu: false,
    };

    let mut viewer = Consumer::looking(daemon, wanted);
    let film = Film::of(daemon, compositor, what);

    joins(&mut viewer, film.node);

    let (at, white) = waits_for_a_picture(&mut viewer, look);

    Arrived {
        told: viewer.told().unwrap(),
        white,
        bytes: viewer.bytes_of(at),
        stride: viewer.stride_of(at) as usize,
    }
}

impl Arrived {
    fn code_at(&self, x: i32, y: i32) -> Code {
        let pixel = self.told.pixel;
        let length = usize::from(pixel.bytes().unwrap());
        let at = y as usize * self.stride + x as usize * length;

        let found = &self.bytes[at..at + length];
        let byte = |at: usize| f64::from(found[at]) / 255.0;
        let half = |at: usize| value_of(u16::from_le_bytes([found[at], found[at + 1]]));

        if pixel == Pixel::RgbaF16 {
            return Code {
                signal: [half(0), half(2), half(4)],
                alpha: half(6),
            };
        }

        if pixel == Pixel::Xrgb210 {
            let word = u32::from_le_bytes([found[0], found[1], found[2], found[3]]);
            let ten = |from: u32| f64::from((word >> from) & 1023) / 1023.0;

            return Code {
                signal: [ten(20), ten(10), ten(0)],
                alpha: 1.0,
            };
        }

        assert!(matches!(pixel, Pixel::Bgrx | Pixel::Bgra), "{pixel:?}");

        Code {
            signal: [byte(2), byte(1), byte(0)],
            alpha: if pixel == Pixel::Bgra { byte(3) } else { 1.0 },
        }
    }

    fn corners(&self) -> Primaries {
        match self.told.colours.corners {
            Corners::Bt709 => Primaries::BT709,
            Corners::DisplayP3 => Primaries::DISPLAY_P3,
            Corners::Bt2020 => Primaries::BT2020,
        }
    }

    fn light_of(&self, signal: f64) -> f64 {
        assert_eq!(self.told.colours.matrix, Matrix::Rgb);
        assert_eq!(self.told.colours.range, Range::Full);

        match self.told.colours.curve {
            Curve::Srgb => Transfer::REFERENCE.decoded(signal) * self.white,
            Curve::Linear => signal * self.white,
            Curve::Pq => Transfer::Pq { white_nits: 1.0 }.decoded(signal),
            Curve::Bt709 => unreachable!("only films in YUV are told in it"),
        }
    }

    fn signal_of(&self, light: f64) -> f64 {
        match self.told.colours.curve {
            Curve::Srgb => Transfer::REFERENCE.encoded(light / self.white),
            Curve::Linear => light / self.white,
            Curve::Pq => Transfer::Pq { white_nits: 1.0 }.encoded(light),
            Curve::Bt709 => unreachable!("only films in YUV are told in it"),
        }
    }

    fn brightest_light_it_holds(&self) -> f64 {
        match self.told.colours.curve {
            Curve::Srgb | Curve::Bt709 => self.white,
            Curve::Linear => f64::INFINITY,
            Curve::Pq => 10_000.0,
        }
    }

    fn beside(&self, signal: f64) -> [f64; 2] {
        let step = match self.told.pixel {
            Pixel::RgbaF16 => {
                let magnitude = half_of(signal.abs());

                value_of(magnitude + 1) - value_of(magnitude)
            }

            Pixel::Xrgb210 => 1.0 / 1023.0,
            _ => 1.0 / 255.0,
        };

        [signal - step, signal + step]
    }

    pub fn expected(&self, truth: &Truth) -> [f64; 3] {
        let to_its_corners = Primaries::BT2020.conversion_to(&self.corners()).unwrap();

        to_its_corners.applied_to(truth.light).map(|light| {
            if self.told.colours.curve == Curve::Linear {
                light
            } else {
                light.clamp(0.0, self.brightest_light_it_holds())
            }
        })
    }

    pub fn misses(&self, at: usize, truth: &Truth) -> Option<String> {
        const NOTHING: f64 = 1e-6;

        let area = Patch::area(at);
        let Code { signal, alpha } =
            self.code_at(area.origin.x + SIDE / 2, area.origin.y + SIDE / 2);
        let has_alpha = matches!(self.told.pixel, Pixel::Bgra | Pixel::RgbaF16);
        let (covered, shown_over) = if has_alpha {
            (truth.alpha, 1.0)
        } else {
            (1.0, truth.alpha)
        };

        let (found, wanted, step): (Vec<f64>, Vec<f64>, Vec<f64>) = signal
            .into_iter()
            .zip(self.expected(truth))
            .map(|(signal, light)| {
                let in_the_format = self.signal_of(light);
                let wanted = self.light_of(in_the_format * shown_over);

                let step = self
                    .beside(in_the_format * truth.alpha)
                    .map(|beside| (self.light_of(beside / covered) - wanted).abs());

                (
                    self.light_of(signal / alpha.max(f64::EPSILON)),
                    wanted,
                    step[0].max(step[1]),
                )
            })
            .collect();

        let is_missed = found
            .iter()
            .zip(&wanted)
            .zip(&step)
            .any(|((found, wanted), step)| (found - wanted).abs() > step + NOTHING);
        let is_covered_as_it_was = !has_alpha || (alpha - truth.alpha).abs() <= 1.0 / 255.0;

        (is_missed || !is_covered_as_it_was).then(|| {
            format!(
                "{:.3?} nits and alpha {alpha:.3}, not {wanted:.3?} within {step:.3?} and alpha {:.3}",
                found, truth.alpha
            )
        })
    }
}

fn value_of(half: u16) -> f64 {
    let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((half >> 10) & 31);
    let fraction = f64::from(half & 1023) / 1024.0;

    sign * if exponent == 0 {
        fraction * f64::from(-14).exp2()
    } else {
        (1.0 + fraction) * f64::from(exponent - 15).exp2()
    }
}

pub fn truths(what: What) -> Vec<(&'static str, Truth)> {
    let white = f64::from(WHITE_NITS);
    let mut all: Vec<(&'static str, Truth)> = patches()
        .into_iter()
        .map(|patch| {
            let to_bt2020 = patch.corners.conversion_to(&Primaries::BT2020).unwrap();
            let as_drawn = patch.light.map(|light| value_of(half_of(light)));

            let light = to_bt2020.applied_to(as_drawn).map(|light| light * white);

            (patch.name, Truth { light, alpha: 1.0 })
        })
        .collect();

    if matches!(what, What::Window) {
        all.push((
            "half see-through white",
            Truth {
                light: [white; 3],
                alpha: f64::from(SEE_THROUGH) / 255.0,
            },
        ));
    }

    all
}

fn are_all_as_they_were(what: What, looks: &[&Look]) {
    let daemon = Daemon::started();
    let compositor = Compositor::started(daemon.folder(), false);
    let mut misses = Vec::new();

    for &look in looks {
        let arrived = arrived(&daemon, &compositor, what, look);
        let &Look { pixel, colours, .. } = look;

        assert_eq!((arrived.told.pixel, arrived.told.colours), (pixel, colours));

        misses.extend(
            truths(what)
                .iter()
                .enumerate()
                .filter_map(|(at, (name, truth))| {
                    arrived
                        .misses(at, truth)
                        .map(|miss| format!("{pixel:?} {:?}, {name}: {miss}", colours.curve))
                }),
        );
    }

    assert!(misses.is_empty(), "{what:?}:\n{}", misses.join("\n"));
}

#[test]
#[ignore = "needs a PipeWire daemon and a Vulkan driver"]
fn every_patch_of_a_screen_arrives_as_the_light_it_was_in_every_look() {
    are_all_as_they_were(What::Screen, &[&PQ, &LINEAR, &P3, &BGRX]);
}

#[test]
#[ignore = "needs a PipeWire daemon and a Vulkan driver"]
fn every_patch_of_a_window_arrives_as_the_light_it_was_in_every_look() {
    are_all_as_they_were(What::Window, &[&PQ, &LINEAR, &P3, &BGRA, &BGRX]);
}

#[test]
#[ignore = "needs a PipeWire daemon and a Vulkan driver"]
fn a_region_arrives_as_large_as_it_is_and_holds_what_the_screen_shows_there() {
    const GRAIN_OF_THE_DITHER: f64 = 1.5 / 255.0;

    let daemon = Daemon::started();
    let compositor = Compositor::started(daemon.folder(), false);

    let whole = arrived(&daemon, &compositor, What::Screen, &BGRX);
    let region = arrived(&daemon, &compositor, What::Region, &BGRX);

    assert_eq!(region.told.size, PART.size);

    for y in 0..PART.size.height {
        for x in 0..PART.size.width {
            let found = region.code_at(x, y).signal;
            let there = whole.code_at(PART.origin.x + x, PART.origin.y + y).signal;

            let is_alike = found
                .iter()
                .zip(there)
                .all(|(found, there)| (found - there).abs() < GRAIN_OF_THE_DITHER);

            assert!(is_alike, "{x} {y}: {found:?} {there:?}");
        }
    }
}
