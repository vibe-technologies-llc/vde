mod error;
mod hidden;
mod login;
mod message;
mod session;
mod wire;

use std::path::{Component, Path, PathBuf};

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
    look_in(Path::new(LOOKS), person)
}

pub fn look_in(looks: &Path, person: &str) -> Option<PathBuf> {
    let mut parts = Path::new(person).components();

    let is_one_name = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(part)), None) if part == person
    ) && !person.contains('\0');

    is_one_name.then(|| looks.join(person))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{LOOKS, look_of};

    #[test]
    fn a_name_that_is_more_than_one_part_of_a_path_has_no_look() {
        for name in [
            "", ".", "..", "/", "/tmp/x", "../x", "a/b", "a/", "a/.", "a\0b",
        ] {
            assert_eq!(look_of(name), None, "{name:?}");
        }
    }

    #[test]
    fn a_name_as_directories_have_them_has_its_look() {
        for name in [
            "nora",
            "anna@example.org",
            "CORP\\anna",
            "anna.lind",
            "Anna Lind",
        ] {
            assert_eq!(look_of(name), Some(Path::new(LOOKS).join(name)), "{name:?}");
        }
    }
}
