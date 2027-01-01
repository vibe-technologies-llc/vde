use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    time::Duration,
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use vde_color::Display;
use vde_core::{DmaBuf, Layout, Rect};
use vde_render::{Canvas, Onto, Paper, Renderer, Scene};

use crate::{
    error::{Error, Result},
    shell::{Buffer, Capture},
};

const MOST_IDLE: usize = 4;

struct Easel {
    canvas: Canvas,
    onto: Onto,
    display: Display,
    reads_back: bool,
    drew_for: Option<u64>,
}

struct Taking {
    capture: Capture,
    easel: Easel,
    done: Option<OwnedFd>,
    changed: Vec<Rect>,
    shown: Duration,
}

#[derive(Default)]
pub struct Captures {
    idle: Vec<Easel>,
    papers: HashMap<u64, Rc<Paper>>,
    taking: Vec<Taking>,
}

impl Captures {
    pub fn take(&mut self, capture: Capture, scene: &Scene, shown: Duration, renderer: &Renderer) {
        match self.begun(&capture, scene, renderer) {
            Ok((easel, done)) => self.taking.push(Taking {
                changed: easel.canvas.changed().to_vec(),
                capture,
                easel,
                done,
                shown,
            }),

            Err(error) => {
                tracing::debug!(
                    error = &error as &dyn std::error::Error,
                    "a picture of the screen was not taken"
                );
                capture.has_failed();
            }
        }
    }

    pub fn fail(self) {
        for taking in self.taking {
            taking.capture.has_failed();
        }
    }

    pub fn forget(&mut self, drawn: u64) {
        self.papers.remove(&drawn);
    }

    pub fn drawing(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.taking
            .iter()
            .filter_map(|taking| taking.done.as_ref().map(AsFd::as_fd))
    }

    pub fn hand_over(&mut self) {
        let done = self
            .taking
            .extract_if(.., |taking| taking.done.as_ref().is_none_or(is_reached));

        for Taking {
            capture,
            mut easel,
            changed,
            shown,
            ..
        } in done
        {
            easel.canvas.gives_back_what_was_lent();

            let written = match &capture.buffer {
                Buffer::Drawn(_) => true,
                Buffer::Written(buffer) => matches!(
                    easel
                        .canvas
                        .read()
                        .map(|read| read.map(|read| buffer.write(read))),
                    Ok(Some(Ok(())))
                ),
            };

            if written {
                let session = capture.session();
                let follows = session.is_some() && easel.drew_for == session;

                for other in &mut self.idle {
                    other.drew_for = other.drew_for.filter(|drew_for| Some(*drew_for) != session);
                }

                easel.drew_for = session;
                capture.was_taken(shown, follows.then_some(changed.as_slice()));
            } else {
                easel.drew_for = None;
                capture.has_failed();
            }

            if self.idle.len() == MOST_IDLE {
                self.idle.remove(0);
            }

            self.idle.push(easel);
        }
    }

    fn begun(
        &mut self,
        capture: &Capture,
        scene: &Scene,
        renderer: &Renderer,
    ) -> Result<(Easel, Option<OwnedFd>)> {
        let mut easel = self.easel(capture, renderer)?;

        let done = match &capture.buffer {
            Buffer::Written(_) => easel.canvas.draw_to_read(scene)?,

            Buffer::Drawn(drawn) => {
                let paper = match self.papers.get(&drawn.number) {
                    Some(paper) => Rc::clone(paper),

                    None => {
                        let paper = paper_over(&drawn.memory, renderer)?;

                        self.papers.insert(drawn.number, Rc::clone(&paper));
                        paper
                    }
                };

                easel.canvas.draw_onto(scene, &paper)?
            }
        };

        Ok((easel, done))
    }

    fn easel(&mut self, capture: &Capture, renderer: &Renderer) -> Result<Easel> {
        let depth = capture.buffer.depth().ok_or_else(|| {
            Error::Render(vde_render::Error::Vulkan(vde_vk::Error::Format {
                format: capture.buffer.format_code(),
            }))
        })?;
        let onto = Onto {
            size: capture.size(),
            depth,
            turn: capture.turn,
        };
        let display = capture.colours.clone();
        let reads_back = matches!(capture.buffer, Buffer::Written(_));

        let fits = |easel: &Easel| {
            (easel.onto, &easel.display, easel.reads_back) == (onto, &display, reads_back)
        };
        let is_its_own = |easel: &Easel| easel.drew_for == capture.session();

        let known = self
            .idle
            .iter()
            .position(|easel| fits(easel) && is_its_own(easel))
            .or_else(|| self.idle.iter().position(fits));

        if let Some(at) = known {
            return Ok(self.idle.swap_remove(at));
        }

        let canvas = if reads_back {
            renderer.canvas_to_read(onto, &display)?
        } else {
            renderer.canvas_for_papers(onto, &display)?
        };

        Ok(Easel {
            canvas,
            onto,
            display,
            reads_back,
            drew_for: None,
        })
    }
}

fn paper_over(memory: &DmaBuf, renderer: &Renderer) -> Result<Rc<Paper>> {
    let layout = Layout {
        format: memory.format,
        modifier: memory.modifier,
        planes: memory.planes.len() as u32,
    };

    if !renderer.layouts_to_draw_on().contains(&layout) {
        return Err(Error::LayoutNotDrawnOn {
            format: layout.format,
            modifier: layout.modifier,
        });
    }

    Ok(renderer.paper(memory)?)
}

fn is_reached(fence: &OwnedFd) -> bool {
    let mut polled = [PollFd::from_borrowed_fd(fence.as_fd(), PollFlags::IN)];

    poll(&mut polled, Some(&Timespec::default())) != Ok(0)
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use vde_core::{PlaneLayout, Size};

    use super::*;

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_capture_into_memory_laid_out_for_another_card_fails_before_the_card_is_asked_for_it() {
        const OF_NO_CARD: u64 = 0x00ff_ffff_ffff_fff0;

        let renderer = Renderer::open_to_draw().unwrap();
        let memory = DmaBuf {
            memory: File::open("/dev/null").unwrap().into(),
            memory_of_colour: None,
            size: Size {
                width: 10,
                height: 10,
            },
            format: DmaBuf::XRGB8888,
            modifier: OF_NO_CARD,
            planes: vec![PlaneLayout {
                offset: 0,
                stride: 64,
            }],
        };

        assert!(matches!(
            paper_over(&memory, &renderer),
            Err(Error::LayoutNotDrawnOn {
                format: DmaBuf::XRGB8888,
                modifier: OF_NO_CARD,
            })
        ));
    }
}
