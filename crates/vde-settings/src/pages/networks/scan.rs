use std::{
    any::Any,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use vde_core::Picture;
use vde_eye::{Eye, Frame, Lensed, Order, Portal, Presence, Sight, Surroundings, preferred_mode};
use vde_toolkit::{
    Drawn, Element, Ground, Setting, Tone, in_a_card, render::Pages, widgets::Icon,
};
use vde_words::common;

use super::{
    Asked,
    qr::{self, Decoded},
};
use crate::{Message, words};

const AROUND: f32 = 12.0;
const PREVIEW_TALL: f32 = 280.0;
const HOLLOW_TALL: f32 = 180.0;
const CORNER: f32 = 8.0;
const BETWEEN_TRIES: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(5);

pub trait Sees {
    fn order(&self, order: Order);

    fn newest(&self) -> Option<Frame>;
}

impl Sees for Eye {
    fn order(&self, order: Order) {
        self.order(order);
    }

    fn newest(&self) -> Option<Frame> {
        self.newest()
    }
}

pub trait CameraWorld {
    fn watch_presence(&self, told: Box<dyn Fn(bool) + Send>) -> Box<dyn Any>;

    fn open_eye(&self, told: Box<dyn Fn(Sight) + Send>) -> vde_eye::Result<Box<dyn Sees>>;
}

pub struct RealCameras;

impl CameraWorld for RealCameras {
    fn watch_presence(&self, told: Box<dyn Fn(bool) + Send>) -> Box<dyn Any> {
        Box::new(Presence::watched(told))
    }

    fn open_eye(&self, told: Box<dyn Fn(Sight) + Send>) -> vde_eye::Result<Box<dyn Sees>> {
        let around = Surroundings {
            program: "vde-settings",
            maps: &Pages,
            processes: PathBuf::from("/proc"),
            devices: PathBuf::from("/dev"),
            patience: PATIENCE,
        };
        let eye = Eye::opened(Box::new(Portal::for_program("vde-settings")), around, told)?;

        Ok(Box::new(eye))
    }
}

struct Shared {
    latest: Mutex<Option<Frame>>,
    wake: Condvar,
    stopped: AtomicBool,
}

pub struct Reader {
    shared: Arc<Shared>,
}

impl Reader {
    pub fn started(
        decode: impl Fn(&Frame) -> Decoded + Send + 'static,
        told: impl Fn(Decoded) + Send + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            latest: Mutex::new(None),
            wake: Condvar::new(),
            stopped: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);

        thread::spawn(move || {
            let mut last_try: Option<Instant> = None;

            loop {
                let frame = {
                    let mut latest = worker.latest.lock();

                    loop {
                        if worker.stopped.load(Ordering::Acquire) {
                            return;
                        }

                        if latest.is_none() {
                            worker.wake.wait(&mut latest);
                            continue;
                        }

                        if let Some(previous) = last_try {
                            let elapsed = previous.elapsed();

                            if elapsed < BETWEEN_TRIES {
                                worker.wake.wait_for(&mut latest, BETWEEN_TRIES - elapsed);
                                continue;
                            }
                        }

                        break latest.take();
                    }
                };

                let Some(frame) = frame else {
                    continue;
                };

                last_try = Some(Instant::now());

                let outcome = panic::catch_unwind(AssertUnwindSafe(|| decode(&frame)));

                if worker.stopped.load(Ordering::Acquire) {
                    return;
                }

                if let Ok(decoded) = outcome {
                    told(decoded);
                }
            }
        });

        Self { shared }
    }

    pub fn offer(&self, frame: Frame) {
        *self.shared.latest.lock() = Some(frame);
        self.shared.wake.notify_one();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        *self.shared.latest.lock() = None;
        self.shared.wake.notify_one();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Asking,
    Starting,
    Live,
    Refused,
    Busy(Option<String>),
    Unplugged,
    Silent,
    Unreachable,
}

pub struct Scanner {
    eye: Box<dyn Sees>,
    reader: Reader,
    pub turn: u64,
    pub stage: Stage,
    pub cameras: Vec<Lensed>,
    pub chosen: Option<String>,
    pub frame: Option<Picture>,
    pub is_wrong_code: bool,
}

impl Scanner {
    pub fn open(
        world: &dyn CameraWorld,
        turn: u64,
        on_sight: impl Fn(Sight) + Send + 'static,
        on_decoded: impl Fn(Decoded) + Send + 'static,
    ) -> vde_eye::Result<Self> {
        let eye = world.open_eye(Box::new(on_sight))?;
        let reader = Reader::started(
            |frame| qr::read_frame(&frame.picture, frame.is_mirrored),
            on_decoded,
        );

        Ok(Self {
            eye,
            reader,
            turn,
            stage: Stage::Asking,
            cameras: Vec::new(),
            chosen: None,
            frame: None,
            is_wrong_code: false,
        })
    }

    pub fn heard(&mut self, sight: Sight) {
        match sight {
            Sight::Asking => {
                self.stage = Stage::Asking;
                self.frame = None;
            }

            Sight::Refused => {
                self.stage = Stage::Refused;
                self.frame = None;
            }

            Sight::Unreachable => {
                self.stage = Stage::Unreachable;
                self.frame = None;
            }

            Sight::Cameras(cameras) => {
                self.cameras = cameras;

                if self.cameras.is_empty() {
                    self.chosen = None;
                    self.frame = None;
                    self.stage = Stage::Unplugged;
                    self.eye.order(Order::Use(None));
                    return;
                }

                let still_there = self
                    .chosen
                    .as_deref()
                    .is_some_and(|name| self.cameras.iter().any(|camera| camera.name == name));

                if !still_there {
                    self.chosen = Some(self.cameras[0].name.clone());
                }

                self.use_chosen();
            }

            Sight::Starting => {
                self.stage = Stage::Starting;
            }

            Sight::Frame => {
                if let Some(frame) = self.eye.newest() {
                    self.stage = Stage::Live;
                    self.frame = Some(frame.picture.clone());
                    self.reader.offer(frame);
                }
            }

            Sight::Busy(holder) => {
                self.frame = None;
                self.stage = Stage::Busy(holder.as_deref().and_then(program_name));
            }

            Sight::Silent => {
                self.frame = None;
                self.stage = Stage::Silent;
            }
        }
    }

    pub fn choose(&mut self, name: String) {
        if self.chosen.as_deref() == Some(name.as_str()) {
            return;
        }

        if self.cameras.iter().any(|camera| camera.name == name) {
            self.chosen = Some(name);
            self.frame = None;
            self.is_wrong_code = false;
            self.use_chosen();
        }
    }

    pub fn try_again(&mut self) {
        self.frame = None;
        self.is_wrong_code = false;

        if self.stage == Stage::Refused {
            self.eye.order(Order::AskAgain);
        } else {
            self.eye.order(Order::Again);
        }
    }

    pub fn wrong_code(&mut self) {
        self.is_wrong_code = true;
    }

    pub fn view(&self) -> Element<Message> {
        let mut parts = Vec::new();
        let shows_preview = matches!(self.stage, Stage::Live)
            || (self.stage == Stage::Starting && self.frame.is_some());

        if shows_preview {
            if let Some(picture) = &self.frame {
                let picture = picture.clone();

                parts.push(
                    Element::Drawn(Drawn {
                        wide: None,
                        tall: PREVIEW_TALL,
                        draw: Rc::new(move |rect, on| {
                            on.fill(rect, on.wear.floor, on.of(CORNER));
                            on.picture(rect, &picture);
                        }),
                    })
                    .spoken(words::vpn_scan_hold()),
                );
            }
        } else {
            let (icon, title) = match &self.stage {
                Stage::Asking => (Icon::Camera, words::vpn_scan_asking().to_owned()),
                Stage::Starting | Stage::Live => {
                    (Icon::Camera, words::vpn_scan_starting().to_owned())
                }
                Stage::Refused => (Icon::Prohibited, words::vpn_scan_refused().to_owned()),
                Stage::Busy(Some(program)) => (Icon::Camera, words::vpn_scan_busy(program)),
                Stage::Busy(None) => (Icon::Camera, words::vpn_scan_busy_other().to_owned()),
                Stage::Unplugged => (Icon::Camera, words::vpn_scan_unplugged().to_owned()),
                Stage::Silent => (Icon::Warning, words::vpn_scan_silent().to_owned()),
                Stage::Unreachable => (Icon::Warning, words::vpn_scan_unreachable().to_owned()),
            };
            let sign = in_a_card::sign_of(30.0, icon, Tone::Faint);

            parts.push(in_a_card::hollow(
                "vpn scan status",
                (Ground::Stage, HOLLOW_TALL),
                sign,
                (&title, ""),
            ));
        }

        if matches!(self.stage, Stage::Asking | Stage::Starting | Stage::Live) {
            parts.push(Element::gap(10.0));
            parts.push(Element::prose(words::vpn_scan_hold(), Tone::Faint));

            if self.is_wrong_code {
                parts.push(Element::gap(6.0));
                parts.push(Element::prose(
                    words::vpn_picture_of_something_else(),
                    Tone::Danger,
                ));
            }
        }

        if self.cameras.len() > 1 {
            let options = self
                .cameras
                .iter()
                .map(|camera| {
                    (
                        camera.label.clone(),
                        Message::Networks(Asked::ChooseCamera(camera.name.clone())),
                    )
                })
                .collect();
            let chosen = self
                .chosen
                .as_deref()
                .and_then(|name| self.cameras.iter().position(|camera| camera.name == name));

            parts.push(Element::gap(10.0));
            parts.push(Element::setting(
                words::vpn_scan_camera(),
                "",
                Setting::Choice { options, chosen },
                None,
            ));
        }

        let mut buttons = vec![Element::button(
            common::cancel(),
            Message::Networks(Asked::CancelScan),
        )];
        let can_try_again = matches!(
            self.stage,
            Stage::Refused | Stage::Busy(_) | Stage::Silent | Stage::Unreachable
        );

        if can_try_again {
            buttons.push(Element::main_button(
                words::vpn_scan_try_again(),
                Message::Networks(Asked::TryScanAgain),
            ));
        }

        parts.push(Element::gap(12.0));
        parts.push(Element::answers(buttons));

        in_a_card::card(
            "scan a vpn",
            vec![Element::around(AROUND, AROUND, Element::stacked(parts))],
        )
    }

    fn use_chosen(&self) {
        let used = self.chosen.as_deref().and_then(|name| {
            let camera = self.cameras.iter().find(|camera| camera.name == name)?;
            let mode = preferred_mode(&camera.modes)?;

            Some((camera.name.clone(), mode))
        });

        self.eye.order(Order::Use(used));
    }
}

fn program_name(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests;
