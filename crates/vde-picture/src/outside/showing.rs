use std::{
    fs::File,
    io::{self, Write},
    ops::DerefMut,
    os::{fd::AsFd, unix::net::UnixStream},
    path::Path,
    time::Instant,
};

use vde_color::Colours;
use vde_core::{Bytes, Maps, Picture, Pixels, Size, Written};

use crate::{
    cutting::Grid,
    error::{Error, Result},
    gain::Headroom,
    levels::Layout,
    lit::is_light_alone,
    look::{Found, Sight, looked_into},
    outside::{
        Call, Carries, LARGEST_SIDE, OUTSIDE, Order, Outside, Purpose, Said, Shape,
        colours::{MOST_BYTES_OF_COLOURS, all_of, deep_in, lit_in, read_back},
        hand_over, hears_said,
        room::{Held, Room},
        telling::followed_by,
    },
    read::{
        Extent, Keeps, MOST_BYTES, MOST_IN_LIGHT, count_of, decoded_into, length_of, opened, owned,
        sized, whole,
    },
    turn::Turn,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub side: u32,
    pub apart: i32,
    pub with_the_large: bool,
    pub with_colours: bool,
    pub headroom: Headroom,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Looking {
    pub(super) apart: i32,
    pub(super) with_colours: bool,
    pub(super) headroom: Headroom,
}

#[derive(Debug)]
pub struct Seen {
    pub size: Size,
    pub large: Vec<Picture>,
    pub kept: Vec<Picture>,
    pub is_moving: bool,
    pub grid: Option<Grid>,
    pub is_only_looked_at: bool,
    pub follows_the_light: bool,
}

struct Laid {
    layout: Layout,
    found: Found,
    size: Size,
}

impl Laid {
    fn seen(&self, large: Option<&Bytes>, kept: &Bytes) -> Option<Seen> {
        Some(Seen {
            size: self.size,
            large: match large {
                Some(large) => self.layout.large_in(large, self.found.written)?,
                None => Vec::new(),
            },
            kept: self.layout.kept_in(kept, self.found.written)?,
            is_moving: self.found.is_moving,
            grid: self.found.grid,
            is_only_looked_at: self.found.is_only_looked_at,
            follows_the_light: self.found.follows_the_light,
        })
    }
}

impl Outside {
    pub(super) fn seen(&self, path: &Path, wanted: Wanted, call: &Call) -> Result<Seen> {
        let seen = self.made_by(Purpose::Showing, path, call, |talk, until| {
            let (file, length) = opened(path)?;
            let order = Order {
                shape: Shape::Looked {
                    apart: wanted.apart,
                    with_colours: wanted.with_colours,
                    headroom: wanted.headroom,
                },
                side: wanted.side.clamp(1, LARGEST_SIDE),
                length,
            };

            Ok(self.asked_to_look(talk, order, &file, wanted, until))
        })?;

        seen.ok_or_else(|| Error::NotRead {
            path: path.to_path_buf(),
        })
    }

    pub(super) fn read(
        &self,
        path: &Path,
        side: u32,
        with_colours: bool,
        call: &Call,
    ) -> Result<Picture> {
        let read = self.made_by(Purpose::Showing, path, call, |talk, until| {
            let (file, length) = opened(path)?;
            let order = Order {
                shape: Shape::Read { with_colours },
                side,
                length,
            };

            Ok(self.asked_to_read(talk, order, &file, with_colours, until))
        })?;

        read.ok_or_else(|| Error::NotRead {
            path: path.to_path_buf(),
        })
    }

    pub(super) fn asked_to_look(
        &self,
        talk: &UnixStream,
        order: Order,
        file: &File,
        wanted: Wanted,
        until: Instant,
    ) -> io::Result<Option<Seen>> {
        let kept = Room::new()?;
        let large = wanted.with_the_large.then(Room::new).transpose()?;

        let files: Vec<_> = [
            Some(file),
            Some(kept.file()),
            large.as_ref().map(Room::file),
        ]
        .into_iter()
        .flatten()
        .map(AsFd::as_fd)
        .collect();

        hand_over(talk, &order.written(), &files)?;

        let said = hears_said(talk, until)?;
        let Some((size, grid)) = checked(said)? else {
            return Ok(None);
        };

        let keeps = Keeps::colours_and_depth(wanted.with_colours);
        let written = told_to_be_written(talk, said, keeps, until)?;

        let layout = Layout::of(Extent::of(size, &written), wanted.apart, said.is_moving);
        let kept = kept.lent(layout.kept_length(), self.maps)?;
        let large = match large {
            Some(large) if layout.left_out > 0 => {
                Some(large.lent(layout.large_length(), self.maps)?)
            }

            _ => None,
        };

        if !are_believed(&kept, &written)
            || large
                .as_ref()
                .is_some_and(|large| !are_believed(large, &written))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let laid = Laid {
            layout,
            found: Found {
                written,
                is_moving: said.is_moving,
                grid,
                is_only_looked_at: said.is_only_looked_at,
                follows_the_light: said.follows_the_light,
            },
            size,
        };

        Ok(laid.seen(large.as_ref(), &kept))
    }

    pub(super) fn asked_to_read(
        &self,
        talk: &UnixStream,
        order: Order,
        file: &File,
        with_colours: bool,
        until: Instant,
    ) -> io::Result<Option<Picture>> {
        let room = Room::new()?;

        hand_over(talk, &order.written(), &[file.as_fd(), room.file().as_fd()])?;

        let said = hears_said(talk, until)?;
        let Some((size, _)) = checked(said)? else {
            return Ok(None);
        };
        let written = told_to_be_written(talk, said, Keeps::colours(with_colours), until)?;
        let bytes = room.lent(length_of(size), self.maps)?;

        Ok(Some(Picture::written_in(Pixels { size, bytes }, written)))
    }
}

pub(super) fn told_to_be_written(
    talk: &UnixStream,
    said: Said,
    keeps: Keeps,
    until: Instant,
) -> io::Result<Written> {
    let told = followed_by(talk, said, MOST_BYTES_OF_COLOURS, until)?;

    match said.carries {
        Carries::EightBits => {
            let colours = read_back(&told)
                .filter(Colours::are_plausible)
                .filter(|_| keeps != Keeps::NothingOfItsOwn);

            Some(Written::InEightBits(colours))
        }

        Carries::TenBits => deep_in(&told)
            .filter(|_| keeps.has_depth() && !said.is_moving)
            .map(Written::InTenBits),

        Carries::HalfFloats => lit_in(&told)
            .filter(|_| keeps.has_depth() && count_of(said.size) <= MOST_IN_LIGHT)
            .map(Written::InHalfFloats),
    }
    .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

pub(super) fn are_believed(pixels: &[u8], written: &Written) -> bool {
    !matches!(written, Written::InHalfFloats(_)) || is_light_alone(pixels)
}

pub fn seen(path: &Path, wanted: Wanted, call: &Call) -> Result<Seen> {
    match OUTSIDE.get() {
        Some(outside) => outside.seen(path, wanted, call),
        None => seen_here(path, wanted),
    }
}

pub fn read_outside(path: &Path, side: u32, with_colours: bool) -> Result<Picture> {
    match OUTSIDE.get() {
        Some(outside) => outside.read(path, side, with_colours, &Call::default()),

        None => {
            let (file, length) = opened(path)?;

            let bytes = whole(file, path, length, MOST_BYTES)?;

            let (pixels, written) =
                decoded_into(&bytes, side, Keeps::colours(with_colours), owned)?;
            let pixels = Pixels {
                size: pixels.size,
                bytes: Bytes::from(pixels.bytes),
            };

            Ok(Picture::written_in(pixels, written))
        }
    }
}

pub(super) fn looked(
    talk: &mut File,
    order: Order,
    looking: Looking,
    mut picture: File,
    kept_room: File,
    large_room: Option<File>,
    maps: &dyn Maps,
) -> io::Result<()> {
    let room = |file: Option<File>, length: usize| match file {
        Some(file) if length > 0 => Held::in_room(file, length, maps),
        _ => Ok(Held::Own(vec![0; length])),
    };
    let made = laid_out(
        &mut picture,
        order.length,
        order.side,
        looking,
        |large, kept| Ok((room(large_room, large)?, room(Some(kept_room), kept)?)),
    );
    let mut told = Vec::new();

    let said = made.map_or_else(
        |_| Said::default(),
        |(Laid { found, size, .. }, large, kept)| {
            drop((large, kept));

            told = all_of(&found.written);

            Said {
                length: told.len() as u64,
                is_moving: found.is_moving,
                is_only_looked_at: found.is_only_looked_at,
                carries: Carries::of(&found.written),
                follows_the_light: found.follows_the_light,
                grid: found.grid.map(|grid| {
                    let (block, turn) = grid.parts();

                    (block, turn.orientation())
                }),
                ..Said::made(size)
            }
        },
    );

    talk.write_all(&said.written())?;
    talk.write_all(&told)
}

pub(super) fn read(
    talk: &mut File,
    order: Order,
    with_colours: bool,
    picture: File,
    room: File,
    maps: &dyn Maps,
) -> io::Result<()> {
    let decoded = whole(picture, Path::new(""), order.length, MOST_BYTES).and_then(|bytes| {
        decoded_into(&bytes, order.side, Keeps::colours(with_colours), |extent| {
            Held::in_room(room, extent.length(), maps)
        })
    });
    let mut told = Vec::new();

    let said = decoded.map_or_else(
        |_| Said::default(),
        |(pixels, written)| {
            told = all_of(&written);

            Said {
                length: told.len() as u64,
                ..Said::made(pixels.size)
            }
        },
    );

    talk.write_all(&said.written())?;
    talk.write_all(&told)
}

fn checked(said: Said) -> io::Result<Option<(Size, Option<Grid>)>> {
    const BLOCKS: std::ops::RangeInclusive<i32> = 1..=64;

    let lies = || io::Error::from(io::ErrorKind::InvalidData);

    if said.done != crate::outside::Done::Made {
        return Ok(None);
    }

    let side = |length: i32| usize::try_from(length).unwrap_or_default();
    let size = sized(side(said.size.width), side(said.size.height)).map_err(|_| lies())?;
    let grid = match said.grid {
        Some((block, orientation)) => {
            let is_fine = BLOCKS.contains(&block.width)
                && BLOCKS.contains(&block.height)
                && (1..=8).contains(&orientation);

            if !is_fine {
                return Err(lies());
            }

            Some(Grid::new(block, Turn::of(u32::from(orientation))))
        }

        None => None,
    };

    Ok(Some((size, grid)))
}

fn laid_out<Held: DerefMut<Target = [u8]>>(
    file: &mut File,
    length: u64,
    side: u32,
    looking: Looking,
    rooms: impl FnOnce(usize, usize) -> Result<(Held, Held)>,
) -> Result<(Laid, Held, Held)> {
    let Looking {
        apart,
        with_colours,
        headroom,
    } = looking;

    let sight = Sight {
        side,
        with_colours,
        headroom,
    };
    let path = Path::new("");
    let mut other = None;

    let (pixels, found) = looked_into(file, path, length, sight, |extent, is_moving| {
        let layout = Layout::of(extent, apart, is_moving);
        let (large, kept) = rooms(layout.large_length(), layout.kept_length())?;

        let (first, second) = if layout.left_out > 0 {
            (large, kept)
        } else {
            (kept, large)
        };

        other = Some((second, layout));
        Ok(first)
    })?;
    let (other, layout) = other.ok_or(Error::NoFrame)?;

    let (mut large, mut kept) = if layout.left_out > 0 {
        (pixels.bytes, other)
    } else {
        (other, pixels.bytes)
    };

    layout.halve_through(&mut large, &mut kept, found.written);

    let laid = Laid {
        layout,
        found,
        size: pixels.size,
    };

    Ok((laid, large, kept))
}

fn seen_here(path: &Path, wanted: Wanted) -> Result<Seen> {
    let (mut file, length) = opened(path)?;

    let (laid, large, kept) = laid_out(
        &mut file,
        length,
        wanted.side.clamp(1, LARGEST_SIDE),
        Looking {
            apart: wanted.apart,
            with_colours: wanted.with_colours,
            headroom: wanted.headroom,
        },
        |large, kept| Ok((vec![0; large], vec![0; kept])),
    )?;

    let (large, kept) = (Bytes::from(large), Bytes::from(kept));

    laid.seen(wanted.with_the_large.then_some(&large), &kept)
        .ok_or(Error::NoFrame)
}
