use std::{mem, os::fd::OwnedFd, rc::Rc, slice};

use ash::{prelude::VkResult, vk};
use vde_core::{DmaBuf, Size};

use crate::{
    device::{Device, Opened, extent_of},
    error::{Error, Op, Result},
    filming::{
        Change, Parted, Sheet, left_to,
        pass::{Part, Pass},
        turn,
    },
    memory::{InTwoPlanes, WHOLE},
};

pub struct Parting {
    pass: Pass,
    finished: vk::Fence,
    done: vk::Semaphore,
    is_under_way: bool,
    held: Option<(Rc<Sheet>, Rc<Parted>)>,
    written: &'static InTwoPlanes,
    of: Size,
    opened: Rc<Opened>,
}

impl Parting {
    pub fn new(device: &Device, of: Size, format: u32) -> Result<Self> {
        let opened = &device.opened;
        let written = InTwoPlanes::of_code(format).ok_or(Error::Format { format })?;
        let _ = extent_of(of.even())?;

        if !opened.writes_planes {
            return Err(Error::PartsNothing);
        }

        let failed = Op::BeginningAFilm;
        let pass = Pass::new(opened, written).map_err(failed.failed())?;
        let finished = unsafe {
            opened
                .raw
                .create_fence(&vk::FenceCreateInfo::default(), None)
        }
        .map_err(failed.failed())?;

        Ok(Self {
            pass,
            finished,
            done: vk::Semaphore::null(),
            is_under_way: false,
            held: None,
            written,
            of,
            opened: Rc::clone(opened),
        })
    }

    pub fn sheet(&self, picture: &DmaBuf) -> Result<Rc<Sheet>> {
        if picture.size != self.of {
            return Err(Error::OtherSize);
        }

        Sheet::lent(&self.opened, picture).map(Rc::new)
    }

    pub fn parts(&mut self, sheet: &Rc<Sheet>, onto: &Rc<Parted>) -> Result<Option<OwnedFd>> {
        if onto.size() != self.of.even() {
            return Err(Error::OtherSize);
        }

        if onto.written.code != self.written.code {
            return Err(Error::OtherFormat);
        }

        self.wait()?;
        self.held = Some((Rc::clone(sheet), Rc::clone(onto)));
        self.write(sheet, onto).map_err(Op::Filming.failed())
    }

    pub fn wait(&mut self) -> Result<()> {
        if mem::take(&mut self.is_under_way) {
            unsafe {
                self.opened
                    .raw
                    .wait_for_fences(slice::from_ref(&self.finished), true, u64::MAX)
            }
            .map_err(Op::WaitingForTheGpu.failed())?;
        }

        self.held = None;

        Ok(())
    }

    fn write(&mut self, sheet: &Sheet, onto: &Parted) -> VkResult<Option<OwnedFd>> {
        let raw = &self.opened.raw;
        let commands = self.pass.commands;
        let picture = &sheet.image;
        let handed_over = left_to(self.opened.family_of_the_others());
        let planes = |from, to| {
            onto.pictures().map(move |image| Change {
                image,
                range: WHOLE,
                from,
                to,
            })
        };

        self.pass.chooses(picture, onto.views());
        self.pass.begins()?;

        let borrows = Change {
            image: picture.raw,
            range: WHOLE,
            from: sheet.comes_up(raw, commands),
            to: self.pass.reads(),
        };

        turn(
            raw,
            commands,
            planes(self.pass.forgets(), self.pass.writes()).chain([borrows]),
        );
        self.pass.parts(&whole_of(self.of), onto.extent);
        turn(
            raw,
            commands,
            planes(self.pass.writes(), handed_over).chain([Change {
                from: borrows.to,
                to: left_to(sheet.lent_to),
                ..borrows
            }]),
        );
        unsafe { raw.end_command_buffer(commands) }?;
        self.submit()
    }

    fn submit(&mut self) -> VkResult<Option<OwnedFd>> {
        let raw = &self.opened.raw;
        let done = self.opened.made_to_tell()?;
        let last = mem::replace(&mut self.done, done.unwrap_or_default());

        unsafe { raw.destroy_semaphore(last, None) };

        let commands = [vk::CommandBufferSubmitInfo::default().command_buffer(self.pass.commands)];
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
            raw.reset_fences(slice::from_ref(&self.finished))?;
            raw.queue_submit2(self.opened.queue, &[asked], self.finished)?;
        }

        self.is_under_way = true;
        done.map_or(Ok(None), |done| self.opened.told_by(done))
    }
}

impl Drop for Parting {
    fn drop(&mut self) {
        let _ = self.wait();

        unsafe {
            self.opened.raw.destroy_fence(self.finished, None);
            self.opened.raw.destroy_semaphore(self.done, None);
        }
    }
}

fn whole_of(of: Size) -> Part {
    let size = of.even();
    let size = [size.width, size.height];

    Part {
        origin: [0.0; 2],
        step: [1.0 / of.width as f32, 1.0 / of.height as f32],
        corner: [0; 2],
        shown: size,
        size,
    }
}
