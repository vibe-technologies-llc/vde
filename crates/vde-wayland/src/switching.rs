use std::{
    collections::HashMap,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use parking_lot::Mutex;
use vde_core::Size;
use vde_protocol::client::{
    vde_shell_v1::VdeShellV1,
    vde_switching_v1::{self, VdeSwitchingV1},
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSwitchTo {
    pub title: String,
    pub app_id: String,
}

#[derive(Clone, Debug)]
pub struct Shows {
    raw: VdeSwitchingV1,
    connection: Connection,
    told: Arc<Mutex<HashMap<usize, [i32; 4]>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Chosen(usize),
    Changed(Vec<ToSwitchTo>),
}

#[derive(Debug)]
pub struct Switching {
    pub windows: Vec<ToSwitchTo>,
    pub room: Size,
    pub shows: Shows,
    pub steps: Receiver<Step>,
}

#[derive(Debug)]
pub struct Switches {
    queue: Queue<Heard>,
}

struct Heard {
    begins: Box<dyn Fn(Switching) + Send>,
    windows: Vec<ToSwitchTo>,
    steps: Option<Sender<Step>>,
}

impl Shows {
    pub fn show(&self, window: usize, place @ [x, y, width, height]: [i32; 4]) {
        if self.told.lock().insert(window, place) == Some(place) {
            return;
        }

        self.raw.show(window as u32, x, y, width, height);

        let _ = self.connection.flush();
    }

    pub fn forgets_the_places(&self) {
        self.told.lock().clear();
    }

    pub fn choose(&self, window: usize) {
        self.raw.choose(window as u32);

        let _ = self.connection.flush();
    }
}

impl Switches {
    pub fn watched() -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        shell.get_switching(&queue.handle(), ());
        shell.destroy();
        Ok(Self { queue })
    }

    pub fn tell(mut self, begins: impl Fn(Switching) + Send + 'static) {
        let mut heard = Heard {
            begins: Box::new(begins),
            windows: Vec::new(),
            steps: None,
        };

        thread::spawn(move || {
            while self
                .queue
                .hear(&mut heard)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })
                .is_ok()
            {}
        });
    }
}

impl Dispatch<WlRegistry, Offers> for Heard {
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

delegate_noop!(Heard: VdeShellV1);

impl Dispatch<VdeSwitchingV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeSwitchingV1,
        event: vde_switching_v1::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_switching_v1::Event::Window { title, app_id } => {
                heard.windows.push(ToSwitchTo { title, app_id });
            }

            vde_switching_v1::Event::Begins { .. } if heard.steps.is_some() => {
                let windows = std::mem::take(&mut heard.windows);

                if let Some(steps) = &heard.steps {
                    let _ = steps.send(Step::Changed(windows));
                }
            }

            vde_switching_v1::Event::Begins { width, height } => {
                let (steps, taken) = channel();

                heard.steps = Some(steps);
                (heard.begins)(Switching {
                    windows: std::mem::take(&mut heard.windows),
                    room: Size { width, height },
                    shows: Shows {
                        raw: raw.clone(),
                        connection: connection.clone(),
                        told: Arc::default(),
                    },
                    steps: taken,
                });
            }

            vde_switching_v1::Event::Chosen { window } => {
                if let Some(steps) = &heard.steps {
                    let _ = steps.send(Step::Chosen(window as usize));
                }
            }

            vde_switching_v1::Event::Ends => heard.steps = None,
            _ => {}
        }
    }
}
