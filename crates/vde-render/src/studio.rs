use vde_core::{DeviceNumber, DmaBuf, Rect, Size};
use vde_vk::{Depth, Device, Instance, Together};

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

    pub fn lend(&self, size: Size, taken: &[u64]) -> Result<DmaBuf> {
        let mut modifiers = self.device.modifiers(size, Depth::Eight)?;

        modifiers.retain(|modifier| taken.contains(modifier));
        Ok(self.device.lent(size, Depth::Eight, &modifiers)?)
    }

    pub fn together(&self, size: Size) -> Result<Together> {
        Ok(Together::new(&self.device, size)?)
    }

    pub fn filmer(&self, of: Size, part: Rect, at_most_a_second: u32) -> Result<Filmer> {
        Filmer::new(&self.device, of, part, at_most_a_second)
    }
}
