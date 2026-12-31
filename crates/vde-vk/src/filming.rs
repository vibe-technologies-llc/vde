mod coder;
mod parted;
mod parter;
mod parting;
mod pass;
#[cfg(any(test, feature = "stand-ins"))]
mod stand_in;
mod written;

use std::rc::Rc;

use ash::{prelude::VkResult, vk};
use vde_core::{DmaBuf, Rect, Size};

pub use crate::filming::{parted::Parted, parting::Parting};
use crate::{
    Depth,
    device::{Device, Opened, extent_of},
    error::{Error, Op, Result},
    filming::{coder::Coder, parter::Parter, pass::Part},
    memory::{For, Image, Mapped, WHOLE},
};

pub(crate) type State = (
    vk::ImageLayout,
    vk::PipelineStageFlags2,
    vk::AccessFlags2,
    u32,
);

#[derive(Clone, Copy)]
pub(crate) struct Change {
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    from: State,
    to: State,
}

pub struct Sheet {
    image: Image,
    lent_to: u32,
}

struct Held {
    sheet: Sheet,
    sent: Mapped,
    of: Size,
}

pub struct Filmer {
    parter: Parter,
    coder: Coder,
    of: Size,
    held: Option<Held>,
    opened: Rc<Opened>,
}

impl Filmer {
    pub fn new(device: &Device, of: Size, part: Rect, at_most_a_second: u32) -> Result<Self> {
        let opened = &device.opened;
        let part = within(of, part);

        let coder = Coder::new(opened, extent_of(part.size)?, at_most_a_second)?;

        Ok(Self {
            parter: Parter::new(opened, coder.plan.coded, part_of(of, part, coder.plan.size))?,
            coder,
            of,
            held: None,
            opened: Rc::clone(opened),
        })
    }

    pub fn looks_at(&mut self, of: Size, part: Rect) -> Result<()> {
        let _ = extent_of(of)?;

        self.of = of;
        self.parter.part = part_of(of, within(of, part), self.coder.plan.size);
        Ok(())
    }

    pub fn size(&self) -> Size {
        let vk::Extent2D { width, height } = self.coder.plan.size;

        Size {
            width: width.cast_signed(),
            height: height.cast_signed(),
        }
    }

    pub fn head(&self) -> &[u8] {
        &self.coder.head
    }

    pub fn sheet(&self, picture: &DmaBuf) -> Result<Sheet> {
        if picture.size != self.of {
            return Err(Error::OtherSize);
        }

        Sheet::lent(&self.opened, picture)
    }

    pub fn film(&mut self, sheet: &Sheet, is_key: bool) -> Result<&[u8]> {
        self.parter
            .parts(&sheet.image, sheet.lent_to, self.coder.picture.raw)
            .map_err(Op::Filming.failed())?;
        self.coder.encodes(self.parter.done, is_key)
    }

    pub fn film_pixels(&mut self, pixels: &[u8], is_key: bool) -> Result<&[u8]> {
        let of = self.of;
        let extent = extent_of(of)?;

        if pixels.len() != extent.width as usize * extent.height as usize * 4 {
            return Err(Error::OtherSize);
        }

        let held = match self.held.take().filter(|held| held.of == of) {
            Some(held) => held,
            None => Held::of(&self.opened, of, pixels.len())?,
        };
        let held = self.held.insert(held);

        held.sent.write(pixels);
        fill(&self.opened, &held.sheet.image, held.sent.raw)
            .map_err(Op::SendingAPicture.failed())?;
        self.parter
            .parts(
                &held.sheet.image,
                held.sheet.lent_to,
                self.coder.picture.raw,
            )
            .map_err(Op::Filming.failed())?;
        self.coder.encodes(self.parter.done, is_key)
    }
}

impl Held {
    fn of(opened: &Rc<Opened>, size: Size, length: usize) -> Result<Self> {
        let image = Image::of_a_picture(opened, extent_of(size)?, Depth::Eight, false)?;

        Ok(Self {
            sheet: Sheet {
                image,
                lent_to: opened.family,
            },
            sent: Mapped::of(opened, length, For::Sending)?,
            of: size,
        })
    }
}

impl Sheet {
    fn lent(opened: &Rc<Opened>, picture: &DmaBuf) -> Result<Self> {
        Image::of_a_program(opened, picture).map(|image| Self {
            image,
            lent_to: vk::QUEUE_FAMILY_FOREIGN_EXT,
        })
    }
}

fn fill(opened: &Opened, image: &Image, from: vk::Buffer) -> VkResult<()> {
    let nothing = (
        vk::ImageLayout::UNDEFINED,
        vk::PipelineStageFlags2::NONE,
        vk::AccessFlags2::NONE,
        opened.family,
    );
    let written = (
        vk::ImageLayout::GENERAL,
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
            raw.cmd_copy_buffer_to_image(commands, from, image.raw, written.0, &[all_of(image)]);
        }

        turn(raw, commands, [change(written, left_to(opened.family))]);
    })
}

fn all_of(image: &Image) -> vk::BufferImageCopy {
    vk::BufferImageCopy::default()
        .image_extent(image.extent.into())
        .image_subresource(vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
}

fn at_once(opened: &Opened, records: impl FnOnce(&ash::Device, vk::CommandBuffer)) -> VkResult<()> {
    let raw = &opened.raw;
    let pool = vk::CommandPoolCreateInfo::default().queue_family_index(opened.family);

    unsafe {
        raw.device_wait_idle()?;

        let pool = raw.create_command_pool(&pool, None)?;
        let commands = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .command_buffer_count(1);
        let commands = raw.allocate_command_buffers(&commands)?[0];
        let submitted = [vk::CommandBufferSubmitInfo::default().command_buffer(commands)];
        let asked = [vk::SubmitInfo2::default().command_buffer_infos(&submitted)];

        raw.begin_command_buffer(commands, &vk::CommandBufferBeginInfo::default())?;
        records(raw, commands);
        raw.end_command_buffer(commands)?;
        raw.queue_submit2(opened.queue, &asked, vk::Fence::null())?;
        raw.device_wait_idle()?;
        raw.destroy_command_pool(pool, None);
    }

    Ok(())
}

const fn left_to(family: u32) -> State {
    (
        vk::ImageLayout::GENERAL,
        vk::PipelineStageFlags2::NONE,
        vk::AccessFlags2::NONE,
        family,
    )
}

fn within(of: Size, part: Rect) -> Rect {
    let whole = Rect::new(0, 0, of.width, of.height);

    part.shared_with(&whole)
        .filter(|part| !part.is_empty())
        .unwrap_or(whole)
}

fn part_of(of: Size, part: Rect, film: vk::Extent2D) -> Part {
    const LOST_TO_BE_EVEN: i32 = 1;

    let size = [film.width.cast_signed(), film.height.cast_signed()];
    let taken = [part.size.width, part.size.height];
    let whole = [of.width as f32, of.height as f32];

    let fits = (0..size.len()).all(|along| taken[along] <= size[along] + LOST_TO_BE_EVEN);
    let pixels = if fits {
        1.0
    } else {
        (taken[0] as f32 / size[0] as f32).max(taken[1] as f32 / size[1] as f32)
    };
    let shown =
        [0, 1].map(|along| ((taken[along] as f32 / pixels).round() as i32).clamp(1, size[along]));

    Part {
        origin: [
            part.origin.x as f32 / whole[0],
            part.origin.y as f32 / whole[1],
        ],
        step: whole.map(|length| pixels / length),
        corner: [0, 1].map(|along| (size[along] - shown[along]) / 2),
        shown,
        size,
    }
}

fn turn(raw: &ash::Device, commands: vk::CommandBuffer, changes: impl IntoIterator<Item = Change>) {
    let barriers: Vec<_> = changes
        .into_iter()
        .map(|change| {
            let (old, before, wrote, from) = change.from;
            let (new, after, reads, to) = change.to;

            vk::ImageMemoryBarrier2::default()
                .image(change.image)
                .subresource_range(change.range)
                .old_layout(old)
                .new_layout(new)
                .src_stage_mask(before)
                .src_access_mask(wrote)
                .dst_stage_mask(after)
                .dst_access_mask(reads)
                .src_queue_family_index(from)
                .dst_queue_family_index(to)
        })
        .collect();

    unsafe {
        raw.cmd_pipeline_barrier2(
            commands,
            &vk::DependencyInfo::default().image_memory_barriers(&barriers),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs};

    use ash::vk;
    use vde_core::{Rect, Size};

    use super::{Filmer, part_of};
    use crate::{
        Correction, Curve, Cut, Depth, Half, Instance, LightKept, Onto, Painter, Pipelines, Quad,
        Stroke,
    };

    const SCREEN: Size = Size {
        width: 1280,
        height: 720,
    };

    fn films(part: Rect, pictures: usize) -> Option<(Size, Vec<Vec<u8>>, Vec<u8>)> {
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

        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();

        let device = adapters
            .iter()
            .filter(|adapter| adapter.can_draw_the_desktop())
            .find_map(|adapter| instance.device_that_films(adapter).ok())?;
        let pipelines = Pipelines::new(&device).unwrap();
        let modifiers = device.modifiers(SCREEN, Depth::Eight).unwrap();

        let mut painter = Painter::new(&pipelines, Onto::plain(SCREEN), &modifiers).unwrap();
        let mut filmer = Filmer::new(&device, SCREEN, part, 60).unwrap();

        let sheet = filmer
            .sheet(&painter.exported(Half::First).unwrap())
            .unwrap();
        let quad = |area, colour| {
            Stroke::Quad(Quad {
                area,
                colour,
                ..Quad::default()
            })
        };

        let coded = (0..pictures)
            .map(|at| {
                let across = at as f32 * 8.0;

                painter
                    .paint(
                        &[
                            quad([0.0, 0.0, 640.0, 720.0], [1.0, 0.0, 0.0, 1.0]),
                            quad([640.0, 0.0, 640.0, 720.0], [1.0, 1.0, 1.0, 1.0]),
                            quad([across, 300.0, 100.0, 100.0], [0.0, 0.0, 1.0, 1.0]),
                        ],
                        &AS_IT_IS,
                        &WHOLE,
                        Half::First,
                    )
                    .unwrap();
                painter.pixels().unwrap();
                filmer.film(&sheet, false).unwrap().to_vec()
            })
            .collect();

        Some((filmer.size(), coded, filmer.head().to_vec()))
    }

    fn kind_of(coded: &[u8]) -> u8 {
        const KIND: u8 = 0b1_1111;
        const BEGINS: [u8; 3] = [0, 0, 1];

        let at = coded
            .windows(BEGINS.len())
            .position(|bytes| bytes == BEGINS)
            .unwrap();

        coded[at + BEGINS.len()] & KIND
    }

    #[test]
    fn what_grew_since_the_film_began_is_made_smaller_and_lies_in_its_middle() {
        let film = vk::Extent2D {
            width: 800,
            height: 600,
        };
        let shown = |width, height| {
            let part = part_of(Size { width, height }, Rect::new(0, 0, width, height), film);

            (part.corner, part.shown)
        };

        assert_eq!(shown(801, 601), ([0, 0], [800, 600]));
        assert_eq!(shown(400, 300), ([200, 150], [400, 300]));
        assert_eq!(shown(1600, 600), ([0, 150], [800, 300]));
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_film_begins_with_a_whole_picture_and_goes_on_with_what_changed() {
        const WHOLE: u8 = 5;
        const CHANGED: u8 = 1;
        const SEQUENCE: u8 = 7;

        let Some((size, coded, head)) = films(Rect::new(0, 0, SCREEN.width, SCREEN.height), 130)
        else {
            return;
        };

        assert_eq!(size, SCREEN);
        assert_eq!(kind_of(&head), SEQUENCE);
        assert_eq!(kind_of(&coded[0]), WHOLE);
        assert_eq!(kind_of(&coded[1]), CHANGED);
        assert_eq!(kind_of(&coded[128]), WHOLE);
        assert!(coded[1].len() < coded[0].len());

        if let Some(kept) = env::var_os("KEEPS_THE_FILM") {
            fs::write(kept, [head, coded.concat()].concat()).unwrap();
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_part_is_filmed_in_its_own_size() {
        let Some((size, coded, head)) = films(Rect::new(600, 280, 101, 51), 3) else {
            return;
        };

        assert_eq!([size.width, size.height], [100, 50]);
        assert_eq!(coded.len(), 3);

        if let Some(kept) = env::var_os("KEEPS_THE_PART") {
            fs::write(kept, [head, coded.concat()].concat()).unwrap();
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn pixels_of_our_own_are_filmed_in_the_size_they_were_begun_in() {
        const WHOLE: u8 = 5;

        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();

        let Some(device) = adapters
            .iter()
            .filter(|adapter| adapter.can_draw_the_desktop())
            .find_map(|adapter| instance.device_that_films(adapter).ok())
        else {
            return;
        };
        let whole = Rect::new(0, 0, SCREEN.width, SCREEN.height);

        let mut filmer = Filmer::new(&device, SCREEN, whole, 30).unwrap();
        let pixels = vec![128; SCREEN.width as usize * SCREEN.height as usize * 4];

        let first = filmer.film_pixels(&pixels, false).unwrap().to_vec();
        let second = filmer.film_pixels(&pixels, false).unwrap().to_vec();

        assert_eq!(kind_of(&first), WHOLE);
        assert!(second.len() < first.len());
        assert!(filmer.film_pixels(&pixels[4..], false).is_err());
    }
}
