use vde_core::{DeviceNumber, DmaBuf, Rect, Size};
use vde_vk::{Depth, Device, Instance, Sheet, Together};

use crate::{
    error::{Error, Result},
    filmer::Filmer,
    renderer::preferred,
};

pub struct Studio {
    device: Device,
}

impl Studio {
    pub fn open(card: Option<DeviceNumber>) -> Result<Self> {
        let instance = Instance::open()?;
        let adapters = instance.adapters()?;
        let found = adapters.len();

        let adapter = preferred(adapters, card).ok_or(Error::NoAdapter { found })?;

        Ok(Self {
            device: instance.device_for_a_film(&adapter)?,
        })
    }

    pub fn shares_a_layout(&self, size: Size, taken: &[u64]) -> bool {
        self.device
            .modifiers(size, Depth::Eight)
            .is_ok_and(|modifiers| modifiers.iter().any(|modifier| taken.contains(modifier)))
    }

    pub fn lend(&self, size: Size, taken: &[u64]) -> Result<DmaBuf> {
        let mut modifiers = self.device.modifiers(size, Depth::Eight)?;

        modifiers.retain(|modifier| taken.contains(modifier));
        Ok(self.device.lent(size, Depth::Eight, &modifiers)?)
    }

    pub fn sheet_to_fill(&self, size: Size) -> Result<Sheet> {
        Ok(Sheet::to_fill(&self.device, size)?)
    }

    pub fn together(&self, size: Size) -> Result<Together> {
        Ok(Together::new(&self.device, size)?)
    }

    pub fn filmer(&self, of: Size, part: Rect, at_most_a_second: u32) -> Result<Filmer> {
        Filmer::new(&self.device, of, part, at_most_a_second)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        os::{
            fd::{AsFd, OwnedFd},
            unix::fs::FileExt,
        },
        time::{Duration, Instant},
    };

    use rustix::{
        event::{PollFd, PollFlags, poll},
        fs::{MemfdFlags, memfd_create},
    };
    use vde_color::Display;
    use vde_core::{Rect, Rgba, Size};
    use vde_vk::Onto;

    use super::Studio;
    use crate::{Quad, Renderer, Scene};

    fn waits_for(done: Option<&OwnedFd>) {
        if let Some(done) = done {
            poll(
                &mut [PollFd::from_borrowed_fd(done.as_fd(), PollFlags::IN)],
                None,
            )
            .unwrap();
        }
    }

    fn middle_of(mut lasted: Vec<Duration>) -> Duration {
        lasted.sort();
        lasted[lasted.len() / 2]
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_layout_is_shared_only_with_who_names_one_of_the_cards() {
        const OF_NO_CARD: u64 = 0x00ff_ffff_ffff_fff0;

        let Ok(studio) = Studio::open(None) else {
            return;
        };
        let size = Size {
            width: 331,
            height: 217,
        };

        let of_the_card = studio.device.modifiers(size, vde_vk::Depth::Eight).unwrap();

        assert!(studio.shares_a_layout(size, &of_the_card));
        assert!(studio.shares_a_layout(size, &[OF_NO_CARD, of_the_card[0]]));
        assert!(!studio.shares_a_layout(size, &[OF_NO_CARD]));
        assert!(!studio.shares_a_layout(size, &[]));
        assert!(studio.lend(size, &[OF_NO_CARD]).is_err());
    }

    #[test]
    #[ignore = "measures"]
    fn what_a_picture_that_comes_through_shared_memory_costs() {
        const PICTURES: usize = 100;

        let (Ok(renderer), Ok(studio)) = (Renderer::open(None), Studio::open(None)) else {
            return;
        };

        for (width, height) in [(2560, 1440), (3840, 2160)] {
            let size = Size { width, height };
            let whole = Rect::new(0, 0, width, height);
            let onto = Onto::plain(size);

            let scene = |at: usize| {
                let mut scene = Scene::default();

                scene.quad(Quad {
                    area: whole,
                    colour: Rgba::opaque(at as u8, 90, 200),
                    corner: 0,
                });
                scene
            };
            let lent = studio
                .lend(size, &renderer.modifiers(size).unwrap())
                .unwrap();
            let paper = renderer.paper(&lent).unwrap();
            let memory = memfd_create("picture", MemfdFlags::CLOEXEC)
                .map(File::from)
                .unwrap();

            let mut straight = renderer.canvas_for_papers(onto, &Display::SRGB).unwrap();
            let mut read = renderer.canvas_to_read(onto, &Display::SRGB).unwrap();
            let mut filmer = studio.filmer(size, whole, 60).unwrap();
            let mut in_memory = studio.sheet_to_fill(size).unwrap();
            let on_the_card = filmer.sheet(&lent).unwrap();

            let mut lasted: [Vec<Duration>; 5] = Default::default();

            for at in 0..PICTURES {
                let scene = scene(at);

                let began = Instant::now();

                waits_for(straight.draw_onto(&scene, &paper).unwrap().as_ref());
                lasted[0].push(began.elapsed());

                let began = Instant::now();

                filmer.film(&on_the_card, false).unwrap();
                lasted[1].push(began.elapsed());

                let began = Instant::now();

                waits_for(read.draw_to_read(&scene).unwrap().as_ref());
                memory
                    .write_all_at(read.read().unwrap().unwrap(), 0)
                    .unwrap();
                lasted[2].push(began.elapsed());

                let began = Instant::now();

                in_memory
                    .fill(|bytes| memory.read_exact_at(bytes, 0))
                    .unwrap();
                lasted[3].push(began.elapsed());

                let began = Instant::now();

                filmer.film(&in_memory, false).unwrap();
                lasted[4].push(began.elapsed());
            }

            let [drawn, filmed, written, filled, brought] = lasted.map(middle_of);

            println!(
                "{width}x{height}: {drawn:?} drawn and {filmed:?} filmed on the card, \
                 {written:?} drawn and written, {filled:?} filled and {brought:?} filmed in memory"
            );
        }
    }
}
