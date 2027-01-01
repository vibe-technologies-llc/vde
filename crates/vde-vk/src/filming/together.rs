use std::{rc::Rc, slice};

use ash::{prelude::VkResult, vk};
use vde_core::{DmaBuf, Rect, Size};

use crate::{
    Depth,
    device::{Device, Opened, extent_of},
    error::{Error, Op, Result},
    filming::{Change, Sheet, State, left_to, turn},
    memory::{Image, WHOLE},
};

pub struct Together {
    made: Sheet,
    size: Size,
    has_been_laid: bool,
    pool: vk::CommandPool,
    commands: vk::CommandBuffer,
    finished: vk::Fence,
    opened: Rc<Opened>,
}

impl Together {
    pub fn new(device: &Device, size: Size) -> Result<Self> {
        let opened = &device.opened;
        let image = Image::of_a_picture(opened, extent_of(size)?, Depth::Eight, false)?;

        let mut together = Self {
            made: Sheet {
                image,
                lent_to: opened.family,
                sent: None,
            },
            size,
            has_been_laid: false,
            pool: vk::CommandPool::null(),
            commands: vk::CommandBuffer::null(),
            finished: vk::Fence::null(),
            opened: Rc::clone(opened),
        };

        together.build().map_err(Op::BeginningAFilm.failed())?;
        Ok(together)
    }

    fn build(&mut self) -> VkResult<()> {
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

    pub const fn size(&self) -> Size {
        self.size
    }

    pub const fn made(&self) -> &Sheet {
        &self.made
    }

    pub fn piece(&self, picture: &DmaBuf) -> Result<Sheet> {
        Image::to_copy_from(&self.opened, picture).map(|image| Sheet {
            image,
            lent_to: vk::QUEUE_FAMILY_FOREIGN_EXT,
            sent: None,
        })
    }

    pub fn lay(&mut self, piece: &Sheet, from: Rect, to: Rect) -> Result<()> {
        let holds = |size: vk::Extent2D, part: Rect| {
            part.origin.x >= 0
                && part.origin.y >= 0
                && !part.is_empty()
                && part.right() <= size.width.cast_signed()
                && part.bottom() <= size.height.cast_signed()
        };

        if !holds(piece.image.extent, from) || !holds(self.made.image.extent, to) {
            return Err(Error::OtherSize);
        }

        self.record(piece, from, to).map_err(Op::Filming.failed())?;
        self.waits()?;
        self.has_been_laid = true;
        Ok(())
    }

    fn record(&self, piece: &Sheet, from: Rect, to: Rect) -> VkResult<()> {
        let raw = &self.opened.raw;
        let family = self.opened.family;
        let left: State = (
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags2::ALL_COMMANDS,
            vk::AccessFlags2::MEMORY_READ,
            family,
        );
        let never_used = (
            vk::ImageLayout::UNDEFINED,
            vk::PipelineStageFlags2::NONE,
            vk::AccessFlags2::NONE,
            family,
        );
        let written = (
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::PipelineStageFlags2::ALL_TRANSFER,
            vk::AccessFlags2::TRANSFER_WRITE,
            family,
        );
        let read = (
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::ALL_TRANSFER,
            vk::AccessFlags2::TRANSFER_READ,
            family,
        );
        let change = |image: &Image, from, to| Change {
            image: image.raw,
            range: WHOLE,
            from,
            to,
        };

        let stood = if self.has_been_laid { left } else { never_used };
        let once = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

        unsafe {
            raw.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            raw.begin_command_buffer(self.commands, &once)?;
        }

        let brought = piece.comes_up(raw, self.commands);

        turn(
            raw,
            self.commands,
            [
                change(&self.made.image, stood, written),
                change(&piece.image, brought, read),
            ],
        );

        if !self.has_been_laid {
            self.darkens();
        }

        self.copies(piece, from, to);
        turn(
            raw,
            self.commands,
            [
                change(&self.made.image, written, left),
                change(&piece.image, read, left_to(piece.lent_to)),
            ],
        );

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.commands)];
        let asked = [vk::SubmitInfo2::default().command_buffer_infos(&commands)];

        unsafe {
            raw.end_command_buffer(self.commands)?;
            raw.queue_submit2(self.opened.queue, &asked, self.finished)
        }
    }

    fn darkens(&self) {
        let black = vk::ClearColorValue {
            float32: [0.0, 0.0, 0.0, 1.0],
        };
        let cleared = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];

        unsafe {
            self.opened.raw.cmd_clear_color_image(
                self.commands,
                self.made.image.raw,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &black,
                &[WHOLE],
            );
            self.opened.raw.cmd_pipeline_barrier2(
                self.commands,
                &vk::DependencyInfo::default().memory_barriers(&cleared),
            );
        }
    }

    fn copies(&self, piece: &Sheet, from: Rect, to: Rect) {
        let layers = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1);
        let corner = |x, y, z| vk::Offset3D { x, y, z };
        let corners = |part: Rect| {
            [
                corner(part.origin.x, part.origin.y, 0),
                corner(part.right(), part.bottom(), 1),
            ]
        };

        if from.size == to.size {
            let as_it_is = vk::ImageCopy::default()
                .src_subresource(layers)
                .src_offset(corners(from)[0])
                .dst_subresource(layers)
                .dst_offset(corners(to)[0])
                .extent(vk::Extent3D {
                    width: from.size.width.cast_unsigned(),
                    height: from.size.height.cast_unsigned(),
                    depth: 1,
                });

            unsafe {
                self.opened.raw.cmd_copy_image(
                    self.commands,
                    piece.image.raw,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    self.made.image.raw,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[as_it_is],
                );
            }

            return;
        }

        let stretched = vk::ImageBlit::default()
            .src_subresource(layers)
            .src_offsets(corners(from))
            .dst_subresource(layers)
            .dst_offsets(corners(to));

        unsafe {
            self.opened.raw.cmd_blit_image(
                self.commands,
                piece.image.raw,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.made.image.raw,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[stretched],
                vk::Filter::LINEAR,
            );
        }
    }

    fn waits(&self) -> Result<()> {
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

        Ok(())
    }
}

impl Drop for Together {
    fn drop(&mut self) {
        let raw = &self.opened.raw;

        unsafe {
            let _ = raw.device_wait_idle();

            raw.destroy_fence(self.finished, None);
            raw.destroy_command_pool(self.pool, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::Together;
    use crate::{
        Correction, Curve, Cut, Depth, Fetcher, Half, Instance, LightKept, Onto, Painter,
        Pipelines, Priority, Quad, Stroke,
    };

    const SCREEN: Size = Size {
        width: 128,
        height: 64,
    };

    #[test]
    #[ignore = "needs a GPU"]
    fn two_screens_lie_where_they_are_told_to_and_what_is_between_them_is_black() {
        const AS_IT_IS: Correction = Correction {
            light: LightKept::InTheWorkingSpace,
            rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            curve: Curve::Srgb,
            glass: None,
        };
        const WHOLE: Cut = Cut {
            window: [0.0; 4],
            corner: 0.0,
            is_see_through: false,
        };
        const MADE: Size = Size {
            width: 128,
            height: 64,
        };

        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();

        let Some(device) = adapters
            .iter()
            .filter(|adapter| adapter.can_draw_the_desktop())
            .find_map(|adapter| instance.device(adapter, Priority::Ordinary).ok())
        else {
            return;
        };
        let pipelines = Pipelines::new(&device).unwrap();
        let modifiers = device.modifiers(SCREEN, Depth::Eight).unwrap();

        let mut painter = Painter::new(&pipelines, Onto::plain(SCREEN), &modifiers).unwrap();
        let white = Stroke::Quad(Quad {
            area: [0.0, 0.0, 128.0, 64.0],
            colour: [1.0, 1.0, 1.0, 1.0],
            ..Quad::default()
        });

        painter
            .paint(&[white], &AS_IT_IS, &WHOLE, Half::First)
            .unwrap();
        painter.pixels().unwrap();

        let mut together = Together::new(&device, MADE).unwrap();

        let piece = together
            .piece(&painter.exported(Half::First).unwrap())
            .unwrap();

        together
            .lay(&piece, Rect::new(0, 0, 48, 32), Rect::new(0, 0, 48, 32))
            .unwrap();
        together
            .lay(&piece, Rect::new(0, 0, 16, 16), Rect::new(80, 32, 48, 32))
            .unwrap();

        assert!(
            together
                .lay(&piece, Rect::new(100, 0, 48, 32), Rect::new(0, 0, 48, 32))
                .is_err()
        );

        let whole = Rect::new(0, 0, MADE.width, MADE.height);
        let mut fetcher = Fetcher::new(&device, MADE, whole, 30, MADE).unwrap();

        let (luma, _) = fetcher.fetch(together.made()).unwrap();
        let light = |x: usize, y: usize| luma[y * MADE.width as usize + x];

        assert_eq!((light(8, 8), light(47, 31)), (235, 235));
        assert_eq!((light(80, 32), light(127, 63)), (235, 235));
        assert_eq!((light(64, 8), light(8, 48), light(64, 48)), (16, 16, 16));
    }
}
