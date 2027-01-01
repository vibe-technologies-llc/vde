use std::{fmt, iter, rc::Rc};

use ash::vk;
use vde_core::{DmaBuf, Size};

use crate::{
    device::{Opened, extent_of},
    error::{Error, Op, Result},
    memory::{
        Image, InTwoPlanes, PLANES, SEEN_BY_THE_PLANE, described, extent_of_the_colour, external,
        file_of, told_of,
    },
};

const ALL: vk::ImageAspectFlags = vk::ImageAspectFlags::MEMORY_PLANE_0_EXT;

struct Kept {
    raw: vk::DeviceMemory,
    opened: Rc<Opened>,
}

struct OnePicture {
    views: [vk::ImageView; 2],
    image: Image,
    opened: Rc<Opened>,
}

enum Planes {
    OfOnePicture(OnePicture),
    OfTwo {
        images: [Image; 2],
        from: [u64; 2],
        memory: Option<Kept>,
    },
}

pub struct Parted {
    planes: Planes,
    pub(crate) written: &'static InTwoPlanes,
    pub(crate) extent: vk::Extent2D,
    size: Size,
}

impl OnePicture {
    fn laid_out_by_the_driver(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        written: &InTwoPlanes,
        modifiers: &[u64],
    ) -> Result<Image> {
        let mut laid_out =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(modifiers);

        Self::bare(opened, extent, written, &mut laid_out)
    }

    fn with_its_colour_from(
        opened: &Rc<Opened>,
        written: &InTwoPlanes,
        image: &Image,
        from: u64,
    ) -> Result<Image> {
        let [light, colour] = planes_of(image);

        let planes = [(light.offset, light), (from, colour)].map(|(offset, plane)| {
            vk::SubresourceLayout::default()
                .offset(offset)
                .row_pitch(plane.row_pitch)
        });
        let mut laid_out = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(image.modifier()?)
            .plane_layouts(&planes);

        let moved = Self::bare(opened, image.extent, written, &mut laid_out)?;
        let [_, colour] = planes_of(&moved);

        if colour.offset == from && from + colour.size <= moved.needs().size {
            Ok(moved)
        } else {
            Err(Error::NoCommonLayout)
        }
    }

    fn bare(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        written: &InTwoPlanes,
        laid_out: &mut impl vk::ExtendsImageCreateInfo,
    ) -> Result<Image> {
        let mut external = external();
        let mut seen = vk::ImageFormatListCreateInfo::default().view_formats(&written.planes);

        let asked = described(extent)
            .flags(SEEN_BY_THE_PLANE)
            .format(written.whole)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::STORAGE)
            .push_next(&mut external)
            .push_next(&mut seen)
            .push_next(laid_out);

        Image::bare(opened, extent, &asked)
    }

    fn backed(opened: &Rc<Opened>, written: &InTwoPlanes, mut image: Image) -> Result<Self> {
        let mut exported = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

        image.back(
            image.needs(),
            vk::MemoryAllocateInfo::default().push_next(&mut exported),
        )?;
        image.bind()?;

        let mut picture = Self {
            views: [vk::ImageView::null(); 2],
            image,
            opened: Rc::clone(opened),
        };
        let aspects = [vk::ImageAspectFlags::PLANE_0, vk::ImageAspectFlags::PLANE_1];

        for ((view, format), aspect) in picture.views.iter_mut().zip(written.planes).zip(aspects) {
            *view = picture
                .image
                .seen_in(format, aspect, vk::ComponentSwizzle::IDENTITY)?;
        }

        Ok(picture)
    }
}

impl Parted {
    pub(crate) fn of_one_picture(
        opened: &Rc<Opened>,
        size: Size,
        written: &'static InTwoPlanes,
        modifiers: &[u64],
    ) -> Result<Self> {
        let extent = extent_of(size)?;
        let image = OnePicture::laid_out_by_the_driver(opened, extent, written, modifiers)?;
        let [_, colour] = planes_of(&image);

        let from = after(colour.offset, colour.row_pitch, image.needs().alignment);

        let image = if from == colour.offset {
            image
        } else {
            OnePicture::with_its_colour_from(opened, written, &image, from).unwrap_or(image)
        };

        Ok(Self {
            planes: Planes::OfOnePicture(OnePicture::backed(opened, written, image)?),
            written,
            extent,
            size,
        })
    }

    pub(crate) fn of_two_pictures(
        opened: &Rc<Opened>,
        size: Size,
        written: &'static InTwoPlanes,
        modifiers: &[u64],
    ) -> Result<Self> {
        let extent = extent_of(size)?;
        let extents = [extent, extent_of_the_colour(extent)?];

        if modifiers.is_empty() {
            return Err(Error::NoCommonLayout);
        }

        let [light, colour] = two_bare(opened, extents, written, modifiers)?;

        let needs = [light.needs(), colour.needs()];
        let from = [
            0,
            after(
                needs[0].size,
                light.laid_out(ALL).row_pitch,
                needs[1].alignment,
            ),
        ];

        let mut exported = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

        let raw = opened.allocated(
            vk::MemoryRequirements {
                size: from[1] + needs[1].size,
                alignment: needs[0].alignment.max(needs[1].alignment),
                memory_type_bits: needs[0].memory_type_bits & needs[1].memory_type_bits,
            },
            &[
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
                vk::MemoryPropertyFlags::empty(),
            ],
            vk::MemoryAllocateInfo::default().push_next(&mut exported),
        )?;
        let memory = Kept {
            raw,
            opened: Rc::clone(opened),
        };
        let mut images = [light, colour];

        for ((image, format), from) in images.iter_mut().zip(written.planes).zip(from) {
            unsafe { opened.raw.bind_image_memory(image.raw, raw, from) }
                .map_err(Op::CreatingAnImage.failed())?;
            image.look(format, vk::ComponentSwizzle::IDENTITY)?;
        }

        Ok(Self {
            planes: Planes::OfTwo {
                images,
                from,
                memory: Some(memory),
            },
            written,
            extent,
            size,
        })
    }

    pub(crate) fn lies_in_one_memory(
        opened: &Rc<Opened>,
        extents: [vk::Extent2D; 2],
        written: &InTwoPlanes,
        modifier: u64,
    ) -> bool {
        two_bare(opened, extents, written, &[modifier])
            .is_ok_and(|images| !images.iter().any(Image::needs_a_memory_of_its_own))
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub(crate) const fn apart(
        images: [Image; 2],
        written: &'static InTwoPlanes,
        size: Size,
    ) -> Self {
        Self {
            extent: images[0].extent,
            planes: Planes::OfTwo {
                images,
                from: [0; 2],
                memory: None,
            },
            written,
            size,
        }
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub(crate) const fn as_two(&self) -> Option<&[Image; 2]> {
        match &self.planes {
            Planes::OfOnePicture(_) => None,
            Planes::OfTwo { images, .. } => Some(images),
        }
    }

    pub const fn size(&self) -> Size {
        self.size
    }

    pub(crate) fn pictures(&self) -> impl Iterator<Item = vk::Image> {
        let (first, second) = match &self.planes {
            Planes::OfOnePicture(picture) => (&picture.image, None),
            Planes::OfTwo {
                images: [light, colour],
                ..
            } => (light, Some(colour)),
        };

        iter::once(first).chain(second).map(|image| image.raw)
    }

    pub(crate) fn views(&self) -> [vk::ImageView; 2] {
        match &self.planes {
            Planes::OfOnePicture(picture) => picture.views,
            Planes::OfTwo { images, .. } => images.each_ref().map(|image| image.view),
        }
    }

    pub fn exported(&self) -> Result<DmaBuf> {
        let (memory, modifier, [light, colour]) = match &self.planes {
            Planes::OfOnePicture(OnePicture { image, .. }) => (
                image.file()?,
                image.modifier()?,
                planes_of(image).map(|plane| told_of(plane, 0)),
            ),

            Planes::OfTwo {
                images: [light, colour],
                from,
                memory,
            } => {
                let memory = memory.as_ref().ok_or(Error::NotOpenedToShare)?;

                (
                    file_of(&memory.opened, memory.raw)?,
                    light.modifier()?,
                    [
                        told_of(light.laid_out(ALL), from[0]),
                        told_of(colour.laid_out(ALL), from[1]),
                    ],
                )
            }
        };

        Ok(DmaBuf {
            memory,
            memory_of_colour: None,
            size: self.size,
            format: self.written.code,
            modifier,
            planes: vec![light?, colour?],
        })
    }
}

impl fmt::Debug for Parted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Parted")
            .field("size", &self.size)
            .field("format", &self.written.code)
            .finish_non_exhaustive()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        unsafe { self.opened.raw.free_memory(self.raw, None) };
    }
}

impl Drop for OnePicture {
    fn drop(&mut self) {
        for view in self.views {
            unsafe { self.opened.raw.destroy_image_view(view, None) };
        }
    }
}

fn planes_of(image: &Image) -> [vk::SubresourceLayout; 2] {
    let [light, colour, ..] = PLANES;

    [light, colour].map(|plane| image.laid_out(plane))
}

fn two_bare(
    opened: &Rc<Opened>,
    extents: [vk::Extent2D; 2],
    written: &InTwoPlanes,
    modifiers: &[u64],
) -> Result<[Image; 2]> {
    let bare = |at: usize, modifiers: &[u64]| {
        let mut external = external();
        let mut laid_out =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(modifiers);

        let asked = described(extents[at])
            .format(written.planes[at])
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::STORAGE)
            .push_next(&mut external)
            .push_next(&mut laid_out);

        Image::bare(opened, extents[at], &asked)
    };
    let light = bare(0, modifiers)?;

    let colour = bare(1, &[light.modifier()?])?;

    Ok([light, colour])
}

fn after(length: u64, stride: u64, alignment: u64) -> u64 {
    let (stride, alignment) = (stride.max(1), alignment.max(1));

    let step = stride / common(stride, alignment) * alignment;

    length.next_multiple_of(step)
}

const fn common(one: u64, other: u64) -> u64 {
    if other == 0 {
        one
    } else {
        common(other, one % other)
    }
}

#[cfg(test)]
mod tests {
    use rustix::fs::{SeekFrom, seek};
    use vde_core::{DmaBuf, Size};

    use super::{OnePicture, after, planes_of};
    use crate::{Device, Instance, Priority, device::extent_of, memory::InTwoPlanes};

    fn device() -> Option<Device> {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let able = adapters
            .iter()
            .find(|adapter| adapter.can_draw_the_desktop())?;

        Some(instance.device(able, Priority::Ordinary).unwrap())
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_film_lies_in_one_file_that_holds_both_planes_and_its_colour_begins_with_a_whole_row() {
        let Some(device) = device() else {
            return;
        };

        for written in &InTwoPlanes::ALL {
            for (width, height) in [(2, 2), (66, 34), (854, 480), (1920, 1080), (3840, 2160)] {
                let size = Size { width, height };

                for modifier in device.modifiers_in_yuv(size, written.code).unwrap() {
                    let lent = device.lent_in_yuv(size, written.code, &[modifier]).unwrap();
                    let lent = lent.exported().unwrap();

                    let [light, colour] = lent.planes[..] else {
                        panic!("{} planes", lent.planes.len());
                    };

                    let rows = [(light, height), (colour, height / 2)];
                    let found = seek(&lent.memory, SeekFrom::End(0));
                    let needed = rows.map(|(plane, rows)| {
                        u64::from(plane.offset)
                            + u64::from(plane.stride) * u64::from(rows.unsigned_abs())
                    });

                    assert_eq!(lent.modifier, modifier);
                    assert_eq!(colour.offset % colour.stride, 0, "{size:?} {modifier:#x}");
                    assert!(needed[0] <= colour.offset.into(), "{size:?} {modifier:#x}");
                    assert!(needed[1] <= found.unwrap(), "{size:?} {modifier:#x}");
                }
            }
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_colour_of_one_picture_lies_where_it_is_asked_to() {
        const SIZE: Size = Size {
            width: 256,
            height: 64,
        };

        let Some(device) = device() else {
            return;
        };
        let opened = &device.opened;
        let written = InTwoPlanes::of_code(DmaBuf::NV12).unwrap();
        let extent = extent_of(SIZE).unwrap();
        let ways = device.ways_in_yuv(SIZE, DmaBuf::NV12).unwrap();

        for modifier in ways.as_one_picture {
            let first = OnePicture::laid_out_by_the_driver(opened, extent, written, &[modifier]);
            let first = first.unwrap();
            let [_, colour] = planes_of(&first);

            let from = after(colour.offset + 1, colour.row_pitch, first.needs().alignment);

            let moved = OnePicture::with_its_colour_from(opened, written, &first, from).unwrap();
            let [light, colour] = planes_of(&moved);

            assert_eq!((light.offset, colour.offset), (0, from), "{modifier:#x}");

            OnePicture::backed(opened, written, moved).unwrap();
        }
    }

    #[test]
    fn the_colour_begins_with_a_whole_row_where_the_gpu_can_put_it() {
        for (length, stride, alignment, from) in [
            (1920 * 1080, 1920, 4096, 2_088_960),
            (2048 * 1088, 2048, 4096, 2048 * 1088),
            (2048 * 1081, 2048, 4096, 2048 * 1082),
            (64 * 3, 64, 1, 64 * 3),
        ] {
            assert_eq!(after(length, stride, alignment), from);
            assert!(from.is_multiple_of(stride) && from.is_multiple_of(alignment));
        }
    }
}
