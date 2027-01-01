#[cfg(any(test, feature = "stand-ins"))]
mod stand_in;

use std::{cell::RefCell, mem, ops::Range, os::fd::OwnedFd, rc::Rc, slice};

use ash::{prelude::VkResult, vk};
use vde_core::{DmaBuf, PlaneLayout, Size};

use crate::{
    device::{Device, Opened, extent_of},
    error::{Error, Op, Result},
    memory::{For, Image, InTwoPlanes, LentBytes, Mapped, extent_of_the_colour, known_as},
    painter::Change,
};

const BYTES_BETWEEN_ROWS: u32 = 256;
const BYTES_BETWEEN_PLANES: u32 = 4096;
const SMALLEST_LENGTH: usize = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    AnotherGpu,
    TheProcessor,
}

pub(crate) struct PlaneInRows {
    pub laid_out: PlaneLayout,
    pub bytes_of_a_texel: u32,
    extent: vk::Extent2D,
    pixels_to_a_row: u32,
}

pub(crate) struct InRows {
    pub planes: Vec<PlaneInRows>,
    length: usize,
}

pub struct Original {
    planes: Vec<Image>,
    size: Size,
    format: u32,
}

enum Bytes {
    Lent(LentBytes),
    Mapped(Mapped),
}

#[derive(Default)]
struct Taking {
    is_under_way: bool,
    was_ever: bool,
    told_by: vk::Semaphore,
    held: Option<Rc<Original>>,
}

pub struct Parcel {
    bytes: Bytes,
    pool: vk::CommandPool,
    commands: vk::CommandBuffer,
    finished: vk::Fence,
    taking: RefCell<Taking>,
    opened: Rc<Opened>,
}

impl PlaneInRows {
    pub fn rows(&self, rows: &Range<u32>) -> Range<u32> {
        let last = self.extent.height;
        let start = (rows.start / self.pixels_to_a_row).min(last);

        start..rows.end.div_ceil(self.pixels_to_a_row).clamp(start, last)
    }

    pub const fn place_of_row(&self, row: u32) -> usize {
        let PlaneLayout { offset, stride } = self.laid_out;

        offset as usize + row as usize * stride as usize
    }

    fn copied(&self, rows: &Range<u32>) -> Option<vk::BufferImageCopy> {
        let rows = self.rows(rows);

        (!rows.is_empty()).then(|| {
            vk::BufferImageCopy::default()
                .buffer_offset(self.place_of_row(rows.start) as u64)
                .buffer_row_length(self.laid_out.stride / self.bytes_of_a_texel)
                .image_offset(vk::Offset3D {
                    y: rows.start.cast_signed(),
                    ..vk::Offset3D::default()
                })
                .image_extent(vk::Extent3D {
                    width: self.extent.width,
                    height: rows.end - rows.start,
                    depth: 1,
                })
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
        })
    }
}

impl InRows {
    pub fn of(size: Size, format: u32) -> Result<Self> {
        let extent = extent_of(size)?;
        let mut rows = Self {
            planes: Vec::new(),
            length: 0,
        };

        if let Some(written) = InTwoPlanes::of_code(format) {
            let bytes_of_a_sample = written.bits.div_ceil(8);

            rows.add(extent, bytes_of_a_sample, 1)?;
            rows.add(extent_of_the_colour(extent)?, 2 * bytes_of_a_sample, 2)?;
        } else {
            rows.add(extent, known_as(format)?.bytes_of_a_pixel(), 1)?;
        }

        Ok(rows)
    }

    fn add(
        &mut self,
        extent: vk::Extent2D,
        bytes_of_a_texel: u32,
        pixels_to_a_row: u32,
    ) -> Result<()> {
        let too_long = || Error::NoCommonLayout;

        let offset = u32::try_from(self.length)
            .ok()
            .and_then(|length| length.checked_next_multiple_of(BYTES_BETWEEN_PLANES))
            .ok_or_else(too_long)?;
        let stride = extent
            .width
            .checked_mul(bytes_of_a_texel)
            .and_then(|bytes| bytes.checked_next_multiple_of(BYTES_BETWEEN_ROWS))
            .ok_or_else(too_long)?;

        self.length = offset as usize + stride as usize * extent.height as usize;
        self.planes.push(PlaneInRows {
            laid_out: PlaneLayout { offset, stride },
            bytes_of_a_texel,
            extent,
            pixels_to_a_row,
        });
        Ok(())
    }

    fn length_to_keep(&self) -> usize {
        let step = (self.length.next_power_of_two() / 8).max(SMALLEST_LENGTH);

        self.length.next_multiple_of(step)
    }
}

impl Original {
    pub fn over(device: &Device, drawn: &DmaBuf) -> Result<Rc<Self>> {
        let opened = &device.opened;
        let written = InTwoPlanes::of_code(drawn.format);
        let (modifier, extent) = (drawn.modifier, extent_of(drawn.size)?);

        let is_copied_out_of = match written {
            Some(written) => written
                .planes
                .iter()
                .all(|format| opened.copies_out_of(*format, modifier, extent)),
            None => opened.copies_out_of(known_as(drawn.format)?.format, modifier, extent),
        };

        if !is_copied_out_of {
            return Err(Error::CopiesNothing { modifier });
        }

        let planes = match written {
            Some(written) => Image::planes_to_copy_from(opened, drawn, written)?.into(),
            None => vec![Image::to_copy_from(opened, drawn)?],
        };

        Ok(Rc::new(Self {
            planes,
            size: drawn.size,
            format: drawn.format,
        }))
    }
}

impl Parcel {
    pub fn new(device: &Device, size: Size, format: u32, reader: Reader) -> Result<Self> {
        let opened = &device.opened;
        let length = InRows::of(size, format)?.length_to_keep();

        let bytes = match reader {
            Reader::AnotherGpu => Bytes::Lent(LentBytes::of(opened, length)?),
            Reader::TheProcessor => Bytes::Mapped(Mapped::of(opened, length, For::ReadingBack)?),
        };

        let mut parcel = Self {
            bytes,
            pool: vk::CommandPool::null(),
            commands: vk::CommandBuffer::null(),
            finished: vk::Fence::null(),
            taking: RefCell::default(),
            opened: Rc::clone(opened),
        };

        parcel.prepare().map_err(Op::CreatingABuffer.failed())?;
        Ok(parcel)
    }

    fn prepare(&mut self) -> VkResult<()> {
        let raw = &self.opened.raw;
        let pool = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(self.opened.family);

        self.pool = unsafe { raw.create_command_pool(&pool, None) }?;

        let commands = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .command_buffer_count(1);

        self.commands = unsafe { raw.allocate_command_buffers(&commands) }?[0];
        self.finished = unsafe { raw.create_fence(&vk::FenceCreateInfo::default(), None) }?;
        Ok(())
    }

    pub const fn reader(&self) -> Reader {
        match self.bytes {
            Bytes::Lent(_) => Reader::AnotherGpu,
            Bytes::Mapped(_) => Reader::TheProcessor,
        }
    }

    pub const fn length(&self) -> usize {
        match &self.bytes {
            Bytes::Lent(lent) => lent.length,
            Bytes::Mapped(mapped) => mapped.length,
        }
    }

    pub fn fits(&self, size: Size, format: u32) -> bool {
        const MOST_TIMES_TOO_LONG: usize = 2;

        InRows::of(size, format).is_ok_and(|rows| {
            rows.length <= self.length()
                && self.length() <= rows.length_to_keep() * MOST_TIMES_TOO_LONG
        })
    }

    pub fn is_done(&self) -> bool {
        !self.taking.borrow().is_under_way
            || unsafe { self.opened.raw.get_fence_status(self.finished) } != Ok(false)
    }

    pub fn takes(&self, from: &Rc<Original>, rows: Range<u32>) -> Result<Option<OwnedFd>> {
        let laid = InRows::of(from.size, from.format)?;

        if laid.length > self.length() {
            return Err(Error::OtherSize);
        }

        let mut taking = self.taking.borrow_mut();

        self.wait_for(&mut taking)?;
        self.record(from, &laid, &rows, taking.was_ever)
            .map_err(Op::SendingAPicture.failed())?;
        taking.held = Some(Rc::clone(from));

        let done = self
            .submit(&mut taking)
            .map_err(Op::SendingAPicture.failed())?;

        if !self.opened.tells_when_done() {
            self.wait_for(&mut taking)?;
        }

        Ok(done)
    }

    pub fn wait(&self) -> Result<()> {
        self.wait_for(&mut self.taking.borrow_mut())
    }

    pub fn lent(&self, size: Size, format: u32) -> Result<DmaBuf> {
        let Bytes::Lent(lent) = &self.bytes else {
            return Err(Error::LendsNoRows);
        };

        Ok(DmaBuf {
            memory: lent.file()?,
            memory_of_colour: None,
            size,
            format,
            modifier: DmaBuf::LINEAR,
            planes: InRows::of(size, format)?
                .planes
                .iter()
                .map(|plane| plane.laid_out)
                .collect(),
        })
    }

    pub(crate) fn read<T>(&self, reads: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
        let Bytes::Mapped(mapped) = &self.bytes else {
            return Err(Error::LendsNoRows);
        };
        let mut taking = self.taking.borrow_mut();

        self.wait_for(&mut taking)?;
        reads(mapped.bytes())
    }

    fn raw_bytes(&self) -> vk::Buffer {
        match &self.bytes {
            Bytes::Lent(lent) => lent.raw,
            Bytes::Mapped(mapped) => mapped.raw,
        }
    }

    fn wait_for(&self, taking: &mut Taking) -> Result<()> {
        if mem::take(&mut taking.is_under_way) {
            unsafe {
                self.opened
                    .raw
                    .wait_for_fences(slice::from_ref(&self.finished), true, u64::MAX)
            }
            .map_err(Op::WaitingForTheGpu.failed())?;
        }

        taking.held = None;
        Ok(())
    }

    fn record(
        &self,
        from: &Original,
        laid: &InRows,
        rows: &Range<u32>,
        was_filled: bool,
    ) -> VkResult<()> {
        let opened = &self.opened;
        let (raw, commands) = (&opened.raw, self.commands);
        let lent = (
            vk::ImageLayout::GENERAL,
            opened.stages_that_read_pictures(),
            vk::AccessFlags2::NONE,
            opened.family_of_the_others(),
        );
        let read = (
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_READ,
            opened.family,
        );
        let turns = |from_state, to_state| -> Vec<Change> {
            from.planes
                .iter()
                .map(|plane| Change {
                    image: plane.raw,
                    from: from_state,
                    to: to_state,
                })
                .collect()
        };
        let once = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

        unsafe {
            raw.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            raw.begin_command_buffer(commands, &once)?;
        }

        if was_filled {
            self.hand_over(Handing::ToUs);
        }

        Change::record(&turns(lent, read), raw, commands);

        for (plane, laid) in from.planes.iter().zip(&laid.planes) {
            if let Some(part) = laid.copied(rows) {
                unsafe {
                    raw.cmd_copy_image_to_buffer(
                        commands,
                        plane.raw,
                        read.0,
                        self.raw_bytes(),
                        &[part],
                    );
                }
            }
        }

        Change::record(&turns(read, lent), raw, commands);
        self.hand_over(Handing::ToTheReader);

        unsafe { raw.end_command_buffer(commands) }
    }

    fn hand_over(&self, handing: Handing) {
        let ours = (
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_WRITE,
            self.opened.family,
        );
        let theirs = match self.reader() {
            Reader::AnotherGpu => (
                vk::PipelineStageFlags2::NONE,
                vk::AccessFlags2::NONE,
                self.opened.family_of_the_others(),
            ),
            Reader::TheProcessor => (
                vk::PipelineStageFlags2::HOST,
                vk::AccessFlags2::HOST_READ,
                self.opened.family,
            ),
        };

        let (from, to) = match handing {
            Handing::ToUs => (theirs, ours),
            Handing::ToTheReader => (ours, theirs),
        };

        let barriers = [vk::BufferMemoryBarrier2::default()
            .buffer(self.raw_bytes())
            .size(vk::WHOLE_SIZE)
            .src_stage_mask(from.0)
            .src_access_mask(from.1)
            .src_queue_family_index(from.2)
            .dst_stage_mask(to.0)
            .dst_access_mask(to.1)
            .dst_queue_family_index(to.2)];
        let asked = vk::DependencyInfo::default().buffer_memory_barriers(&barriers);

        unsafe {
            self.opened.raw.cmd_pipeline_barrier2(self.commands, &asked);
        }
    }

    fn submit(&self, taking: &mut Taking) -> VkResult<Option<OwnedFd>> {
        let raw = &self.opened.raw;
        let done = self.opened.made_to_tell()?;
        let last = mem::replace(&mut taking.told_by, done.unwrap_or_default());

        unsafe { raw.destroy_semaphore(last, None) };

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.commands)];
        let signalled: Vec<_> = done
            .into_iter()
            .map(|done| {
                vk::SemaphoreSubmitInfo::default()
                    .semaphore(done)
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            })
            .collect();

        let asked = [vk::SubmitInfo2::default()
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(&signalled)];

        unsafe {
            raw.reset_fences(slice::from_ref(&self.finished))?;
            raw.queue_submit2(self.opened.queue, &asked, self.finished)?;
        }

        taking.is_under_way = true;
        taking.was_ever = true;
        done.map_or(Ok(None), |done| self.opened.told_by(done))
    }
}

impl Drop for Parcel {
    fn drop(&mut self) {
        let _ = self.wait();
        let raw = &self.opened.raw;

        unsafe {
            raw.destroy_semaphore(self.taking.borrow().told_by, None);
            raw.destroy_fence(self.finished, None);
            raw.destroy_command_pool(self.pool, None);
        }
    }
}

#[derive(Clone, Copy)]
enum Handing {
    ToUs,
    ToTheReader,
}

#[cfg(test)]
mod tests {
    use vde_core::{DmaBuf, PlaneLayout, Size};

    use super::{InRows, SMALLEST_LENGTH};
    use crate::Error;

    fn size(width: i32, height: i32) -> Size {
        Size { width, height }
    }

    fn laid_out(size: Size, format: u32) -> Vec<(u32, u32)> {
        InRows::of(size, format)
            .unwrap()
            .planes
            .iter()
            .map(|plane| {
                let PlaneLayout { offset, stride } = plane.laid_out;

                (offset, stride)
            })
            .collect()
    }

    #[test]
    fn rows_begin_where_every_card_can_read_them() {
        for (at, format, wanted) in [
            (size(1, 1), DmaBuf::XRGB8888, vec![(0, 256)]),
            (size(64, 3), DmaBuf::XRGB8888, vec![(0, 256)]),
            (size(65, 3), DmaBuf::ARGB2101010, vec![(0, 512)]),
            (size(33, 3), DmaBuf::ABGR16161616F, vec![(0, 512)]),
            (
                size(1920, 1080),
                DmaBuf::NV12,
                vec![(0, 2048), (2_211_840, 2048)],
            ),
            (size(130, 10), DmaBuf::P010, vec![(0, 512), (8192, 512)]),
        ] {
            assert_eq!(laid_out(at, format), wanted, "{at:?} {format:#x}");
        }
    }

    #[test]
    fn the_rows_of_the_colour_are_those_that_share_a_pixel_with_the_rows_of_the_light() {
        let film = InRows::of(size(64, 20), DmaBuf::NV12).unwrap();
        let [light, colour] = &film.planes[..] else {
            panic!("a film has two planes");
        };

        for (rows, of_light, of_colour) in [
            (0..u32::MAX, 0..20, 0..10),
            (3..4, 3..4, 1..2),
            (3..5, 3..5, 1..3),
            (19..20, 19..20, 9..10),
            (30..40, 20..20, 10..10),
        ] {
            assert_eq!(light.rows(&rows), of_light, "{rows:?}");
            assert_eq!(colour.rows(&rows), of_colour, "{rows:?}");
        }
    }

    #[test]
    fn memory_is_kept_in_steps_so_that_a_window_that_grows_seldom_needs_more() {
        let kept = |width, height| {
            InRows::of(size(width, height), DmaBuf::XRGB8888)
                .unwrap()
                .length_to_keep()
        };

        assert_eq!(kept(1, 1), SMALLEST_LENGTH);
        assert_eq!(kept(1920, 1080), kept(1920, 1000));
        assert!(kept(3840, 2160) < 3840 * 4 * 2160 * 9 / 8);
    }

    #[test]
    fn what_is_unknown_or_longer_than_any_offset_is_refused() {
        assert!(matches!(
            InRows::of(size(4, 4), 7),
            Err(Error::Format { format: 7 })
        ));
        assert!(matches!(
            InRows::of(size(i32::MAX, 4), DmaBuf::XRGB8888),
            Err(Error::NoCommonLayout)
        ));
        assert!(matches!(
            InRows::of(size(5, 4), DmaBuf::NV12),
            Err(Error::OddSize { .. })
        ));
    }
}
