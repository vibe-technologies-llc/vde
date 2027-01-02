use std::{
    fs::File,
    io,
    os::{fd::AsFd, unix::fs::FileExt},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_core::Size;
use vde_toolkit::wayland::{self, Cast, CastNews, Depth, Gamut, ToCast, Writing};

use crate::colours::signal_of;

const PATIENCE: Duration = Duration::from_millis(500);
const BYTES_OF_ONE: usize = 8;

#[derive(Debug)]
pub struct Unclipped {
    size: Size,
    memory: File,
}

pub struct Awaited(Vec<(String, Receiver<Option<Unclipped>>)>);

#[derive(Debug, thiserror::Error)]
enum Dark {
    #[error(transparent)]
    Wayland(#[from] wayland::Error),
    #[error("there is no memory for it")]
    NoMemory(#[source] io::Error),
    #[error("it did not come in time")]
    TooLate,
}

impl Awaited {
    pub fn of(screens: impl IntoIterator<Item = String>) -> Self {
        let begun = screens
            .into_iter()
            .map(|screen| {
                let (says, said) = channel();
                let name = screen.clone();

                thread::spawn(move || {
                    let taken = taken_of(&name).unwrap_or_else(|error| {
                        eprintln!("vde-shot: colors past sRGB are not seen on {name}: {error}");
                        None
                    });

                    says.send(taken)
                });
                (screen, said)
            })
            .collect();

        Self(begun)
    }

    pub fn taken(self) -> Vec<(String, Unclipped)> {
        let until = Instant::now() + PATIENCE;

        self.0
            .into_iter()
            .filter_map(|(screen, said)| {
                let left = until.saturating_duration_since(Instant::now());

                Some((screen, said.recv_timeout(left).ok()??))
            })
            .collect()
    }
}

impl Unclipped {
    pub fn signal_at(&self, (x, y): (i32, i32)) -> Option<[f32; 3]> {
        let Size { width, height } = self.size;

        if !(0..width).contains(&x) || !(0..height).contains(&y) {
            return None;
        }

        let at = (y as u64 * width as u64 + x as u64) * BYTES_OF_ONE as u64;
        let mut read = [0; BYTES_OF_ONE];

        self.memory.read_exact_at(&mut read, at).ok()?;

        let [red, green, blue, _] = *read.as_chunks::<2>().0 else {
            return None;
        };

        Some([red, green, blue].map(|part| signal_of(number_of(u16::from_ne_bytes(part)))))
    }

    pub fn mean_around(&self, (x, y): (i32, i32), reach: i32) -> Option<[f32; 3]> {
        let (sums, count) = (-reach..=reach)
            .flat_map(|down| (-reach..=reach).map(move |right| (x + right, y + down)))
            .filter_map(|at| self.signal_at(at))
            .fold(([0.0; 3], 0.0), |(mut sums, count), signal| {
                for (sum, part) in sums.iter_mut().zip(signal) {
                    *sum += part;
                }

                (sums, count + 1.0)
            });

        (count > 0.0).then(|| sums.map(|sum: f32| sum / count))
    }

    #[cfg(test)]
    pub fn holding(size: Size, pixel: [u16; 4]) -> Self {
        let bytes: Vec<u8> = pixel
            .iter()
            .flat_map(|part| part.to_ne_bytes())
            .collect::<Vec<u8>>()
            .repeat((size.width * size.height) as usize);
        let memory = File::from(memfd_create("light", MemfdFlags::CLOEXEC).unwrap());

        memory.write_all_at(&bytes, 0).unwrap();
        Self { size, memory }
    }
}

fn taken_of(screen: &str) -> Result<Option<Unclipped>, Dark> {
    let until = Instant::now() + PATIENCE;
    let Some(mut cast) = Cast::of(&ToCast::Screen(screen.to_owned()), false)? else {
        return Ok(None);
    };

    cast.hears_of_the_light()?;

    let Some(size) = cast
        .size()
        .filter(|_| cast.is_written_in_memory(Depth::Half))
    else {
        return Ok(None);
    };

    cast.writes(Writing::Linear(Gamut::Bt709))?;

    let memory = memfd_create("light", MemfdFlags::CLOEXEC)
        .map(File::from)
        .map_err(|errno| Dark::NoMemory(errno.into()))?;
    let stride = size.width * BYTES_OF_ONE as i32;

    memory
        .set_len(stride as u64 * size.height as u64)
        .map_err(Dark::NoMemory)?;

    let sheet = cast.sheet(memory.as_fd(), size, stride, Depth::Half);

    cast.look()?;
    cast.take(&sheet)?;

    loop {
        for news in cast.look()? {
            match news {
                CastNews::Taken { .. } => return Ok(Some(Unclipped { size, memory })),
                CastNews::Failed | CastNews::Over => return Ok(None),
                CastNews::Sized(_) | CastNews::Lit(_) => {}
            }
        }

        let left = until.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(Dark::TooLate);
        }

        let mut waits = [PollFd::from_borrowed_fd(cast.waits_on(), PollFlags::IN)];
        let left = Timespec::try_from(left).ok();

        let _ = poll(&mut waits, left.as_ref());
    }
}

fn number_of(half: u16) -> f32 {
    const FRACTION: u16 = 0x3ff;
    const EXPONENT: u16 = 0x1f;
    const STEP_BELOW_THE_LEAST: f32 = 1.0 / 16_777_216.0;
    const EXPONENTS_APART: u32 = 127 - 15;

    let (exponent, fraction) = (half >> 10 & EXPONENT, half & FRACTION);

    let strength = match exponent {
        0 => f32::from(fraction) * STEP_BELOW_THE_LEAST,
        EXPONENT => f32::NAN,
        _ => f32::from_bits(
            (u32::from(exponent) + EXPONENTS_APART) << 23 | u32::from(fraction) << 13,
        ),
    };

    if half >> 15 == 1 { -strength } else { strength }
}

#[cfg(test)]
mod tests {
    use vde_core::Size;

    use super::{Unclipped, number_of};

    #[test]
    fn a_half_float_is_read_below_zero_and_above_one() {
        for (half, number) in [
            (0x0000, 0.0),
            (0x3c00, 1.0),
            (0xbc00, -1.0),
            (0x3800, 0.5),
            (0x4000, 2.0),
            (0x0001, 1.0 / 16_777_216.0),
            (0x7bff, 65_504.0),
        ] {
            assert_eq!(number_of(half), number, "{half:#06x}");
        }

        assert!(number_of(0x7c00).is_nan() && number_of(0xfe00).is_nan());
    }

    #[test]
    fn light_past_srgb_is_told_as_a_signal_past_it_and_nothing_beyond_the_edges() {
        let size = Size {
            width: 3,
            height: 2,
        };
        let light = Unclipped::holding(size, [0x3ce6, 0xa963, 0xa507, 0x3c00]);
        let [red, green, blue] = light.signal_at((2, 1)).unwrap();

        assert!(
            red > 1.05 && green < -0.2 && blue < -0.1,
            "{red} {green} {blue}"
        );
        assert_eq!(light.signal_at((3, 0)), None);
        assert_eq!(light.signal_at((0, -1)), None);

        let mean = light.mean_around((0, 0), 2).unwrap();

        assert!((mean[0] - red).abs() < 0.0001);
        assert_eq!(light.mean_around((40, 40), 1), None);
    }
}
