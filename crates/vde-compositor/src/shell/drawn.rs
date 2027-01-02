use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    sync::Arc,
};

use rustix::fs::{
    MemfdFlags, SealFlags, SeekFrom, fcntl_add_seals, fstat, makedev, memfd_create, seek,
};
use vde_core::{DeviceNumber, DmaBuf, Layout, PlaneLayout, Size};
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1::{self, Error as Fault, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_feedback_v1::{self, TrancheFlags, ZwpLinuxDmabufFeedbackV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::ClientId, protocol::wl_buffer::WlBuffer,
};

use super::{
    Shell,
    buffer::Buffer,
    surface::SurfaceId,
    tally::{Counted, Counts},
};

const MODIFIERS_SINCE: u32 = 3;
const FEEDBACK_SINCE: u32 = 4;

#[derive(Debug)]
pub struct Drawn {
    pub number: u64,
    pub memory: DmaBuf,
    _counted: Vec<Counted>,
}

#[derive(Debug)]
pub struct Advised {
    surface: Option<SurfaceId>,
    raw: ZwpLinuxDmabufFeedbackV1,
    gpu: Arc<Gpu>,
}

#[derive(Debug)]
pub struct Gpu {
    device: u64,
    layouts: Vec<Layout>,
    table: File,
}

impl Gpu {
    const BYTES_OF_AN_ENTRY: usize = 16;

    pub fn new(device: DeviceNumber, layouts: Vec<Layout>) -> io::Result<Self> {
        let layouts: Vec<_> = layouts.into_iter().take(u16::MAX.into()).collect();
        let table = File::from(memfd_create(
            "formats",
            MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
        )?);
        let entries: Vec<u8> = layouts
            .iter()
            .flat_map(|layout| {
                let mut entry = [0; Self::BYTES_OF_AN_ENTRY];

                entry[..4].copy_from_slice(&layout.format.to_ne_bytes());
                entry[8..].copy_from_slice(&layout.modifier.to_ne_bytes());
                entry
            })
            .collect();

        table.write_all_at(&entries, 0)?;
        fcntl_add_seals(
            &table,
            SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL,
        )?;

        Ok(Self {
            device: makedev(device.major, device.minor),
            layouts,
            table,
        })
    }

    fn tell(&self, feedback: &ZwpLinuxDmabufFeedbackV1, as_they_are: ShownAsTheyAre<'_>) {
        let device = self.device.to_ne_bytes().to_vec();
        let places_of = |is_meant: &dyn Fn(&Layout) -> bool| -> Vec<u8> {
            (0_u16..)
                .zip(&self.layouts)
                .filter(|(_, layout)| is_meant(layout))
                .flat_map(|(place, _)| place.to_ne_bytes())
                .collect()
        };
        let direct = places_of(&|layout| {
            !DmaBuf::is_yuv(layout.format)
                && as_they_are
                    .layouts
                    .contains(&(DmaBuf::opaque(layout.format), layout.modifier))
        });

        feedback.format_table(
            self.table.as_fd(),
            (self.layouts.len() * Self::BYTES_OF_AN_ENTRY) as u32,
        );
        feedback.main_device(device.clone());

        if !direct.is_empty() {
            let shown_by = as_they_are.by.unwrap_or(self.device);

            feedback.tranche_target_device(shown_by.to_ne_bytes().to_vec());
            feedback.tranche_flags(TrancheFlags::Scanout);
            feedback.tranche_formats(direct);
            feedback.tranche_done();
        }

        feedback.tranche_target_device(device);
        feedback.tranche_flags(TrancheFlags::empty());
        feedback.tranche_formats(places_of(&|_| true));
        feedback.tranche_done();
        feedback.done();
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ShownAsTheyAre<'a> {
    by: Option<u64>,
    layouts: &'a [(u32, u64)],
}

#[derive(Debug)]
struct Plane {
    counted: Option<Counted>,
    memory: OwnedFd,
    laid_out: PlaneLayout,
    modifier: u64,
}

#[derive(Debug, Default)]
pub struct Parts {
    planes: BTreeMap<u32, Plane>,
    is_used: bool,
    _counted: Option<Counted>,
}

pub type Assembled = HashMap<ZwpLinuxBufferParamsV1, Parts>;

struct LaidPlane {
    laid_out: PlaneLayout,
    rows: u64,
    length: u64,
}

impl LaidPlane {
    fn begins(&self) -> u64 {
        self.laid_out.offset.into()
    }

    fn ends(&self) -> u64 {
        self.begins() + u64::from(self.laid_out.stride) * self.rows
    }

    fn fits(&self) -> bool {
        self.ends() <= self.length
    }

    fn meets(&self, other: &Self) -> bool {
        self.begins() < other.ends() && other.begins() < self.ends()
    }

    const fn is_made_of(&self, bytes_of_a_texel: u32, texels: u32) -> bool {
        let PlaneLayout { offset, stride } = self.laid_out;

        offset.is_multiple_of(bytes_of_a_texel)
            && stride.is_multiple_of(bytes_of_a_texel)
            && stride as u64 >= bytes_of_a_texel as u64 * texels as u64
    }
}

fn found_wrong_in_yuv(
    [luma, colour]: [&LaidPlane; 2],
    size: Size,
    format: u32,
    are_rows_of_one_memory: bool,
) -> Option<(Fault, &'static str)> {
    let bytes_of_a_sample = if format == DmaBuf::NV12 { 1 } else { 2 };
    let width = size.width.unsigned_abs();
    let is_odd = [size.width, size.height]
        .iter()
        .any(|side| side.rem_euclid(2) != 0);

    let has_whole_rows = luma.is_made_of(bytes_of_a_sample, width)
        && colour.is_made_of(2 * bytes_of_a_sample, width / 2);

    if is_odd {
        Some((
            Fault::InvalidWlBuffer,
            "two pixels share a colour, so no side is odd",
        ))
    } else if !has_whole_rows {
        Some((
            Fault::InvalidWlBuffer,
            "a row of a plane does not hold its pixels",
        ))
    } else if are_rows_of_one_memory && luma.meets(colour) {
        Some((
            Fault::InvalidWlBuffer,
            "a plane does not lie within another",
        ))
    } else {
        None
    }
}

impl Parts {
    fn assembled(
        self,
        is_offered: impl Fn(&Layout) -> bool,
        size: Size,
        format: u32,
    ) -> Result<(DmaBuf, Vec<Counted>), (Fault, &'static str)> {
        let count = self.planes.len() as u32;
        let is_whole = count > 0 && self.planes.keys().copied().eq(0..count);
        let mut planes = self.planes.into_values();

        let Some(first) = planes.next().filter(|_| is_whole) else {
            return Err((Fault::Incomplete, "a plane is missing"));
        };

        if size.width <= 0 || size.height <= 0 {
            return Err((Fault::InvalidDimensions, "a picture is not empty"));
        }

        let modifier = first.modifier;
        let layout = Layout {
            format,
            modifier,
            planes: count,
        };

        if !is_offered(&layout) {
            return Err((Fault::InvalidFormat, "the format was not offered"));
        }

        let (length, inode) = measured(&first.memory)
            .map_err(|_| (Fault::InvalidWlBuffer, "the memory cannot be measured"))?;
        let is_yuv = DmaBuf::is_yuv(format);
        let rows = u64::from(size.height.unsigned_abs());

        let rows_of_the_others = if is_yuv { rows / 2 } else { 1 };
        let mut laid = vec![LaidPlane {
            laid_out: first.laid_out,
            rows,
            length,
        }];
        let mut counted: Vec<_> = first.counted.into_iter().collect();
        let mut memory_of_colour = None;

        for plane in planes {
            let (length, other) = measured(&plane.memory)
                .map_err(|_| (Fault::InvalidWlBuffer, "the memory cannot be measured"))?;
            let is_apart = other != inode;

            if plane.modifier != modifier || is_apart && !is_yuv {
                return Err((
                    Fault::InvalidWlBuffer,
                    "the planes are not of one memory and one layout",
                ));
            }

            laid.push(LaidPlane {
                laid_out: plane.laid_out,
                rows: rows_of_the_others,
                length,
            });

            if is_apart {
                memory_of_colour = Some(plane.memory);
                counted.extend(plane.counted);
            }
        }

        if !laid.iter().all(LaidPlane::fits) {
            return Err((Fault::OutOfBounds, "the picture leaves its memory"));
        }

        if let ([luma, colour], true) = (&laid[..], is_yuv) {
            let are_rows_of_one_memory = modifier == DmaBuf::LINEAR && memory_of_colour.is_none();
            let wrong = found_wrong_in_yuv([luma, colour], size, format, are_rows_of_one_memory);

            if let Some(wrong) = wrong {
                return Err(wrong);
            }
        }

        let whole = DmaBuf {
            memory: first.memory,
            memory_of_colour,
            size,
            format,
            modifier,
            planes: laid.iter().map(|plane| plane.laid_out).collect(),
        };

        Ok((whole, counted))
    }
}

fn measured(memory: &OwnedFd) -> io::Result<(u64, (u64, u64))> {
    let told = fstat(memory)?;
    let length = seek(memory, SeekFrom::End(0))?;

    Ok((length, (told.st_dev, told.st_ino)))
}

impl GlobalDispatch<ZwpLinuxDmabufV1, Arc<Gpu>> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpLinuxDmabufV1>,
        gpu: &Arc<Gpu>,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, Arc::clone(gpu));

        if raw.version() == MODIFIERS_SINCE {
            for layout in &gpu.layouts {
                raw.modifier(
                    layout.format,
                    (layout.modifier >> 32) as u32,
                    layout.modifier as u32,
                );
            }
        } else if raw.version() < FEEDBACK_SINCE {
            let mut formats: Vec<_> = gpu.layouts.iter().map(|layout| layout.format).collect();

            formats.dedup();

            for format in formats {
                raw.format(format);
            }
        }
    }
}

impl Dispatch<ZwpLinuxDmabufV1, Arc<Gpu>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        request: zwp_linux_dmabuf_v1::Request,
        gpu: &Arc<Gpu>,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_linux_dmabuf_v1::Request::CreateParams { params_id } => {
                let params = data.init(params_id, Arc::clone(gpu));
                let counted = shell.count(&params, Counts::BufferParams);

                shell.assembled.insert(
                    params,
                    Parts {
                        _counted: counted,
                        ..Parts::default()
                    },
                );
            }

            zwp_linux_dmabuf_v1::Request::GetDefaultFeedback { id } => {
                let raw = data.init(id, ());

                gpu.tell(&raw, ShownAsTheyAre::default());
                shell.advised.push(Advised {
                    surface: None,
                    raw,
                    gpu: Arc::clone(gpu),
                });
            }

            zwp_linux_dmabuf_v1::Request::GetSurfaceFeedback { id, surface } => {
                let raw = data.init(id, ());

                let Some(&surface) = surface.data::<SurfaceId>() else {
                    return;
                };

                gpu.tell(&raw, shell.shown_as_it_is(Some(surface)));
                shell.advised.push(Advised {
                    surface: Some(surface),
                    raw,
                    gpu: Arc::clone(gpu),
                });
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufFeedbackV1,
        _: zwp_linux_dmabuf_feedback_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpLinuxDmabufFeedbackV1, (): &()) {
        shell.advised.retain(|advised| advised.raw != *raw);
    }
}

impl Shell {
    pub fn shows_as_they_are(
        &mut self,
        screen: &str,
        layouts: impl Iterator<Item = (u32, u64)> + Clone,
    ) {
        if is_told_anew(&mut self.shown_as_they_are, screen, layouts) {
            let filling = self.filling.get(screen).copied();

            self.advise(|known| Some(known) == filling);
        }
    }

    pub fn shows_above(&mut self, screen: &str, layouts: impl Iterator<Item = (u32, u64)> + Clone) {
        if is_told_anew(&mut self.shown_above, screen, layouts) {
            let raised = self.raised.get(screen).copied();

            self.advise(|known| Some(known) == raised);
        }
    }

    pub fn may_be_raised(&mut self, screen: &str, surface: SurfaceId) {
        if self.raised.get(screen) == Some(&surface) {
            return;
        }

        let before = self.raised.insert(screen.to_owned(), surface);

        self.advise(|known| known == surface || Some(known) == before);
    }

    fn shown_as_it_is<'a>(&'a self, surface: Option<SurfaceId>) -> ShownAsTheyAre<'a> {
        let on = |known: &HashMap<String, SurfaceId>| {
            known
                .iter()
                .find(|(_, known)| Some(**known) == surface)
                .map(|(screen, _)| screen.clone())
        };

        let shown = |screen: String, known: &'a HashMap<String, Vec<(u32, u64)>>| {
            Some(ShownAsTheyAre {
                by: self.cards.device_of(&screen),
                layouts: known.get(&screen)?,
            })
        };

        on(&self.filling)
            .and_then(|screen| shown(screen, &self.shown_as_they_are))
            .or_else(|| shown(on(&self.raised)?, &self.shown_above))
            .unwrap_or_default()
    }

    pub(super) fn advise(&self, is_meant: impl Fn(SurfaceId) -> bool) {
        for Advised { surface, raw, gpu } in &self.advised {
            if surface.is_some_and(&is_meant) {
                gpu.tell(raw, self.shown_as_it_is(*surface));
            }
        }
    }

    pub(super) fn is_advised_by(&mut self, gpu: &Arc<Gpu>) {
        for advised in &mut self.advised {
            advised.gpu = Arc::clone(gpu);
        }

        self.advise_all_anew();
    }

    pub fn advise_all_anew(&self) {
        for Advised { surface, raw, gpu } in &self.advised {
            gpu.tell(raw, self.shown_as_it_is(*surface));
        }
    }

    pub(super) fn advise_what_fills(&mut self) {
        let filling: HashMap<String, SurfaceId> = self
            .screens
            .iter()
            .filter_map(|screen| {
                let name = &screen.shown.name;

                Some((name.clone(), self.what_fills(name)?))
            })
            .collect();

        if filling == self.filling {
            return;
        }

        let screen_of = |filling: &HashMap<String, SurfaceId>, surface: SurfaceId| {
            filling
                .iter()
                .find(|(_, known)| **known == surface)
                .map(|(screen, _)| screen.clone())
        };
        let before = std::mem::replace(&mut self.filling, filling);

        self.advise(|surface| screen_of(&self.filling, surface) != screen_of(&before, surface));
    }

    fn drawn(
        &mut self,
        raw: &ZwpLinuxBufferParamsV1,
        gpu: &Gpu,
        size: Size,
        format: u32,
        is_plain: bool,
    ) -> Option<Result<Buffer, (Fault, &'static str)>> {
        let parts = self.assembled.get_mut(raw)?;

        if parts.is_used {
            raw.post_error(Fault::AlreadyUsed, "a picture was made of this already");
            return None;
        }

        let counted = parts._counted.take();
        let parts = std::mem::replace(
            parts,
            Parts {
                is_used: true,
                _counted: counted,
                ..Parts::default()
            },
        );
        let made = if is_plain {
            parts.assembled(
                |layout| gpu.layouts.contains(layout) || self.cards.were_ever_named(layout),
                size,
                format,
            )
        } else {
            Err((
                Fault::InvalidWlBuffer,
                "a picture is neither turned nor interlaced",
            ))
        };

        Some(made.map(|(memory, counted)| {
            Buffer::Drawn(Arc::new(Drawn {
                number: self.next_number(),
                memory,
                _counted: counted,
            }))
        }))
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, Arc<Gpu>> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwpLinuxBufferParamsV1,
        request: zwp_linux_buffer_params_v1::Request,
        gpu: &Arc<Gpu>,
        handle: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        const MOST_PLANES: u32 = 4;

        match request {
            zwp_linux_buffer_params_v1::Request::Add {
                fd,
                plane_idx,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
            } => {
                let counted = shell.count(raw, Counts::Files);
                let Some(parts) = shell.assembled.get_mut(raw) else {
                    return;
                };
                let plane = Plane {
                    counted,
                    memory: fd,
                    laid_out: PlaneLayout { offset, stride },
                    modifier: u64::from(modifier_hi) << 32 | u64::from(modifier_lo),
                };

                if parts.is_used {
                    raw.post_error(Fault::AlreadyUsed, "a picture was made of this already");
                } else if plane_idx >= MOST_PLANES {
                    raw.post_error(Fault::PlaneIdx, "a picture has no more than four planes");
                } else if parts.planes.insert(plane_idx, plane).is_some() {
                    raw.post_error(Fault::PlaneSet, "the plane is there already");
                }
            }

            zwp_linux_buffer_params_v1::Request::Create {
                width,
                height,
                format,
                flags,
            } => {
                let is_plain = flags.into_result().is_ok_and(|flags| flags.is_empty());
                let size = Size { width, height };

                match shell.drawn(raw, gpu, size, format, is_plain) {
                    None => {}

                    Some(Ok(buffer)) => {
                        let made =
                            client.create_resource::<WlBuffer, _, Self>(handle, 1, Some(buffer));

                        if let Ok(made) = made {
                            raw.created(&made);
                        }
                    }

                    Some(Err((
                        fault @ (Fault::Incomplete | Fault::InvalidDimensions | Fault::OutOfBounds),
                        why,
                    ))) => raw.post_error(fault, why),
                    Some(Err(_)) => raw.failed(),
                }
            }

            zwp_linux_buffer_params_v1::Request::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                flags,
            } => {
                let is_plain = matches!(flags, WEnum::Value(flags) if flags.is_empty());
                let made = shell.drawn(raw, gpu, Size { width, height }, format, is_plain);

                if let Some(Err((fault, why))) = made {
                    raw.post_error(fault, why);
                }

                data.init(buffer_id, made.and_then(Result::ok));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpLinuxBufferParamsV1, _: &Arc<Gpu>) {
        shell.assembled.remove(raw);
    }
}

fn is_told_anew(
    told: &mut HashMap<String, Vec<(u32, u64)>>,
    screen: &str,
    layouts: impl Iterator<Item = (u32, u64)> + Clone,
) -> bool {
    let is_known = told
        .get(screen)
        .is_some_and(|known| known.iter().copied().eq(layouts.clone()));

    if !is_known {
        told.insert(screen.to_owned(), layouts.collect());
    }

    !is_known
}
