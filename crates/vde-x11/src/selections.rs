use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use rustix::{
    event::PollFlags,
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    io::Errno,
    pipe::{PipeFlags, pipe_with},
};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::Connection as _,
    protocol::{
        xfixes::{ConnectionExt as _, SelectionEventMask, SelectionNotifyEvent as Owned},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux,
            EventMask, PropMode, Property, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT,
            SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::{
    atoms::Atoms,
    desktop::{Desktop, IS_FROM_X11, Shelf, Wanted},
    error::Result,
};

const AT_ONCE: usize = 1 << 17;
const MOST_UNDER_WAY: usize = 32;
const PLAIN: &str = "text/plain";
const PLAIN_UTF8: &str = "text/plain;charset=utf-8";

#[derive(Debug)]
struct ToX11 {
    asked: SelectionRequestEvent,
    kind: Atom,
    from: OwnedFd,
    held: Vec<u8>,
    is_ended: bool,
    is_in_parts: bool,
    is_wanted: bool,
}

#[derive(Debug)]
struct FromX11 {
    window: Window,
    to: OwnedFd,
    held: Vec<u8>,
    written: usize,
    is_in_parts: bool,
    is_ended: bool,
}

#[derive(Debug, Default)]
struct OnShelf {
    is_ours: bool,
    asks_with: Window,
    kinds: Vec<(String, Atom)>,
}

#[derive(Debug, Default)]
pub struct Selections {
    window: Window,
    names: HashMap<Atom, String>,
    copied: OnShelf,
    selected: OnShelf,
    dragged: OnShelf,
    to_x11: Vec<ToX11>,
    from_x11: Vec<FromX11>,
}

impl Selections {
    pub fn over(x11: &RustConnection, atoms: &Atoms, window: Window, root: Window) -> Result<Self> {
        let mut selections = Self {
            window,
            ..Self::default()
        };

        for shelf in Shelf::ALL {
            if shelf != Shelf::Dragged {
                selections.on(shelf).asks_with = asking_window(x11, root)?;
            }

            x11.xfixes_select_selection_input(
                window,
                named(shelf, atoms),
                SelectionEventMask::SET_SELECTION_OWNER
                    | SelectionEventMask::SELECTION_WINDOW_DESTROY
                    | SelectionEventMask::SELECTION_CLIENT_CLOSE,
            )?;
        }

        Ok(selections)
    }

    const fn on(&mut self, shelf: Shelf) -> &mut OnShelf {
        match shelf {
            Shelf::Copied => &mut self.copied,
            Shelf::Selected => &mut self.selected,
            Shelf::Dragged => &mut self.dragged,
        }
    }

    pub fn waits_for(&self) -> impl Iterator<Item = (BorrowedFd<'_>, PollFlags)> {
        let to_x11 = self
            .to_x11
            .iter()
            .filter(|going| going.reads())
            .map(|going| (going.from.as_fd(), PollFlags::IN));
        let from_x11 = self
            .from_x11
            .iter()
            .filter(|going| going.written < going.held.len())
            .map(|going| (going.to.as_fd(), PollFlags::OUT));

        to_x11.chain(from_x11)
    }

    pub fn is_offered(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        desktop: &Desktop,
        shelf: Shelf,
    ) -> Result<()> {
        let kinds = desktop.heard.kinds_on(shelf);
        let is_something = !kinds.is_empty();

        if kinds.iter().any(|kind| kind == IS_FROM_X11) {
            return Ok(());
        }

        let selection = named(shelf, atoms);
        let window = self.window;
        let on = self.on(shelf);

        if is_something || on.is_ours {
            on.is_ours = is_something;
            on.kinds.clear();
            x11.set_selection_owner(
                if is_something { window } else { NONE },
                selection,
                CURRENT_TIME,
            )?;
        }

        Ok(())
    }

    pub fn is_owned(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        desktop: &mut Desktop,
        owned: &Owned,
        root: Window,
    ) -> Result<()> {
        let Some(shelf) = shelf_named(owned.selection, atoms) else {
            return Ok(());
        };

        if owned.owner == self.window {
            return Ok(());
        }

        let on = self.on(shelf);

        on.is_ours = false;

        if owned.owner == NONE {
            let was_of_a_program = !std::mem::take(&mut on.kinds).is_empty();

            if was_of_a_program {
                desktop.copies(shelf, &[]);
            }

            return Ok(());
        }

        if on.asks_with == NONE {
            on.asks_with = asking_window(x11, root)?;
        }

        x11.convert_selection(
            on.asks_with,
            owned.selection,
            atoms.TARGETS,
            atoms._VDE_SELECTION,
            owned.timestamp,
        )?;
        Ok(())
    }

    pub fn is_wanted_by_x11(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        desktop: &Desktop,
        asked: SelectionRequestEvent,
        root: Window,
        is_let: bool,
    ) -> Result<()> {
        if asked.requestor == root {
            return Ok(());
        }

        let kinds = shelf_named(asked.selection, atoms)
            .filter(|shelf| (is_let || *shelf == Shelf::Dragged) && asked.owner == self.window)
            .map(|shelf| (shelf, desktop.heard.kinds_on(shelf)));
        let Some((shelf, kinds)) = kinds.filter(|(_, kinds)| !kinds.is_empty()) else {
            return answers(x11, &asked, NONE);
        };

        let into = into_property(&asked);

        if asked.target == atoms.TARGETS {
            let mut known = vec![atoms.TARGETS, atoms.TIMESTAMP];

            known.extend(self.targets_of(x11, atoms, kinds)?);
            known.sort_unstable();
            known.dedup();
            x11.change_property32(
                PropMode::REPLACE,
                asked.requestor,
                into,
                AtomEnum::ATOM,
                &known,
            )?;
            return answers(x11, &asked, into);
        }

        if asked.target == atoms.TIMESTAMP {
            x11.change_property32(
                PropMode::REPLACE,
                asked.requestor,
                into,
                AtomEnum::INTEGER,
                &[asked.time],
            )?;
            return answers(x11, &asked, into);
        }

        let is_text = [atoms.UTF8_STRING, atoms.TEXT, AtomEnum::STRING.into()];
        let kind = if is_text.contains(&asked.target) {
            utf8_among(kinds).map(str::to_owned)
        } else {
            self.name_of(x11, asked.target)?
                .filter(|name| kinds.contains(name))
        };
        let piped = kind.and_then(|kind| {
            let (from, to) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).ok()?;

            writes_and_waits(&to).ok()?;
            desktop.wants(shelf, kind, to.as_fd());
            Some(from)
        });
        let Some(from) = piped else {
            return answers(x11, &asked, NONE);
        };

        desktop.flush()?;
        x11.change_window_attributes(
            asked.requestor,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::FOCUS_CHANGE),
        )?;

        if self.to_x11.len() == MOST_UNDER_WAY {
            answers(x11, &self.to_x11.remove(0).asked, NONE)?;
        }

        self.to_x11.push(ToX11 {
            kind: if asked.target == atoms.TEXT {
                atoms.UTF8_STRING
            } else {
                asked.target
            },
            asked,
            from,
            held: Vec::new(),
            is_ended: false,
            is_in_parts: false,
            is_wanted: true,
        });
        Ok(())
    }

    pub fn is_wanted_by_the_desktop(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        root: Window,
        wanted: Wanted,
    ) -> Result<()> {
        let Wanted { shelf, kind, to } = wanted;

        let found = self
            .on(shelf)
            .kinds
            .iter()
            .find(|(known, _)| *known == kind)
            .map(|(_, target)| *target);
        let Some(target) = found.filter(|_| gives_up_at_once(&to).is_ok()) else {
            return Ok(());
        };
        let window = asking_window(x11, root)?;

        x11.convert_selection(
            window,
            named(shelf, atoms),
            target,
            atoms._VDE_SELECTION,
            CURRENT_TIME,
        )?;

        if self.from_x11.len() == MOST_UNDER_WAY {
            x11.destroy_window(self.from_x11.remove(0).window)?;
        }

        self.from_x11.push(FromX11 {
            window,
            to,
            held: Vec::new(),
            written: 0,
            is_in_parts: false,
            is_ended: false,
        });
        Ok(())
    }

    pub fn is_answered(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        desktop: &mut Desktop,
        answer: &SelectionNotifyEvent,
    ) -> Result<()> {
        let is_given = answer.property != NONE;

        for shelf in Shelf::KEPT {
            if self.on(shelf).asks_with == answer.requestor {
                let kinds = if is_given {
                    self.kinds_told(x11, atoms, answer.requestor)?
                } else {
                    Vec::new()
                };
                let names: Vec<String> = kinds.iter().map(|(name, _)| name.clone()).collect();

                self.on(shelf).kinds = kinds;
                desktop.copies(shelf, &names);
                return Ok(());
            }
        }

        let Some(at) = self
            .from_x11
            .iter()
            .position(|going| going.window == answer.requestor)
        else {
            return Ok(());
        };

        if !is_given {
            x11.destroy_window(self.from_x11.remove(at).window)?;
            return Ok(());
        }

        self.from_x11[at].takes(x11, atoms)
    }

    pub fn is_changed(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        changed: &PropertyNotifyEvent,
    ) -> Result<()> {
        if changed.state == Property::DELETE {
            for going in &mut self.to_x11 {
                if going.asked.requestor == changed.window
                    && into_property(&going.asked) == changed.atom
                {
                    going.is_wanted = true;
                }
            }

            return Ok(());
        }

        if changed.atom != atoms._VDE_SELECTION {
            return Ok(());
        }

        for going in &mut self.from_x11 {
            if going.window == changed.window && going.is_in_parts {
                going.takes(x11, atoms)?;
            }
        }

        Ok(())
    }

    pub fn goes_on(&mut self, x11: &RustConnection, atoms: &Atoms) -> Result<()> {
        let mut at = 0;

        while at < self.to_x11.len() {
            if self.to_x11[at].goes_on(x11, atoms)? {
                self.to_x11.swap_remove(at);
            } else {
                at += 1;
            }
        }

        at = 0;

        while at < self.from_x11.len() {
            if self.from_x11[at].goes_on(x11, atoms)? {
                x11.destroy_window(self.from_x11.swap_remove(at).window)?;
            } else {
                at += 1;
            }
        }

        Ok(())
    }

    fn kinds_told(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        window: Window,
    ) -> Result<Vec<(String, Atom)>> {
        const MOST_KINDS: u32 = 256;

        let told = x11
            .get_property(
                true,
                window,
                atoms._VDE_SELECTION,
                AtomEnum::ATOM,
                0,
                MOST_KINDS,
            )?
            .reply()?;
        let targets: Vec<Atom> = told.value32().into_iter().flatten().collect();

        self.kinds_among(x11, atoms, &targets)
    }

    pub fn is_dragged(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        targets: &[Atom],
    ) -> Result<Vec<String>> {
        self.dragged.kinds = self.kinds_among(x11, atoms, targets)?;

        Ok(self
            .dragged
            .kinds
            .iter()
            .map(|(name, _)| name.clone())
            .collect())
    }

    pub fn targets_of(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        kinds: &[String],
    ) -> Result<Vec<Atom>> {
        let mut targets = self.atoms_of(x11, kinds)?;

        if utf8_among(kinds).is_some() {
            targets.extend([atoms.UTF8_STRING, atoms.TEXT, AtomEnum::STRING.into()]);
        }

        Ok(targets)
    }

    fn kinds_among(
        &mut self,
        x11: &RustConnection,
        atoms: &Atoms,
        targets: &[Atom],
    ) -> Result<Vec<(String, Atom)>> {
        let mut kinds = Vec::new();

        for target in targets {
            if let Some(name) = self.name_of(x11, *target)?.filter(|name| is_a_kind(name)) {
                kinds.push((name, *target));
            }
        }

        let text = [atoms.UTF8_STRING, AtomEnum::STRING.into(), atoms.TEXT]
            .into_iter()
            .find(|text| targets.contains(text));

        if let Some(text) = text {
            for kind in [PLAIN_UTF8, PLAIN] {
                if !kinds.iter().any(|(known, _)| known == kind) {
                    kinds.push((kind.to_owned(), text));
                }
            }
        }

        Ok(kinds)
    }

    fn name_of(&mut self, x11: &RustConnection, atom: Atom) -> Result<Option<String>> {
        if let Some(name) = self.names.get(&atom) {
            return Ok(Some(name.clone()));
        }

        let told = match x11.get_atom_name(atom)?.reply() {
            Ok(told) => told.name,
            Err(x11rb::errors::ReplyError::X11Error(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let Ok(name) = String::from_utf8(told) else {
            return Ok(None);
        };

        self.names.insert(atom, name.clone());
        Ok(Some(name))
    }

    fn atoms_of(&mut self, x11: &RustConnection, kinds: &[String]) -> Result<Vec<Atom>> {
        let asked: Vec<_> = kinds
            .iter()
            .map(|kind| x11.intern_atom(false, kind.as_bytes()))
            .collect::<std::result::Result<_, _>>()?;
        let mut known = Vec::with_capacity(asked.len());

        for (kind, asked) in kinds.iter().zip(asked) {
            let atom = asked.reply()?.atom;

            self.names.insert(atom, kind.clone());
            known.push(atom);
        }

        Ok(known)
    }
}

impl ToX11 {
    fn reads(&self) -> bool {
        !self.is_ended && self.held.len() < AT_ONCE && (self.is_wanted || !self.is_in_parts)
    }

    fn goes_on(&mut self, x11: &RustConnection, atoms: &Atoms) -> Result<bool> {
        if self.reads() {
            self.is_ended = reads_on(&self.from, &mut self.held);
        }

        let into = into_property(&self.asked);
        let is_full = self.held.len() >= AT_ONCE;

        if !self.is_in_parts {
            if self.is_ended {
                self.gives(x11)?;
                answers(x11, &self.asked, into)?;
                return Ok(true);
            }

            if is_full {
                self.is_in_parts = true;
                self.is_wanted = false;
                x11.change_property32(
                    PropMode::REPLACE,
                    self.asked.requestor,
                    into,
                    atoms.INCR,
                    &[AT_ONCE as u32],
                )?;
                answers(x11, &self.asked, into)?;
            }

            return Ok(false);
        }

        if !self.is_wanted || !(is_full || self.is_ended) {
            return Ok(false);
        }

        let is_the_end = self.held.is_empty();

        self.gives(x11)?;
        self.held.clear();
        self.is_wanted = false;
        Ok(is_the_end)
    }

    fn gives(&self, x11: &RustConnection) -> Result<()> {
        x11.change_property8(
            PropMode::REPLACE,
            self.asked.requestor,
            into_property(&self.asked),
            self.kind,
            &self.held,
        )?;
        Ok(())
    }
}

impl FromX11 {
    fn takes(&mut self, x11: &RustConnection, atoms: &Atoms) -> Result<()> {
        const ALL: u32 = u32::MAX / 4;

        if self.is_ended || self.written < self.held.len() {
            return Ok(());
        }

        let told = x11
            .get_property(
                false,
                self.window,
                atoms._VDE_SELECTION,
                AtomEnum::ANY,
                0,
                ALL,
            )?
            .reply()?;

        if told.type_ == atoms.INCR {
            self.is_in_parts = true;
            x11.delete_property(self.window, atoms._VDE_SELECTION)?;
            return Ok(());
        }

        if self.is_in_parts && told.type_ == NONE {
            return Ok(());
        }

        self.is_ended = !self.is_in_parts || told.value.is_empty();
        self.held = told.value;
        self.written = 0;
        Ok(())
    }

    fn goes_on(&mut self, x11: &RustConnection, atoms: &Atoms) -> Result<bool> {
        let had_some = self.written < self.held.len();

        while self.written < self.held.len() {
            match rustix::io::write(&self.to, &self.held[self.written..]) {
                Ok(written) => self.written += written,
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => return Ok(false),
                Err(_) => return Ok(true),
            }
        }

        if had_some && !self.is_ended {
            x11.delete_property(self.window, atoms._VDE_SELECTION)?;
        }

        Ok(self.is_ended)
    }
}

fn asking_window(x11: &RustConnection, root: Window) -> Result<Window> {
    let window = x11.generate_id()?;

    x11.create_window(
        0,
        window,
        root,
        -1,
        -1,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(EventMask::PROPERTY_CHANGE),
    )?;
    Ok(window)
}

fn answers(x11: &RustConnection, asked: &SelectionRequestEvent, property: Atom) -> Result<()> {
    let answer = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: asked.time,
        requestor: asked.requestor,
        selection: asked.selection,
        target: asked.target,
        property,
    };

    x11.send_event(false, asked.requestor, EventMask::NO_EVENT, answer)?;
    Ok(())
}

const fn into_property(asked: &SelectionRequestEvent) -> Atom {
    if asked.property == NONE {
        asked.target
    } else {
        asked.property
    }
}

const fn named(shelf: Shelf, atoms: &Atoms) -> Atom {
    match shelf {
        Shelf::Copied => atoms.CLIPBOARD,
        Shelf::Selected => atoms.PRIMARY,
        Shelf::Dragged => atoms.XdndSelection,
    }
}

fn shelf_named(selection: Atom, atoms: &Atoms) -> Option<Shelf> {
    Shelf::ALL
        .into_iter()
        .find(|shelf| named(*shelf, atoms) == selection)
}

fn utf8_among(kinds: &[String]) -> Option<&str> {
    [PLAIN_UTF8, "UTF8_STRING", PLAIN]
        .into_iter()
        .find(|wanted| kinds.iter().any(|kind| kind == wanted))
}

fn is_a_kind(name: &str) -> bool {
    name.contains('/') || name.starts_with("x-")
}

fn writes_and_waits(to: &OwnedFd) -> std::result::Result<(), Errno> {
    fcntl_setfl(to, fcntl_getfl(to)? - OFlags::NONBLOCK)
}

fn gives_up_at_once(to: &OwnedFd) -> std::result::Result<(), Errno> {
    fcntl_setfl(to, fcntl_getfl(to)? | OFlags::NONBLOCK)
}

fn reads_on(from: &OwnedFd, held: &mut Vec<u8>) -> bool {
    let mut part = [0; 1 << 14];

    while held.len() < AT_ONCE {
        let room = part.len().min(AT_ONCE - held.len());

        match rustix::io::read(from, &mut part[..room]) {
            Ok(0) => return true,
            Ok(read) => held.extend_from_slice(&part[..read]),
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => return false,
            Err(_) => return true,
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::{PLAIN, PLAIN_UTF8, is_a_kind, utf8_among};

    #[test]
    fn text_is_taken_as_utf8_where_it_is_given_and_a_note_that_it_is_secret_is_passed_on() {
        let kinds = |kinds: &[&str]| -> Vec<String> {
            kinds.iter().map(|kind| (*kind).to_owned()).collect()
        };

        assert_eq!(
            utf8_among(&kinds(&["text/html", PLAIN, PLAIN_UTF8])),
            Some(PLAIN_UTF8)
        );
        assert_eq!(utf8_among(&kinds(&[PLAIN])), Some(PLAIN));
        assert_eq!(utf8_among(&kinds(&["image/png"])), None);
        assert!(is_a_kind("x-kde-passwordManagerHint"));
        assert!(!is_a_kind("MULTIPLE"));
    }
}
