use std::{rc::Rc, slice};

use ash::vk;
use vde_core::{DmaBuf, Rect, Size};

use crate::{
    device::{Device, Opened, extent_of},
    error::{Error, Op, Result},
    filming::{
        Sheet, Taken,
        parter::Planes,
        size_of_extent, within,
        written::{Offered, Plan},
    },
    memory::{For, Mapped},
};

pub struct Fetcher {
    taken: Taken,
    plan: Plan,
    read: Mapped,
    finished: vk::Fence,
    opened: Rc<Opened>,
}

impl Fetcher {
    pub fn new(
        device: &Device,
        of: Size,
        part: Rect,
        at_most_a_second: u32,
        largest: Size,
    ) -> Result<Self> {
        const MACROBLOCK: u32 = 16;

        let opened = &device.opened;
        let part = within(of, part);

        if !opened.writes_planes {
            return Err(Error::PartsNothing);
        }

        let offered = Offered {
            smallest: vk::Extent2D {
                width: MACROBLOCK,
                height: MACROBLOCK,
            },
            largest: extent_of(largest)?,
            ..Offered::default()
        };
        let plan = Plan::of(extent_of(part.size)?, at_most_a_second, &offered).ok_or(
            Error::NotFilmed {
                width: part.size.width,
                height: part.size.height,
            },
        )?;

        let pixels = plan.coded.width as usize * plan.coded.height as usize;
        let taken = Taken::new(opened, of, part, &plan)?;
        let read = Mapped::of(opened, pixels + pixels / 2, For::ReadingBack)?;
        let finished = unsafe {
            opened
                .raw
                .create_fence(&vk::FenceCreateInfo::default(), None)
        }
        .map_err(Op::BeginningAFilm.failed())?;

        Ok(Self {
            taken,
            plan,
            read,
            finished,
            opened: Rc::clone(opened),
        })
    }

    pub fn looks_at(&mut self, of: Size, part: Rect) -> Result<()> {
        self.taken.looks_at(of, part, self.plan.size)
    }

    pub fn size(&self) -> Size {
        size_of_extent(self.plan.size)
    }

    pub fn sheet(&self, picture: &DmaBuf) -> Result<Sheet> {
        self.taken.sheet(picture)
    }

    pub fn fetch(&mut self, sheet: &Sheet) -> Result<(&[u8], &[u8])> {
        self.taken.parts(sheet, self.read_into())?;
        self.waits()
    }

    pub fn fetch_pixels(&mut self, pixels: &[u8]) -> Result<(&[u8], &[u8])> {
        self.taken.parts_pixels(pixels, self.read_into())?;
        self.waits()
    }

    const fn read_into(&self) -> Planes {
        Planes::Read {
            into: self.read.raw,
            finished: self.finished,
        }
    }

    fn waits(&mut self) -> Result<(&[u8], &[u8])> {
        const PATIENCE: u64 = 5_000_000_000;

        let finished = slice::from_ref(&self.finished);

        unsafe {
            self.opened
                .raw
                .wait_for_fences(finished, true, PATIENCE)
                .map_err(Op::WaitingForTheGpu.failed())?;
            self.opened
                .raw
                .reset_fences(finished)
                .map_err(Op::Filming.failed())?;
        }

        let pixels = self.plan.coded.width as usize * self.plan.coded.height as usize;

        Ok(self.read.bytes().split_at(pixels))
    }
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        unsafe {
            let _ = self.opened.raw.device_wait_idle();

            self.opened.raw.destroy_fence(self.finished, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::Fetcher;
    use crate::{Device, Instance, Priority};

    const LARGEST: Size = Size {
        width: 4096,
        height: 2304,
    };

    fn device() -> Option<Device> {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();

        adapters
            .iter()
            .filter(|adapter| adapter.can_draw_the_desktop())
            .find_map(|adapter| instance.device(adapter, Priority::Ordinary).ok())
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn planes_come_back_in_whole_blocks_and_a_change_of_size_fits_the_film_that_was_begun() {
        let Some(device) = device() else {
            return;
        };
        let of = Size {
            width: 70,
            height: 34,
        };
        let grown = Size {
            width: 140,
            height: 68,
        };
        let whole = |size: Size| Rect::new(0, 0, size.width, size.height);

        let mut fetcher = Fetcher::new(&device, of, whole(of), 30, LARGEST).unwrap();

        fetcher.looks_at(grown, whole(grown)).unwrap();

        let white = vec![u8::MAX; 140 * 68 * 4];
        let size = fetcher.size();
        let (luma, chroma) = fetcher.fetch_pixels(&white).unwrap();

        assert_eq!([size.width, size.height], [70, 34]);
        assert_eq!([luma.len(), chroma.len()], [80 * 48, 80 * 24]);
        assert!(
            luma[..80 * 34]
                .chunks(80)
                .all(|row| row[..70].iter().all(|light| *light == 235))
        );
        assert!(
            chroma[..80 * 17]
                .iter()
                .all(|colour| colour.abs_diff(128) <= 1)
        );
        assert!(fetcher.fetch_pixels(&white[4..]).is_err());
    }
}
