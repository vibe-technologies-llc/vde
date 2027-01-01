use std::{ffi::CStr, io::Cursor, rc::Rc, slice};

use ash::{prelude::VkResult, vk};

use crate::{
    device::Opened,
    filming::State,
    memory::{Image, InTwoPlanes},
};

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Part {
    pub origin: [f32; 2],
    pub step: [f32; 2],
    pub corner: [i32; 2],
    pub shown: [i32; 2],
    pub size: [i32; 2],
}

pub(crate) struct Pass {
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    sets: vk::DescriptorPool,
    set: vk::DescriptorSet,
    pool: vk::CommandPool,
    pub commands: vk::CommandBuffer,
    first: u32,
    opened: Rc<Opened>,
}

impl Part {
    const fn bytes(&self) -> &[u8; size_of::<Self>()] {
        unsafe { &*std::ptr::from_ref(self).cast() }
    }
}

impl Pass {
    pub fn new(opened: &Rc<Opened>, written: &InTwoPlanes) -> VkResult<Self> {
        let (entry, first) = if written.bits > 8 {
            (c"parted_deep", 3)
        } else {
            (c"parted", 1)
        };
        let mut pass = Self {
            sampler: vk::Sampler::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            sets: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            pool: vk::CommandPool::null(),
            commands: vk::CommandBuffer::null(),
            first,
            opened: Rc::clone(opened),
        };

        pass.build(entry)?;
        Ok(pass)
    }

    pub fn reads(&self) -> State {
        (
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::PipelineStageFlags2::COMPUTE_SHADER,
            vk::AccessFlags2::SHADER_SAMPLED_READ,
            self.opened.family,
        )
    }

    pub fn writes(&self) -> State {
        (
            vk::ImageLayout::GENERAL,
            vk::PipelineStageFlags2::COMPUTE_SHADER,
            vk::AccessFlags2::SHADER_STORAGE_WRITE,
            self.opened.family,
        )
    }

    pub fn forgets(&self) -> State {
        (
            vk::ImageLayout::UNDEFINED,
            vk::PipelineStageFlags2::COMPUTE_SHADER,
            vk::AccessFlags2::NONE,
            self.opened.family,
        )
    }

    fn build(&mut self, entry: &'static CStr) -> VkResult<()> {
        const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/film.spv"));

        let raw = &self.opened.raw;
        let sampler = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);

        self.sampler = unsafe { raw.create_sampler(&sampler, None) }?;

        let binding = |binding, kind| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
        };
        let bindings = [
            binding(0, vk::DescriptorType::COMBINED_IMAGE_SAMPLER),
            binding(self.first, vk::DescriptorType::STORAGE_IMAGE),
            binding(self.first + 1, vk::DescriptorType::STORAGE_IMAGE),
        ];
        let set = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);

        self.set_layout = unsafe { raw.create_descriptor_set_layout(&set, None) }?;

        let constants = [vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::COMPUTE,
            offset: 0,
            size: size_of::<Part>() as u32,
        }];
        let laid_out = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(slice::from_ref(&self.set_layout))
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
                    .name(entry),
            )
            .layout(self.layout);
        let built =
            unsafe { raw.create_compute_pipelines(vk::PipelineCache::null(), &[asked], None) };

        unsafe { raw.destroy_shader_module(module, None) };

        self.pipeline = built.map_err(|(_, error)| error)?[0];

        let room = [
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                descriptor_count: 1,
            },
            vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_IMAGE,
                descriptor_count: 2,
            },
        ];
        let sets = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&room);

        self.sets = unsafe { raw.create_descriptor_pool(&sets, None) }?;

        let asked = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.sets)
            .set_layouts(slice::from_ref(&self.set_layout));

        self.set = unsafe { raw.allocate_descriptor_sets(&asked) }?[0];

        let pool = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(self.opened.family);

        self.pool = unsafe { raw.create_command_pool(&pool, None) }?;

        let commands = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .command_buffer_count(1);

        self.commands = unsafe { raw.allocate_command_buffers(&commands) }?[0];
        Ok(())
    }

    pub fn chooses(&self, picture: &Image, planes: [vk::ImageView; 2]) {
        let seen = [vk::DescriptorImageInfo::default()
            .sampler(self.sampler)
            .image_view(picture.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let written = planes.map(|plane| {
            [vk::DescriptorImageInfo::default()
                .image_view(plane)
                .image_layout(vk::ImageLayout::GENERAL)]
        });
        let write = |binding, kind| {
            vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(binding)
                .descriptor_type(kind)
        };

        let writes = [
            write(0, vk::DescriptorType::COMBINED_IMAGE_SAMPLER).image_info(&seen),
            write(self.first, vk::DescriptorType::STORAGE_IMAGE).image_info(&written[0]),
            write(self.first + 1, vk::DescriptorType::STORAGE_IMAGE).image_info(&written[1]),
        ];

        unsafe { self.opened.raw.update_descriptor_sets(&writes, &[]) };
    }

    pub fn begins(&self) -> VkResult<()> {
        let once = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

        unsafe {
            self.opened
                .raw
                .reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            self.opened.raw.begin_command_buffer(self.commands, &once)
        }
    }

    pub fn parts(&self, part: &Part, film: vk::Extent2D) {
        const PIXELS_OF_A_GROUP: u32 = 16;

        let raw = &self.opened.raw;

        unsafe {
            raw.cmd_bind_pipeline(self.commands, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            raw.cmd_bind_descriptor_sets(
                self.commands,
                vk::PipelineBindPoint::COMPUTE,
                self.layout,
                0,
                &[self.set],
                &[],
            );
            raw.cmd_push_constants(
                self.commands,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                part.bytes(),
            );
            raw.cmd_dispatch(
                self.commands,
                film.width.div_ceil(PIXELS_OF_A_GROUP),
                film.height.div_ceil(PIXELS_OF_A_GROUP),
                1,
            );
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let raw = &self.opened.raw;

        unsafe {
            let _ = raw.device_wait_idle();

            raw.destroy_command_pool(self.pool, None);
            raw.destroy_descriptor_pool(self.sets, None);
            raw.destroy_pipeline(self.pipeline, None);
            raw.destroy_pipeline_layout(self.layout, None);
            raw.destroy_descriptor_set_layout(self.set_layout, None);
            raw.destroy_sampler(self.sampler, None);
        }
    }
}
