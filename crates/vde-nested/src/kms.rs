use std::{
    fs,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use rustix::fs::stat;
use vde_color::Conversion;
use vde_core::{DeviceNumber, DmaBuf, Point, Rect, Size};
use vde_input::ScreenWindow;
pub use vde_kms::{
    ColourRange, Connector, Glow, Headset, LeaseId, Lent, Level, Mode, Timeline, Timelines,
};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::Flags;

pub use crate::window::{Flip, Showing as Crtc};
use crate::{outer::Outer, window::Held};

pub(crate) const WINDOWS: &str = "windows";

pub const A_FLIP_COMES_WITHIN: Option<Duration> = None;
pub const LENDS_HEADSETS: bool = false;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Window(#[from] crate::error::Error),
    #[error(transparent)]
    Timelines(vde_kms::Error),
    #[error("the desktop takes no pictures in the format {format:#010x}")]
    Format { format: u32 },
    #[error("a window has nothing above the rest")]
    NoPlaneAbove,
    #[error("a window does not change colours")]
    NoPipeline,
    #[error("a window does not show the pointer")]
    NoPointer,
    #[error("a window lends no headset")]
    NothingToLend,
    #[error("a window shows nothing before the desktop is ready for it")]
    NeverAtOnce,
}

pub struct Card(Rc<Outer>);

pub struct Found {
    pub outputs: Vec<Output>,
    pub dark: Vec<Connector>,
    pub headsets: Vec<Headset>,
}

pub struct Picture(WlBuffer);

pub enum Pipeline {}

pub enum Written {}

#[derive(Clone, Copy)]
pub struct Laid<'a> {
    pub picture: &'a Picture,
    pub pipeline: Option<&'a Rc<Pipeline>>,
    pub ready: Option<BorrowedFd<'a>>,
    pub changed: &'a [Rect],
}

#[derive(Clone, Copy, Default)]
pub enum Pointing<'a> {
    #[default]
    AsBefore,
    Nowhere,
    At {
        laid: Laid<'a>,
        origin: Point,
        tip: Point,
    },
}

#[derive(Clone, Copy, Default)]
pub enum Raised<'a> {
    #[default]
    AsBefore,
    Nowhere,
    At {
        laid: Laid<'a>,
        area: Rect,
    },
}

#[derive(Clone, Copy, Default)]
pub struct Layers<'a> {
    pub whole: Option<Laid<'a>>,
    pub raised: Raised<'a>,
    pub pointing: Pointing<'a>,
}

pub struct Output {
    pub connector: Connector,
    pub modifiers: Vec<u64>,
    pub deep_modifiers: Vec<u64>,
    pub taken_as_they_are: Vec<(u32, u64)>,
    pub taken_above: Vec<(u32, u64)>,
    crtc: Crtc,
    window: usize,
    place: usize,
    is_lit: bool,
    outer: Rc<Outer>,
}

impl Written {
    pub const fn picture(&self) -> &Picture {
        match *self {}
    }

    pub const fn write(&mut self, _: &[u8]) -> Result<()> {
        match *self {}
    }
}

impl Error {
    pub const fn was_interrupted(&self) -> bool {
        false
    }

    pub const fn is_for_want_of_another_mode(&self) -> bool {
        false
    }

    pub const fn is_for_want_of_memory(&self) -> bool {
        false
    }

    pub const fn is_for_want_of_a_master(&self) -> bool {
        false
    }

    pub const fn is_for_want_of_the_screen(&self) -> bool {
        false
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Card {
    pub const fn given(_: &Path, outer: Rc<Outer>) -> Self {
        Self(outer)
    }

    pub fn number(&self) -> Result<DeviceNumber> {
        let told = self.0.told().graphics_card;

        Ok(told
            .map(DeviceNumber::of)
            .ok_or(crate::error::Error::NoGraphicsCard)?)
    }

    pub fn timelines(&self) -> Result<Option<Timelines>> {
        let number = self.0.told().graphics_card;
        let node = nodes_of_graphics_cards()
            .into_iter()
            .find(|path| stat(path).is_ok_and(|told| Some(told.st_rdev) == number));

        match node {
            Some(node) => vde_kms::Card::open(&node)
                .and_then(|card| card.timelines())
                .map_err(Error::Timelines),
            None => Ok(None),
        }
    }

    pub fn outputs(&self, chosen: &dyn Fn(&Connector) -> Option<usize>) -> Result<Found> {
        let told = self.0.told();
        let modifiers: Vec<u64> = told
            .layouts
            .iter()
            .filter(|(format, _)| *format == DmaBuf::XRGB8888)
            .map(|(_, modifier)| *modifier)
            .collect();
        let mut found = Found {
            outputs: Vec::new(),
            dark: Vec::new(),
            headsets: Vec::new(),
        };

        for (at, window) in told.open() {
            let connector = connector_of(at, window.size, told.refresh);

            match chosen(&connector) {
                None => found.dark.push(connector),

                Some(place) => found.outputs.push(Output {
                    connector,
                    modifiers: modifiers.clone(),
                    deep_modifiers: Vec::new(),
                    taken_as_they_are: told.layouts.clone(),
                    taken_above: Vec::new(),
                    crtc: self.0.next_showing(),
                    window: at,
                    place,
                    is_lit: false,
                    outer: Rc::clone(&self.0),
                }),
            }
        }

        Ok(found)
    }

    pub const fn file_to_look_through(&self) -> Result<OwnedFd> {
        Err(Error::NothingToLend)
    }

    pub const fn lend(&self, _: &[u32], _: &[&Output]) -> Result<Lent> {
        Err(Error::NothingToLend)
    }

    pub const fn leases_that_go_on(&self) -> Result<Vec<LeaseId>> {
        Ok(Vec::new())
    }

    pub const fn take_back(&self, _: LeaseId) -> Result<()> {
        Ok(())
    }

    pub const fn clear_for(&self, _: &[&Output]) -> Result<()> {
        Ok(())
    }

    pub fn flips(&self) -> Result<Vec<Flip>> {
        Ok(std::mem::take(&mut self.0.told().flips))
    }
}

impl Output {
    pub const fn crtc(&self) -> Crtc {
        self.crtc
    }

    pub const fn place(&self) -> usize {
        self.place
    }

    pub fn mode(&self) -> Mode {
        self.connector.modes[self.place]
    }

    pub fn size(&self) -> Size {
        let mode = self.mode();

        Size {
            width: mode.width.into(),
            height: mode.height.into(),
        }
    }

    pub fn picture(&self, buffer: &DmaBuf) -> Result<Picture> {
        self.picture_as(buffer, buffer.format)
    }

    pub fn picture_of_another(&self, buffer: &DmaBuf) -> Result<Picture> {
        self.picture_as(buffer, DmaBuf::opaque(buffer.format))
    }

    fn picture_as(&self, buffer: &DmaBuf, format: u32) -> Result<Picture> {
        if !self.taken_as_they_are.contains(&(format, buffer.modifier)) {
            return Err(Error::Format { format });
        }

        let queue = &self.outer.queue;
        let made = self.outer.globals.pictures.create_params(queue, ());

        for (at, plane) in (0..).zip(&buffer.planes) {
            made.add(
                buffer.memory.as_fd(),
                at,
                plane.offset,
                plane.stride,
                (buffer.modifier >> 32) as u32,
                buffer.modifier as u32,
            );
        }

        let picture = made.create_immed(
            buffer.size.width,
            buffer.size.height,
            format,
            Flags::empty(),
            queue,
            (),
        );

        made.destroy();
        Ok(Picture(picture))
    }

    pub const fn picture_to_raise(&self, _: &DmaBuf) -> Result<Picture> {
        Err(Error::NoPlaneAbove)
    }

    pub const fn would_raise(&self, _: Laid<'_>, _: Rect) -> bool {
        false
    }

    pub const fn would_fill(&self, _: Laid<'_>) -> bool {
        false
    }

    pub const fn changes_colours(&self, _: Level) -> bool {
        false
    }

    pub const fn pipeline(&self, _: Level, _: &Conversion, _: f64) -> Result<Pipeline> {
        Err(Error::NoPipeline)
    }

    pub const fn recolours_the_pointer(&self) -> bool {
        false
    }

    pub const fn largest_pointer(&self) -> Option<Size> {
        None
    }

    pub const fn pointer_takes_a_tip(&self) -> bool {
        false
    }

    pub const fn picture_written_for_a_pointer(&self, _: Size) -> Result<Written> {
        Err(Error::NoPointer)
    }

    pub fn modifiers_of_a_pointer(&self) -> Vec<u64> {
        self.modifiers.clone()
    }

    pub fn picture_of_a_pointer(&self, buffer: &DmaBuf) -> Result<Picture> {
        self.picture(buffer)
    }

    pub const fn can_glow(&self) -> bool {
        false
    }

    pub const fn glows(&mut self, _: Option<&Glow>) -> Result<()> {
        self.is_lit = false;
        Ok(())
    }

    pub const fn takes_ten_bits(&self) -> bool {
        false
    }

    pub const fn dithers_for_the_cable(&self) -> bool {
        false
    }

    pub const fn deepens(&mut self, _: bool) {}

    pub const fn has_range(&self) -> bool {
        false
    }

    pub const fn ranges(&mut self, _: Option<ColourRange>) {}

    pub const fn table_length(&self) -> Option<usize> {
        None
    }

    pub const fn tints(&mut self, _: Option<&[[u16; 3]]>) -> Result<()> {
        Ok(())
    }

    pub const fn has_new_table(&self) -> bool {
        false
    }

    pub const fn forgets_the_table(&mut self) {}

    pub const fn leaves_no_colours(&mut self) -> Result<()> {
        Ok(())
    }

    pub fn is_the_same_as(&self, other: &Self) -> bool {
        self.window == other.window
            && self.connector == other.connector
            && self.place == other.place
    }

    pub const fn is_lit(&self) -> bool {
        self.is_lit
    }

    pub const fn varies(&mut self, _: bool) {}

    pub const fn was_taken_away(&mut self) {
        self.is_lit = false;
    }

    pub fn show(&mut self, Layers { whole, raised, .. }: Layers<'_>) -> Result<()> {
        if matches!(raised, Raised::At { .. }) {
            return Err(Error::NoPlaneAbove);
        }

        if let Some(Laid { picture, ready, .. }) = whole {
            let ready = ready
                .map(|ready| ready.try_clone_to_owned())
                .transpose()
                .map_err(|source| crate::error::Error::Waiting { source })?;

            self.outer.show(
                self.window,
                Held {
                    buffer: picture.0.clone(),
                    ready,
                    crtc: self.crtc,
                },
            )?;
        }

        self.is_lit = true;
        Ok(())
    }

    pub const fn can_show_at_once(&self) -> bool {
        false
    }

    pub const fn has_only_the_picture_to_change(&self, _: Laid<'_>) -> bool {
        self.is_lit
    }

    pub const fn is_written_otherwise(&self, _: &Picture) -> bool {
        false
    }

    pub const fn show_at_once(&self, _: Laid<'_>) -> Result<()> {
        Err(Error::NeverAtOnce)
    }

    pub fn darken(&mut self) -> Result<()> {
        if self.is_lit {
            self.outer.darken(self.window)?;
            self.is_lit = false;
        }

        Ok(())
    }
}

pub fn cards() -> Result<Vec<PathBuf>> {
    Ok(vec![PathBuf::from(WINDOWS)])
}

fn connector_of(at: usize, size: Size, refresh: Option<Duration>) -> Connector {
    const USUAL: Duration = Duration::from_nanos(16_666_667);

    let period = refresh.unwrap_or(USUAL);
    let side = |side: i32| u16::try_from(side).unwrap_or(u16::MAX);

    Connector {
        name: ScreenWindow(at).name(),
        is_connected: true,
        modes: vec![Mode {
            width: side(size.width),
            height: side(size.height),
            is_interlaced: false,
            hertz: period.as_secs_f64().recip().round() as u32,
            period,
            blank: Duration::ZERO,
        }],
        edid: None,
        millimetres: Size::default(),
        has_variable_refresh: false,
    }
}

fn nodes_of_graphics_cards() -> Vec<PathBuf> {
    const FOLDER: &str = "/dev/dri";

    fs::read_dir(FOLDER)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::A_FLIP_COMES_WITHIN;

    #[test]
    fn only_a_real_card_has_to_say_in_time_what_it_has_shown() {
        assert_eq!(A_FLIP_COMES_WITHIN, None);
        assert!(vde_kms::A_FLIP_COMES_WITHIN.is_some());
    }
}
