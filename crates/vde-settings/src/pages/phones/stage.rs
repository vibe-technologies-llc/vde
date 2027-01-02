use std::{path::PathBuf, sync::Arc, thread, time::Duration};

use parking_lot::Mutex;
use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_phones_client::{
    Battery, CodeEnd, CodeShown, Device, DeviceKey, DeviceKind, Error as ClientError, PORT, Powers,
    Reply, Request, State, Transfer, TransferDirection, TransferId, TransferStage,
};
use vde_toolkit::{Offscreen, widgets::Measure};

use super::{Asked, Door, Phones};
use crate::{Message, SettingsApp, pictures::Drawing};

const LONG: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, Default)]
pub struct World {
    pub running: bool,
    pub state: State,
    pub picked_files: Vec<PathBuf>,
    pub requests: Vec<Request>,
    pub reads: u32,
}

pub struct Stage {
    pub world: Arc<Mutex<World>>,
}

pub struct Window {
    pub shown: Offscreen<Drawing>,
}

pub fn phone_device(key: u8, name: &str, is_near: bool) -> Device {
    Device {
        key: DeviceKey([key; 32]),
        name: name.to_owned(),
        remote_name: name.to_owned(),
        kind: DeviceKind::Phone,
        system: "Android 15".to_owned(),
        version: "1.0".to_owned(),
        is_near,
        has_introduced: true,
        battery: Some(Battery {
            percent: 78,
            is_charging: false,
        }),
        may: Powers::DEFAULT_MAY,
        can: Powers::ALL,
        allows: Powers::ALL,
        sends_clipboard: false,
        last_used_secs: 0,
    }
}

pub fn pc_device(key: u8, name: &str, is_near: bool) -> Device {
    let pc_powers = Powers {
        send_files: true,
        open_links: true,
        set_clipboard: true,
        show_notices: false,
        act_on_notices: false,
        show_playing: false,
        control_playing: false,
        show_battery: false,
        ring: false,
        steer: false,
        pause_for_calls: false,
        browse_files: false,
    };

    Device {
        key: DeviceKey([key; 32]),
        name: name.to_owned(),
        remote_name: name.to_owned(),
        kind: DeviceKind::Computer,
        system: "Windows 11".to_owned(),
        version: "1.0".to_owned(),
        is_near,
        has_introduced: true,
        battery: None,
        may: Powers {
            show_notices: false,
            act_on_notices: false,
            show_playing: false,
            control_playing: false,
            show_battery: false,
            ring: false,
            pause_for_calls: false,
            ..Powers::DEFAULT_MAY
        },
        can: pc_powers,
        allows: pc_powers,
        sends_clipboard: false,
        last_used_secs: 0,
    }
}

pub fn laptop_device(key: u8, name: &str, is_near: bool) -> Device {
    let laptop_powers = Powers {
        send_files: true,
        open_links: true,
        set_clipboard: true,
        show_notices: false,
        act_on_notices: false,
        show_playing: false,
        control_playing: false,
        show_battery: true,
        ring: false,
        steer: false,
        pause_for_calls: false,
        browse_files: false,
    };

    Device {
        key: DeviceKey([key; 32]),
        name: name.to_owned(),
        remote_name: name.to_owned(),
        kind: DeviceKind::Laptop,
        system: "Windows 11".to_owned(),
        version: "1.0".to_owned(),
        is_near,
        has_introduced: true,
        battery: Some(Battery {
            percent: 54,
            is_charging: true,
        }),
        may: Powers {
            show_notices: false,
            act_on_notices: false,
            show_playing: false,
            control_playing: false,
            ring: false,
            pause_for_calls: false,
            ..Powers::DEFAULT_MAY
        },
        can: laptop_powers,
        allows: laptop_powers,
        sends_clipboard: true,
        last_used_secs: 0,
    }
}

pub fn sample_code() -> CodeShown {
    CodeShown {
        text: "VDE-PHONE:MZXW6YTBOI6HI2DFON2CA5LTMVZSAYLOMQQG233SMUQGS3TGN4".to_owned(),
        lives_secs: 300,
        remaining_secs: 285,
    }
}

pub fn sample_transfer(device: DeviceKey) -> Transfer {
    Transfer {
        id: TransferId([3; 16]),
        device,
        direction: TransferDirection::Incoming,
        stage: TransferStage::Running,
        names: vec!["Summer photos.zip".to_owned()],
        count: 1,
        bytes: 120 * 1024 * 1024,
        carried: 48 * 1024 * 1024,
    }
}

impl World {
    pub fn running(state: State) -> Self {
        Self {
            running: true,
            state: State {
                port: if state.port == 0 { PORT } else { state.port },
                ..state
            },
            picked_files: vec![PathBuf::from("/tmp/sample.pdf")],
            requests: Vec::new(),
            reads: 0,
        }
    }

    pub fn not_running() -> Self {
        Self {
            running: false,
            state: State::default(),
            picked_files: Vec::new(),
            requests: Vec::new(),
            reads: 0,
        }
    }

    fn handle(&mut self, request: Request) -> Result<Reply, ClientError> {
        if !self.running {
            return Err(ClientError::NobodyHome {
                path: PathBuf::from("/run/user/1000/vde-phones"),
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            });
        }

        self.requests.push(request.clone());

        match request {
            Request::State => Ok(Reply::State(Box::new(self.state.clone()))),
            Request::Watch => Ok(Reply::Done),

            Request::ShowCode => {
                let code = sample_code();

                self.state.code = Some(code.clone());
                self.state.last_code_ended = None;
                Ok(Reply::Code(Box::new(code)))
            }

            Request::EndCode => {
                self.state.code = None;
                self.state.last_code_ended = Some(CodeEnd::TakenBack);
                Ok(Reply::Done)
            }

            Request::Forget { device } => {
                self.state.devices.retain(|one| one.key != device);
                Ok(Reply::Done)
            }

            Request::SetPowers {
                device,
                may,
                sends_clipboard,
            } => {
                if let Some(one) = self.state.devices.iter_mut().find(|one| one.key == device) {
                    one.may = may;
                    one.sends_clipboard = sends_clipboard;
                }

                Ok(Reply::Done)
            }

            Request::Rename { device, name } => {
                if let Some(one) = self.state.devices.iter_mut().find(|one| one.key == device) {
                    one.name = name;
                }

                Ok(Reply::Done)
            }

            Request::Ring { .. } | Request::SendLink { .. } => Ok(Reply::Done),

            Request::OpenFiles { .. } => Ok(Reply::FilesOpened),

            Request::SendFiles { .. } => Ok(Reply::Transfer {
                transfer: TransferId([9; 16]),
            }),

            Request::Accept { transfer }
            | Request::Refuse { transfer }
            | Request::Stop { transfer } => {
                self.state.transfers.retain(|one| one.id != transfer);
                Ok(Reply::Done)
            }
        }
    }
}

impl Stage {
    pub fn with(world: World) -> Self {
        Self {
            world: Arc::new(Mutex::new(world)),
        }
    }

    pub fn door(&self) -> Door {
        let read_world = Arc::clone(&self.world);
        let ask_world = Arc::clone(&self.world);
        let pick_world = Arc::clone(&self.world);

        Door::through(
            move || {
                let mut guard = read_world.lock();

                guard.reads += 1;

                if guard.running {
                    Ok(guard.state.clone())
                } else {
                    Err(ClientError::NobodyHome {
                        path: PathBuf::from("/run/user/1000/vde-phones"),
                        source: std::io::Error::from(std::io::ErrorKind::NotFound),
                    })
                }
            },
            |_| None,
            move |request| ask_world.lock().handle(request),
            move |_| Ok(pick_world.lock().picked_files.clone()),
        )
    }

    pub fn requests(&self) -> Vec<Request> {
        self.world.lock().requests.clone()
    }
}

impl Phones {
    pub fn has_read(&self) -> bool {
        self.seen.is_some()
    }

    pub fn has_copied_code(&self) -> bool {
        self.copied_code
    }
}

impl Window {
    pub fn open(door: Door) -> Self {
        Self::sized(
            door,
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
            (1060, 1600),
        )
    }

    pub fn sized(
        door: Door,
        settings: &Settings,
        measure: Measure,
        (wide, tall): (u32, u32),
    ) -> Self {
        let app = SettingsApp {
            settings: settings.clone(),
            phones: Phones::through(door),
            ..SettingsApp::default()
        };
        let mut shown = Offscreen::of(Drawing(app), settings, measure);

        shown.is_sized(wide, tall);
        shown.says(Message::Turn(Page::Phones));

        Self { shown }
    }

    pub fn page(&self) -> &Phones {
        &self.shown.app().0.phones
    }

    pub fn reads(&mut self) -> String {
        self.shown.reads_aloud().join("\n")
    }

    pub fn says(&mut self, asked: Asked) {
        self.shown.says(Message::Phones(asked));
    }

    pub fn until(&mut self, what: &str, is_so: impl Fn(&Phones) -> bool) {
        for _ in 0..1000 {
            self.shown.hears_what_is_posted();

            if is_so(self.page()) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{what} never came to be");
    }

    pub fn rests(&mut self) {
        self.until("rest", |page| page.waiting.is_empty());
    }

    pub fn types(&mut self, key: Key) {
        self.shown.types(&KeyEvent::pressed(key, Modifiers::NONE));
    }

    pub fn goes_by_keys_to(&mut self, name: &str) {
        const STEPS: usize = 300;
        const LAST: &str = "Sidebar edge";

        let mut way = Modifiers::NONE;

        for _ in 0..STEPS {
            let focused = self.shown.name_of_the_focused();

            if focused.as_deref() == Some(name) {
                return;
            }

            if focused.as_deref() == Some(LAST) {
                way = Modifiers::SHIFT;
            }

            self.shown.types(&KeyEvent::pressed(Key::Tab, way));
        }

        panic!("the keys do not come to {name:?} in {}", self.reads());
    }

    pub fn presses(&mut self, name: &str) {
        self.goes_by_keys_to(name);
        self.types(Key::Enter);
    }

    pub fn is_walked_through(&mut self) {
        self.goes_by_keys_to("Search settings");

        let walked = self.shown.walks_by_keys();

        assert!(walked.stops > 15, "{walked:#?}");
        assert_eq!(walked.nameless, Vec::<String>::new());
        assert_eq!(walked.unreached, Vec::<String>::new());
    }
}
