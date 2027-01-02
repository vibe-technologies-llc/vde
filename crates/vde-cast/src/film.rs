use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
    io::Errno,
};
use vde_core::{DeviceNumber, DmaBuf, Point, Rect, Size};
use vde_render::Lender;
use vde_stream::{Colours, Memory, News, Offer, Picture, Pixel, Plane, Source};
use vde_wayland::{Cast, CastNews, Depth, FilmFrame, Pace, ScreenRegion, Sheet, ToCast};

use crate::{
    error::{Error, Result},
    looks::{self, lent_in},
    negotiation::Negotiation,
    sheets::{Parts, Sheets},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filmed {
    Whole(ToCast),
    Region(ScreenRegion),
}

pub struct Film {
    is_of_a_window: bool,
    cast: Cast,
    _frame: Option<FilmFrame>,
    source: Source,
    lender: Option<Lender>,
    parts_films: bool,
    negotiation: Negotiation,
    sheets: Sheets,
    under_way: Option<usize>,
    taken: Option<(usize, Instant)>,
    pace: Pace,
    shown_at: Option<Instant>,
    is_wanted_again: bool,
}

impl Filmed {
    fn cast(&self, has_the_pointer: bool) -> Result<Cast> {
        match self {
            Self::Whole(what) => Cast::of(what, has_the_pointer)?,
            Self::Region(region) => Cast::of_a_region(region, has_the_pointer)?,
        }
        .ok_or(Error::NotThere)
    }

    fn framed(&self) -> Option<FilmFrame> {
        let Self::Region(ScreenRegion { screen, of, part }) = self else {
            return None;
        };
        let whole = Rect {
            origin: Point::default(),
            size: *of,
        };

        (*part != whole).then(|| {
            FilmFrame::around(screen, *part)
                .inspect_err(|error| {
                    eprintln!("vde-cast: no frame shows what is shared: {error}");
                })
                .ok()
        })?
    }
}

impl Film {
    pub fn of(what: &Filmed, has_the_pointer: bool, program: &str) -> Result<Self> {
        let is_of_a_window = matches!(what, Filmed::Whole(ToCast::Window(_)));
        let mut cast = what.cast(has_the_pointer)?;

        cast.is_for_an_app(program);
        cast.hears_of_the_light()?;

        let lender = Lender::open(cast.device().map(DeviceNumber::of))
            .inspect_err(|error| eprintln!("vde-cast: pictures are not shared by a GPU: {error}"))
            .ok();

        let offer =
            offer_of(&cast, lender.as_ref(), true, is_of_a_window, None).ok_or(Error::NotThere)?;
        let mut source = Source::offered("vde-screen", offer.clone())?;

        if let Some(light) = cast.light() {
            source.tells_of_the_light(looks::nits_of(&light))?;
        }

        Ok(Self {
            is_of_a_window,
            source,
            cast,
            _frame: what.framed(),
            lender,
            parts_films: true,
            negotiation: Negotiation::of(offer),
            sheets: Sheets::none(),
            under_way: None,
            taken: None,
            pace: Pace::default(),
            shown_at: None,
            is_wanted_again: false,
        })
    }

    pub fn runs(mut self) -> Result<()> {
        loop {
            let mut may_have_changed = false;

            for news in self.cast.look()? {
                match news {
                    CastNews::Sized(_) => may_have_changed = true,

                    CastNews::Lit(_) => {
                        self.follows_the_light()?;
                        may_have_changed = true;
                    }

                    CastNews::Taken { shown } => {
                        self.source.changed(self.cast.changed());
                        self.pace.saw_one(shown);

                        if let Some(at) = self.under_way.take() {
                            self.was_taken(at, shown)?;
                        }
                    }

                    CastNews::Failed => self.under_way = None,
                    CastNews::Over => return Ok(()),
                }
            }

            if may_have_changed {
                self.may_have_changed()?;
            }

            loop {
                let news = self.source.look()?;

                if news.is_empty() {
                    break;
                }

                for news in news {
                    self.hear(news)?;
                }
            }

            if let Some(parted) = self.sheets.look()? {
                self.taken = Some(parted);
            }

            self.show_what_was_taken()?;
            self.take_the_next()?;

            if !self.waits()? {
                return Ok(());
            }
        }
    }

    fn hear(&mut self, news: News) -> Result<()> {
        match news {
            News::Named { node, serial } => {
                let Size { width, height } = self.negotiation.offered().size;
                let serial = serial.unwrap_or_default();
                let mut out = io::stdout().lock();

                writeln!(out, "{node} {serial} {width} {height}")
                    .and_then(|()| out.flush())
                    .map_err(|source| Error::NotTold { source })?;
            }

            News::Choose {
                pixel,
                modifiers,
                size,
            } => {
                let lent = self
                    .lender
                    .as_ref()
                    .map(|lender| modifier_of(lender, size, pixel, &modifiers));

                match lent {
                    Some(Ok(modifier)) => self.source.settles_on(modifier)?,
                    _ => self.does_without_the_gpu_for(pixel)?,
                }
            }

            News::Needs { count, of } => {
                self.negotiation.forgets_the_renewal();
                self.forget_the_sheets();
                self.pace = Pace::of(of.at_most_a_second);
                self.writes(of.colours)?;

                match self.memory_for(count, &of) {
                    Ok(memory) => self.source.give(&memory)?,

                    Err(error) => {
                        eprintln!("vde-cast: pictures are not shared by the GPU: {error}");
                        self.does_without_the_gpu_for(of.pixel)?;
                    }
                }

                self.may_have_changed()?;
            }

            News::Runs(true) => {
                self.under_way = None;
                self.taken = None;
                self.sheets.forget_what_is_under_way();
                self.cast.begin_anew();
            }

            News::Runs(false) => {}
            News::Joined => self.is_wanted_again = true,

            News::Refused => {
                if !self.negotiation.is_renewing() {
                    self.may_have_changed()?;
                }
            }

            News::Dropped => {
                self.negotiation.forgets_the_renewal();
                self.may_have_changed()?;
            }
        }

        Ok(())
    }

    fn forget_the_sheets(&mut self) {
        self.sheets = Sheets::none();
        self.under_way = None;
        self.taken = None;
    }

    fn was_taken(&mut self, at: usize, shown: Instant) -> Result<()> {
        match self.sheets.was_taken(at, shown) {
            Ok(taken) => self.taken = taken,

            Err(error) => {
                eprintln!("vde-cast: pictures are not made into films: {error}");
                self.forget_the_sheets();
                self.does_without_films()?;
            }
        }

        Ok(())
    }

    fn does_without_the_gpu_for(&mut self, pixel: Pixel) -> Result<()> {
        if pixel.is_in_yuv() {
            self.does_without_films()
        } else {
            self.lender = None;
            self.offers(looks::without_the_gpu(self.negotiation.offered()))
        }
    }

    fn does_without_films(&mut self) -> Result<()> {
        self.parts_films = false;
        self.offers(looks::without_films(self.negotiation.offered()))
    }

    fn offers(&mut self, offer: Offer) -> Result<()> {
        let agreed = self.agreed_on();

        self.negotiation.offers_anew(agreed, offer.clone());
        self.source.offer(offer)?;
        Ok(())
    }

    fn may_have_changed(&mut self) -> Result<()> {
        if self.cast.awaits_the_light() {
            return Ok(());
        }

        self.follows_the_card()?;

        let agreed = self.agreed_on();
        let held = self.negotiation.held(agreed);
        let offer = offer_of(
            &self.cast,
            self.lender.as_ref(),
            self.parts_films,
            self.is_of_a_window,
            held,
        );
        let Some(offer) = offer else {
            return Ok(());
        };
        let is_of_another_size = offer.size != self.negotiation.offered().size;

        if self.negotiation.takes(agreed, offer) {
            if is_of_another_size {
                self.forget_the_sheets();
            }

            self.source.offer(self.negotiation.offered().clone())?;
        }

        Ok(())
    }

    fn follows_the_card(&mut self) -> Result<()> {
        let Some(lender) = &self.lender else {
            return Ok(());
        };

        match self.sheets.is_laid_anew_for(&self.cast, lender) {
            Ok(true) => self.under_way = None,
            Ok(false) => {}

            Err(error) => {
                eprintln!("vde-cast: pictures are not made into films: {error}");
                self.forget_the_sheets();
                self.does_without_films()?;
            }
        }

        Ok(())
    }

    fn agreed_on(&self) -> Option<(Pixel, Colours)> {
        self.source
            .agreed()
            .map(|picture| (picture.pixel, picture.colours))
    }

    fn follows_the_light(&mut self) -> Result<()> {
        if let Some(light) = self.cast.light() {
            self.source.tells_of_the_light(looks::nits_of(&light))?;
        }

        if let Some((_, colours)) = self.negotiation.held(self.agreed_on()) {
            self.writes(colours)?;
        }

        Ok(())
    }

    fn writes(&mut self, colours: Colours) -> Result<()> {
        if let Some(light) = self.cast.light() {
            self.cast.writes(looks::writing(colours, &light))?;
        }

        Ok(())
    }

    fn memory_for(&mut self, count: usize, of: &Picture) -> Result<Vec<Memory>> {
        if of.pixel.is_in_yuv() {
            let lender = self.lender.as_ref().ok_or(Error::NotThere)?;
            let offered = self.negotiation.offered().size;
            let whole = if of.pixel.fits(offered) == of.size {
                offered
            } else {
                of.size
            };

            let (parts, memory) = Parts::of(&self.cast, lender, whole, count, of)?;

            self.sheets = Sheets::InParts(Box::new(parts));
            return Ok(memory);
        }

        let (sheets, memory) = (0..count)
            .map(|_| self.sheet_for(of))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .unzip();

        self.sheets = Sheets::Straight(sheets);
        Ok(memory)
    }

    fn sheet_for(&self, of: &Picture) -> Result<(Sheet, Memory)> {
        if let (Some(modifier), Some(lender)) = (of.modifier, &self.lender) {
            let lent = labelled(
                lender.lend_in(of.size, lent_depth(of.pixel), &[modifier])?,
                of.pixel,
            );
            let plane = lent.planes.first().copied().unwrap_or_default();
            let sheet = self.cast.sheet_of_the_gpu(&lent).ok_or(Error::NotThere)?;

            let memory = Memory {
                fd: lent.memory,
                planes: vec![Plane {
                    offset: plane.offset,
                    stride: plane.stride,
                    length: plane.stride.saturating_mul(of.size.height.unsigned_abs()),
                }],
            };

            return Ok((sheet, memory));
        }

        let (memory, stride) = in_memory(of.size, of.pixel)?;

        let sheet = self.cast.sheet(
            memory.fd.as_fd(),
            of.size,
            stride,
            looks::depth_of(of.pixel),
        );

        Ok((sheet, memory))
    }

    fn show_what_was_taken(&mut self) -> Result<()> {
        const PATIENCE: Duration = Duration::from_millis(250);

        if !self.source.runs() {
            return Ok(());
        }

        let was_long_ago = self.shown_at.is_none_or(|at| at.elapsed() > PATIENCE);

        if !was_long_ago && !self.source.can_show()? {
            return Ok(());
        }

        if let Some((at, shown)) = self.taken.take() {
            self.source.show(at, shown)?;
        } else if self.is_wanted_again {
            self.source.show_again()?;
        } else {
            return Ok(());
        }

        self.is_wanted_again = false;
        self.shown_at = Some(Instant::now());
        Ok(())
    }

    fn take_the_next(&mut self) -> Result<()> {
        let is_early = !self.pace.asks_in(Instant::now()).is_zero();

        let is_busy =
            self.cast.is_taking() || self.taken.is_some() || self.sheets.waits_on().is_some();

        if !self.source.runs() || is_busy || is_early {
            return Ok(());
        }

        if let Some(at) = self.source.free_one()?
            && let Some(sheet) = self.sheets.to_take(at)
        {
            self.cast.take(sheet)?;
            self.under_way = Some(at);
        }

        Ok(())
    }

    fn waits(&self) -> Result<bool> {
        const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(3);

        let is_held_back = self.taken.is_some() || self.is_wanted_again;
        let is_taking = self.cast.is_taking() || self.sheets.waits_on().is_some();

        let is_idle = !self.source.runs() || !self.sheets.are_there() || is_taking && !is_held_back;

        let until = (!is_idle).then(|| {
            if is_held_back {
                LOOKS_AGAIN_AFTER
            } else {
                self.pace.asks_in(Instant::now()).max(LOOKS_AGAIN_AFTER)
            }
        });
        let until = until.map(|until| Timespec {
            tv_sec: until.as_secs().cast_signed(),
            tv_nsec: until.subsec_nanos().into(),
        });
        let stdin = io::stdin();
        let fds: Vec<BorrowedFd<'_>> = [stdin.as_fd(), self.cast.waits_on()]
            .into_iter()
            .chain(self.source.waits_on())
            .chain(self.sheets.waits_on())
            .collect();
        let mut polled: Vec<PollFd<'_>> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();

        match poll(&mut polled, until.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}

            Err(errno) => {
                return Err(Error::Waiting {
                    source: errno.into(),
                });
            }
        }

        Ok(polled[0].revents().is_empty())
    }
}

fn offer_of(
    cast: &Cast,
    lender: Option<&Lender>,
    parts_films: bool,
    is_of_a_window: bool,
    held: Option<(Pixel, Colours)>,
) -> Option<Offer> {
    const AT_MOST_A_SECOND: u32 = 240;

    let size = cast.size()?;
    let straight = |depth: Depth| {
        let mut modifiers = lender
            .and_then(|lender| lender.modifiers_of_one_plane_in(size, lent_in(depth)).ok())
            .unwrap_or_default();

        modifiers.retain(|modifier| cast.modifiers(depth).contains(modifier));
        modifiers
    };
    let in_parts = |depth: Depth, format: u32| {
        lender
            .filter(|_| parts_films)
            .filter(|lender| {
                lender.parts_what_is_written(size, lent_in(depth), cast.modifiers(depth))
            })
            .and_then(|lender| lender.modifiers_in_yuv(size.even(), format).ok())
            .unwrap_or_default()
    };

    let written_by = |pixel: Pixel| {
        let depth = looks::depth_of(pixel);

        match looks::film_of(pixel) {
            Some(format) => (in_parts(depth, format), false),
            None => (straight(depth), cast.is_written_in_memory(depth)),
        }
    };

    Some(Offer {
        size,
        looks: looks::offered(
            &looks::wanted(cast.light().as_ref(), is_of_a_window, held),
            written_by,
        ),
        at_most_a_second: AT_MOST_A_SECOND,
    })
}

fn modifier_of(lender: &Lender, size: Size, pixel: Pixel, modifiers: &[u64]) -> Result<u64> {
    let lent = match looks::film_of(pixel) {
        Some(format) => lender
            .lend_in_yuv(size, format, modifiers)?
            .exported()
            .map_err(vde_render::Error::from)?,

        None => lender.lend_in(size, lent_depth(pixel), modifiers)?,
    };

    Ok(lent.modifier)
}

fn lent_depth(pixel: Pixel) -> vde_render::Depth {
    lent_in(looks::depth_of(pixel))
}

fn labelled(lent: DmaBuf, pixel: Pixel) -> DmaBuf {
    match looks::depth_of(pixel) {
        Depth::EightSeeThrough => DmaBuf {
            format: DmaBuf::ARGB8888,
            ..lent
        },

        Depth::Eight | Depth::Ten | Depth::Half => lent,
    }
}

fn in_memory(size: Size, pixel: Pixel) -> Result<(Memory, i32)> {
    let bytes = pixel.bytes().ok_or(Error::NotThere)?;
    let stride = size.width.saturating_mul(bytes.into());
    let length = stride.saturating_mul(size.height).unsigned_abs();

    let memory = Memory {
        fd: shared(length.into())?,
        planes: vec![Plane {
            offset: 0,
            stride: stride.unsigned_abs(),
            length,
        }],
    };

    Ok((memory, stride))
}

fn shared(length: u64) -> Result<OwnedFd> {
    let memory = memfd_create("picture", MemfdFlags::CLOEXEC)
        .map(File::from)
        .map_err(|errno| Error::NoMemory {
            source: errno.into(),
        })?;

    memory
        .set_len(length)
        .map_err(|source| Error::NoMemory { source })?;
    Ok(memory.into())
}

#[cfg(test)]
mod tests;
