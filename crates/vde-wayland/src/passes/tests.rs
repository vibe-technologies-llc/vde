use std::{os::unix::net::UnixStream, sync::Arc, thread};

use parking_lot::Mutex;
use rustix::event::{PollFd, PollFlags, poll};
use vde_protocol::server::{
    vde_pass_v1::{self, VdePassV1},
    vde_passes_v1::{self, VdePassesV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
    backend::{ClientData, ClientId, DisconnectReason},
};

use super::Pass;

struct Guest;

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    EnteredWith(String),
    Made,
    Allowed(String),
}

struct Server {
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl ClientData for Guest {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl GlobalDispatch<VdePassesV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdePassesV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }
}

impl Dispatch<VdePassesV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &VdePassesV1,
        request: vde_passes_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_passes_v1::Request::Make { id } => {
                data.init(id, ()).key("the one handed on".to_owned());
                server.asked.lock().push(Asked::Made);
            }

            vde_passes_v1::Request::Enter { key } => {
                server.asked.lock().push(Asked::EnteredWith(key));
            }

            _ => {}
        }
    }
}

impl Dispatch<VdePassV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &VdePassV1,
        request: vde_pass_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let vde_pass_v1::Request::AllowScreen { name } = request {
            server.asked.lock().push(Asked::Allowed(name));
        }
    }
}

fn asked_by(own_key: Option<&str>) -> Vec<Asked> {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut server = Server {
        asked: Arc::clone(&asked),
    };

    thread::spawn(move || {
        let mut display = Display::<Server>::new().unwrap();

        let mut handle = display.handle();

        handle.create_global::<Server, VdePassesV1, _>(1, ());
        handle.insert_client(theirs, Arc::new(Guest)).unwrap();

        loop {
            let backend = display.backend();
            let mut watched = [PollFd::from_borrowed_fd(backend.poll_fd(), PollFlags::IN)];

            if poll(&mut watched, None).is_err()
                || display.dispatch_clients(&mut server).is_err()
                || display.flush_clients().is_err()
            {
                return;
            }
        }
    });

    let connection = wayland_client::Connection::from_socket(ours).unwrap();
    let pass = Pass::over(connection, (1, own_key.map(str::to_owned)), |pass| {
        pass.allow_screen("DP-1".to_owned());
    })
    .unwrap();

    assert_eq!(pass.handed_over(), ("VDE_PASS", "the one handed on"));

    std::mem::take(&mut asked.lock())
}

#[test]
fn who_hands_on_what_it_sees_has_entered_with_its_own_pass_before() {
    assert_eq!(
        asked_by(Some("its own")),
        [
            Asked::EnteredWith("its own".to_owned()),
            Asked::Made,
            Asked::Allowed("DP-1".to_owned()),
        ]
    );
    assert_eq!(
        asked_by(None),
        [Asked::Made, Asked::Allowed("DP-1".to_owned())]
    );
}
