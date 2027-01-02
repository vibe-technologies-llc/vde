use vde_protocol::client::{
    vde_macro_pads_v1::VdeMacroPadsV1,
    vde_macro_recorder_v1::{self, Reason, VdeMacroRecorderV1},
    vde_macros_v1::VdeMacrosV1,
    vde_shell_v1::{self, VdeShellV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Globals, Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordEndReason {
    Stopped,
    LeftWindow,
    Limit,
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordedEvent {
    Key {
        code: u32,
        name: String,
        is_pressed: bool,
        time: u32,
    },
    Button {
        button: u32,
        is_pressed: bool,
        time: u32,
    },
    Wheel {
        x: i32,
        y: i32,
        time: u32,
    },
    Omitted,
    Ended(RecordEndReason),
}

#[derive(Clone, Debug)]
pub struct MacroPadSender {
    raw: VdeMacroPadsV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct MacroPads {
    sender: MacroPadSender,
}

#[derive(Debug, Default)]
struct PadTold;

#[derive(Clone, Debug)]
pub struct MacroRecordStopper {
    raw: VdeMacroRecorderV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct MacroRecorder {
    queue: Queue<RecordTold>,
    told: RecordTold,
    raw: VdeMacroRecorderV1,
    connection: Connection,
}

#[derive(Debug, Default)]
struct RecordTold(Vec<RecordedEvent>);

impl MacroPadSender {
    pub fn button(&self, pad: u32, button: &str, is_pressed: bool) {
        self.raw
            .button(pad, button.to_owned(), u32::from(is_pressed));

        let _ = self.connection.flush();
    }

    pub fn pad_gone(&self, pad: u32) {
        self.raw.pad_gone(pad);

        let _ = self.connection.flush();
    }
}

impl MacroPads {
    pub fn connect() -> Result<Option<Self>> {
        let Reached {
            queue,
            shell,
            connection,
        } = Reached::<PadTold>::new()?;

        Self::from_reached(queue, shell, connection)
    }

    pub fn over(connection: Connection) -> Result<Option<Self>> {
        let Reached {
            queue,
            shell,
            connection,
        } = Reached::<PadTold>::over(connection)?;

        Self::from_reached(queue, shell, connection)
    }

    fn from_reached(
        queue: Queue<PadTold>,
        shell: VdeShellV1,
        connection: Connection,
    ) -> Result<Option<Self>> {
        if shell.version() < vde_shell_v1::REQ_GET_MACRO_PADS_SINCE {
            shell.destroy();
            return Ok(None);
        }

        let raw = shell.get_macro_pads(&queue.handle(), ());

        shell.destroy();

        let _ = connection.flush();

        Ok(Some(Self {
            sender: MacroPadSender { raw, connection },
        }))
    }

    pub fn sender(&self) -> MacroPadSender {
        self.sender.clone()
    }

    pub fn button(&self, pad: u32, button: &str, is_pressed: bool) {
        self.sender.button(pad, button, is_pressed);
    }

    pub fn pad_gone(&self, pad: u32) {
        self.sender.pad_gone(pad);
    }
}

impl Drop for MacroPads {
    fn drop(&mut self) {
        self.sender.raw.destroy();

        let _ = self.sender.connection.flush();
    }
}

impl MacroRecordStopper {
    pub fn stop(&self) {
        self.raw.destroy();

        let _ = self.connection.flush();
    }
}

impl MacroRecorder {
    pub fn start() -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;

        Self::over(connection)
    }

    pub fn over(connection: Connection) -> Result<Self> {
        let (globals, queue) = Globals::offered::<RecordTold>(&connection)
            .map_err(|source| Error::NoRegistry { source })?;

        let manager: VdeMacrosV1 =
            globals
                .bind(&queue.handle(), 1..=1, ())
                .map_err(|_| Error::NotOffered {
                    interface: VdeMacrosV1::interface().name,
                })?;
        let raw = manager.record(None, &queue.handle(), ());

        manager.destroy();

        let _ = connection.flush();

        Ok(Self {
            queue,
            told: RecordTold::default(),
            raw,
            connection,
        })
    }

    pub fn stopper(&self) -> MacroRecordStopper {
        MacroRecordStopper {
            raw: self.raw.clone(),
            connection: self.connection.clone(),
        }
    }

    pub fn wait(&mut self) -> Result<Vec<RecordedEvent>> {
        while self.told.0.is_empty() {
            self.queue
                .hear(&mut self.told)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.told.0))
    }

    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for MacroRecorder {
    fn drop(&mut self) {
        self.raw.destroy();

        let _ = self.connection.flush();
    }
}

impl Dispatch<WlRegistry, Offers> for PadTold {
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

delegate_noop!(PadTold: VdeShellV1);
delegate_noop!(PadTold: VdeMacroPadsV1);

impl Dispatch<WlRegistry, Offers> for RecordTold {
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

delegate_noop!(RecordTold: VdeMacrosV1);

impl Dispatch<VdeMacroRecorderV1, ()> for RecordTold {
    fn event(
        told: &mut Self,
        _: &VdeMacroRecorderV1,
        event: vde_macro_recorder_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let recorded = match event {
            vde_macro_recorder_v1::Event::Key {
                code,
                name,
                is_pressed,
                time,
            } => RecordedEvent::Key {
                code,
                name,
                is_pressed: is_pressed != 0,
                time,
            },

            vde_macro_recorder_v1::Event::Button {
                button,
                is_pressed,
                time,
            } => RecordedEvent::Button {
                button,
                is_pressed: is_pressed != 0,
                time,
            },

            vde_macro_recorder_v1::Event::Wheel { x, y, time } => {
                RecordedEvent::Wheel { x, y, time }
            }

            vde_macro_recorder_v1::Event::Omitted => RecordedEvent::Omitted,

            vde_macro_recorder_v1::Event::Ended { reason } => {
                let reason = match reason {
                    WEnum::Value(Reason::Stopped) => RecordEndReason::Stopped,
                    WEnum::Value(Reason::LeftWindow) => RecordEndReason::LeftWindow,
                    WEnum::Value(Reason::Limit) => RecordEndReason::Limit,

                    WEnum::Value(Reason::Refused) | WEnum::Value(_) | WEnum::Unknown(_) => {
                        RecordEndReason::Refused
                    }
                };

                RecordedEvent::Ended(reason)
            }

            _ => return,
        };

        told.0.push(recorded);
    }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixStream, sync::Arc, thread};

    use vde_protocol::server::{
        vde_macro_pads_v1::{self, VdeMacroPadsV1},
        vde_macro_recorder_v1::{self, Reason, VdeMacroRecorderV1},
        vde_macros_v1::{self, VdeMacrosV1},
        vde_shell_v1::{self, VdeShellV1},
    };
    use wayland_client::Connection;
    use wayland_server::{
        Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
        backend::ClientData,
    };

    use super::{MacroPads, MacroRecorder, RecordEndReason, RecordedEvent};

    #[derive(Default)]
    struct Server {
        pad_events: Vec<(u32, String, bool)>,
        pads_gone: Vec<u32>,
    }

    struct ClientInfo;

    impl ClientData for ClientInfo {}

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
            _: &mut Self,
            _: &Client,
            _: &VdeShellV1,
            request: vde_shell_v1::Request,
            (): &(),
            _: &DisplayHandle,
            data: &mut DataInit<'_, Self>,
        ) {
            if let vde_shell_v1::Request::GetMacroPads { id } = request {
                data.init(id, ());
            }
        }
    }

    impl Dispatch<VdeMacroPadsV1, ()> for Server {
        fn request(
            server: &mut Self,
            _: &Client,
            _: &VdeMacroPadsV1,
            request: vde_macro_pads_v1::Request,
            (): &(),
            _: &DisplayHandle,
            _: &mut DataInit<'_, Self>,
        ) {
            match request {
                vde_macro_pads_v1::Request::Button {
                    pad,
                    button,
                    is_pressed,
                } => {
                    server.pad_events.push((pad, button, is_pressed != 0));
                }

                vde_macro_pads_v1::Request::PadGone { pad } => {
                    server.pads_gone.push(pad);
                }

                _ => {}
            }
        }
    }

    impl GlobalDispatch<VdeMacrosV1, ()> for Server {
        fn bind(
            _: &mut Self,
            _: &DisplayHandle,
            _: &Client,
            new: New<VdeMacrosV1>,
            (): &(),
            data: &mut DataInit<'_, Self>,
        ) {
            data.init(new, ());
        }
    }

    impl Dispatch<VdeMacrosV1, ()> for Server {
        fn request(
            _: &mut Self,
            _: &Client,
            _: &VdeMacrosV1,
            request: vde_macros_v1::Request,
            (): &(),
            _: &DisplayHandle,
            data: &mut DataInit<'_, Self>,
        ) {
            if let vde_macros_v1::Request::Record { id, .. } = request {
                let recorder = data.init(id, ());

                recorder.key(18, "e".to_owned(), 1, 0);
                recorder.button(0x110, 1, 45);
                recorder.wheel(0, -1, 60);
                recorder.omitted();
                recorder.ended(Reason::Stopped);
            }
        }
    }

    impl Dispatch<VdeMacroRecorderV1, ()> for Server {
        fn request(
            _: &mut Self,
            _: &Client,
            _: &VdeMacroRecorderV1,
            _: vde_macro_recorder_v1::Request,
            (): &(),
            _: &DisplayHandle,
            _: &mut DataInit<'_, Self>,
        ) {
        }
    }

    #[test]
    fn macro_recorder_and_macro_pads_speak_the_wire_protocol() {
        let mut display: Display<Server> = Display::new().unwrap();
        let mut server = Server::default();

        display
            .handle()
            .create_global::<Server, VdeShellV1, ()>(8, ());
        display
            .handle()
            .create_global::<Server, VdeMacrosV1, ()>(1, ());

        let (server_rec, client_rec) = UnixStream::pair().unwrap();
        let (server_pad, client_pad) = UnixStream::pair().unwrap();

        display
            .handle()
            .insert_client(server_rec, Arc::new(ClientInfo))
            .unwrap();
        display
            .handle()
            .insert_client(server_pad, Arc::new(ClientInfo))
            .unwrap();

        let rec_thread = thread::spawn(move || {
            let connection = Connection::from_socket(client_rec).unwrap();
            let mut recorder = MacroRecorder::over(connection).unwrap();
            let mut received = Vec::new();

            while !received
                .iter()
                .any(|event| matches!(event, RecordedEvent::Ended(_)))
            {
                received.extend(recorder.wait().unwrap());
            }

            received
        });

        let pad_thread = thread::spawn(move || {
            let connection = Connection::from_socket(client_pad).unwrap();
            let pads = MacroPads::over(connection).unwrap().unwrap();

            pads.button(3, "right-bumper", true);
            pads.button(3, "right-bumper", false);
            pads.pad_gone(3);

            let _ = pads.sender().connection.roundtrip();
        });

        while !rec_thread.is_finished() || !pad_thread.is_finished() {
            display.dispatch_clients(&mut server).unwrap();
            display.flush_clients().unwrap();
            thread::sleep(std::time::Duration::from_millis(2));
        }

        let received = rec_thread.join().unwrap();

        pad_thread.join().unwrap();
        display.dispatch_clients(&mut server).unwrap();

        assert_eq!(
            received,
            [
                RecordedEvent::Key {
                    code: 18,
                    name: "e".to_owned(),
                    is_pressed: true,
                    time: 0,
                },
                RecordedEvent::Button {
                    button: 0x110,
                    is_pressed: true,
                    time: 45,
                },
                RecordedEvent::Wheel {
                    x: 0,
                    y: -1,
                    time: 60,
                },
                RecordedEvent::Omitted,
                RecordedEvent::Ended(RecordEndReason::Stopped),
            ]
        );
        assert_eq!(
            server.pad_events,
            [
                (3, "right-bumper".to_owned(), true),
                (3, "right-bumper".to_owned(), false),
            ]
        );
        assert_eq!(server.pads_gone, [3]);
    }
}
