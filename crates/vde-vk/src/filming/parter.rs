use std::rc::Rc;

use ash::{prelude::VkResult, vk};

use crate::{
    device::Opened,
    error::{Op, Result},
    filming::{
        Change, left_to,
        pass::{Part, Pass},
        turn,
    },
    memory::{Image, InTwoPlanes, WHOLE, described},
};

const PLANES: [(vk::Format, vk::ImageAspectFlags, u32); 2] = [
    (vk::Format::R8_UNORM, vk::ImageAspectFlags::PLANE_0, 1),
    (vk::Format::R8G8_UNORM, vk::ImageAspectFlags::PLANE_1, 2),
];

#[derive(Clone, Copy)]
pub(crate) enum Planes {
    Coded(vk::Image),
    Read {
        into: vk::Buffer,
        finished: vk::Fence,
    },
}

pub(crate) struct Parter {
    pass: Pass,
    pub done: vk::Semaphore,
    planes: [Image; 2],
    coded: vk::Extent2D,
    pub part: Part,
    opened: Rc<Opened>,
}

impl Parter {
    pub fn new(opened: &Rc<Opened>, coded: vk::Extent2D, part: Part) -> Result<Self> {
        let plane = |(format, _, smaller): (vk::Format, vk::ImageAspectFlags, u32)| {
            let extent = vk::Extent2D {
                width: coded.width / smaller,
                height: coded.height / smaller,
            };
            let asked = described(extent)
                .format(format)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::TRANSFER_SRC);

            Image::created(
                opened,
                extent,
                asked,
                vk::MemoryAllocateInfo::default(),
                vk::ComponentSwizzle::IDENTITY,
            )
        };
        let [of_light, of_colour] = PLANES;

        let planes = [plane(of_light)?, plane(of_colour)?];
        let failed = Op::BeginningAFilm;
        let pass = Pass::new(opened, &InTwoPlanes::EIGHT).map_err(failed.failed())?;
        let done = unsafe {
            opened
                .raw
                .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
        }
        .map_err(failed.failed())?;

        Ok(Self {
            pass,
            done,
            planes,
            coded,
            part,
            opened: Rc::clone(opened),
        })
    }

    pub fn parts(&mut self, picture: &Image, lent_to: u32, into: Planes) -> VkResult<()> {
        self.pass
            .chooses(picture, self.planes.each_ref().map(|plane| plane.view));
        self.write(picture, lent_to, into)?;

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.pass.commands)];
        let done = [vk::SemaphoreSubmitInfo::default()
            .semaphore(self.done)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
        let (signalled, finished): (&[_], _) = match into {
            Planes::Coded(_) => (&done, vk::Fence::null()),
            Planes::Read { finished, .. } => (&[], finished),
        };

        let asked = vk::SubmitInfo2::default()
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(signalled);

        unsafe {
            self.opened
                .raw
                .queue_submit2(self.opened.queue, &[asked], finished)
        }
    }

    fn write(&self, picture: &Image, lent_to: u32, into: Planes) -> VkResult<()> {
        let raw = &self.opened.raw;
        let commands = self.pass.commands;
        let (nothing, written) = (self.pass.forgets(), self.pass.writes());
        let handed_over = left_to(lent_to);
        let sent = (
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_READ,
            self.opened.family,
        );
        let unused = (
            vk::ImageLayout::UNDEFINED,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::NONE,
            vk::QUEUE_FAMILY_IGNORED,
        );
        let filled = (
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::PipelineStageFlags2::COPY,
            vk::AccessFlags2::TRANSFER_WRITE,
            vk::QUEUE_FAMILY_IGNORED,
        );
        let changes = |from, to| {
            self.planes.iter().map(move |plane| Change {
                image: plane.raw,
                range: WHOLE,
                from,
                to,
            })
        };

        let borrows = Change {
            image: picture.raw,
            range: WHOLE,
            from: handed_over,
            to: self.pass.reads(),
        };

        self.pass.begins()?;
        turn(raw, commands, changes(nothing, written).chain([borrows]));

        self.pass.parts(&self.part, self.coded);

        let handed_back = Change {
            from: borrows.to,
            to: borrows.from,
            ..borrows
        };
        let filled_next = match into {
            Planes::Coded(into) => Some(Change {
                image: into,
                range: WHOLE,
                from: unused,
                to: filled,
            }),
            Planes::Read { .. } => None,
        };

        turn(
            raw,
            commands,
            changes(written, sent).chain([handed_back].into_iter().chain(filled_next)),
        );

        match into {
            Planes::Coded(into) => self.copies_to_be_coded(into),
            Planes::Read { into, .. } => self.copies_to_be_read(into),
        }

        unsafe { raw.end_command_buffer(commands) }
    }

    fn copies_to_be_coded(&self, into: vk::Image) {
        for (plane, (_, aspect, _)) in self.planes.iter().zip(PLANES) {
            let layers = |aspect| {
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(aspect)
                    .layer_count(1)
            };
            let whole = vk::ImageCopy::default()
                .src_subresource(layers(vk::ImageAspectFlags::COLOR))
                .dst_subresource(layers(aspect))
                .extent(plane.extent.into());

            unsafe {
                self.opened.raw.cmd_copy_image(
                    self.pass.commands,
                    plane.raw,
                    vk::ImageLayout::GENERAL,
                    into,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[whole],
                );
            }
        }
    }

    fn copies_to_be_read(&self, into: vk::Buffer) {
        let raw = &self.opened.raw;
        let mut from = 0;

        for plane in &self.planes {
            let whole = vk::BufferImageCopy::default()
                .buffer_offset(from)
                .image_extent(plane.extent.into())
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                });

            unsafe {
                raw.cmd_copy_image_to_buffer(
                    self.pass.commands,
                    plane.raw,
                    vk::ImageLayout::GENERAL,
                    into,
                    &[whole],
                );
            }

            from += u64::from(plane.extent.width) * u64::from(plane.extent.height);
        }

        let read = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];

        unsafe {
            raw.cmd_pipeline_barrier2(
                self.pass.commands,
                &vk::DependencyInfo::default().memory_barriers(&read),
            );
        }
    }
}

impl Drop for Parter {
    fn drop(&mut self) {
        let raw = &self.opened.raw;

        unsafe {
            let _ = raw.device_wait_idle();

            raw.destroy_semaphore(self.done, None);
        }
    }
}

#[cfg(test)]
mod tests;
