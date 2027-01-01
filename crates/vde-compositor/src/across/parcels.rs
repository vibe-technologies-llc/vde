use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    ops::Range,
    os::fd::OwnedFd,
    rc::Rc,
    sync::{Arc, Weak},
};

use vde_core::{DmaBuf, Size};
use vde_render::{Content, Original, Parcel, Reader, Renderer};

use crate::{
    error::Result,
    shell::{Drawn, Rows, SurfaceId},
};

const MOST_OF_A_SURFACE: usize = 5;

pub trait Ships {
    type Original;
    type Parcel;

    fn original(&self, memory: &DmaBuf) -> Result<Self::Original>;

    fn parcel(&self, kind: Kind, reader: Reader) -> Result<Self::Parcel>;

    fn fits(parcel: &Self::Parcel, kind: Kind, reader: Reader) -> bool;

    fn is_done(parcel: &Self::Parcel) -> bool;

    fn takes(
        parcel: &Self::Parcel,
        original: &Self::Original,
        rows: Range<u32>,
    ) -> Result<Option<OwnedFd>>;

    fn lent(parcel: &Self::Parcel, kind: Kind) -> Result<Option<DmaBuf>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub size: Size,
    pub format: u32,
}

pub struct Copied<Of> {
    pub number: u64,
    pub kind: Kind,
    pub memory: Option<DmaBuf>,
    pub parcel: Rc<Of>,
}

pub struct Sent<Of> {
    pub copy: Rc<Copied<Of>>,
    pub done: Option<OwnedFd>,
}

#[derive(Clone, Copy)]
pub enum Turn<'a> {
    InOrder(&'a Rows),
    ByItself,
}

struct Slot<Of> {
    copy: Rc<Copied<Of>>,
    holds: Option<u64>,
}

struct OfASurface<Of> {
    kind: Kind,
    content: Option<Content>,
    slots: Vec<Slot<Of>>,
}

pub struct Parcels<Of: Ships> {
    reader: Reader,
    originals: HashMap<u64, (Weak<Drawn>, Of::Original)>,
    surfaces: HashMap<SurfaceId, OfASurface<Of::Parcel>>,
    last_number: u64,
}

impl Ships for Renderer {
    type Original = Rc<Original>;
    type Parcel = Parcel;

    fn original(&self, memory: &DmaBuf) -> Result<Self::Original> {
        Ok(Self::original(self, memory)?)
    }

    fn parcel(&self, Kind { size, format }: Kind, reader: Reader) -> Result<Parcel> {
        Ok(Self::parcel(self, size, format, reader)?)
    }

    fn fits(parcel: &Parcel, Kind { size, format }: Kind, reader: Reader) -> bool {
        parcel.reader() == reader && parcel.fits(size, format)
    }

    fn is_done(parcel: &Parcel) -> bool {
        parcel.is_done()
    }

    fn takes(
        parcel: &Parcel,
        original: &Self::Original,
        rows: Range<u32>,
    ) -> Result<Option<OwnedFd>> {
        Ok(parcel
            .takes(original, rows)
            .map_err(vde_render::Error::from)?)
    }

    fn lent(parcel: &Parcel, Kind { size, format }: Kind) -> Result<Option<DmaBuf>> {
        match parcel.reader() {
            Reader::TheProcessor => Ok(None),

            Reader::AnotherGpu => Ok(Some(
                parcel.lent(size, format).map_err(vde_render::Error::from)?,
            )),
        }
    }
}

impl Kind {
    pub const fn of(drawn: &Drawn) -> Self {
        Self {
            size: drawn.memory.size,
            format: drawn.memory.format,
        }
    }
}

impl<Of> Slot<Of> {
    fn is_free(&self) -> bool {
        Rc::strong_count(&self.copy) == 1
    }
}

impl<Of: Ships> Default for Parcels<Of> {
    fn default() -> Self {
        Self {
            reader: Reader::AnotherGpu,
            originals: HashMap::new(),
            surfaces: HashMap::new(),
            last_number: 0,
        }
    }
}

impl<Of: Ships> Parcels<Of> {
    pub fn carry(
        &mut self,
        ships: &Of,
        surface: SurfaceId,
        drawn: &Arc<Drawn>,
        turn: Turn<'_>,
    ) -> Result<Option<Sent<Of::Parcel>>> {
        self.forgets_what_is_gone();

        if let Entry::Vacant(free) = self.originals.entry(drawn.number) {
            free.insert((Arc::downgrade(drawn), ships.original(&drawn.memory)?));
        }

        let kind = Kind::of(drawn);

        let version = self.next_number();
        let known = self.surfaces.entry(surface).or_insert_with(|| OfASurface {
            kind,
            content: None,
            slots: Vec::new(),
        });

        if known.kind != kind {
            known.kind = kind;
            known.content = None;
        }

        if let Turn::InOrder(rows) = turn {
            known.content = Some(match &known.content {
                Some(before) => before.followed_by(version, rows.spoiled()),
                None => Content {
                    source: version,
                    version,
                    spoiled: Vec::new(),
                },
            });
        }

        known.slots.retain(|slot| {
            !slot.is_free()
                || !Of::is_done(&slot.copy.parcel)
                || Of::fits(&slot.copy.parcel, kind, self.reader)
        });

        let free = known
            .slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| {
                slot.is_free()
                    && Of::is_done(&slot.copy.parcel)
                    && Of::fits(&slot.copy.parcel, kind, self.reader)
            })
            .max_by_key(|(_, slot)| slot.holds)
            .map(|(at, _)| at);

        let at = match free {
            Some(at) => at,
            None if known.slots.len() >= MOST_OF_A_SURFACE => return Ok(None),

            None => {
                self.last_number += 1;

                let (copy, reader) = made(ships, self.last_number, kind, self.reader)?;

                self.reader = reader;
                known.slots.push(Slot {
                    copy: Rc::new(copy),
                    holds: None,
                });
                known.slots.len() - 1
            }
        };
        let (slot, content) = (&mut known.slots[at], known.content.as_ref());

        if slot.copy.kind != kind {
            self.last_number += 1;
            slot.copy = Rc::new(copied::<Of>(
                self.last_number,
                kind,
                Rc::clone(&slot.copy.parcel),
            )?);
            slot.holds = None;
        }

        let rows = slot
            .holds
            .take()
            .filter(|_| matches!(turn, Turn::InOrder(_)))
            .and_then(|held| content?.spoiled_since(held))
            .map_or(0..u32::MAX, |spoiled| spoiled.rows);
        let (_, original) = &self.originals[&drawn.number];

        let done = Of::takes(&slot.copy.parcel, original, rows)?;

        slot.holds = matches!(turn, Turn::InOrder(_)).then_some(version);

        Ok(Some(Sent {
            copy: Rc::clone(&slot.copy),
            done,
        }))
    }

    pub const fn goes_by_hand(&mut self) -> bool {
        let was_lent = matches!(self.reader, Reader::AnotherGpu);

        self.reader = Reader::TheProcessor;
        was_lent
    }

    pub fn forget(&mut self, surface: SurfaceId) {
        self.surfaces.remove(&surface);
    }

    pub fn keeps_only(&mut self, wanted: &HashSet<SurfaceId>) {
        self.surfaces.retain(|surface, _| wanted.contains(surface));
        self.forgets_what_is_gone();

        if self.surfaces.is_empty() {
            self.originals.clear();
        }
    }

    pub fn discard(&mut self, drawn: u64) {
        self.originals.remove(&drawn);
    }

    fn forgets_what_is_gone(&mut self) {
        self.originals
            .retain(|_, (drawn, _)| drawn.strong_count() > 0);
    }

    const fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }
}

fn made<Of: Ships>(
    ships: &Of,
    number: u64,
    kind: Kind,
    reader: Reader,
) -> Result<(Copied<Of::Parcel>, Reader)> {
    let made_for = |reader| copied::<Of>(number, kind, Rc::new(ships.parcel(kind, reader)?));

    match made_for(reader) {
        Ok(copy) => Ok((copy, reader)),

        Err(error) if matches!(reader, Reader::TheProcessor) || error.is_of_a_lost_device() => {
            Err(error)
        }

        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "what is drawn cannot be lent to another graphics card and goes through the \
                 processor"
            );
            Ok((made_for(Reader::TheProcessor)?, Reader::TheProcessor))
        }
    }
}

fn copied<Of: Ships>(
    number: u64,
    kind: Kind,
    parcel: Rc<Of::Parcel>,
) -> Result<Copied<Of::Parcel>> {
    Ok(Copied {
        number,
        kind,
        memory: Of::lent(&parcel, kind)?,
        parcel,
    })
}
