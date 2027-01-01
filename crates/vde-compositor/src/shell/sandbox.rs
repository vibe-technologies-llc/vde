use std::{
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixListener,
    },
    sync::Arc,
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{AddressFamily, sockopt},
    process::Pid,
};
use vde_config::Power;
use vde_kin::{FLATPAK, Kin};
use wayland_protocols::wp::security_context::v1::server::{
    wp_security_context_manager_v1::{self, WpSecurityContextManagerV1},
    wp_security_context_v1::{self, WpSecurityContextV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientData};

use super::{
    Shell,
    tally::{Counted, Counts, Tally},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guest {
    Part,
    Helper,
    Program,
    X11,
    Sandboxed,
}

#[derive(Clone, Debug)]
pub struct Visitor {
    pub guest: Guest,
    pub program: Option<String>,
    pub process: Option<Pid>,
    pub other_names: Vec<String>,
    pub is_ours: bool,
    pub kept_from: Vec<Power>,
    pub tally: Arc<Tally>,
}

#[derive(Debug)]
pub struct Gate {
    listener: UnixListener,
    until: OwnedFd,
    program: Option<String>,
    _counted: Option<Counted>,
}

#[derive(Debug, Default)]
struct Said {
    engine: Option<String>,
    app: Option<String>,
    instance: Option<String>,
}

#[derive(Debug)]
pub struct Making(Mutex<Stage>);

#[derive(Debug)]
enum Stage {
    Told(Said, Option<Gate>),
    Done,
}

impl ClientData for Visitor {}

impl From<Kin> for Guest {
    fn from(kin: Kin) -> Self {
        match kin {
            Kin::Part => Self::Part,
            Kin::Helper => Self::Helper,
            Kin::Stranger => Self::Program,
        }
    }
}

impl From<Guest> for Visitor {
    fn from(guest: Guest) -> Self {
        Self {
            guest,
            program: None,
            process: None,
            other_names: Vec::new(),
            is_ours: matches!(guest, Guest::Part | Guest::Helper),
            kept_from: Vec::new(),
            tally: Arc::new(Tally::of(guest)),
        }
    }
}

impl Guest {
    pub fn of(client: &Client) -> Option<Self> {
        client.get_data::<Visitor>().map(|visitor| visitor.guest)
    }

    pub fn is_a_part(client: &Client) -> bool {
        Self::of(client) == Some(Self::Part)
    }
}

impl Said {
    fn program(self) -> Option<String> {
        const OF_FLATPAK: &str = "org.flatpak";

        let app = self.app.filter(|app| !app.is_empty())?;

        Some(match self.engine.as_deref() {
            Some(OF_FLATPAK) => format!("{FLATPAK}{app}"),
            Some(engine) => format!("{engine}:{app}"),
            None => app,
        })
    }
}

impl Gate {
    fn over(listener: OwnedFd, until: OwnedFd) -> Option<Self> {
        let is_of_this_machine =
            sockopt::socket_domain(&listener).is_ok_and(|domain| domain == AddressFamily::UNIX);
        let is_open = sockopt::socket_acceptconn(&listener).unwrap_or(false);

        if !is_of_this_machine || !is_open {
            return None;
        }

        let listener = UnixListener::from(listener);

        listener.set_nonblocking(true).ok()?;
        Some(Self {
            listener,
            until,
            program: None,
            _counted: None,
        })
    }

    pub const fn listener(&self) -> &UnixListener {
        &self.listener
    }

    pub fn visitor(&self) -> Visitor {
        Visitor {
            program: self.program.clone(),
            ..Guest::Sandboxed.into()
        }
    }

    fn is_shut(&self) -> bool {
        let mut polled = [PollFd::new(&self.until, PollFlags::empty())];

        poll(&mut polled, Some(&Timespec::default())).is_ok() && !polled[0].revents().is_empty()
    }
}

impl Shell {
    pub fn gates(&self) -> &[Gate] {
        &self.gates
    }

    pub fn gates_shut_by(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.gates.iter().map(|gate| gate.until.as_fd())
    }

    pub fn shut_the_gates(&mut self) {
        self.gates.retain(|gate| !gate.is_shut());
    }
}

impl Dispatch<WpSecurityContextManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpSecurityContextManagerV1,
        request: wp_security_context_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wp_security_context_manager_v1::Request::CreateListener {
            id,
            listen_fd,
            close_fd,
        } = request
        {
            let gate = Gate::over(listen_fd, close_fd).map(|gate| Gate {
                _counted: shell.count(raw, Counts::Doors),
                ..gate
            });
            let is_one = gate.is_some();
            let stage = Stage::Told(Said::default(), gate);

            data.init(id, Making(Mutex::new(stage)));

            if !is_one {
                raw.post_error(
                    wp_security_context_manager_v1::Error::InvalidListenFd,
                    "nobody listens there",
                );
            }
        }
    }
}

impl Dispatch<WpSecurityContextV1, Making> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpSecurityContextV1,
        request: wp_security_context_v1::Request,
        making: &Making,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut stage = making.0.lock();

        if matches!(request, wp_security_context_v1::Request::Destroy) {
            return;
        }

        let Stage::Told(said, gate) = &mut *stage else {
            raw.post_error(
                wp_security_context_v1::Error::AlreadyUsed,
                "the sandbox is made already",
            );
            return;
        };

        let (was_said, name) = match request {
            wp_security_context_v1::Request::SetSandboxEngine { name } => (&mut said.engine, name),
            wp_security_context_v1::Request::SetAppId { app_id } => (&mut said.app, app_id),

            wp_security_context_v1::Request::SetInstanceId { instance_id } => {
                (&mut said.instance, instance_id)
            }

            wp_security_context_v1::Request::Commit => {
                let program = std::mem::take(said).program();

                shell
                    .gates
                    .extend(gate.take().map(|gate| Gate { program, ..gate }));
                *stage = Stage::Done;
                return;
            }

            _ => return,
        };

        if was_said.replace(name).is_some() {
            raw.post_error(
                wp_security_context_v1::Error::AlreadySet,
                "that was said already",
            );
        }
    }
}
