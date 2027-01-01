mod atoms;
mod desktop;
mod dragging;
mod error;
mod looks;
mod manager;
mod pace;
mod pointers;
mod selections;
mod server;
mod told;

use std::{
    io,
    os::{fd::AsFd, unix::net::UnixListener},
    process::ExitCode,
};

use rustix::event::PollFlags;

use crate::{
    desktop::Desktop,
    error::{Error, Result},
    manager::Manager,
    server::Server,
};

fn main() -> ExitCode {
    tracing_subscriber::fmt().with_writer(io::stderr).init();

    vde_core::outcome("vde-x11", done())
}

fn done() -> Result<()> {
    let display = server::display()?;
    let door = io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .map(UnixListener::from)
        .map_err(|source| Error::Sockets { source })?;
    let mut desktop = Desktop::reached()?;

    door.set_nonblocking(true)
        .map_err(|source| Error::Sockets { source })?;

    loop {
        while !desktop.wait_with([(door.as_fd(), PollFlags::IN)], None)? {}

        match serves(&display, &door, &mut desktop) {
            Ok(()) => tracing::info!("the last X11 program is gone, and so is the X server"),
            Err(error @ (Error::DesktopGone { .. } | Error::Unread { .. })) => return Err(error),

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "no X11 program was let in"
                );
                server::turn_away_who_knocked(&door);
            }
        }

        desktop.is_left();
    }
}

fn serves(number: &str, door: &UnixListener, desktop: &mut Desktop) -> Result<()> {
    let mut server = Server::started(number, door, desktop)?;

    let Some(managed_over) = server.managed_over.take() else {
        return Ok(());
    };
    let mut manager = Manager::over(managed_over, desktop)?;

    tracing::info!(number, "the X server runs");

    let ended = manager.runs(desktop);

    manager.leaves();
    desktop.flush()?;

    match ended {
        Err(Error::ServerGone { .. }) => Ok(()),
        ended => ended,
    }
}
