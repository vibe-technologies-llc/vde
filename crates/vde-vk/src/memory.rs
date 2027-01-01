use std::{
    fs::File,
    io::{Seek, SeekFrom},
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    ptr::NonNull,
    rc::Rc,
    slice,
};

use ash::vk;
use vde_core::{DmaBuf, PlaneLayout, Size};

use crate::{
    device::{Depth, Opened, SHOWN, USE_OF_PAPER, USE_OF_SHOWN, extent_of},
    error::{Error, Op, Result},
};

pub(crate) const LIGHT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
pub(crate) const WHOLE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};
pub(crate) const SEEN_BY_THE_PLANE: vk::ImageCreateFlags = vk::ImageCreateFlags::from_raw(
    vk::ImageCreateFlags::MUTABLE_FORMAT.as_raw() | vk::ImageCreateFlags::EXTENDED_USAGE.as_raw(),
);
const WRITTEN_BY_US: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::from_raw(
    vk::MemoryPropertyFlags::HOST_VISIBLE.as_raw()
        | vk::MemoryPropertyFlags::HOST_COHERENT.as_raw(),
);
const CLOSE_TO_THE_GPU: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::from_raw(
    WRITTEN_BY_US.as_raw() | vk::MemoryPropertyFlags::DEVICE_LOCAL.as_raw(),
);
const READ_BY_US: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::from_raw(
    WRITTEN_BY_US.as_raw() | vk::MemoryPropertyFlags::HOST_CACHED.as_raw(),
);
pub(crate) const PLANES: [vk::ImageAspectFlags; 4] = [
    vk::ImageAspectFlags::MEMORY_PLANE_0_EXT,
    vk::ImageAspectFlags::MEMORY_PLANE_1_EXT,
    vk::ImageAspectFlags::MEMORY_PLANE_2_EXT,
    vk::ImageAspectFlags::MEMORY_PLANE_3_EXT,
];

pub(crate) struct Drawn {
    pub code: u32,
    pub format: vk::Format,
    pub has_alpha: bool,
}

impl Drawn {
    pub const ALL: [Self; 10] = [
        Self::new(*b"AR24", SHOWN, true),
        Self::new(*b"XR24", SHOWN, false),
        Self::new(*b"AB24", vk::Format::R8G8B8A8_UNORM, true),
        Self::new(*b"XB24", vk::Format::R8G8B8A8_UNORM, false),
        Self::new(*b"AR30", vk::Format::A2R10G10B10_UNORM_PACK32, true),
        Self::new(*b"XR30", vk::Format::A2R10G10B10_UNORM_PACK32, false),
        Self::new(*b"AB30", vk::Format::A2B10G10R10_UNORM_PACK32, true),
        Self::new(*b"XB30", vk::Format::A2B10G10R10_UNORM_PACK32, false),
        Self::new(*b"AB4H", LIGHT, true),
        Self::new(*b"XB4H", LIGHT, false),
    ];

    pub const fn bytes_of_a_pixel(&self) -> u32 {
        if self.format.as_raw() == LIGHT.as_raw() {
            8
        } else {
            4
        }
    }

    pub fn bits_of_a_code(code: u32) -> Option<u32> {
        if let Some(known) = InTwoPlanes::of_code(code) {
            return Some(known.bits);
        }

        let known = Self::ALL.iter().find(|known| known.code == code)?;

        match known.format {
            LIGHT => None,

            vk::Format::A2R10G10B10_UNORM_PACK32 | vk::Format::A2B10G10R10_UNORM_PACK32 => Some(10),

            _ => Some(8),
        }
    }

    const fn new(code: [u8; 4], format: vk::Format, has_alpha: bool) -> Self {
        Self {
            code: u32::from_le_bytes(code),
            format,
            has_alpha,
        }
    }
}

pub(crate) struct InTwoPlanes {
    pub code: u32,
    pub whole: vk::Format,
    pub planes: [vk::Format; 2],
    pub bits: u32,
}

impl InTwoPlanes {
    pub const COUNT: u32 = 2;

    pub const EIGHT: Self = Self {
        code: DmaBuf::NV12,
        whole: vk::Format::G8_B8R8_2PLANE_420_UNORM,
        planes: [vk::Format::R8_UNORM, vk::Format::R8G8_UNORM],
        bits: 8,
    };

    pub const ALL: [Self; 2] = [
        Self::EIGHT,
        Self {
            code: DmaBuf::P010,
            whole: vk::Format::G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
            planes: [vk::Format::R16_UNORM, vk::Format::R16G16_UNORM],
            bits: 10,
        },
    ];

    pub fn of_code(code: u32) -> Option<&'static Self> {
        const ALL: &[InTwoPlanes] = &InTwoPlanes::ALL;

        ALL.iter().find(|known| known.code == code)
    }
}

pub(crate) fn extent_of_the_colour(extent: vk::Extent2D) -> Result<vk::Extent2D> {
    let vk::Extent2D { width, height } = extent;

    if width.is_multiple_of(2) && height.is_multiple_of(2) {
        Ok(vk::Extent2D {
            width: width / 2,
            height: height / 2,
        })
    } else {
        Err(Error::OddSize { width, height })
    }
}

struct Import<'a> {
    memory: &'a OwnedFd,
    modifier: u64,
    planes: &'a [PlaneLayout],
    extent: vk::Extent2D,
    format: vk::Format,
    alpha: vk::ComponentSwizzle,
}

pub(crate) struct Image {
    pub raw: vk::Image,
    pub view: vk::ImageView,
    pub extent: vk::Extent2D,
    memory: vk::DeviceMemory,
    opened: Rc<Opened>,
}

impl Image {
    pub fn of_light(opened: &Rc<Opened>, extent: vk::Extent2D) -> Result<Self> {
        let asked = described(extent)
            .format(LIGHT)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED);

        Self::created(
            opened,
            extent,
            asked,
            vk::MemoryAllocateInfo::default(),
            vk::ComponentSwizzle::IDENTITY,
        )
    }

    pub fn of_a_picture(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        depth: Depth,
        has_alpha: bool,
    ) -> Result<Self> {
        Self::to_fill(opened, extent, depth.format(), has_alpha)
    }

    pub fn to_fill(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        format: vk::Format,
        has_alpha: bool,
    ) -> Result<Self> {
        let asked = described(extent)
            .format(format)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED);

        Self::created(
            opened,
            extent,
            asked,
            vk::MemoryAllocateInfo::default(),
            alpha_of(has_alpha),
        )
    }

    pub fn to_read(opened: &Rc<Opened>, extent: vk::Extent2D, depth: Depth) -> Result<Self> {
        let asked = described(extent)
            .format(depth.format())
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(USE_OF_SHOWN);

        Self::created(
            opened,
            extent,
            asked,
            vk::MemoryAllocateInfo::default(),
            vk::ComponentSwizzle::IDENTITY,
        )
    }

    pub fn is_kept_by(&self, opened: &Rc<Opened>) -> bool {
        Rc::ptr_eq(&self.opened, opened)
    }

    pub fn of_a_program(opened: &Rc<Opened>, drawn: &DmaBuf) -> Result<Self> {
        let known = known_as(drawn.format)?;

        Self::imported(
            opened,
            &Import {
                memory: &drawn.memory,
                modifier: drawn.modifier,
                planes: &drawn.planes,
                extent: extent_of(drawn.size)?,
                format: known.format,
                alpha: alpha_of(known.has_alpha),
            },
            vk::ImageUsageFlags::SAMPLED,
        )
    }

    pub fn to_copy_from(opened: &Rc<Opened>, drawn: &DmaBuf) -> Result<Self> {
        let known = known_as(drawn.format)?;

        Self::imported(
            opened,
            &Import {
                memory: &drawn.memory,
                modifier: drawn.modifier,
                planes: &drawn.planes,
                extent: extent_of(drawn.size)?,
                format: known.format,
                alpha: alpha_of(known.has_alpha),
            },
            vk::ImageUsageFlags::TRANSFER_SRC,
        )
    }

    pub fn planes_of_a_program(
        opened: &Rc<Opened>,
        drawn: &DmaBuf,
        written: &InTwoPlanes,
    ) -> Result<[Self; 2]> {
        Self::planes_imported(opened, drawn, written, vk::ImageUsageFlags::SAMPLED)
    }

    pub fn planes_to_copy_from(
        opened: &Rc<Opened>,
        drawn: &DmaBuf,
        written: &InTwoPlanes,
    ) -> Result<[Self; 2]> {
        Self::planes_imported(opened, drawn, written, vk::ImageUsageFlags::TRANSFER_SRC)
    }

    fn planes_imported(
        opened: &Rc<Opened>,
        drawn: &DmaBuf,
        written: &InTwoPlanes,
        usage: vk::ImageUsageFlags,
    ) -> Result<[Self; 2]> {
        let [first, second] = &drawn.planes[..] else {
            return Err(Error::Planes {
                found: drawn.planes.len(),
            });
        };
        let [of_light, of_colour] = written.planes;
        let extent = extent_of(drawn.size)?;
        let extent_of_colour = extent_of_the_colour(extent)?;

        let plane = |memory, laid_out, extent, format| {
            Self::imported(
                opened,
                &Import {
                    memory,
                    modifier: drawn.modifier,
                    planes: slice::from_ref(laid_out),
                    extent,
                    format,
                    alpha: vk::ComponentSwizzle::IDENTITY,
                },
                usage,
            )
        };
        let memory_of_colour = drawn.memory_of_colour.as_ref().unwrap_or(&drawn.memory);

        Ok([
            plane(&drawn.memory, first, extent, of_light)?,
            plane(memory_of_colour, second, extent_of_colour, of_colour)?,
        ])
    }

    pub fn to_draw_on(opened: &Rc<Opened>, drawn: &DmaBuf) -> Result<Self> {
        let known = known_as(drawn.format)?;

        if Depth::of_vk(known.format).is_none() {
            return Err(Error::Format {
                format: drawn.format,
            });
        }

        Self::imported(
            opened,
            &Import {
                memory: &drawn.memory,
                modifier: drawn.modifier,
                planes: &drawn.planes,
                extent: extent_of(drawn.size)?,
                format: known.format,
                alpha: vk::ComponentSwizzle::IDENTITY,
            },
            USE_OF_PAPER,
        )
    }

    fn imported(
        opened: &Rc<Opened>,
        drawn: &Import<'_>,
        usage: vk::ImageUsageFlags,
    ) -> Result<Self> {
        let sharing = opened.sharing()?;
        let failed = Op::ImportingAnImage;
        let planes: Vec<_> = drawn
            .planes
            .iter()
            .map(|plane| {
                vk::SubresourceLayout::default()
                    .offset(plane.offset.into())
                    .row_pitch(plane.stride.into())
            })
            .collect();
        let memory = drawn
            .memory
            .try_clone()
            .map_err(|source| Error::Unmeasured { source })?;
        let mut memory = File::from(memory);

        let found = memory
            .seek(SeekFrom::End(0))
            .map_err(|source| Error::Unmeasured { source })?;

        let mut external = external();
        let mut laid_out = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(drawn.modifier)
            .plane_layouts(&planes);

        let asked = described(drawn.extent)
            .format(drawn.format)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(usage)
            .push_next(&mut external)
            .push_next(&mut laid_out);

        let mut image = Self::bare(opened, drawn.extent, &asked)?;

        let mut needs = image.needs();

        let needed = bytes_read_of(
            needs,
            PLANES
                .into_iter()
                .take(planes.len())
                .map(|plane| image.laid_out(plane)),
        );

        if found < needed {
            return Err(Error::TooShort { needed, found });
        }

        let mut suited = vk::MemoryFdPropertiesKHR::default();

        unsafe {
            sharing.memory_fd.get_memory_fd_properties(
                vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
                memory.as_raw_fd(),
                &mut suited,
            )
        }
        .map_err(failed.failed())?;

        needs.memory_type_bits &= suited.memory_type_bits;

        let mut imported = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT)
            .fd(memory.as_raw_fd());

        image.back(
            needs,
            vk::MemoryAllocateInfo::default().push_next(&mut imported),
        )?;

        let _ = memory.into_raw_fd();

        image.bind()?;

        if usage != vk::ImageUsageFlags::TRANSFER_SRC {
            image.look(drawn.format, drawn.alpha)?;
        }

        Ok(image)
    }

    pub fn to_show(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        modifiers: &[u64],
        depth: Depth,
    ) -> Result<Self> {
        let _ = opened.sharing()?;
        let modifiers: Vec<u64> = modifiers
            .iter()
            .copied()
            .filter(|modifier| opened.can_export(depth, *modifier, extent))
            .collect();

        if modifiers.is_empty() {
            return Err(Error::NoCommonLayout);
        }

        let mut external = external();
        let mut laid_out =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
        let mut exported = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

        let asked = described(extent)
            .format(depth.format())
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(USE_OF_SHOWN)
            .push_next(&mut external)
            .push_next(&mut laid_out);

        Self::created(
            opened,
            extent,
            asked,
            vk::MemoryAllocateInfo::default().push_next(&mut exported),
            vk::ComponentSwizzle::IDENTITY,
        )
    }

    pub fn modifier(&self) -> Result<u64> {
        let mut told = vk::ImageDrmFormatModifierPropertiesEXT::default();

        unsafe {
            self.opened
                .sharing()?
                .drm_modifier
                .get_image_drm_format_modifier_properties(self.raw, &mut told)
        }
        .map_err(Op::ExportingAnImage.failed())?;

        Ok(told.drm_format_modifier)
    }

    pub fn laid_out(&self, plane: vk::ImageAspectFlags) -> vk::SubresourceLayout {
        let plane = vk::ImageSubresource::default().aspect_mask(plane);

        unsafe {
            self.opened
                .raw
                .get_image_subresource_layout(self.raw, plane)
        }
    }

    pub fn file(&self) -> Result<OwnedFd> {
        file_of(&self.opened, self.memory)
    }

    pub fn exported(&self, size: Size, depth: Depth) -> Result<DmaBuf> {
        let modifier = self.modifier()?;
        let count = self
            .opened
            .planes_of(depth, modifier)
            .ok_or(Error::NoCommonLayout)?;
        let planes = PLANES
            .into_iter()
            .take(count as usize)
            .map(|aspect| told_of(self.laid_out(aspect), 0))
            .collect::<Result<_>>()?;

        Ok(DmaBuf {
            memory: self.file()?,
            memory_of_colour: None,
            size,
            format: depth.code(),
            modifier,
            planes,
        })
    }

    pub fn created(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        asked: vk::ImageCreateInfo<'_>,
        backed: vk::MemoryAllocateInfo<'_>,
        alpha: vk::ComponentSwizzle,
    ) -> Result<Self> {
        let mut image = Self::bare(opened, extent, &asked)?;

        image.back(image.needs(), backed)?;
        image.bind()?;
        image.look(asked.format, alpha)?;
        Ok(image)
    }

    pub fn of_layers(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        asked: vk::ImageCreateInfo<'_>,
    ) -> Result<Self> {
        let mut image = Self::bare(opened, extent, &asked)?;

        image.back(image.needs(), vk::MemoryAllocateInfo::default())?;
        image.bind()?;

        let viewed = vk::ImageViewCreateInfo::default()
            .image(image.raw)
            .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
            .format(asked.format)
            .subresource_range(vk::ImageSubresourceRange {
                layer_count: asked.array_layers,
                ..WHOLE
            });

        image.view = unsafe { opened.raw.create_image_view(&viewed, None) }
            .map_err(Op::CreatingAnImage.failed())?;
        Ok(image)
    }

    pub fn bare(
        opened: &Rc<Opened>,
        extent: vk::Extent2D,
        asked: &vk::ImageCreateInfo<'_>,
    ) -> Result<Self> {
        let longest = opened.longest_side_of_an_image();

        if extent.width > longest || extent.height > longest {
            return Err(Error::TooLarge { longest });
        }

        Ok(Self {
            raw: unsafe { opened.raw.create_image(asked, None) }
                .map_err(Op::CreatingAnImage.failed())?,
            view: vk::ImageView::null(),
            extent,
            memory: vk::DeviceMemory::null(),
            opened: Rc::clone(opened),
        })
    }

    pub fn needs(&self) -> vk::MemoryRequirements {
        unsafe { self.opened.raw.get_image_memory_requirements(self.raw) }
    }

    pub fn needs_a_memory_of_its_own(&self) -> bool {
        let of = vk::ImageMemoryRequirementsInfo2::default().image(self.raw);
        let mut alone = vk::MemoryDedicatedRequirements::default();

        let mut needs = vk::MemoryRequirements2::default().push_next(&mut alone);

        unsafe {
            self.opened
                .raw
                .get_image_memory_requirements2(&of, &mut needs);
        }

        alone.requires_dedicated_allocation == vk::TRUE
    }

    pub fn back(
        &mut self,
        needs: vk::MemoryRequirements,
        backed: vk::MemoryAllocateInfo<'_>,
    ) -> Result<()> {
        let mut alone = vk::MemoryDedicatedAllocateInfo::default().image(self.raw);

        self.memory = self.opened.allocated(
            needs,
            &[
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
                vk::MemoryPropertyFlags::empty(),
            ],
            backed.push_next(&mut alone),
        )?;
        Ok(())
    }

    pub fn bind(&self) -> Result<()> {
        unsafe { self.opened.raw.bind_image_memory(self.raw, self.memory, 0) }
            .map_err(Op::CreatingAnImage.failed())
    }

    pub fn look(&mut self, format: vk::Format, alpha: vk::ComponentSwizzle) -> Result<()> {
        self.view = self.seen_in(format, WHOLE.aspect_mask, alpha)?;
        Ok(())
    }

    pub fn seen_in(
        &self,
        format: vk::Format,
        aspect_mask: vk::ImageAspectFlags,
        alpha: vk::ComponentSwizzle,
    ) -> Result<vk::ImageView> {
        let viewed = vk::ImageViewCreateInfo::default()
            .image(self.raw)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .components(vk::ComponentMapping::default().a(alpha))
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask,
                ..WHOLE
            });

        unsafe { self.opened.raw.create_image_view(&viewed, None) }
            .map_err(Op::CreatingAnImage.failed())
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            self.opened.raw.destroy_image_view(self.view, None);
            self.opened.raw.destroy_image(self.raw, None);
            self.opened.raw.free_memory(self.memory, None);
        }
    }
}

fn bytes_read_of(
    needs: vk::MemoryRequirements,
    planes: impl IntoIterator<Item = vk::SubresourceLayout>,
) -> u64 {
    let last_byte = planes.into_iter().try_fold(0, |last: u64, plane| {
        (plane.size > 0).then(|| last.max(plane.offset.saturating_add(plane.size)))
    });
    let is_only_padded_after = |last: &u64| {
        last.checked_next_multiple_of(needs.alignment.max(1))
            .is_some_and(|padded| padded >= needs.size)
    };

    last_byte.filter(is_only_padded_after).unwrap_or(needs.size)
}

pub(crate) fn external() -> vk::ExternalMemoryImageCreateInfo<'static> {
    vk::ExternalMemoryImageCreateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT)
}

pub(crate) fn told_of(laid_out: vk::SubresourceLayout, from: u64) -> Result<PlaneLayout> {
    let offset = laid_out.offset + from;

    match (offset.try_into(), laid_out.row_pitch.try_into()) {
        (Ok(offset), Ok(stride)) => Ok(PlaneLayout { offset, stride }),
        _ => Err(Error::NoCommonLayout),
    }
}

pub(crate) fn file_of(opened: &Opened, memory: vk::DeviceMemory) -> Result<OwnedFd> {
    let asked = vk::MemoryGetFdInfoKHR::default()
        .memory(memory)
        .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

    unsafe { opened.sharing()?.memory_fd.get_memory_fd(&asked) }
        .map(|raw| unsafe { OwnedFd::from_raw_fd(raw) })
        .map_err(Op::ExportingAnImage.failed())
}

pub(crate) fn known_as(code: u32) -> Result<&'static Drawn> {
    const ALL: &[Drawn] = &Drawn::ALL;

    ALL.iter()
        .find(|known| known.code == code)
        .ok_or(Error::Format { format: code })
}

const fn alpha_of(has_alpha: bool) -> vk::ComponentSwizzle {
    if has_alpha {
        vk::ComponentSwizzle::IDENTITY
    } else {
        vk::ComponentSwizzle::ONE
    }
}

pub(crate) fn described(extent: vk::Extent2D) -> vk::ImageCreateInfo<'static> {
    vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .extent(extent.into())
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    Quads,
    Counting,
    Sending,
    ReadingBack,
}

pub(crate) struct Mapped {
    pub raw: vk::Buffer,
    pub length: usize,
    memory: vk::DeviceMemory,
    at: NonNull<u8>,
    opened: Rc<Opened>,
}

impl Mapped {
    pub fn of(opened: &Rc<Opened>, length: usize, purpose: For) -> Result<Self> {
        let (usage, wanted) = match purpose {
            For::Quads => (
                vk::BufferUsageFlags::STORAGE_BUFFER,
                [CLOSE_TO_THE_GPU, WRITTEN_BY_US],
            ),
            For::Counting => (
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_SRC
                    | vk::BufferUsageFlags::TRANSFER_DST,
                [CLOSE_TO_THE_GPU, WRITTEN_BY_US],
            ),
            For::Sending => (vk::BufferUsageFlags::TRANSFER_SRC, [WRITTEN_BY_US; 2]),
            For::ReadingBack => (
                vk::BufferUsageFlags::TRANSFER_DST,
                [READ_BY_US, WRITTEN_BY_US],
            ),
        };
        let asked = vk::BufferCreateInfo::default().usage(usage);

        Self::described(opened, length, asked, &wanted)
    }

    pub fn to_be_read(
        opened: &Rc<Opened>,
        length: usize,
        asked: vk::BufferCreateInfo<'_>,
    ) -> Result<Self> {
        Self::described(opened, length, asked, &[READ_BY_US, WRITTEN_BY_US])
    }

    fn described(
        opened: &Rc<Opened>,
        length: usize,
        asked: vk::BufferCreateInfo<'_>,
        wanted: &[vk::MemoryPropertyFlags],
    ) -> Result<Self> {
        let failed = Op::CreatingABuffer;
        let asked = asked.size(length as u64);

        let raw = unsafe { opened.raw.create_buffer(&asked, None) }.map_err(failed.failed())?;
        let mut mapped = Self {
            raw,
            length,
            memory: vk::DeviceMemory::null(),
            at: NonNull::dangling(),
            opened: Rc::clone(opened),
        };

        let needs = unsafe { opened.raw.get_buffer_memory_requirements(raw) };

        mapped.memory = opened.allocated(needs, wanted, vk::MemoryAllocateInfo::default())?;

        unsafe { opened.raw.bind_buffer_memory(raw, mapped.memory, 0) }.map_err(failed.failed())?;

        let at = unsafe {
            opened.raw.map_memory(
                mapped.memory,
                0,
                vk::WHOLE_SIZE,
                vk::MemoryMapFlags::empty(),
            )
        }
        .map_err(failed.failed())?;

        mapped.at = NonNull::new(at.cast())
            .ok_or_else(|| failed.failed()(vk::Result::ERROR_MEMORY_MAP_FAILED))?;

        unsafe { mapped.at.write_bytes(0, length) };
        Ok(mapped)
    }

    pub fn write<T: Copy>(&mut self, values: &[T]) {
        assert!(size_of_val(values) <= self.length);

        unsafe {
            self.at
                .cast::<T>()
                .copy_from_nonoverlapping(NonNull::from(values).cast(), values.len());
        }
    }

    pub fn write_at<T: Copy>(&mut self, first: usize, values: &[T]) {
        let skipped = first * size_of::<T>();

        assert!(skipped + size_of_val(values) <= self.length);

        unsafe {
            self.at
                .add(skipped)
                .cast::<T>()
                .copy_from_nonoverlapping(NonNull::from(values).cast(), values.len());
        }
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.at.as_ptr(), self.length) }
    }

    pub fn bytes(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.at.as_ptr(), self.length) }
    }
}

pub(crate) struct LentBytes {
    pub raw: vk::Buffer,
    pub length: usize,
    memory: vk::DeviceMemory,
    opened: Rc<Opened>,
}

impl LentBytes {
    pub fn of(opened: &Rc<Opened>, length: usize) -> Result<Self> {
        const USE: vk::BufferUsageFlags = vk::BufferUsageFlags::TRANSFER_DST;

        let failed = Op::CreatingABuffer;

        if !opened.lends_bytes(USE) {
            return Err(Error::LendsNoRows);
        }

        let mut external = vk::ExternalMemoryBufferCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

        let asked = vk::BufferCreateInfo::default()
            .usage(USE)
            .size(length as u64)
            .push_next(&mut external);

        let raw = unsafe { opened.raw.create_buffer(&asked, None) }.map_err(failed.failed())?;
        let mut lent = Self {
            raw,
            length,
            memory: vk::DeviceMemory::null(),
            opened: Rc::clone(opened),
        };

        let needs = unsafe { opened.raw.get_buffer_memory_requirements(raw) };
        let mut exported = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut alone = vk::MemoryDedicatedAllocateInfo::default().buffer(raw);

        lent.memory = opened.allocated(
            needs,
            &[WRITTEN_BY_US, vk::MemoryPropertyFlags::empty()],
            vk::MemoryAllocateInfo::default()
                .push_next(&mut exported)
                .push_next(&mut alone),
        )?;

        unsafe { opened.raw.bind_buffer_memory(raw, lent.memory, 0) }.map_err(failed.failed())?;
        Ok(lent)
    }

    pub fn file(&self) -> Result<OwnedFd> {
        file_of(&self.opened, self.memory)
    }
}

impl Drop for LentBytes {
    fn drop(&mut self) {
        unsafe {
            self.opened.raw.destroy_buffer(self.raw, None);
            self.opened.raw.free_memory(self.memory, None);
        }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe {
            self.opened.raw.destroy_buffer(self.raw, None);
            self.opened.raw.free_memory(self.memory, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use ash::vk;
    use vde_core::DmaBuf;

    use super::{Drawn, bytes_read_of, extent_of_the_colour};
    use crate::Error;

    const TILE: u64 = 65536;

    fn laid_out(offset: u64, size: u64) -> vk::SubresourceLayout {
        vk::SubresourceLayout::default().offset(offset).size(size)
    }

    fn needs(size: u64) -> vk::MemoryRequirements {
        vk::MemoryRequirements {
            size,
            alignment: TILE,
            memory_type_bits: 1,
        }
    }

    #[test]
    fn a_file_may_lack_the_padding_after_a_picture_and_nothing_of_its_last_row() {
        const ROWS: u64 = 65 * 1024;
        const IN_WHOLE_PAGES: u64 = ROWS.next_multiple_of(4096);

        let needed = bytes_read_of(needs(2 * TILE), [laid_out(0, ROWS)]);

        for (found, is_taken) in [
            (2 * TILE, true),
            (IN_WHOLE_PAGES, true),
            (ROWS, true),
            (ROWS - 1, false),
            (TILE, false),
        ] {
            assert_eq!(found >= needed, is_taken, "{found}");
        }
    }

    #[test]
    fn a_picture_ends_with_the_last_of_its_planes_wherever_that_one_is_named() {
        let planes = [laid_out(TILE, 3000), laid_out(0, TILE)];

        assert_eq!(bytes_read_of(needs(2 * TILE), planes), TILE + 3000);
    }

    #[test]
    fn all_that_the_card_asks_for_is_there_where_the_planes_do_not_say_where_they_end() {
        let asked = needs(4 * TILE);

        for planes in [
            vec![],
            vec![laid_out(0, 3 * TILE + 1), laid_out(2 * TILE, 0)],
            vec![laid_out(0, 3 * TILE)],
            vec![laid_out(u64::MAX, TILE)],
        ] {
            assert_eq!(bytes_read_of(asked, planes), asked.size);
        }
    }

    #[test]
    fn the_plane_of_colour_is_half_as_large_and_no_side_of_it_is_odd() {
        let extent = |width, height| vk::Extent2D { width, height };

        assert!(extent_of_the_colour(extent(1920, 1080)).unwrap() == extent(960, 540));

        for odd in [extent(853, 480), extent(1920, 1081)] {
            assert!(matches!(
                extent_of_the_colour(odd),
                Err(Error::OddSize { width, height }) if extent(width, height) == odd
            ));
        }
    }

    #[test]
    fn a_code_has_the_bits_of_its_format_and_numbers_with_a_point_have_none() {
        for (format, bits) in [
            (DmaBuf::ARGB8888, Some(8)),
            (DmaBuf::XBGR2101010, Some(10)),
            (DmaBuf::XBGR16161616F, None),
            (DmaBuf::XRGB16161616F, None),
            (DmaBuf::NV12, Some(8)),
            (DmaBuf::P010, Some(10)),
            (0, None),
        ] {
            assert_eq!(Drawn::bits_of_a_code(format), bits, "{format:#x}");
        }
    }
}
