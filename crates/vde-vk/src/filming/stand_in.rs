use std::rc::Rc;

use ash::{prelude::VkResult, vk};
use vde_core::Size;

use crate::{
    Depth, Device,
    device::{Opened, extent_of},
    error::{Error, Op, Result},
    filming::{Parted, Sheet, all_of, at_once, fill},
    memory::{For, Image, InTwoPlanes, Mapped, described, extent_of_the_colour},
};

impl Sheet {
    pub fn in_memory(device: &Device, size: Size, depth: Depth, bytes: &[u8]) -> Result<Rc<Self>> {
        let opened = &device.opened;
        let image = Image::of_a_picture(opened, extent_of(size)?, depth, false)?;
        let mut sent = Mapped::of(opened, bytes.len(), For::Sending)?;

        sent.write(bytes);
        fill(opened, &image, sent.raw).map_err(Op::SendingAPicture.failed())?;
        Ok(Rc::new(Self {
            image,
            lent_to: opened.family,
        }))
    }
}

impl Parted {
    pub fn in_memory(device: &Device, size: Size, format: u32) -> Result<Rc<Self>> {
        let written = InTwoPlanes::of_code(format).ok_or(Error::Format { format })?;
        let extent = extent_of(size)?;
        let plane = |extent, format| {
            let asked = described(extent)
                .format(format)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::TRANSFER_SRC);

            Image::created(
                &device.opened,
                extent,
                asked,
                vk::MemoryAllocateInfo::default(),
                vk::ComponentSwizzle::IDENTITY,
            )
        };
        let [of_light, of_colour] = written.planes;

        Ok(Rc::new(Self::apart(
            [
                plane(extent, of_light)?,
                plane(extent_of_the_colour(extent)?, of_colour)?,
            ],
            written,
            size,
        )))
    }

    pub fn read(&self, device: &Device) -> Result<[Vec<u8>; 2]> {
        let bytes_of_a_sample = self.written.bits.div_ceil(8);
        let [light, colour] = self.as_two().ok_or(Error::NotReading)?;

        Ok([
            read_back(&device.opened, light, bytes_of_a_sample)?,
            read_back(&device.opened, colour, 2 * bytes_of_a_sample)?,
        ])
    }
}

pub(crate) fn read_back(
    opened: &Rc<Opened>,
    plane: &Image,
    bytes_of_a_pixel: u32,
) -> Result<Vec<u8>> {
    let vk::Extent2D { width, height } = plane.extent;

    let read = Mapped::of(
        opened,
        (width * height * bytes_of_a_pixel) as usize,
        For::ReadingBack,
    )?;

    sent_back(opened, plane, read.raw).map_err(Op::ReadingBack.failed())?;
    Ok(read.bytes().to_vec())
}

fn sent_back(opened: &Opened, plane: &Image, into: vk::Buffer) -> VkResult<()> {
    at_once(opened, |raw, commands| unsafe {
        raw.cmd_copy_image_to_buffer(
            commands,
            plane.raw,
            vk::ImageLayout::GENERAL,
            into,
            &[all_of(plane)],
        );
    })
}
