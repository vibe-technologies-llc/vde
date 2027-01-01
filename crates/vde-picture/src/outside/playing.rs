use std::{
    fs::File,
    io::{self, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::{Maps, Picture, Pixels, Size, Written};

use crate::{
    error::{Error, Result},
    levels::{Layout, halvings_of},
    moving::{Moving, moves},
    outside::{
        Call, Carries, Done, Hand, OUTSIDE, Order, Outside, Purpose, Said, Shape,
        colours::all_of,
        hand_over, hears_said,
        room::Room,
        showing::{are_believed, told_to_be_written},
    },
    read::{Extent, Keeps, Kind, MOST_BYTES, opened, sized, whole},
};

pub struct Playing(From);

enum From {
    Here {
        moving: Box<Moving>,
        standing: Option<Pixels>,
    },
    Apart(Box<Apart>),
}

pub(super) struct Apart {
    outside: &'static Outside,
    hand: Hand,
    call: Call,
    path: PathBuf,
    size: Size,
    written: Written,
}

#[derive(Default)]
pub(super) struct Played {
    moving: Option<Moving>,
    standing: Option<Pixels>,
}

impl Playing {
    pub fn open(path: &Path, with_colours: bool, call: &Call) -> Result<Option<Self>> {
        let keeps = Keeps::colours_and_depth(with_colours);
        let from = match OUTSIDE.get() {
            Some(outside) => outside
                .plays(path, with_colours, call)?
                .map(|apart| From::Apart(Box::new(apart))),

            None => Moving::open_keeping(path, keeps)?.map(|moving| From::Here {
                moving: Box::new(moving),
                standing: None,
            }),
        };

        Ok(from.map(Self))
    }

    pub fn advance(&mut self) -> Result<Option<Duration>> {
        match &mut self.0 {
            From::Here { moving, standing } => Ok(moving.next()?.map(|frame| {
                *standing = Some(frame.pixels);
                frame.lasts
            })),

            From::Apart(apart) => apart.advance(),
        }
    }

    pub fn frame(&mut self) -> Result<Vec<Picture>> {
        match &mut self.0 {
            From::Here { moving, standing } => standing
                .take()
                .map(|standing| halvings_of(standing, moving.written()))
                .ok_or(Error::NoFrame),

            From::Apart(apart) => apart.frame(),
        }
    }
}

impl Apart {
    pub(super) fn advance(&mut self) -> Result<Option<Duration>> {
        const SHORTEST: u64 = 20;
        const LONGEST: u64 = 3_600_000;

        let order = Order {
            shape: Shape::Advanced,
            side: 0,
            length: 0,
        };
        let until = Instant::now() + self.outside.patience;

        let said = hand_over(&self.hand.talk, &order.written(), &[])
            .and_then(|()| hears_said(&self.hand.talk, until))
            .map_err(|_| self.failed())?;

        match said.done {
            Done::Made => Ok(Some(Duration::from_millis(
                said.length.clamp(SHORTEST, LONGEST),
            ))),

            Done::Ended => Ok(None),
            _ => Err(self.failed()),
        }
    }

    pub(super) fn frame(&mut self) -> Result<Vec<Picture>> {
        let until = Instant::now() + self.outside.patience;

        self.asked_for_the_frame(until).map_err(|_| self.failed())
    }

    fn asked_for_the_frame(&self, until: Instant) -> io::Result<Vec<Picture>> {
        let lies = || io::Error::from(io::ErrorKind::InvalidData);
        let order = Order {
            shape: Shape::Frame,
            side: 0,
            length: 0,
        };
        let room = Room::new()?;

        hand_over(&self.hand.talk, &order.written(), &[room.file().as_fd()])?;

        let said = hears_said(&self.hand.talk, until)?;

        if said.done != Done::Made || said.size != self.size {
            return Err(lies());
        }

        let layout = Layout::of(Extent::of(self.size, &self.written), i32::MAX, true);
        let bytes = room.lent(layout.kept_length(), self.outside.maps)?;

        if !are_believed(&bytes, &self.written) {
            return Err(lies());
        }

        layout.kept_in(&bytes, self.written).ok_or_else(lies)
    }

    fn failed(&self) -> Error {
        let path = self.path.clone();

        if self.call.is_off() {
            Error::CalledOff { path }
        } else {
            Error::NotRead { path }
        }
    }
}

impl Outside {
    pub(super) fn plays(
        &'static self,
        path: &Path,
        with_colours: bool,
        call: &Call,
    ) -> Result<Option<Apart>> {
        let (file, length) = opened(path)?;
        let hand = self.begins(Purpose::Playing)?;
        let order = Order {
            shape: Shape::Played { with_colours },
            side: 0,
            length,
        };
        let not_read = || Error::NotRead {
            path: path.to_path_buf(),
        };

        if !call.holds(&hand.process) {
            return Err(Error::CalledOff {
                path: path.to_path_buf(),
            });
        }

        let playing = self
            .asked_to_play(&hand.talk, order, &file, with_colours)
            .map_err(|_| not_read())?;

        Ok(playing.map(|(size, written)| Apart {
            outside: self,
            hand,
            call: call.clone(),
            path: path.to_path_buf(),
            size,
            written,
        }))
    }

    pub(super) fn asked_to_play(
        &self,
        talk: &UnixStream,
        order: Order,
        file: &File,
        with_colours: bool,
    ) -> io::Result<Option<(Size, Written)>> {
        let lies = || io::Error::from(io::ErrorKind::InvalidData);

        hand_over(talk, &order.written(), &[file.as_fd()])?;

        let until = Instant::now() + self.patience;
        let said = hears_said(talk, until)?;

        match said.done {
            Done::Made => {
                let side = |length: i32| usize::try_from(length).unwrap_or_default();

                let size =
                    sized(side(said.size.width), side(said.size.height)).map_err(|_| lies())?;
                let keeps = Keeps::colours_and_depth(with_colours);
                let written = told_to_be_written(talk, said, keeps, until)?;

                Ok(Some((size, written)))
            }

            Done::Ended => Ok(None),
            _ => Err(lies()),
        }
    }
}

impl Played {
    pub(super) fn opens(
        &mut self,
        talk: &mut File,
        picture: File,
        length: u64,
        keeps: Keeps,
    ) -> io::Result<()> {
        let path = Path::new("");
        let opened = whole(picture, path, length, MOST_BYTES).and_then(|bytes| {
            Kind::of(&bytes).ok_or(Error::Unknown)?;

            moves(&bytes)
                .then(|| Moving::of(Arc::from(bytes), keeps))
                .transpose()
        });
        let mut told = Vec::new();

        let said = match opened {
            Ok(Some(moving)) => {
                let (size, written) = (moving.size(), moving.written());

                told = all_of(&written);
                self.moving = Some(moving);

                Said {
                    length: told.len() as u64,
                    is_moving: true,
                    carries: Carries::of(&written),
                    ..Said::made(size)
                }
            }

            Ok(None) => Said::of(Done::Ended),
            Err(_) => Said::default(),
        };

        talk.write_all(&said.written())?;
        talk.write_all(&told)
    }

    pub(super) fn advances(&mut self, talk: &mut File) -> io::Result<()> {
        let next = self.moving.as_mut().map(Moving::next);
        let said = match next {
            Some(Ok(Some(frame))) => {
                let lasts = u64::try_from(frame.lasts.as_millis()).unwrap_or(u64::MAX);

                self.standing = Some(frame.pixels);

                Said {
                    length: lasts,
                    ..Said::of(Done::Made)
                }
            }

            Some(Ok(None)) => Said::of(Done::Ended),
            _ => Said::default(),
        };

        talk.write_all(&said.written())
    }

    pub(super) fn shows(&mut self, talk: &mut File, room: File, maps: &dyn Maps) -> io::Result<()> {
        let said = match self.moving.as_ref().zip(self.standing.as_ref()) {
            Some((moving, standing)) => {
                let written = moving.written();
                let layout = Layout::of(Extent::of(standing.size, &written), i32::MAX, true);
                let mut kept = maps.filled(room, layout.kept_length())?;

                kept[..standing.bytes.len()].copy_from_slice(&standing.bytes);
                layout.halve_through(&mut [], &mut kept, written);

                Said::made(standing.size)
            }

            None => Said::default(),
        };

        talk.write_all(&said.written())
    }
}
