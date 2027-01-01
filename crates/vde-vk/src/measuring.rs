use std::{
    io::Cursor,
    mem,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    slice,
};

use ash::{prelude::VkResult, vk};
use vde_core::Seen;

use crate::{
    device::Opened,
    error::{Error, Op, Result},
    memory::{For, Mapped},
    painter::{Change, Use, waits},
    pipelines::{Alpha, Pipelines, Stored, Yuv},
    texture::Texture,
};

pub const LIGHT_STEPS: usize = 512;

const IN_LINEAR_LIGHT: f32 = 4.0;
const LENGTH: usize = LIGHT_STEPS * size_of::<u32>();
const MOST_LOOKS: [u32; 2] = [512, 288];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Written {
    Rgb(Stored),
    Yuv(Yuv),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasuredCurve {
    Pq,
    Linear,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Asked {
    into_rgb: [[f32; 4]; 3],
    into_light: [[f32; 4]; 3],
    origin: [f32; 2],
    across: [f32; 2],
    down: [f32; 2],
    looks: [u32; 2],
}

pub struct Gauge {
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pipelines: Rc<Pipelines>,
}

pub struct Gauging {
    sets: vk::DescriptorPool,
    set: vk::DescriptorSet,
    pool: vk::CommandPool,
    commands: vk::CommandBuffer,
    finished: vk::Fence,
    done: vk::Semaphore,
    told: Option<OwnedFd>,
    counts: Mapped,
    read: Mapped,
    held: Option<Rc<Texture>>,
    gauge: Rc<Gauge>,
    #[cfg(test)]
    clock: Option<cost::Clock>,
}

impl Asked {
    fn of(
        texture: &Texture,
        seen: Seen,
        written: &Written,
        curve: MeasuredCurve,
        rows: [[f32; 3]; 3],
    ) -> Self {
        let beside = |[one, two, three]: [[f32; 3]; 3], last: [f32; 3]| {
            let row = |[a, b, c]: [f32; 3], d| [a, b, c, d];

            [row(one, last[0]), row(two, last[1]), row(three, last[2])]
        };
        let (into_rgb, kind, [across, down]) = match written {
            Written::Rgb(Stored {
                alpha,
                black,
                stretch,
            }) => (
                beside(
                    [
                        [*stretch, 0.0, 0.0],
                        [0.0, *stretch, 0.0],
                        [0.0, 0.0, *stretch],
                    ],
                    [*black; 3],
                ),
                match alpha {
                    Alpha::Electrical => 0.0,
                    Alpha::Optical => 1.0,
                    Alpha::Straight => 2.0,
                },
                [0.0; 2],
            ),

            Written::Yuv(yuv) => (beside(yuv.rows, yuv.lifted), 3.0, yuv.colour_moved),
        };

        let asked_as = match curve {
            MeasuredCurve::Pq => kind,
            MeasuredCurve::Linear => kind + IN_LINEAR_LIGHT,
        };

        Self {
            into_rgb,
            into_light: beside(rows, [asked_as, across, down]),
            origin: seen.origin,
            across: seen.across,
            down: seen.down,
            looks: looks_at(texture.extent(), seen),
        }
    }

    const fn bytes(&self) -> &[u8; size_of::<Self>()] {
        unsafe { &*std::ptr::from_ref(self).cast() }
    }
}

impl Gauge {
    pub fn new(pipelines: &Rc<Pipelines>) -> Result<Rc<Self>> {
        if !pipelines.opened.computes {
            return Err(Error::MeasuresNothing);
        }

        let mut gauge = Self {
            set_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            pipelines: Rc::clone(pipelines),
        };

        gauge.build().map_err(Op::BeginningToMeasure.failed())?;
        Ok(Rc::new(gauge))
    }

    fn build(&mut self) -> VkResult<()> {
        const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/measure.spv"));

        let raw = &self.pipelines.opened.raw;
        let counts = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::COMPUTE)];
        let set = vk::DescriptorSetLayoutCreateInfo::default().bindings(&counts);

        self.set_layout = unsafe { raw.create_descriptor_set_layout(&set, None) }?;

        let sets = [self.set_layout, self.pipelines.picture_layout];
        let constants = [vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::COMPUTE,
            offset: 0,
            size: size_of::<Asked>() as u32,
        }];

        let laid_out = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&sets)
            .push_constant_ranges(&constants);

        self.layout = unsafe { raw.create_pipeline_layout(&laid_out, None) }?;

        let code = ash::util::read_spv(&mut Cursor::new(SPIRV))
            .map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let module = unsafe {
            raw.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
        }?;
        let asked = vk::ComputePipelineCreateInfo::default()
            .stage(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::COMPUTE)
                    .module(module)
                    .name(c"measured"),
            )
            .layout(self.layout);
        let built =
            unsafe { raw.create_compute_pipelines(vk::PipelineCache::null(), &[asked], None) };

        unsafe { raw.destroy_shader_module(module, None) };

        self.pipeline = built.map_err(|(_, error)| error)?[0];
        Ok(())
    }
}

impl Drop for Gauge {
    fn drop(&mut self) {
        let raw = &self.pipelines.opened.raw;

        unsafe {
            raw.destroy_pipeline(self.pipeline, None);
            raw.destroy_pipeline_layout(self.layout, None);
            raw.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

impl Gauging {
    pub fn new(gauge: &Rc<Gauge>) -> Result<Self> {
        let opened = &gauge.pipelines.opened;
        let mut gauging = Self {
            sets: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            pool: vk::CommandPool::null(),
            commands: vk::CommandBuffer::null(),
            finished: vk::Fence::null(),
            done: vk::Semaphore::null(),
            told: None,
            counts: Mapped::of(opened, LENGTH, For::Counting)?,
            read: Mapped::of(opened, LENGTH, For::ReadingBack)?,
            held: None,
            gauge: Rc::clone(gauge),
            #[cfg(test)]
            clock: None,
        };

        gauging.prepare().map_err(Op::BeginningToMeasure.failed())?;
        Ok(gauging)
    }

    pub fn measure(
        &mut self,
        texture: &Rc<Texture>,
        seen: Seen,
        written: &Written,
        curve: MeasuredCurve,
        into_light: [[f32; 3]; 3],
    ) -> Result<()> {
        if self.held.is_some() {
            return Err(Error::StillMeasuring);
        }

        if !texture.is_kept_by(self.opened()) {
            return Err(Error::ForeignPicture);
        }

        if texture.is_in_yuv() != matches!(written, Written::Yuv(_)) {
            return Err(Error::OtherPlanes);
        }

        self.record(
            texture,
            &Asked::of(texture, seen, written, curve, into_light),
        )
        .and_then(|()| self.submit(texture))
        .map_err(Op::Measuring.failed())
    }

    pub fn done(&self) -> Option<BorrowedFd<'_>> {
        self.told.as_ref().map(AsFd::as_fd)
    }

    pub fn counted(&mut self) -> Result<Option<Box<[u32; LIGHT_STEPS]>>> {
        if self.held.is_none() {
            return Ok(None);
        }

        let is_done = unsafe { self.opened().raw.get_fence_status(self.finished) }
            .map_err(Op::Measuring.failed())?;

        if !is_done {
            return Ok(None);
        }

        self.held = None;
        self.told = None;

        let mut counts = Box::new([0; LIGHT_STEPS]);

        for (count, bytes) in counts.iter_mut().zip(self.read.bytes().as_chunks::<4>().0) {
            *count = u32::from_ne_bytes(*bytes);
        }

        Ok(Some(counts))
    }

    fn opened(&self) -> &Rc<Opened> {
        &self.gauge.pipelines.opened
    }

    fn prepare(&mut self) -> VkResult<()> {
        let gauge = Rc::clone(&self.gauge);
        let opened = &gauge.pipelines.opened;
        let raw = &opened.raw;

        let room = [vk::DescriptorPoolSize {
            ty: vk::DescriptorType::STORAGE_BUFFER,
            descriptor_count: 1,
        }];
        let sets = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&room);

        self.sets = unsafe { raw.create_descriptor_pool(&sets, None) }?;

        let set = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.sets)
            .set_layouts(slice::from_ref(&gauge.set_layout));

        self.set = unsafe { raw.allocate_descriptor_sets(&set) }?[0];

        let counts = [vk::DescriptorBufferInfo {
            buffer: self.counts.raw,
            offset: 0,
            range: vk::WHOLE_SIZE,
        }];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(&counts);

        unsafe { raw.update_descriptor_sets(&[write], &[]) };

        let pool = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(opened.family);

        self.pool = unsafe { raw.create_command_pool(&pool, None) }?;

        let commands = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .command_buffer_count(1);

        self.commands = unsafe { raw.allocate_command_buffers(&commands) }?[0];
        self.finished = unsafe { raw.create_fence(&vk::FenceCreateInfo::default(), None) }?;
        Ok(())
    }

    fn record(&self, texture: &Texture, asked: &Asked) -> VkResult<()> {
        const LOOKS_OF_A_GROUP: u32 = 8;

        let raw = &self.opened().raw;
        let gauge = &self.gauge;
        let (borrows, gives_back) = self.turns_of(texture);
        let once = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        let whole = vk::BufferCopy {
            src_offset: 0,
            dst_offset: 0,
            size: LENGTH as u64,
        };
        let [across, down] = asked.looks;

        unsafe {
            raw.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            raw.begin_command_buffer(self.commands, &once)?;
        }

        #[cfg(test)]
        if let Some(clock) = &self.clock {
            clock.starts(raw, self.commands);
        }

        unsafe {
            raw.cmd_fill_buffer(self.commands, self.counts.raw, 0, vk::WHOLE_SIZE, 0);
        }

        waits(
            raw,
            self.commands,
            (
                vk::PipelineStageFlags2::ALL_TRANSFER,
                vk::AccessFlags2::TRANSFER_WRITE,
            ),
            (
                vk::PipelineStageFlags2::COMPUTE_SHADER,
                vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
            ),
        );
        Change::record(&borrows, raw, self.commands);

        unsafe {
            raw.cmd_bind_pipeline(
                self.commands,
                vk::PipelineBindPoint::COMPUTE,
                gauge.pipeline,
            );
            raw.cmd_bind_descriptor_sets(
                self.commands,
                vk::PipelineBindPoint::COMPUTE,
                gauge.layout,
                0,
                &[self.set, texture.set],
                &[],
            );
            raw.cmd_push_constants(
                self.commands,
                gauge.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                asked.bytes(),
            );
            raw.cmd_dispatch(
                self.commands,
                across.div_ceil(LOOKS_OF_A_GROUP),
                down.div_ceil(LOOKS_OF_A_GROUP),
                1,
            );
        }

        Change::record(&gives_back, raw, self.commands);
        waits(
            raw,
            self.commands,
            (
                vk::PipelineStageFlags2::COMPUTE_SHADER,
                vk::AccessFlags2::SHADER_STORAGE_WRITE,
            ),
            (
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::TRANSFER_READ,
            ),
        );

        unsafe {
            raw.cmd_copy_buffer(self.commands, self.counts.raw, self.read.raw, &[whole]);
        }

        waits(
            raw,
            self.commands,
            (
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::TRANSFER_WRITE,
            ),
            (vk::PipelineStageFlags2::HOST, vk::AccessFlags2::HOST_READ),
        );

        #[cfg(test)]
        if let Some(clock) = &self.clock {
            clock.stops(raw, self.commands);
        }

        unsafe { raw.end_command_buffer(self.commands) }
    }

    fn turns_of(&self, texture: &Texture) -> (Vec<Change>, Vec<Change>) {
        let family = self.opened().family;
        let read_by = |stage| -> Use {
            (
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                stage,
                vk::AccessFlags2::SHADER_SAMPLED_READ,
                family,
            )
        };
        let measured = read_by(vk::PipelineStageFlags2::COMPUTE_SHADER);
        let drawn = read_by(vk::PipelineStageFlags2::FRAGMENT_SHADER);
        let of_a_program: Use = (
            vk::ImageLayout::GENERAL,
            self.opened().stages_that_read_pictures(),
            vk::AccessFlags2::NONE,
            self.opened().family_of_the_others(),
        );

        let kept = |is_of_a_program| {
            if is_of_a_program { of_a_program } else { drawn }
        };
        let turns = |is_borrowed: bool| {
            texture
                .planes()
                .map(|(image, is_of_a_program)| {
                    let kept = kept(is_of_a_program);
                    let (from, to) = if is_borrowed {
                        (kept, measured)
                    } else {
                        (measured, kept)
                    };

                    Change { image, from, to }
                })
                .collect()
        };

        (turns(true), turns(false))
    }

    fn submit(&mut self, texture: &Rc<Texture>) -> VkResult<()> {
        let gauge = Rc::clone(&self.gauge);
        let opened = &gauge.pipelines.opened;
        let done = opened.made_to_tell()?;
        let last = mem::replace(&mut self.done, done.unwrap_or_default());

        unsafe { opened.raw.destroy_semaphore(last, None) };

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.commands)];
        let signalled: Vec<_> = done
            .into_iter()
            .map(|done| {
                vk::SemaphoreSubmitInfo::default()
                    .semaphore(done)
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            })
            .collect();

        let asked = vk::SubmitInfo2::default()
            .command_buffer_infos(&commands)
            .signal_semaphore_infos(&signalled);

        unsafe {
            opened.raw.reset_fences(slice::from_ref(&self.finished))?;
            opened
                .raw
                .queue_submit2(opened.queue, &[asked], self.finished)?;
        }

        self.held = Some(Rc::clone(texture));

        if let Some(done) = done {
            self.told = opened.told_by(done)?;

            let is_done_already = self.told.is_none();

            if is_done_already {
                unsafe {
                    opened
                        .raw
                        .wait_for_fences(slice::from_ref(&self.finished), true, u64::MAX)
                }?;
            }
        }

        Ok(())
    }
}

impl Drop for Gauging {
    fn drop(&mut self) {
        let raw = &self.gauge.pipelines.opened.raw;

        unsafe {
            if self.held.is_some() {
                let _ = raw.wait_for_fences(slice::from_ref(&self.finished), true, u64::MAX);
            }

            raw.destroy_semaphore(self.done, None);
            raw.destroy_fence(self.finished, None);
            raw.destroy_command_pool(self.pool, None);
            raw.destroy_descriptor_pool(self.sets, None);
        }
    }
}

fn looks_at(extent: vk::Extent2D, seen: Seen) -> [u32; 2] {
    let texels = |[across, down]: [f32; 2]| {
        (across * extent.width as f32).hypot(down * extent.height as f32)
    };
    let looks = |way, most| (texels(way).ceil() as u32).clamp(1, most);

    let [across, down] = MOST_LOOKS;

    [looks(seen.across, across), looks(seen.down, down)]
}

#[cfg(test)]
mod cost;

#[cfg(test)]
mod tests {
    use ash::vk;
    use vde_core::Seen;

    use super::{Asked, looks_at};

    #[test]
    fn what_is_asked_fits_what_every_card_takes() {
        const LEAST_A_CARD_TAKES: usize = 128;

        assert_eq!(size_of::<Asked>(), LEAST_A_CARD_TAKES);
    }

    #[test]
    fn a_large_picture_is_looked_at_no_more_often_than_a_smaller_one() {
        let looks = |width, height| looks_at(vk::Extent2D { width, height }, Seen::WHOLE);

        assert_eq!(looks(7680, 4320), [512, 288]);
        assert_eq!(looks(3840, 2160), [512, 288]);
        assert_eq!(looks(64, 48), [64, 48]);
        assert_eq!(looks(1, 1), [1, 1]);
    }

    #[test]
    fn a_picture_on_its_side_and_a_part_of_one_are_looked_at_by_what_is_seen_of_them() {
        let extent = vk::Extent2D {
            width: 400,
            height: 100,
        };
        let on_its_side = Seen {
            origin: [0.0, 1.0],
            across: [0.0, -1.0],
            down: [1.0, 0.0],
        };

        assert_eq!(looks_at(extent, on_its_side), [100, 288]);
        assert_eq!(
            looks_at(extent, Seen::WHOLE.cut([0.0, 0.5], [0.0, 1.0])),
            [200, 100]
        );
    }
}
