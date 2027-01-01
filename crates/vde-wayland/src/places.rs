use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Path,
};

use vde_protocol::session_management::client::{
    xdg_session_manager_v1::{Reason, XdgSessionManagerV1},
    xdg_session_v1::{self, XdgSessionV1},
    xdg_toplevel_session_v1::XdgToplevelSessionV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

use crate::{hearing::Globals, state::State};

#[derive(Debug)]
pub struct KnownPlace {
    file: File,
    session: Option<String>,
}

impl KnownPlace {
    pub fn free_in(folder: &Path, program: &str) -> Option<Self> {
        const MOST: u32 = 16;

        fs::create_dir_all(folder).ok()?;

        (1..=MOST).find_map(|number| Self::taken(&folder.join(format!("{program}.{number}"))))
    }

    fn taken(path: &Path) -> Option<Self> {
        const LONGEST: u64 = 256;

        let mut file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .ok()?;

        file.try_lock().ok()?;

        let mut session = String::new();

        let is_read = (&mut file)
            .take(LONGEST)
            .read_to_string(&mut session)
            .is_ok();

        Some(Self {
            file,
            session: Some(session).filter(|session| is_read && !session.is_empty()),
        })
    }

    pub(crate) fn held_on(&self) -> Option<Self> {
        let file = self
            .file
            .try_clone()
            .inspect_err(|error| {
                eprintln!("vde: this window will not be found where it was: {error}");
            })
            .ok()?;

        Some(Self {
            file,
            session: self.session.clone(),
        })
    }

    fn is_known_as(&mut self, session: &str) {
        self.session = Some(session.to_owned());

        let written = self
            .file
            .rewind()
            .and_then(|()| self.file.set_len(0))
            .and_then(|()| self.file.write_all(session.as_bytes()));

        if let Err(error) = written {
            eprintln!("vde: this window will not be found where it was: {error}");
        }
    }

    pub(crate) fn asked_for(
        &self,
        reason: Reason,
        top: &XdgToplevel,
        globals: &Globals,
        handle: &QueueHandle<State>,
    ) -> Option<impl FnOnce() + use<>> {
        const NAME: &str = "window";

        let manager: XdgSessionManagerV1 = globals.bind(handle, 1..=1, ()).ok()?;
        let session = manager.get_session(reason, self.session.clone(), handle, ());
        let window = session.restore_toplevel(top, NAME.to_owned(), handle, ());

        Some(move || {
            window.destroy();
            session.destroy();
            manager.destroy();
        })
    }
}

impl Dispatch<XdgSessionV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &XdgSessionV1,
        event: xdg_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_session_v1::Event::Created { session_id } = event
            && let Some(known) = &mut state.known_place
        {
            known.is_known_as(&session_id);
        }
    }
}

delegate_noop!(State: XdgSessionManagerV1);
delegate_noop!(State: ignore XdgToplevelSessionV1);

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::KnownPlace;

    #[test]
    fn a_window_takes_the_first_place_that_no_other_window_has() {
        let folder = env::temp_dir().join(format!("vde-places-{}", process::id()));

        let mut first = KnownPlace::free_in(&folder, "files").unwrap();
        let mut second = KnownPlace::free_in(&folder, "files").unwrap();
        let other = KnownPlace::free_in(&folder, "editor").unwrap();

        assert_eq!((&first.session, &second.session), (&None, &None));

        first.is_known_as("a longer name");
        first.is_known_as("one");
        second.is_known_as("two");
        drop(first);

        let again = KnownPlace::free_in(&folder, "files").unwrap();
        let third = KnownPlace::free_in(&folder, "files").unwrap();

        assert_eq!(again.session.as_deref(), Some("one"));
        assert_eq!((third.session, other.session), (None, None));

        drop((again, second));

        let _first = KnownPlace::free_in(&folder, "files").unwrap();
        let second = KnownPlace::free_in(&folder, "files").unwrap();

        assert_eq!(second.session.as_deref(), Some("two"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_window_that_opens_again_keeps_its_place_and_the_name_it_was_given() {
        let folder = env::temp_dir().join(format!("vde-places-again-{}", process::id()));

        let mut first = KnownPlace::free_in(&folder, "files").unwrap();

        first.is_known_as("one");

        let again = first.held_on().unwrap();

        drop(first);

        let other = KnownPlace::free_in(&folder, "files").unwrap();

        assert_eq!(again.session.as_deref(), Some("one"));
        assert_eq!(other.session, None);

        fs::remove_dir_all(folder).unwrap();
    }
}
