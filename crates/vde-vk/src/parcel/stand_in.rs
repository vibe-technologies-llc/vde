use std::{os::fd::OwnedFd, rc::Rc};

use ash::vk;
use vde_core::{DmaBuf, Layout, PlaneLayout, Size};

use crate::{
    device::{Device, Opened, extent_of},
    error::{Op, Result},
    filming::{Change, State, all_of, at_once, left_to, turn},
    memory::{
        For, Image, InTwoPlanes, Mapped, PLANES, WHOLE, described, extent_of_the_colour, external,
        known_as, told_of,
    },
};

struct Made {
    memory: OwnedFd,
    planes: Vec<PlaneLayout>,
}

impl Device {
    pub fn draws_as_a_program(
        &self,
        size: Size,
        layout: Layout,
        planes: &[Vec<u8>],
    ) -> Result<DmaBuf> {
        let opened = &self.opened;
        let Layout {
            format, modifier, ..
        } = layout;
        let extent = extent_of(size)?;

        let whole = |memory, memory_of_colour, planes| DmaBuf {
            memory,
            memory_of_colour,
            size,
            format,
            modifier,
            planes,
        };

        if let Some(written) = InTwoPlanes::of_code(format) {
            let [of_light, of_colour] = written.planes;

            let light = made(opened, extent, of_light, (modifier, 1), &planes[0])?;
            let colour = made(
                opened,
                extent_of_the_colour(extent)?,
                of_colour,
                (modifier, 1),
                &planes[1],
            )?;

            return Ok(whole(
                light.memory,
                Some(colour.memory),
                [light.planes, colour.planes].concat(),
            ));
        }

        let known = known_as(format)?;
        let made = made(
            opened,
            extent,
            known.format,
            (modifier, layout.planes),
            &planes[0],
        )?;

        Ok(whole(made.memory, None, made.planes))
    }
}

fn made(
    opened: &Rc<Opened>,
    extent: vk::Extent2D,
    format: vk::Format,
    (modifier, count): (u64, u32),
    bytes: &[u8],
) -> Result<Made> {
    let modifiers = [modifier];
    let mut external = external();
    let mut laid_out =
        vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
    let mut exported = vk::ExportMemoryAllocateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);

    let asked = described(extent)
        .format(format)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
        .push_next(&mut external)
        .push_next(&mut laid_out);
    let image = Image::created(
        opened,
        extent,
        asked,
        vk::MemoryAllocateInfo::default().push_next(&mut exported),
        vk::ComponentSwizzle::IDENTITY,
    )?;
    let mut sent = Mapped::of(opened, bytes.len(), For::Sending)?;

    sent.bytes_mut().copy_from_slice(bytes);

    let nothing: State = (
        vk::ImageLayout::UNDEFINED,
        vk::PipelineStageFlags2::NONE,
        vk::AccessFlags2::NONE,
        opened.family,
    );
    let written: State = (
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::PipelineStageFlags2::COPY,
        vk::AccessFlags2::TRANSFER_WRITE,
        opened.family,
    );
    let change = |from, to| Change {
        image: image.raw,
        range: WHOLE,
        from,
        to,
    };

    at_once(opened, |raw, commands| {
        turn(raw, commands, [change(nothing, written)]);

        unsafe {
            raw.cmd_copy_buffer_to_image(
                commands,
                sent.raw,
                image.raw,
                written.0,
                &[all_of(&image)],
            );
        }

        turn(
            raw,
            commands,
            [change(written, left_to(opened.family_of_the_others()))],
        );
    })
    .map_err(Op::SendingAPicture.failed())?;

    Ok(Made {
        memory: image.file()?,
        planes: PLANES
            .into_iter()
            .take(count as usize)
            .map(|plane| told_of(image.laid_out(plane), 0))
            .collect::<Result<_>>()?,
    })
}
