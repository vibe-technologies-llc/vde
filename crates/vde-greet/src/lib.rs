mod error;
mod hidden;
mod login;
mod message;
mod session;
mod wire;

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub use vde_core::Secret;

pub use crate::{
    error::{Error, Result},
    login::{Authenticator, Launcher, Login, Step},
    message::{
        Desktop, Ending, FingerNews, Guest, Refusal, Reply, Request, Welcome, WithoutAPassword,
    },
    session::{FromASession, FromTheBus, NotShown, SESSIONS_DOOR, ToASession, ToTheBus},
    wire::Wire,
};

pub const DOOR: &str = "/run/vde-dm/greeter";
pub const SEATS_DOOR: &str = "/run/vde-dm/seats";
pub const LOOKS: &str = "/var/lib/vde-looks";
pub const LOOKS_LIKE: &str = "VDE_LOOKS_LIKE";
pub const SEAT_ON_THE_BUS: &str = "/org/freedesktop/DisplayManager/Seat0";

pub fn session_on_the_bus(console: u32) -> String {
    format!("/org/freedesktop/DisplayManager/Session{console}")
}

pub fn look_of(person: &str) -> Option<PathBuf> {
    let is_one_name = Path::new(person).file_name() == Some(OsStr::new(person));

    is_one_name.then(|| Path::new(LOOKS).join(person))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::look_of;

    #[test]
    fn the_look_of_a_person_never_lies_outside_of_the_folder_of_looks() {
        assert_eq!(
            look_of("anna"),
            Some(PathBuf::from("/var/lib/vde-looks/anna"))
        );

        for name in ["", ".", "..", "/tmp/x", "../x", "x/", "a/b", "./a"] {
            assert_eq!(look_of(name), None, "{name:?}");
        }
    }
}
