use std::os::unix::net::UnixStream;

use vde_protocol::client::{
    vde_focus_v1::{self, VdeFocusV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Debug)]
pub struct FocusReport {
    raw: VdeFocusV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Focus {
    queue: Queue<Heard>,
    heard: Heard,
    report: FocusReport,
}

#[derive(Debug, Default)]
struct Heard(Vec<bool>);

impl FocusReport {
    pub fn focused(&self, process: i32, x: i32, y: i32, width: i32, height: i32) {
        self.raw.focused(process, x, y, width, height);

        let _ = self.connection.flush();
    }
}

impl Focus {
    pub fn taken() -> Result<Self> {
        Reached::new().and_then(Self::of)
    }

    pub fn over(socket: UnixStream) -> Result<Self> {
        let connection =
            Connection::from_socket(socket).map_err(|source| Error::NoCompositor { source })?;

        Reached::over(connection).and_then(Self::of)
    }

    fn of(reached: Reached<Heard>) -> Result<Self> {
        let Reached {
            queue,
            shell,
            connection,
        } = reached;

        if shell.version() < 7 {
            shell.destroy();
            return Err(Error::NotOffered {
                interface: "vde_focus_v1",
            });
        }

        let raw = shell.get_focus(&queue.handle(), ());

        shell.destroy();

        Ok(Self {
            queue,
            heard: Heard::default(),
            report: FocusReport { raw, connection },
        })
    }

    pub fn report(&self) -> FocusReport {
        self.report.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<bool>> {
        while self.heard.0.is_empty() {
            self.queue
                .hear(&mut self.heard)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.heard.0))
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

impl Dispatch<VdeFocusV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFocusV1,
        event: vde_focus_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_focus_v1::Event::Wanted { is_wanted } = event {
            heard.0.push(is_wanted != 0);
        }
    }
}
