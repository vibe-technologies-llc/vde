use std::{env, fs, process};

use vde_protocol::session_management::server::{
    xdg_session_manager_v1::{self, Reason, XdgSessionManagerV1},
    xdg_session_v1::{self, XdgSessionV1},
    xdg_toplevel_session_v1::{self, XdgToplevelSessionV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, WEnum};

use super::{Desk, Opening, Server, Window, sync};
use crate::KnownPlace;

const GIVEN: &str = "a-name-nobody-knew";

impl GlobalDispatch<XdgSessionManagerV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<XdgSessionManagerV1>,
        (): &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(resource, ());
    }
}

impl Dispatch<XdgSessionManagerV1, ()> for Server {
    fn request(
        server: &mut Self,
        _: &Client,
        _: &XdgSessionManagerV1,
        request: xdg_session_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_session_manager_v1::Request::GetSession {
            id,
            reason: WEnum::Value(reason),
            session_id,
        } = request
        {
            let session = init.init(id, ());

            if session_id.is_none() {
                session.created(GIVEN.to_owned());
            }

            server.sessions.push((reason, session_id));
        }
    }
}

impl Dispatch<XdgSessionV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &XdgSessionV1,
        request: xdg_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_session_v1::Request::AddToplevel { id, .. }
        | xdg_session_v1::Request::RestoreToplevel { id, .. } = request
        {
            init.init(id, ());
        }
    }
}

impl Dispatch<XdgToplevelSessionV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &XdgToplevelSessionV1,
        _: xdg_toplevel_session_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

#[test]
fn a_window_is_followed_on_by_the_compositor_that_comes_after_the_one_it_was_opened_on() {
    let folder = env::temp_dir().join(format!("vde-followed-on-{}", process::id()));
    let asked = |desk: &Desk| desk.on(|server| std::mem::take(&mut server.sessions));
    let place = KnownPlace::free_in(&folder, "files");

    let (first, wire) = Desk::new();
    let mut window = Window::open_where_it_was(&wire, Opening::default(), place).unwrap();

    sync(&mut window);

    assert_eq!(asked(&first), [(Reason::Launch, None)]);

    for _ in 0..2 {
        let (next, wire) = Desk::new();

        window = window.opened_again(&wire, Opening::default()).unwrap();
        sync(&mut window);

        assert_eq!(asked(&next), [(Reason::Recover, Some(GIVEN.to_owned()))]);
    }

    fs::remove_dir_all(folder).unwrap();
}
