use std::rc::Rc;

use vde_core::{DeviceNumber, DmaBuf, Size};
use vde_vk::{Depth, Device, Instance, Parted, Parting, Priority};

use crate::{
    error::{Error, Result},
    renderer::preferred,
};

pub struct Lender {
    device: Device,
}

impl Lender {
    pub fn open(card: Option<DeviceNumber>) -> Result<Self> {
        let instance = Instance::open()?;
        let adapters = instance.adapters()?;
        let found = adapters.len();

        let adapter = preferred(adapters, card).ok_or(Error::NoAdapter { found })?;

        Ok(Self {
            device: instance.device(&adapter, Priority::Ordinary)?,
        })
    }

    pub fn modifiers_of_one_plane(&self, size: Size) -> Result<Vec<u64>> {
        self.modifiers_of_one_plane_in(size, Depth::Eight)
    }

    pub fn modifiers_of_one_plane_in(&self, size: Size, depth: Depth) -> Result<Vec<u64>> {
        let layouts = self.device.layouts_to_draw_on();
        let code = depth.code();
        let mut modifiers = self.device.modifiers(size, depth)?;

        modifiers.retain(|modifier| {
            layouts.iter().any(|layout| {
                layout.format == code && layout.modifier == *modifier && layout.planes == 1
            })
        });
        Ok(modifiers)
    }

    pub fn lend(&self, size: Size, modifiers: &[u64]) -> Result<DmaBuf> {
        self.lend_in(size, Depth::Eight, modifiers)
    }

    pub fn lend_in(&self, size: Size, depth: Depth, modifiers: &[u64]) -> Result<DmaBuf> {
        Ok(self.device.lent(size, depth, modifiers)?)
    }

    pub fn lend_to_part(&self, size: Size, depth: Depth, taken: &[u64]) -> Result<DmaBuf> {
        let mut modifiers = self.device.modifiers_to_part(size, depth)?;

        modifiers.retain(|modifier| taken.contains(modifier));
        Ok(self.device.lent(size, depth, &modifiers)?)
    }

    pub fn parts_what_is_written(&self, size: Size, depth: Depth, taken: &[u64]) -> bool {
        self.device
            .modifiers_to_part(size, depth)
            .is_ok_and(|modifiers| modifiers.iter().any(|modifier| taken.contains(modifier)))
    }

    pub fn modifiers_in_yuv(&self, size: Size, format: u32) -> Result<Vec<u64>> {
        Ok(self.device.modifiers_in_yuv(size, format)?)
    }

    pub fn lend_in_yuv(&self, size: Size, format: u32, modifiers: &[u64]) -> Result<Rc<Parted>> {
        Ok(self.device.lent_in_yuv(size, format, modifiers)?)
    }

    pub fn parting(&self, of: Size, format: u32) -> Result<Parting> {
        Ok(Parting::new(&self.device, of, format)?)
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn takes_back(&self, lent: &DmaBuf) -> Result<Vec<Vec<u8>>> {
        Ok(self.device.takes_back(lent)?)
    }
}

#[cfg(test)]
mod tests;
