use std::{
    ffi::CStr,
    iter,
    os::fd::{FromRawFd, OwnedFd},
    rc::Rc,
};

use ash::{ext, khr, prelude::VkResult, vk};
use vde_core::{DmaBuf, Layout, Size};

use crate::{
    adapter::{Adapter, Extension},
    error::{Error, Op, Result},
    filming::Parted,
    instance::Loaded,
    memory::{Drawn, Image, InTwoPlanes, LIGHT, SEEN_BY_THE_PLANE, extent_of_the_colour},
    priority::{Priority, Standing, made_at, raising_extension},
};

pub(crate) const SHOWN: vk::Format = vk::Format::B8G8R8A8_UNORM;
pub(crate) const SHOWN_DEEP: vk::Format = vk::Format::A2R10G10B10_UNORM_PACK32;
pub(crate) const USE_OF_SHOWN: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw() | vk::ImageUsageFlags::TRANSFER_SRC.as_raw(),
);

const TO_FILM: [&CStr; 3] = [
    khr::video_queue::NAME,
    khr::video_encode_queue::NAME,
    khr::video_encode_h264::NAME,
];
pub(crate) const USE_OF_PAPER: vk::ImageUsageFlags = USE_OF_SHOWN;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    #[default]
    Eight,
    Ten,
    Half,
}

struct Shared {
    format: vk::Format,
    usage: vk::ImageUsageFlags,
    features: vk::FormatFeatureFlags,
    external: vk::ExternalMemoryFeatureFlags,
    seen_by_the_plane: Option<[vk::Format; 2]>,
}

pub(crate) struct WaysInYuv {
    written: &'static InTwoPlanes,
    pub as_one_picture: Vec<u64>,
    as_two: Vec<u64>,
}

impl Depth {
    pub(crate) const fn format(self) -> vk::Format {
        match self {
            Self::Eight => SHOWN,
            Self::Ten => SHOWN_DEEP,
            Self::Half => LIGHT,
        }
    }

    pub const fn code(self) -> u32 {
        match self {
            Self::Eight => DmaBuf::XRGB8888,
            Self::Ten => DmaBuf::XRGB2101010,
            Self::Half => DmaBuf::XBGR16161616F,
        }
    }

    pub const fn bytes_of_a_pixel(self) -> usize {
        match self {
            Self::Eight | Self::Ten => 4,
            Self::Half => 8,
        }
    }

    pub const fn of_code(code: u32) -> Option<Self> {
        match code {
            DmaBuf::XRGB8888 | DmaBuf::ARGB8888 => Some(Self::Eight),
            DmaBuf::XRGB2101010 | DmaBuf::ARGB2101010 => Some(Self::Ten),
            DmaBuf::XBGR16161616F | DmaBuf::ABGR16161616F => Some(Self::Half),
            _ => None,
        }
    }

    pub(crate) const fn of_vk(format: vk::Format) -> Option<Self> {
        match format {
            SHOWN => Some(Self::Eight),
            SHOWN_DEEP => Some(Self::Ten),
            LIGHT => Some(Self::Half),
            _ => None,
        }
    }

    const fn to_show(self) -> Shared {
        Shared {
            format: self.format(),
            usage: USE_OF_SHOWN,
            features: vk::FormatFeatureFlags::COLOR_ATTACHMENT,
            external: vk::ExternalMemoryFeatureFlags::EXPORTABLE,
            seen_by_the_plane: None,
        }
    }
}

pub(crate) struct Films {
    pub queue: vk::Queue,
    pub family: u32,
    pub asks: khr::video_queue::Instance,
    pub codes: khr::video_queue::Device,
    pub encodes: khr::video_encode_queue::Device,
}

pub(crate) struct Sharing {
    pub memory_fd: khr::external_memory_fd::Device,
    pub drm_modifier: ext::image_drm_format_modifier::Device,
}

pub(crate) struct Opened {
    pub raw: ash::Device,
    pub queue: vk::Queue,
    pub family: u32,
    pub films: Option<Films>,
    pub sharing: Option<Sharing>,
    pub writes_planes: bool,
    pub computes: bool,
    standing: Standing,
    semaphore_fd: Option<khr::external_semaphore_fd::Device>,
    pub physical: vk::PhysicalDevice,
    memory: vk::PhysicalDeviceMemoryProperties,
    #[cfg(any(test, feature = "stand-ins"))]
    has_no_memory_left: std::cell::Cell<bool>,
    loaded: Rc<Loaded>,
}

impl Opened {
    pub fn sharing(&self) -> Result<&Sharing> {
        self.sharing.as_ref().ok_or(Error::NotOpenedToShare)
    }

    pub const fn family_of_the_others(&self) -> u32 {
        if self.sharing.is_some() {
            vk::QUEUE_FAMILY_FOREIGN_EXT
        } else {
            self.family
        }
    }

    pub fn stages_that_read_pictures(&self) -> vk::PipelineStageFlags2 {
        let drawing = vk::PipelineStageFlags2::FRAGMENT_SHADER;

        if self.computes {
            drawing | vk::PipelineStageFlags2::COMPUTE_SHADER
        } else {
            drawing
        }
    }

    pub fn allocated(
        &self,
        needs: vk::MemoryRequirements,
        wanted: &[vk::MemoryPropertyFlags],
        asked: vk::MemoryAllocateInfo<'_>,
    ) -> Result<vk::DeviceMemory> {
        let kinds = self.memory.memory_types_as_slice();
        let (index, _) = wanted
            .iter()
            .find_map(|wanted| {
                (0..).zip(kinds).find(|(index, kind)| {
                    needs.memory_type_bits & 1 << index != 0
                        && kind.property_flags.contains(*wanted)
                })
            })
            .ok_or(Error::NoMemoryType)?;
        let asked = asked.allocation_size(needs.size).memory_type_index(index);

        #[cfg(any(test, feature = "stand-ins"))]
        if self.has_no_memory_left.get() {
            return Err(Op::Allocating.failed()(
                vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
            ));
        }

        unsafe { self.raw.allocate_memory(&asked, None) }.map_err(Op::Allocating.failed())
    }

    pub fn longest_side_of_an_image(&self) -> u32 {
        unsafe {
            self.loaded
                .raw
                .get_physical_device_properties(self.physical)
        }
        .limits
        .max_image_dimension2_d
    }

    #[cfg(test)]
    pub fn timestamps(&self) -> Option<(u64, f32)> {
        let bits =
            families_of(&self.loaded, self.physical)[self.family as usize].timestamp_valid_bits;
        let properties = unsafe {
            self.loaded
                .raw
                .get_physical_device_properties(self.physical)
        };

        (bits > 0).then(|| {
            (
                u64::MAX >> (u64::BITS - bits),
                properties.limits.timestamp_period,
            )
        })
    }

    pub fn planes_of(&self, depth: Depth, modifier: u64) -> Option<u32> {
        self.told_modifiers(&depth.to_show())
            .into_iter()
            .find(|told| told.drm_format_modifier == modifier)
            .map(|told| told.drm_format_modifier_plane_count)
    }

    pub fn can_export(&self, depth: Depth, modifier: u64, size: vk::Extent2D) -> bool {
        self.shares(&depth.to_show(), modifier, size)
    }

    pub fn lends_bytes(&self, usage: vk::BufferUsageFlags) -> bool {
        if self.sharing.is_none() {
            return false;
        }

        let asked = vk::PhysicalDeviceExternalBufferInfo::default()
            .usage(usage)
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut told = vk::ExternalBufferProperties::default();

        unsafe {
            self.loaded
                .raw
                .get_physical_device_external_buffer_properties(self.physical, &asked, &mut told);
        }

        told.external_memory_properties
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
    }

    pub fn copies_out_of(&self, format: vk::Format, modifier: u64, size: vk::Extent2D) -> bool {
        let to_copy_from = Shared {
            format,
            usage: vk::ImageUsageFlags::TRANSFER_SRC,
            features: vk::FormatFeatureFlags::TRANSFER_SRC,
            external: vk::ExternalMemoryFeatureFlags::IMPORTABLE,
            seen_by_the_plane: None,
        };

        self.shares(&to_copy_from, modifier, size)
    }

    pub const fn tells_when_done(&self) -> bool {
        self.semaphore_fd.is_some()
    }

    pub fn made_to_tell(&self) -> VkResult<Option<vk::Semaphore>> {
        if self.semaphore_fd.is_none() {
            return Ok(None);
        }

        let mut exported = vk::ExportSemaphoreCreateInfo::default()
            .handle_types(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);

        let asked = vk::SemaphoreCreateInfo::default().push_next(&mut exported);

        unsafe { self.raw.create_semaphore(&asked, None) }.map(Some)
    }

    pub fn told_by(&self, semaphore: vk::Semaphore) -> VkResult<Option<OwnedFd>> {
        let Some(semaphore_fd) = &self.semaphore_fd else {
            return Ok(None);
        };
        let asked = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(semaphore)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);

        let fd = unsafe { semaphore_fd.get_semaphore_fd(&asked) }?;

        Ok((fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn shares(&self, shared: &Shared, modifier: u64, size: vk::Extent2D) -> bool {
        self.sharing_of(shared, modifier, size)
            .contains(shared.external)
    }

    fn sharing_of(
        &self,
        shared: &Shared,
        modifier: u64,
        size: vk::Extent2D,
    ) -> vk::ExternalMemoryFeatureFlags {
        let mut external = vk::PhysicalDeviceExternalImageFormatInfo::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mut laid_out = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let mut seen = vk::ImageFormatListCreateInfo::default();

        let mut asked = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(shared.format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(shared.usage)
            .push_next(&mut external)
            .push_next(&mut laid_out);

        if let Some(formats) = &shared.seen_by_the_plane {
            seen = seen.view_formats(formats);
            asked = asked.flags(SEEN_BY_THE_PLANE).push_next(&mut seen);
        }

        let mut exported = vk::ExternalImageFormatProperties::default();

        let mut told = vk::ImageFormatProperties2::default().push_next(&mut exported);

        let answered = unsafe {
            self.loaded
                .raw
                .get_physical_device_image_format_properties2(self.physical, &asked, &mut told)
        };
        let most = told.image_format_properties.max_extent;

        if answered.is_ok() && most.width >= size.width && most.height >= size.height {
            exported.external_memory_properties.external_memory_features
        } else {
            vk::ExternalMemoryFeatureFlags::empty()
        }
    }

    fn told_modifiers(&self, shared: &Shared) -> Vec<vk::DrmFormatModifierPropertiesEXT> {
        let ask = |list: &mut vk::DrmFormatModifierPropertiesListEXT<'_>| {
            let mut told = vk::FormatProperties2::default().push_next(list);

            unsafe {
                self.loaded.raw.get_physical_device_format_properties2(
                    self.physical,
                    shared.format,
                    &mut told,
                );
            }
        };
        let mut counted = vk::DrmFormatModifierPropertiesListEXT::default();

        ask(&mut counted);

        let mut found = vec![
            vk::DrmFormatModifierPropertiesEXT::default();
            counted.drm_format_modifier_count as usize
        ];

        let mut listed = vk::DrmFormatModifierPropertiesListEXT::default()
            .drm_format_modifier_properties(&mut found);

        ask(&mut listed);

        let written = listed.drm_format_modifier_count as usize;

        found.truncate(written);
        found.retain(|told| {
            told.drm_format_modifier_tiling_features
                .contains(shared.features)
        });
        found
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = self.raw.device_wait_idle();

            self.raw.destroy_device(None);
        }
    }
}

enum Open {
    Draw,
    Show,
    #[cfg(any(test, feature = "stand-ins"))]
    ShowWithoutANode,
    Film(u32),
}

impl Open {
    const fn needs(&self, extension: Extension) -> bool {
        match (self, extension) {
            #[cfg(any(test, feature = "stand-ins"))]
            (Self::ShowWithoutANode, Extension::DrmNode) => false,
            _ => true,
        }
    }
}

#[derive(Clone)]
pub struct Device {
    pub(crate) opened: Rc<Opened>,
}

impl Device {
    pub(crate) fn open(
        loaded: &Rc<Loaded>,
        physical: vk::PhysicalDevice,
        adapter: &Adapter,
        priority: Priority,
    ) -> Result<Self> {
        Self::opened(loaded, physical, adapter, Open::Show, priority)
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub fn has_no_memory_left(&self, is_full: bool) {
        self.opened.has_no_memory_left.set(is_full);
    }

    #[cfg(any(test, feature = "stand-ins"))]
    pub(crate) fn open_without_a_node(
        loaded: &Rc<Loaded>,
        physical: vk::PhysicalDevice,
        adapter: &Adapter,
    ) -> Result<Self> {
        Self::opened(
            loaded,
            physical,
            adapter,
            Open::ShowWithoutANode,
            Priority::Ordinary,
        )
    }

    pub(crate) fn open_to_draw(
        loaded: &Rc<Loaded>,
        physical: vk::PhysicalDevice,
        adapter: &Adapter,
    ) -> Result<Self> {
        Self::opened(loaded, physical, adapter, Open::Draw, Priority::Ordinary)
    }

    pub(crate) fn open_to_film(
        loaded: &Rc<Loaded>,
        physical: vk::PhysicalDevice,
        adapter: &Adapter,
    ) -> Result<Self> {
        let films_nothing = || Error::FilmsNothing {
            name: adapter.name.clone(),
        };
        let offered = unsafe { loaded.raw.enumerate_device_extension_properties(physical) }
            .map_err(Op::ListingExtensions.failed())?;
        let is_offered = |wanted: &&CStr| {
            offered
                .iter()
                .any(|offered| offered.extension_name_as_c_str() == Ok(*wanted))
        };

        if !TO_FILM.iter().all(is_offered) {
            return Err(films_nothing());
        }

        let family = family_that_films(
            &families_of(loaded, physical),
            can_write_planes(loaded, physical),
        )
        .ok_or_else(films_nothing)?;

        Self::opened(
            loaded,
            physical,
            adapter,
            Open::Film(family),
            Priority::Ordinary,
        )
    }

    fn opened(
        loaded: &Rc<Loaded>,
        physical: vk::PhysicalDevice,
        adapter: &Adapter,
        open: Open,
        priority: Priority,
    ) -> Result<Self> {
        if !adapter.can_draw() {
            return Err(Error::CannotDraw {
                name: adapter.name.clone(),
            });
        }

        let offered = unsafe { loaded.raw.enumerate_device_extension_properties(physical) }
            .map_err(Op::ListingExtensions.failed())?;
        let is_offered = |wanted: &CStr| {
            offered
                .iter()
                .any(|offered| offered.extension_name_as_c_str() == Ok(wanted))
        };
        let (films, wants_sharing) = match open {
            Open::Draw => (None, false),
            Open::Show => (None, true),
            #[cfg(any(test, feature = "stand-ins"))]
            Open::ShowWithoutANode => (None, true),
            Open::Film(family) => (Some(family), true),
        };
        let to_show = Extension::TO_SHOW
            .into_iter()
            .filter(|extension| open.needs(*extension));

        if wants_sharing && !to_show.clone().all(|ext| is_offered(ext.name())) {
            return Err(Error::CannotShare {
                name: adapter.name.clone(),
            });
        }

        let has_semaphore_fd =
            is_offered(Extension::ExternalSemaphore.name()) && can_export_sync_fd(loaded, physical);

        let (family, told) = (0..)
            .zip(families_of(loaded, physical))
            .find(|(_, told)| told.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or_else(|| Error::NoQueue {
                name: adapter.name.clone(),
            })?;

        let mut extensions: Vec<_> = if wants_sharing {
            to_show
                .map(Extension::name)
                .chain(TO_FILM.into_iter().filter(|_| films.is_some()))
                .map(CStr::as_ptr)
                .collect()
        } else {
            Extension::TO_DRAW
                .map(Extension::name)
                .into_iter()
                .map(CStr::as_ptr)
                .collect()
        };

        if !wants_sharing && has_semaphore_fd {
            extensions.push(Extension::ExternalSemaphore.name().as_ptr());
        }

        let writes_planes = can_write_planes(loaded, physical);
        let more = vk::PhysicalDeviceFeatures::default()
            .shader_storage_image_extended_formats(writes_planes);

        let create = |raising: Option<&CStr>| {
            let mut features = vk::PhysicalDeviceVulkan13Features::default()
                .dynamic_rendering(true)
                .synchronization2(true);
            let mut high = vk::DeviceQueueGlobalPriorityCreateInfoKHR::default()
                .global_priority(vk::QueueGlobalPriorityKHR::HIGH);

            let mut queues: Vec<_> = families_to_open(family, films)
                .map(|family| {
                    vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(family)
                        .queue_priorities(&[1.0])
                })
                .collect();
            let mut enabled = extensions.clone();

            if let Some(raising) = raising {
                queues[0] = queues[0].push_next(&mut high);
                enabled.push(raising.as_ptr());
            }

            let asked = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&enabled)
                .enabled_features(&more)
                .push_next(&mut features);

            unsafe { loaded.raw.create_device(physical, &asked, None) }
        };

        let (raw, standing) = made_at(priority, raising_extension(is_offered), create)
            .map_err(Op::CreatingTheDevice.failed())?;

        Ok(Self {
            opened: Rc::new(Opened {
                queue: unsafe { raw.get_device_queue(family, 0) },
                family,
                films: films.map(|family| Films {
                    queue: unsafe { raw.get_device_queue(family, 0) },
                    family,
                    asks: khr::video_queue::Instance::new(&loaded.loader, &loaded.raw),
                    codes: khr::video_queue::Device::new(&loaded.raw, &raw),
                    encodes: khr::video_encode_queue::Device::new(&loaded.raw, &raw),
                }),
                sharing: wants_sharing.then(|| Sharing {
                    memory_fd: khr::external_memory_fd::Device::new(&loaded.raw, &raw),
                    drm_modifier: ext::image_drm_format_modifier::Device::new(&loaded.raw, &raw),
                }),
                writes_planes,
                standing,
                computes: told.queue_flags.contains(vk::QueueFlags::COMPUTE),
                semaphore_fd: has_semaphore_fd
                    .then(|| khr::external_semaphore_fd::Device::new(&loaded.raw, &raw)),
                physical,
                memory: unsafe { loaded.raw.get_physical_device_memory_properties(physical) },
                #[cfg(any(test, feature = "stand-ins"))]
                has_no_memory_left: std::cell::Cell::new(false),
                loaded: Rc::clone(loaded),
                raw,
            }),
        })
    }

    pub fn codes_films(&self) -> bool {
        self.opened.films.is_some()
    }

    pub fn standing(&self) -> Standing {
        self.opened.standing
    }

    pub fn modifiers(&self, size: Size, depth: Depth) -> Result<Vec<u64>> {
        let _ = self.opened.sharing()?;
        let extent = extent_of(size)?;

        Ok(self
            .opened
            .told_modifiers(&depth.to_show())
            .into_iter()
            .map(|told| told.drm_format_modifier)
            .filter(|modifier| self.opened.can_export(depth, *modifier, extent))
            .collect())
    }

    pub fn lent(&self, size: Size, depth: Depth, modifiers: &[u64]) -> Result<DmaBuf> {
        Image::to_show(&self.opened, extent_of(size)?, modifiers, depth)?.exported(size, depth)
    }

    pub fn modifiers_in_yuv(&self, size: Size, format: u32) -> Result<Vec<u64>> {
        let mut ways = self.ways_in_yuv(size, format)?;

        ways.as_one_picture.append(&mut ways.as_two);
        Ok(ways.as_one_picture)
    }

    pub(crate) fn ways_in_yuv(&self, size: Size, format: u32) -> Result<WaysInYuv> {
        let written = InTwoPlanes::of_code(format).ok_or(Error::Format { format })?;
        let _ = self.opened.sharing()?;
        let extent = extent_of(size)?;
        let extents = [extent, extent_of_the_colour(extent)?];

        if !self.opened.writes_planes {
            return Ok(WaysInYuv {
                written,
                as_one_picture: Vec::new(),
                as_two: Vec::new(),
            });
        }

        let of_a_plane = written.planes.map(|format| Shared {
            format,
            usage: vk::ImageUsageFlags::STORAGE,
            features: vk::FormatFeatureFlags::STORAGE_IMAGE,
            external: vk::ExternalMemoryFeatureFlags::EXPORTABLE,
            seen_by_the_plane: None,
        });
        let of_both = Shared {
            format: written.whole,
            usage: vk::ImageUsageFlags::STORAGE,
            features: vk::FormatFeatureFlags::empty(),
            external: vk::ExternalMemoryFeatureFlags::EXPORTABLE,
            seen_by_the_plane: Some(written.planes),
        };
        let [mut of_light, mut of_colour] = of_a_plane
            .each_ref()
            .map(|shared| self.opened.told_modifiers(shared));

        let can_be_written = taken_by_both(&of_light, &of_colour);

        let as_one_picture: Vec<u64> = self
            .opened
            .told_modifiers(&of_both)
            .into_iter()
            .filter(|told| told.drm_format_modifier_plane_count == InTwoPlanes::COUNT)
            .map(|told| told.drm_format_modifier)
            .filter(|modifier| can_be_written.contains(modifier))
            .filter(|modifier| self.opened.shares(&of_both, *modifier, extent))
            .collect();

        for ((told, shared), extent) in [&mut of_light, &mut of_colour]
            .into_iter()
            .zip(&of_a_plane)
            .zip(extents)
        {
            told.retain(|told| {
                let modifier = told.drm_format_modifier;

                !as_one_picture.contains(&modifier)
                    && shares_a_memory(self.opened.sharing_of(shared, modifier, extent))
            });
        }

        let as_two = taken_by_both(&of_light, &of_colour)
            .into_iter()
            .filter(|modifier| {
                Parted::lies_in_one_memory(&self.opened, extents, written, *modifier)
            })
            .collect();

        Ok(WaysInYuv {
            written,
            as_one_picture,
            as_two,
        })
    }

    pub fn modifiers_to_part(&self, size: Size, depth: Depth) -> Result<Vec<u64>> {
        let seen = self.taken_in(&Shared {
            format: depth.format(),
            usage: vk::ImageUsageFlags::SAMPLED,
            features: vk::FormatFeatureFlags::SAMPLED_IMAGE,
            external: vk::ExternalMemoryFeatureFlags::IMPORTABLE,
            seen_by_the_plane: None,
        });
        let mut modifiers = self.modifiers(size, depth)?;

        modifiers.retain(|modifier| {
            seen.iter()
                .any(|told| told.drm_format_modifier == *modifier)
        });
        Ok(modifiers)
    }

    pub fn lent_in_yuv(&self, size: Size, format: u32, modifiers: &[u64]) -> Result<Rc<Parted>> {
        let ways = self.ways_in_yuv(size, format)?;
        let wanted = |offered: &[u64]| -> Vec<u64> {
            modifiers
                .iter()
                .copied()
                .filter(|modifier| offered.contains(modifier))
                .collect()
        };

        let [as_one_picture, as_two] = [&ways.as_one_picture, &ways.as_two].map(|way| wanted(way));

        let parted = if as_one_picture.is_empty() {
            Parted::of_two_pictures(&self.opened, size, ways.written, &as_two)
        } else {
            Parted::of_one_picture(&self.opened, size, ways.written, &as_one_picture)
        };

        parted.map(Rc::new)
    }

    pub fn layouts(&self) -> Vec<Layout> {
        let mut layouts = self.layouts_for(
            vk::ImageUsageFlags::SAMPLED,
            vk::FormatFeatureFlags::SAMPLED_IMAGE,
        );

        layouts.extend(self.layouts_in_yuv());
        layouts
    }

    fn layouts_in_yuv(&self) -> Vec<Layout> {
        InTwoPlanes::ALL
            .iter()
            .flat_map(|written| {
                let [of_light, of_colour] = written.planes.map(|format| {
                    self.taken_in(&Shared {
                        format,
                        usage: vk::ImageUsageFlags::SAMPLED,
                        features: vk::FormatFeatureFlags::SAMPLED_IMAGE
                            | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR,
                        external: vk::ExternalMemoryFeatureFlags::IMPORTABLE,
                        seen_by_the_plane: None,
                    })
                });

                taken_by_both(&of_light, &of_colour)
                    .into_iter()
                    .map(|modifier| Layout {
                        format: written.code,
                        modifier,
                        planes: InTwoPlanes::COUNT,
                    })
            })
            .collect()
    }

    pub fn layouts_to_draw_on(&self) -> Vec<Layout> {
        let mut layouts = self.layouts_for(USE_OF_PAPER, vk::FormatFeatureFlags::COLOR_ATTACHMENT);

        layouts.retain(|layout| {
            Drawn::ALL
                .iter()
                .any(|drawn| drawn.code == layout.format && Depth::of_vk(drawn.format).is_some())
        });
        layouts
    }

    fn layouts_for(
        &self,
        usage: vk::ImageUsageFlags,
        features: vk::FormatFeatureFlags,
    ) -> Vec<Layout> {
        Drawn::ALL
            .iter()
            .flat_map(|drawn| {
                self.taken_in(&Shared {
                    format: drawn.format,
                    usage,
                    features,
                    external: vk::ExternalMemoryFeatureFlags::IMPORTABLE,
                    seen_by_the_plane: None,
                })
                .into_iter()
                .map(|told| Layout {
                    format: drawn.code,
                    modifier: told.drm_format_modifier,
                    planes: told.drm_format_modifier_plane_count,
                })
            })
            .collect()
    }

    fn taken_in(&self, shared: &Shared) -> Vec<vk::DrmFormatModifierPropertiesEXT> {
        const SMALLEST: vk::Extent2D = vk::Extent2D {
            width: 1,
            height: 1,
        };

        if self.opened.sharing.is_none() {
            return Vec::new();
        }

        let mut taken = self.opened.told_modifiers(shared);

        taken.retain(|told| {
            self.opened
                .shares(shared, told.drm_format_modifier, SMALLEST)
        });
        taken
    }
}

fn taken_by_both(
    of_light: &[vk::DrmFormatModifierPropertiesEXT],
    of_colour: &[vk::DrmFormatModifierPropertiesEXT],
) -> Vec<u64> {
    let whole =
        |told: &&vk::DrmFormatModifierPropertiesEXT| told.drm_format_modifier_plane_count == 1;

    of_light
        .iter()
        .filter(whole)
        .map(|told| told.drm_format_modifier)
        .filter(move |modifier| {
            of_colour
                .iter()
                .filter(whole)
                .any(|told| told.drm_format_modifier == *modifier)
        })
        .collect()
}

fn shares_a_memory(told: vk::ExternalMemoryFeatureFlags) -> bool {
    told.contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
        && !told.contains(vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY)
}

fn can_export_sync_fd(loaded: &Loaded, physical: vk::PhysicalDevice) -> bool {
    let asked = vk::PhysicalDeviceExternalSemaphoreInfo::default()
        .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
    let mut told = vk::ExternalSemaphoreProperties::default();

    unsafe {
        loaded
            .raw
            .get_physical_device_external_semaphore_properties(physical, &asked, &mut told);
    }

    told.external_semaphore_features
        .contains(vk::ExternalSemaphoreFeatureFlags::EXPORTABLE)
}

fn families_of(loaded: &Loaded, physical: vk::PhysicalDevice) -> Vec<vk::QueueFamilyProperties> {
    unsafe {
        loaded
            .raw
            .get_physical_device_queue_family_properties(physical)
    }
}

fn can_write_planes(loaded: &Loaded, physical: vk::PhysicalDevice) -> bool {
    unsafe { loaded.raw.get_physical_device_features(physical) }
        .shader_storage_image_extended_formats
        == vk::TRUE
}

fn family_that_films(families: &[vk::QueueFamilyProperties], writes_planes: bool) -> Option<u32> {
    (0..)
        .zip(families)
        .find(|(_, told)| told.queue_flags.contains(vk::QueueFlags::VIDEO_ENCODE_KHR))
        .map(|(family, _)| family)
        .filter(|_| writes_planes)
}

fn families_to_open(draws: u32, films: Option<u32>) -> impl Iterator<Item = u32> {
    iter::once(draws).chain(films.filter(move |films| *films != draws))
}

pub(crate) fn extent_of(size: Size) -> Result<vk::Extent2D> {
    match (u32::try_from(size.width), u32::try_from(size.height)) {
        (Ok(width @ 1..), Ok(height @ 1..)) => Ok(vk::Extent2D { width, height }),
        _ => Err(Error::NoSuchSize {
            width: size.width,
            height: size.height,
        }),
    }
}

#[cfg(test)]
mod tests {
    use ash::vk;

    use super::{families_to_open, family_that_films, shares_a_memory, taken_by_both};

    #[test]
    fn a_family_that_draws_and_films_is_opened_once() {
        let opened = |draws, films| families_to_open(draws, films).collect::<Vec<_>>();

        assert_eq!(opened(0, Some(3)), [0, 3]);
        assert_eq!(opened(2, Some(2)), [2]);
        assert_eq!(opened(1, None), [1]);
    }

    #[test]
    fn a_card_films_only_where_it_codes_and_writes_the_planes_of_a_film() {
        let family = |flags| vk::QueueFamilyProperties::default().queue_flags(flags);
        let draws = family(vk::QueueFlags::GRAPHICS);
        let draws_and_codes = family(vk::QueueFlags::GRAPHICS | vk::QueueFlags::VIDEO_ENCODE_KHR);
        let codes = family(vk::QueueFlags::VIDEO_ENCODE_KHR);

        assert_eq!(family_that_films(&[draws, codes], true), Some(1));
        assert_eq!(family_that_films(&[draws_and_codes], true), Some(0));
        assert_eq!(family_that_films(&[draws, codes], false), None);
        assert_eq!(family_that_films(&[draws], true), None);
    }

    #[test]
    fn yuv_is_taken_in_the_layouts_that_both_its_planes_have_without_more_beside_them() {
        let told = |modifier, planes| {
            vk::DrmFormatModifierPropertiesEXT::default()
                .drm_format_modifier(modifier)
                .drm_format_modifier_plane_count(planes)
        };
        let of_light = [told(0, 1), told(1, 1), told(2, 2), told(3, 1)];
        let of_colour = [told(3, 1), told(2, 1), told(1, 2), told(0, 1), told(4, 1)];

        assert_eq!(taken_by_both(&of_light, &of_colour), [0, 3]);
    }

    #[test]
    fn planes_lie_in_one_memory_only_where_each_need_not_have_its_own() {
        const OUT: vk::ExternalMemoryFeatureFlags = vk::ExternalMemoryFeatureFlags::EXPORTABLE;
        const IN: vk::ExternalMemoryFeatureFlags = vk::ExternalMemoryFeatureFlags::IMPORTABLE;
        const ALONE: vk::ExternalMemoryFeatureFlags =
            vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY;

        assert!(shares_a_memory(OUT | IN));

        for told in [
            IN,
            OUT | IN | ALONE,
            vk::ExternalMemoryFeatureFlags::empty(),
        ] {
            assert!(!shares_a_memory(told), "{told:?}", told = told.as_raw());
        }
    }
}
