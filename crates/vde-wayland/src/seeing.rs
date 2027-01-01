use vde_protocol::client::{
    vde_captures_v1::{self, VdeCapturesV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Debug)]
pub struct Answering {
    raw: VdeCapturesV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Seers {
    queue: Queue<Told>,
    told: Told,
    answering: Answering,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seer {
    Asks {
        number: u32,
        process: u32,
    },
    Left {
        number: u32,
    },
    Refused {
        program: String,
        power: String,
    },
    Used {
        program: String,
        power: String,
    },
    Wants {
        number: u32,
        program: String,
        power: String,
    },
}

#[derive(Debug, Default)]
struct Told(Vec<Seer>);

impl Answering {
    pub fn answers(&self, number: u32, may: bool) {
        self.raw.answer(number, may.into());

        let _ = self.connection.flush();
    }

    pub fn answers_wanted(&self, number: u32, span: u32) {
        self.raw.answer_wanted(number, span);

        let _ = self.connection.flush();
    }
}

impl Seers {
    pub fn heard() -> Result<Self> {
        let Reached {
            queue,
            shell,
            connection,
        } = Reached::new()?;

        let raw = shell.get_captures(&queue.handle(), ());

        shell.destroy();

        Ok(Self {
            queue,
            told: Told::default(),
            answering: Answering { raw, connection },
        })
    }

    pub fn answering(&self) -> Answering {
        self.answering.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<Seer>> {
        while self.told.0.is_empty() {
            self.queue
                .hear(&mut self.told)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.told.0))
    }
}

impl Dispatch<WlRegistry, Offers> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Told: VdeShellV1);

impl Dispatch<VdeCapturesV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeCapturesV1,
        event: vde_captures_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        told.0.extend(match event {
            vde_captures_v1::Event::Asked { asked, process } => Some(Seer::Asks {
                number: asked,
                process,
            }),
            vde_captures_v1::Event::Left { asked } => Some(Seer::Left { number: asked }),

            vde_captures_v1::Event::Refused { program, power } => {
                Some(Seer::Refused { program, power })
            }

            vde_captures_v1::Event::Used { program, power } => Some(Seer::Used { program, power }),

            vde_captures_v1::Event::Wanted {
                asked,
                program,
                power,
            } => Some(Seer::Wants {
                number: asked,
                program,
                power,
            }),

            _ => None,
        });
    }
}
