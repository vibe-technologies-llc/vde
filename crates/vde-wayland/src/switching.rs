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
    icons::{WindowIcon, read_icon},
    summons::Reached,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSwitchTo {
    pub title: String,
    pub app_id: String,
    pub icon: WindowIcon,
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
                heard.windows.push(ToSwitchTo {
                    title,
                    app_id,
                    icon: WindowIcon::default(),
                });
            }

            vde_switching_v1::Event::IconName { name } => {
                if let Some(window) = heard.windows.last_mut() {
                    window.icon.name = (!name.is_empty()).then_some(name);
                }
            }

            vde_switching_v1::Event::Icon {
                width,
                height,
                pixels,
                is_a_last_resort,
            } => {
                if let Some(window) = heard.windows.last_mut()
                    && let Some(picture) = read_icon(pixels, Size { width, height }).ok().flatten()
                {
                    window.icon.picture = Some(picture);
                    window.icon.is_a_last_resort = is_a_last_resort != 0;
                }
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

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        os::{
            fd::AsFd,
            unix::{fs::FileExt, net::UnixStream},
        },
        sync::mpsc::channel,
        thread,
        time::Duration,
    };

    use rustix::fs::{MemfdFlags, memfd_create};
    use vde_core::{Pixels, Size};
    use vde_protocol::server::{
        vde_shell_v1::{self, VdeShellV1},
        vde_switching_v1::{self, VdeSwitchingV1},
    };
    use wayland_client::Connection;
    use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New};

    use super::{Heard, Switches};
    use crate::summons::Reached;

    struct Server {
        switcher: Option<VdeSwitchingV1>,
    }

    impl GlobalDispatch<VdeShellV1, ()> for Server {
        fn bind(
            _: &mut Self,
            _: &DisplayHandle,
            _: &Client,
            new: New<VdeShellV1>,
            (): &(),
            data: &mut DataInit<'_, Self>,
        ) {
            data.init(new, ());
        }
    }

    impl Dispatch<VdeShellV1, ()> for Server {
        fn request(
            server: &mut Self,
            _: &Client,
            _: &VdeShellV1,
            request: vde_shell_v1::Request,
            (): &(),
            _: &DisplayHandle,
            data: &mut DataInit<'_, Self>,
        ) {
            if let vde_shell_v1::Request::GetSwitching { id } = request {
                server.switcher = Some(data.init(id, ()));
            }
        }
    }

    impl Dispatch<VdeSwitchingV1, ()> for Server {
        fn request(
            _: &mut Self,
            _: &Client,
            _: &VdeSwitchingV1,
            _: vde_switching_v1::Request,
            (): &(),
            _: &DisplayHandle,
            _: &mut DataInit<'_, Self>,
        ) {
        }
    }

    fn memory(bytes: &[u8]) -> File {
        let memory = File::from(memfd_create("icon", MemfdFlags::CLOEXEC).unwrap());

        memory.write_all_at(bytes, 0).unwrap();
        memory
    }

    #[test]
    fn pixels_of_a_wrong_size_or_length_are_refused_without_ending_the_list() {
        let (server_end, client_end) = UnixStream::pair().unwrap();
        let mut display = Display::<Server>::new().unwrap();
        let mut server = Server { switcher: None };

        display
            .handle()
            .create_global::<Server, VdeShellV1, _>(2, ());
        display
            .handle()
            .insert_client(server_end, std::sync::Arc::new(()))
            .unwrap();

        let (begun, heard) = channel();
        let client = thread::spawn(move || {
            let connection = Connection::from_socket(client_end).unwrap();
            let Reached { queue, shell, .. } = Reached::<Heard>::over(connection).unwrap();

            shell.get_switching(&queue.handle(), ());
            shell.destroy();

            let switches = Switches { queue };

            switches.tell(move |switching| {
                let _ = begun.send(switching.windows);
            });
        });

        while server.switcher.is_none() {
            display.dispatch_clients(&mut server).unwrap();
            display.flush_clients().unwrap();
            thread::sleep(Duration::from_millis(2));
        }

        let switcher = server.switcher.as_ref().unwrap();
        let good = Pixels {
            size: Size {
                width: 2,
                height: 2,
            },
            bytes: [1, 2, 3, 255].repeat(4),
        };
        let good_fd = memory(&good.bytes);
        let short_fd = memory(&[1, 2]);
        let oversized_fd = memory(&[0; 16]);
        let zero_fd = memory(&[]);
        let last_resort_fd = memory(&good.bytes);

        switcher.window("Good".to_owned(), "good".to_owned());
        switcher.icon(2, 2, good_fd.as_fd(), 0);
        switcher.window("TooBig".to_owned(), "big".to_owned());
        switcher.icon(513, 513, oversized_fd.as_fd(), 0);
        switcher.window("Zero".to_owned(), "zero".to_owned());
        switcher.icon(0, 2, zero_fd.as_fd(), 0);
        switcher.window("TooShort".to_owned(), "short".to_owned());
        switcher.icon(4, 4, short_fd.as_fd(), 0);
        switcher.window("LastResort".to_owned(), "x11".to_owned());
        switcher.icon_name("document-edit".to_owned());
        switcher.icon(2, 2, last_resort_fd.as_fd(), 1);
        switcher.begins(1000, 800);
        display.flush_clients().unwrap();

        let windows = heard.recv_timeout(Duration::from_secs(5)).unwrap();

        client.join().unwrap();

        assert_eq!(windows.len(), 5);
        assert_eq!(
            windows[0]
                .icon
                .picture
                .as_ref()
                .map(|pic| (pic.size, &*pic.bytes)),
            Some((good.size, good.bytes.as_slice()))
        );
        assert!(!windows[0].icon.is_a_last_resort);
        assert_eq!(windows[1].icon.picture, None);
        assert_eq!(windows[2].icon.picture, None);
        assert_eq!(windows[3].icon.picture, None);
        assert_eq!(windows[4].icon.name.as_deref(), Some("document-edit"));
        assert_eq!(
            windows[4]
                .icon
                .picture
                .as_ref()
                .map(|pic| (pic.size, &*pic.bytes)),
            Some((good.size, good.bytes.as_slice()))
        );
        assert!(windows[4].icon.is_a_last_resort);
    }
}
