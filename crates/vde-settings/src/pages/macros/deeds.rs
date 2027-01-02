use std::{sync::Arc, thread};

use vde_toolkit::{
    Post,
    wayland::{MacroRecorder, RecordEndReason, RecordedEvent},
};

use super::{Asked, message};
use crate::{Message, pages::gamepad};

pub struct Stopper {
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl Stopper {
    pub fn new(stop: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            stop: Arc::new(stop),
        }
    }

    pub fn stop(&self) {
        (self.stop)();
    }
}

type StartRecording = Arc<dyn Fn(u64, Post<Message>) -> Result<Stopper, String> + Send + Sync>;

#[derive(Clone)]
pub struct Door {
    start_recording: StartRecording,
    pub pads: gamepad::Door,
}

impl Door {
    pub fn of_this_computer() -> Self {
        Self {
            start_recording: Arc::new(start_real_recording),
            pads: gamepad::Door::of_this_computer(),
        }
    }

    #[cfg(test)]
    pub fn pretend(
        start_recording: impl Fn(u64, Post<Message>) -> Result<Stopper, String> + Send + Sync + 'static,
        pads: gamepad::Door,
    ) -> Self {
        Self {
            start_recording: Arc::new(start_recording),
            pads,
        }
    }

    pub fn record(&self, generation: u64, post: Post<Message>) -> Result<Stopper, String> {
        (self.start_recording)(generation, post)
    }
}

fn start_real_recording(generation: u64, post: Post<Message>) -> Result<Stopper, String> {
    let mut recorder = MacroRecorder::start().map_err(|error| error.to_string())?;

    let raw_stopper = recorder.stopper();

    thread::spawn(move || {
        loop {
            match recorder.wait() {
                Ok(events) => {
                    let mut ended = false;

                    for event in events {
                        if matches!(event, RecordedEvent::Ended(_)) {
                            ended = true;
                        }

                        if !post.send(message(Asked::Recorded(generation, event))) {
                            return;
                        }
                    }

                    if ended {
                        return;
                    }
                }

                Err(_) => {
                    let _ = post.send(message(Asked::Recorded(
                        generation,
                        RecordedEvent::Ended(RecordEndReason::Stopped),
                    )));

                    return;
                }
            }
        }
    });

    Ok(Stopper::new(move || raw_stopper.stop()))
}
