use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    time::Instant,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use vde_core::Size;
use vde_render::{Lender, Parted, Parting};
use vde_stream::{Memory, Picture, Plane};
use vde_wayland::{Cast, Depth, Sheet};

use crate::{
    error::{Error, Result},
    looks,
};

pub enum Sheets {
    Straight(Vec<Sheet>),
    InParts(Box<Parts>),
}

pub struct Parts {
    parting: Parting,
    onto: Vec<Rc<Parted>>,
    whole: Size,
    depth: Depth,
    written_in: u64,
    written: Sheet,
    seen: Rc<vde_render::Sheet>,
    under_way: Option<UnderWay>,
}

struct UnderWay {
    at: usize,
    shown: Instant,
    done: OwnedFd,
}

impl Sheets {
    pub const fn none() -> Self {
        Self::Straight(Vec::new())
    }

    pub fn are_there(&self) -> bool {
        match self {
            Self::Straight(sheets) => !sheets.is_empty(),
            Self::InParts(_) => true,
        }
    }

    pub fn to_take(&self, at: usize) -> Option<&Sheet> {
        match self {
            Self::Straight(sheets) => sheets.get(at),
            Self::InParts(parts) => (at < parts.onto.len()).then_some(&parts.written),
        }
    }

    pub fn was_taken(&mut self, at: usize, shown: Instant) -> Result<Option<(usize, Instant)>> {
        match self {
            Self::Straight(_) => Ok(Some((at, shown))),
            Self::InParts(parts) => parts.begin(at, shown),
        }
    }

    pub fn look(&mut self) -> Result<Option<(usize, Instant)>> {
        match self {
            Self::Straight(_) => Ok(None),
            Self::InParts(parts) => parts.look(),
        }
    }

    pub fn waits_on(&self) -> Option<BorrowedFd<'_>> {
        match self {
            Self::Straight(_) => None,
            Self::InParts(parts) => parts.under_way.as_ref().map(|parting| parting.done.as_fd()),
        }
    }

    pub fn is_laid_anew_for(&mut self, cast: &Cast, lender: &Lender) -> Result<bool> {
        match self {
            Self::Straight(_) => Ok(false),
            Self::InParts(parts) => parts.is_laid_anew_for(cast, lender),
        }
    }

    pub fn forget_what_is_under_way(&mut self) {
        if let Self::InParts(parts) = self {
            parts.under_way = None;
        }
    }
}

impl Parts {
    pub fn of(
        cast: &Cast,
        lender: &Lender,
        whole: Size,
        count: usize,
        of: &Picture,
    ) -> Result<(Self, Vec<Memory>)> {
        let depth = looks::depth_of(of.pixel);
        let format = looks::film_of(of.pixel).ok_or(Error::NotThere)?;
        let modifier = of.modifier.ok_or(Error::NotThere)?;

        let parting = lender.parting(whole, format)?;
        let (written_in, written, seen) = laid(cast, lender, &parting, whole, depth)?;

        let onto: Vec<Rc<Parted>> = (0..count)
            .map(|_| lender.lend_in_yuv(of.size, format, &[modifier]))
            .collect::<vde_render::Result<_>>()?;
        let memory = onto
            .iter()
            .map(|parted| memory_of(parted))
            .collect::<Result<_>>()?;

        Ok((
            Self {
                parting,
                onto,
                whole,
                depth,
                written_in,
                written,
                seen,
                under_way: None,
            },
            memory,
        ))
    }

    fn is_laid_anew_for(&mut self, cast: &Cast, lender: &Lender) -> Result<bool> {
        let taken = cast.modifiers(self.depth);
        let has_to_be = cast.size() == Some(self.whole)
            && !taken.contains(&self.written_in)
            && lender.parts_what_is_written(self.whole, looks::lent_in(self.depth), taken);

        if has_to_be {
            (self.written_in, self.written, self.seen) =
                laid(cast, lender, &self.parting, self.whole, self.depth)?;
        }

        Ok(has_to_be)
    }

    fn begin(&mut self, at: usize, shown: Instant) -> Result<Option<(usize, Instant)>> {
        let onto = self.onto.get(at).ok_or(Error::NotThere)?;

        let done = self
            .parting
            .parts(&self.seen, onto)
            .map_err(vde_render::Error::from)?;

        if let Some(done) = done {
            self.under_way = Some(UnderWay { at, shown, done });
            return Ok(None);
        }

        self.parting.wait().map_err(vde_render::Error::from)?;
        Ok(Some((at, shown)))
    }

    fn look(&mut self) -> Result<Option<(usize, Instant)>> {
        let Some(UnderWay { at, shown, done }) = &self.under_way else {
            return Ok(None);
        };

        if !is_told(done.as_fd())? {
            return Ok(None);
        }

        let done = (*at, *shown);

        self.under_way = None;
        Ok(Some(done))
    }
}

fn laid(
    cast: &Cast,
    lender: &Lender,
    parting: &Parting,
    whole: Size,
    depth: Depth,
) -> Result<(u64, Sheet, Rc<vde_render::Sheet>)> {
    let lent = lender.lend_to_part(whole, looks::lent_in(depth), cast.modifiers(depth))?;
    let written = cast.sheet_of_the_gpu(&lent).ok_or(Error::NotThere)?;
    let seen = parting.sheet(&lent).map_err(vde_render::Error::from)?;

    Ok((lent.modifier, written, seen))
}

fn memory_of(parted: &Parted) -> Result<Memory> {
    let lent = parted.exported().map_err(vde_render::Error::from)?;
    let rows = parted.size().height.unsigned_abs();

    Ok(Memory {
        planes: planes_of(&lent.planes, rows),
        fd: lent.memory,
    })
}

fn planes_of(laid_out: &[vde_core::PlaneLayout], rows: u32) -> Vec<Plane> {
    laid_out
        .iter()
        .zip([rows, rows / 2])
        .map(|(plane, rows)| Plane {
            offset: plane.offset,
            stride: plane.stride,
            length: plane.stride.saturating_mul(rows),
        })
        .collect()
}

fn is_told(done: BorrowedFd<'_>) -> Result<bool> {
    const AT_ONCE: Timespec = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };

    match poll(
        &mut [PollFd::from_borrowed_fd(done, PollFlags::IN)],
        Some(&AT_ONCE),
    ) {
        Ok(told) => Ok(told > 0),
        Err(Errno::INTR) => Ok(false),

        Err(errno) => Err(Error::Waiting {
            source: errno.into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd;

    use vde_core::PlaneLayout;
    use vde_stream::Plane;

    use super::{is_told, planes_of};

    #[test]
    fn a_plane_of_colour_has_half_the_rows_of_the_one_of_light() {
        let laid_out =
            [(0, 2048), (2_228_224, 2048)].map(|(offset, stride)| PlaneLayout { offset, stride });

        assert_eq!(
            planes_of(&laid_out, 1080),
            [
                Plane {
                    offset: 0,
                    stride: 2048,
                    length: 2048 * 1080,
                },
                Plane {
                    offset: 2_228_224,
                    stride: 2048,
                    length: 2048 * 540,
                },
            ]
        );
    }

    #[test]
    fn a_picture_is_done_only_once_the_gpu_told_so() {
        let (reads, writes) = rustix::pipe::pipe().unwrap();

        assert!(!is_told(reads.as_fd()).unwrap());

        rustix::io::write(&writes, b"1").unwrap();

        assert!(is_told(reads.as_fd()).unwrap());
    }
}
