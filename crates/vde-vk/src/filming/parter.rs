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

pub(crate) struct Parter {
    pass: Pass,
    pub done: vk::Semaphore,
    planes: Vec<Image>,
    coded: vk::Extent2D,
    pub part: Part,
    opened: Rc<Opened>,
}

impl Parter {
    pub fn new(opened: &Rc<Opened>, coded: vk::Extent2D, part: Part) -> Result<Self> {
        let planes = PLANES
            .iter()
            .map(|(format, _, smaller)| {
                let extent = vk::Extent2D {
                    width: coded.width / smaller,
                    height: coded.height / smaller,
                };
                let asked = described(extent)
                    .format(*format)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::STORAGE | vk::ImageUsageFlags::TRANSFER_SRC);

                Image::created(
                    opened,
                    extent,
                    asked,
                    vk::MemoryAllocateInfo::default(),
                    vk::ComponentSwizzle::IDENTITY,
                )
            })
            .collect::<Result<_>>()?;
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

    pub fn parts(&mut self, picture: &Image, lent_to: u32, into: vk::Image) -> VkResult<()> {
        self.pass.chooses(picture, &self.planes);
        self.write(picture, lent_to, into)?;

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.pass.commands)];
        let done = [vk::SemaphoreSubmitInfo::default()
            .semaphore(self.done)
            .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];

        let asked = vk::SubmitInfo2::default()
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(&done);

        unsafe {
            self.opened
                .raw
                .queue_submit2(self.opened.queue, &[asked], vk::Fence::null())
        }
    }

    fn write(&self, picture: &Image, lent_to: u32, into: vk::Image) -> VkResult<()> {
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
        turn(
            raw,
            commands,
            changes(written, sent).chain([
                Change {
                    from: borrows.to,
                    to: borrows.from,
                    ..borrows
                },
                Change {
                    image: into,
                    range: WHOLE,
                    from: unused,
                    to: filled,
                },
            ]),
        );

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
                raw.cmd_copy_image(
                    commands,
                    plane.raw,
                    vk::ImageLayout::GENERAL,
                    into,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[whole],
                );
            }
        }

        unsafe { raw.end_command_buffer(commands) }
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
