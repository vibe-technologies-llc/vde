use std::{
    collections::{BTreeSet, HashMap},
    fs,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process,
    time::Instant,
};

use rustix::{
    event::PollFlags,
    fs::{MemfdFlags, memfd_create},
    io::Errno,
    process::{Pid, Signal, kill_process},
};
use vde_protocol::x11::client::vde_x11_window_v1::{self, Edge, Manner, State, VdeX11WindowV1};
use wayland_client::Proxy;
use x11rb::{
    COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE,
    connection::{Connection as _, RequestConnection as _},
    errors::ReplyError,
    protocol::{
        Event,
        composite::{ConnectionExt as _, Redirect},
        present::{self, CompleteKind, CompleteNotifyEvent, ConnectionExt as _},
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        sync::{ChangeAlarmAux, ConnectionExt as _, CreateAlarmAux, Int64, TESTTYPE, VALUETYPE},
        xfixes::{ClientDisconnectFlags, ConnectionExt as _},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigWindow,
            ConfigureNotifyEvent, ConfigureRequestEvent, ConfigureWindowAux, ConnectionExt as _,
            CreateWindowAux, EventMask, InputFocus, NotifyDetail, NotifyMode, PropMode, StackMode,
            Window, WindowClass,
        },
    },
    rust_connection::{DefaultStream, RustConnection},
    wrapper::ConnectionExt as _,
};

use crate::{
    atoms::Atoms,
    desktop::{Desktop, Free, Shelf, Wish},
    dragging::{Around, Dragging},
    error::{Error, Result},
    looks::Dress,
    pace::{Pace, Step},
    selections::Selections,
    told::{self, Icon, Told, smaller_screens},
};

const IS_WITHDRAWN: u32 = 0;
const IS_NORMAL: u32 = 1;
const IS_ICONIC: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
enum Drawn {
    Counted { counter: u32, alarm: u32 },
    Presented { watch: u32, since: Option<u32> },
}

#[derive(Debug)]
struct Paced {
    by: Drawn,
    pace: Pace,
}

#[derive(Debug)]
struct Known {
    raw: Option<VdeX11WindowV1>,
    is_loose: bool,
    lies: Area,
    is_to_fill: Option<Area>,
    serial: Option<(u32, u32)>,
    told: Option<Told>,
    is: State,
    is_its_process_said: bool,
    paced: Option<Paced>,
}

#[derive(Debug)]
pub struct Manager {
    x11: RustConnection,
    atoms: Atoms,
    root: Window,
    sign: Window,
    windows: HashMap<Window, Known>,
    in_order: Vec<Window>,
    stale: BTreeSet<Window>,
    focused: Option<Window>,
    bar: u32,
    free: Option<Free>,
    selections: Selections,
    dragging: Dragging,
    dress: Dress,
    density: u32,
    tells_of_frames: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WithTheKeys {
    TheOneInFront,
    AMenu,
    Another,
    Nobody,
}

impl WithTheKeys {
    fn gives_them_back(self, detail: NotifyDetail) -> bool {
        match self {
            Self::TheOneInFront | Self::AMenu => false,
            Self::Another => detail != NotifyDetail::POINTER,

            Self::Nobody => [
                NotifyDetail::INFERIOR,
                NotifyDetail::POINTER_ROOT,
                NotifyDetail::NONE,
            ]
            .contains(&detail),
        }
    }
}

impl Drawn {
    const fn counter(&self) -> Option<u32> {
        match self {
            Self::Counted { counter, .. } => Some(*counter),
            Self::Presented { .. } => None,
        }
    }
}

impl Area {
    fn aux(self) -> ConfigureWindowAux {
        ConfigureWindowAux::new()
            .x(self.x)
            .y(self.y)
            .width(self.width)
            .height(self.height)
    }
}

impl Known {
    const fn at(lies: Area, is_loose: bool) -> Self {
        Self {
            raw: None,
            is_loose,
            lies,
            is_to_fill: None,
            serial: None,
            told: None,
            is: State::empty(),
            is_its_process_said: false,
            paced: None,
        }
    }

    fn tells_where_it_lies(&self) {
        if let Some(raw) = &self.raw {
            let Area {
                x,
                y,
                width,
                height,
            } = self.lies;

            raw.lies(x, y, width as i32, height as i32);
        }
    }
}

impl Manager {
    pub fn over(stream: UnixStream, desktop: &Desktop) -> Result<Self> {
        let failed = |source| Error::NoServer {
            source: Box::new(source),
        };
        let (stream, _) =
            DefaultStream::from_unix_stream(stream).map_err(|source| Error::Sockets { source })?;

        let x11 = RustConnection::connect_to_stream(stream, 0).map_err(failed)?;
        let atoms = Atoms::new(&x11)?.reply()?;
        let root = x11.setup().roots[0].root;
        let sign = x11.generate_id()?;

        let watches = EventMask::SUBSTRUCTURE_REDIRECT
            | EventMask::SUBSTRUCTURE_NOTIFY
            | EventMask::PROPERTY_CHANGE
            | EventMask::FOCUS_CHANGE;

        x11.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(watches))?
            .check()?;
        x11.composite_redirect_subwindows(root, Redirect::MANUAL)?
            .check()?;
        x11.sync_initialize(3, 1)?.reply()?;

        let tells_of_frames = x11
            .extension_information(present::X11_EXTENSION_NAME)?
            .is_some();

        x11.create_window(
            COPY_DEPTH_FROM_PARENT,
            sign,
            root,
            -1,
            -1,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().override_redirect(1),
        )?;

        ends_without_programs(&x11)?;

        let selections = Selections::over(&x11, &atoms, sign, root)?;
        let dragging = Dragging::over(&x11, &atoms, sign, root)?;

        let mut manager = Self {
            x11,
            atoms,
            root,
            sign,
            windows: HashMap::new(),
            in_order: Vec::new(),
            stale: BTreeSet::new(),
            focused: None,
            bar: 0,
            free: None,
            selections,
            dragging,
            dress: Dress::new(),
            density: desktop.heard.density,
            tells_of_frames,
        };

        manager
            .dress
            .takes_over(&manager.x11, &manager.atoms, root, sign, manager.density)?;
        manager.says_who_it_is()?;

        for shelf in Shelf::KEPT {
            manager
                .selections
                .is_offered(&manager.x11, &manager.atoms, desktop, shelf)?;
        }

        Ok(manager)
    }

    fn says_who_it_is(&self) -> Result<()> {
        let Self {
            x11,
            atoms,
            root,
            sign,
            ..
        } = self;
        let supported = [
            atoms._NET_ACTIVE_WINDOW,
            atoms._NET_CLIENT_LIST,
            atoms._NET_CLIENT_LIST_STACKING,
            atoms._NET_CLOSE_WINDOW,
            atoms._NET_CURRENT_DESKTOP,
            atoms._NET_FRAME_EXTENTS,
            atoms._NET_NUMBER_OF_DESKTOPS,
            atoms._NET_REQUEST_FRAME_EXTENTS,
            atoms._NET_SUPPORTING_WM_CHECK,
            atoms._NET_WM_MOVERESIZE,
            atoms._NET_WM_NAME,
            atoms._NET_WM_PING,
            atoms._NET_WM_STATE,
            atoms._NET_WM_STATE_ABOVE,
            atoms._NET_WM_STATE_DEMANDS_ATTENTION,
            atoms._NET_WM_STATE_FOCUSED,
            atoms._NET_WM_STATE_FULLSCREEN,
            atoms._NET_WM_STATE_HIDDEN,
            atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            atoms._NET_WM_STATE_MAXIMIZED_VERT,
            atoms._NET_WM_STATE_MODAL,
            atoms._NET_WM_SYNC_REQUEST,
            atoms._NET_WM_WINDOW_TYPE,
            atoms._NET_WORKAREA,
            atoms._GTK_FRAME_EXTENTS,
        ];

        for window in [*root, *sign] {
            self.says_window(window, atoms._NET_SUPPORTING_WM_CHECK, &[*sign])?;
        }

        x11.change_property8(
            PropMode::REPLACE,
            *sign,
            atoms._NET_WM_NAME,
            atoms.UTF8_STRING,
            b"VDE",
        )?;
        self.says_atoms(*root, atoms._NET_SUPPORTED, &supported)?;
        self.says_number(*root, atoms._NET_NUMBER_OF_DESKTOPS, 1)?;
        self.says_number(*root, atoms._NET_CURRENT_DESKTOP, 0)?;
        self.says_window(*root, atoms._NET_ACTIVE_WINDOW, &[NONE])?;
        self.says_window(*root, atoms._NET_CLIENT_LIST, &[])?;
        self.says_window(*root, atoms._NET_CLIENT_LIST_STACKING, &[])?;
        x11.set_selection_owner(*sign, atoms.WM_S0, CURRENT_TIME)?;
        x11.set_selection_owner(*sign, atoms._NET_WM_CM_S0, CURRENT_TIME)?;
        x11.flush()?;
        Ok(())
    }

    fn says_number(&self, on: Window, property: Atom, number: u32) -> Result<()> {
        self.x11.change_property32(
            PropMode::REPLACE,
            on,
            property,
            AtomEnum::CARDINAL,
            &[number],
        )?;
        Ok(())
    }

    fn says_atoms(&self, on: Window, property: Atom, atoms: &[Atom]) -> Result<()> {
        self.x11
            .change_property32(PropMode::REPLACE, on, property, AtomEnum::ATOM, atoms)?;
        Ok(())
    }

    fn says_window(&self, on: Window, property: Atom, windows: &[Window]) -> Result<()> {
        self.x11
            .change_property32(PropMode::REPLACE, on, property, AtomEnum::WINDOW, windows)?;
        Ok(())
    }

    pub fn runs(&mut self, desktop: &mut Desktop) -> Result<()> {
        loop {
            while let Some(event) = self.x11.poll_for_event()? {
                self.hears(event, desktop)?;
            }

            self.tells_what_changed()?;
            self.says_how_things_look(desktop.heard.density)?;

            for (window, wish) in latest(std::mem::take(&mut desktop.heard.wishes)) {
                self.does(window, wish)?;
            }

            self.gives_the_keys(desktop)?;
            self.passes_on_what_is_dragged(desktop)?;

            if desktop.heard.bar != self.bar {
                self.bar = desktop.heard.bar;
                self.says_how_high_every_bar_is()?;
            }

            if let Some(free) = desktop.heard.free.filter(|free| self.free != Some(*free)) {
                self.free = Some(free);
                self.says_what_is_free(free)?;
            }

            self.gives_up_on_the_slow()?;
            self.passes_on_what_is_copied(desktop)?;
            self.x11.flush()?;

            if let Some(event) = self.x11.poll_for_event()? {
                self.hears(event, desktop)?;
                continue;
            }

            let x11 = (self.x11.stream().as_fd(), PollFlags::IN);

            let patience = self
                .windows
                .values()
                .filter_map(|known| known.paced.as_ref()?.pace.due())
                .min()
                .map(|due| due.saturating_duration_since(Instant::now()));

            desktop.wait_with(
                std::iter::once(x11)
                    .chain(self.dress.waits_for())
                    .chain(self.selections.waits_for()),
                patience,
            )?;
        }
    }

    fn says_how_things_look(&mut self, density: u32) -> Result<()> {
        let is_said_anew = self.dress.heeds_the_settings();

        if !is_said_anew && density == self.density {
            return Ok(());
        }

        self.density = density;
        self.dress
            .puts_on(&self.x11, &self.atoms, self.root, self.sign, density)
    }

    fn passes_on_what_is_dragged(&mut self, desktop: &mut Desktop) -> Result<()> {
        for news in std::mem::take(&mut desktop.heard.drags) {
            let mut around = Around {
                x11: &self.x11,
                atoms: &self.atoms,
                desktop: &mut *desktop,
                selections: &mut self.selections,
            };

            self.dragging.hears(&mut around, news)?;
        }

        Ok(())
    }

    fn passes_on_what_is_copied(&mut self, desktop: &mut Desktop) -> Result<()> {
        for shelf in Shelf::KEPT {
            if desktop.heard.is_offered_anew(shelf) {
                self.selections
                    .is_offered(&self.x11, &self.atoms, desktop, shelf)?;
            }
        }

        for wanted in std::mem::take(&mut desktop.heard.wanted) {
            self.selections
                .is_wanted_by_the_desktop(&self.x11, &self.atoms, self.root, wanted)?;
        }

        self.selections.goes_on(&self.x11, &self.atoms)
    }

    fn says_what_is_free(&self, free: Free) -> Result<()> {
        let Free {
            at: (x, y),
            size: (width, height),
        } = free;

        self.x11.change_property32(
            PropMode::REPLACE,
            self.root,
            self.atoms._NET_WORKAREA,
            AtomEnum::CARDINAL,
            &[x.unsigned_abs(), y.unsigned_abs(), width, height],
        )?;
        Ok(())
    }

    pub fn leaves(&mut self) {
        for (_, known) in self.windows.drain() {
            if let Some(raw) = known.raw {
                raw.destroy();
            }
        }
    }

    fn hears(&mut self, event: Event, desktop: &mut Desktop) -> Result<()> {
        match event {
            Event::CreateNotify(made)
                if made.window != self.sign && !self.dragging.is_the_net(made.window) =>
            {
                let lies = Area {
                    x: made.x.into(),
                    y: made.y.into(),
                    width: made.width.into(),
                    height: made.height.into(),
                };

                self.windows
                    .insert(made.window, Known::at(lies, made.override_redirect));

                let watches = EventMask::PROPERTY_CHANGE | EventMask::FOCUS_CHANGE;

                self.x11.change_window_attributes(
                    made.window,
                    &ChangeWindowAttributesAux::new().event_mask(watches),
                )?;
            }

            Event::MapRequest(asked) => self.maps(asked.window, desktop)?,

            Event::MapNotify(mapped) => {
                if let Some(known) = self.windows.get_mut(&mapped.window) {
                    known.is_loose = mapped.override_redirect;

                    if known.is_loose && known.raw.is_none() {
                        self.brings(mapped.window, desktop)?;
                    }
                }
            }

            Event::UnmapNotify(gone) => self.takes_away(gone.window)?,

            Event::SyncAlarmNotify(alarm) => {
                self.is_counted(alarm.alarm, whole(alarm.counter_value))?;
            }

            Event::PresentCompleteNotify(shown) => self.is_presented(&shown)?,

            Event::DestroyNotify(gone) => {
                self.takes_away(gone.window)?;
                self.windows.remove(&gone.window);
                self.dragging.is_without(gone.window);
                self.stale.remove(&gone.window);
            }

            Event::ConfigureRequest(asked) => self.is_asked_to_lie(&asked)?,
            Event::ConfigureNotify(told) => self.lies_now(&told),

            Event::PropertyNotify(told)
                if told.atom == self.atoms._XWAYLAND_RANDR_EMU_MONITOR_RECTS =>
            {
                self.fills_what_it_was_told_to(told.window)?;
            }

            Event::PropertyNotify(told) => {
                if self.is_told_by(told.atom) {
                    self.stale.insert(told.window);
                }

                self.selections.is_changed(&self.x11, &self.atoms, &told)?;
            }

            Event::XfixesSelectionNotify(owned) if owned.selection == self.atoms.XdndSelection => {
                let around = Around {
                    x11: &self.x11,
                    atoms: &self.atoms,
                    desktop,
                    selections: &mut self.selections,
                };

                self.dragging.is_owned(&around, owned.owner);
            }

            Event::XfixesSelectionNotify(owned) => {
                self.selections
                    .is_owned(&self.x11, &self.atoms, desktop, &owned, self.root)?;
            }

            Event::XfixesCursorNotify(shown) => {
                self.dress.a_pointer_is_shown(&self.x11, shown.name)?;
            }

            Event::SelectionRequest(asked) => {
                self.selections.is_wanted_by_x11(
                    &self.x11,
                    &self.atoms,
                    desktop,
                    asked,
                    self.root,
                    self.focused.is_some(),
                )?;
            }

            Event::SelectionNotify(answer) => {
                self.selections
                    .is_answered(&self.x11, &self.atoms, desktop, &answer)?;
            }

            Event::ClientMessage(message) => {
                let mut around = Around {
                    x11: &self.x11,
                    atoms: &self.atoms,
                    desktop,
                    selections: &mut self.selections,
                };

                if !self.dragging.is_told(&mut around, &message)? {
                    self.is_asked(&message)?;
                }
            }

            Event::FocusIn(focused) => {
                let has_moved = !matches!(focused.mode, NotifyMode::GRAB | NotifyMode::UNGRAB);
                let who = self.who_has_the_keys(focused.event);

                if has_moved
                    && who.gives_them_back(focused.detail)
                    && let Some(focused) = self.focused
                {
                    self.focuses(Some(focused))?;
                }
            }

            Event::Error(error) => tracing::debug!(?error, "an X11 window was gone already"),
            _ => {}
        }

        Ok(())
    }

    fn is_told_by(&self, atom: Atom) -> bool {
        let atoms = &self.atoms;

        [
            AtomEnum::WM_NAME.into(),
            AtomEnum::WM_CLASS.into(),
            AtomEnum::WM_NORMAL_HINTS.into(),
            AtomEnum::WM_HINTS.into(),
            AtomEnum::WM_TRANSIENT_FOR.into(),
            atoms.WM_PROTOCOLS,
            atoms._NET_WM_NAME,
            atoms._NET_WM_ICON,
            atoms._NET_WM_WINDOW_TYPE,
            atoms._MOTIF_WM_HINTS,
            atoms._GTK_FRAME_EXTENTS,
            atoms._NET_WM_SYNC_REQUEST_COUNTER,
        ]
        .contains(&atom)
    }

    fn maps(&mut self, window: Window, desktop: &Desktop) -> Result<()> {
        if !self.windows.contains_key(&window) {
            return Ok(());
        }

        self.brings(window, desktop)?;
        self.x11.map_window(window)?;
        self.is_in_state(window, IS_NORMAL)?;
        self.says_how_high_the_bar_is(window)?;

        if !self.in_order.contains(&window) {
            self.in_order.push(window);
            self.says_which_there_are()?;
        }

        Ok(())
    }

    fn brings(&mut self, window: Window, desktop: &Desktop) -> Result<()> {
        let told = told::read(&self.x11, &self.atoms, window)?;
        let parent = self.raw_of_the_parent(&told);
        let atoms = &self.atoms;
        let Some(known) = self.windows.get_mut(&window) else {
            return Ok(());
        };

        if known.raw.is_some() {
            return Ok(());
        }

        let raw = desktop.window(window, known.is_loose);

        if let Some((lo, hi)) = known.serial {
            raw.drawn_on(lo, hi);
        }

        describe(&raw, &told, parent.as_ref());
        gives_the_icon(&raw, told.icon.as_ref());
        known.raw = Some(raw.clone());
        known.tells_where_it_lies();
        raw.done();

        for state in &told.states {
            if let Some(state) = state_named(atoms, *state) {
                raw.wants(state, 1);
            }
        }

        known.told = Some(told);
        self.stale.remove(&window);
        Ok(())
    }

    fn raw_of_the_parent(&self, told: &Told) -> Option<VdeX11WindowV1> {
        self.windows.get(&told.belongs_to?)?.raw.clone()
    }

    fn takes_away(&mut self, window: Window) -> Result<()> {
        let Some(known) = self.windows.get_mut(&window) else {
            return Ok(());
        };

        known.serial = None;
        known.told = None;
        known.is = State::empty();

        let was_managed = !known.is_loose;

        if let Some(raw) = known.raw.take() {
            raw.destroy();
        }

        self.stops_pacing(window)?;

        if self.focused == Some(window) {
            self.focused = None;
            self.says_window(self.root, self.atoms._NET_ACTIVE_WINDOW, &[NONE])?;
        }

        if was_managed && self.in_order.contains(&window) {
            self.in_order.retain(|known| *known != window);
            self.says_which_there_are()?;
            self.is_in_state(window, IS_WITHDRAWN)?;
            self.x11.delete_property(window, self.atoms._NET_WM_STATE)?;
        }

        Ok(())
    }

    fn says_which_there_are(&self) -> Result<()> {
        self.says_window(self.root, self.atoms._NET_CLIENT_LIST, &self.in_order)?;
        self.says_window(
            self.root,
            self.atoms._NET_CLIENT_LIST_STACKING,
            &self.in_order,
        )
    }

    fn is_in_state(&self, window: Window, state: u32) -> Result<()> {
        self.x11.change_property32(
            PropMode::REPLACE,
            window,
            self.atoms.WM_STATE,
            self.atoms.WM_STATE,
            &[state, NONE],
        )?;
        Ok(())
    }

    fn says_how_high_every_bar_is(&self) -> Result<()> {
        for window in &self.in_order {
            self.says_how_high_the_bar_is(*window)?;
        }

        Ok(())
    }

    fn says_how_high_the_bar_is(&self, window: Window) -> Result<()> {
        let bar = self.windows.get(&window).map_or(self.bar, |known| {
            let is_bare = known
                .told
                .as_ref()
                .is_some_and(|told| told.manners.contains(Manner::Bare));

            bar_above(is_bare, known.is, self.bar)
        });

        self.x11.change_property32(
            PropMode::REPLACE,
            window,
            self.atoms._NET_FRAME_EXTENTS,
            AtomEnum::CARDINAL,
            &[0, 0, bar, 0],
        )?;
        Ok(())
    }

    fn is_asked_to_lie(&mut self, asked: &ConfigureRequestEvent) -> Result<()> {
        let Some(known) = self.windows.get_mut(&asked.window) else {
            return Ok(());
        };
        let says = |part| asked.value_mask.contains(part);
        let before = known.lies;

        let wanted = Area {
            x: if says(ConfigWindow::X) {
                asked.x.into()
            } else {
                before.x
            },
            y: if says(ConfigWindow::Y) {
                asked.y.into()
            } else {
                before.y
            },
            width: if says(ConfigWindow::WIDTH) {
                asked.width.into()
            } else {
                before.width
            },
            height: if says(ConfigWindow::HEIGHT) {
                asked.height.into()
            } else {
                before.height
            },
        };

        if known.raw.is_some() && !known.is_loose {
            known.lies = wanted;
            known.tells_where_it_lies();
            known.lies = before;

            if let Some(raw) = &known.raw {
                raw.done();
            }

            return self.says_where_it_lies(asked.window);
        }

        known.lies = wanted;
        self.x11.configure_window(asked.window, &wanted.aux())?;
        Ok(())
    }

    fn lies_now(&mut self, told: &ConfigureNotifyEvent) {
        let Some(known) = self.windows.get_mut(&told.window) else {
            return;
        };
        let now = Area {
            x: told.x.into(),
            y: told.y.into(),
            width: told.width.into(),
            height: told.height.into(),
        };

        known.is_loose = told.override_redirect;

        if let Some(Paced {
            by: Drawn::Presented { since, .. },
            ..
        }) = &mut known.paced
        {
            since.get_or_insert(0);
        }

        if known.lies != now {
            known.lies = now;

            if known.is_loose {
                known.tells_where_it_lies();

                if let Some(raw) = &known.raw {
                    raw.done();
                }
            }
        }
    }

    fn says_where_it_lies(&self, window: Window) -> Result<()> {
        let Some(Known { lies, .. }) = self.windows.get(&window) else {
            return Ok(());
        };
        let event = ConfigureNotifyEvent {
            response_type: x11rb::protocol::xproto::CONFIGURE_NOTIFY_EVENT,
            sequence: 0,
            event: window,
            window,
            above_sibling: NONE,
            x: lies.x as i16,
            y: lies.y as i16,
            width: lies.width as u16,
            height: lies.height as u16,
            border_width: 0,
            override_redirect: false,
        };

        self.x11
            .send_event(false, window, EventMask::STRUCTURE_NOTIFY, event)?;
        Ok(())
    }

    fn tells_what_changed(&mut self) -> Result<()> {
        for window in std::mem::take(&mut self.stale) {
            let is_shown = self
                .windows
                .get(&window)
                .is_some_and(|known| known.raw.is_some());

            if !is_shown {
                continue;
            }

            let told = told::read(&self.x11, &self.atoms, window)?;
            let parent = self.raw_of_the_parent(&told);
            let Some(known) = self.windows.get_mut(&window) else {
                continue;
            };

            let is_bare_anew = known
                .told
                .as_ref()
                .is_none_or(|before| before.manners != told.manners);
            let is_urgent_anew =
                told.is_urgent && known.told.as_ref().is_none_or(|before| !before.is_urgent);

            if let Some(raw) = known
                .raw
                .as_ref()
                .filter(|_| known.told.as_ref() != Some(&told))
            {
                describe(raw, &told, parent.as_ref());

                if known.told.as_ref().and_then(|before| before.icon.as_ref()) != told.icon.as_ref()
                {
                    gives_the_icon(raw, told.icon.as_ref());
                }

                raw.done();

                if is_urgent_anew {
                    raw.asks_to_be_seen();
                }
            }

            known.told = Some(told);

            if is_bare_anew {
                self.says_how_high_the_bar_is(window)?;
            }
        }

        Ok(())
    }

    fn has_answered(&self, serial: u32, window: Window) {
        if let Some(raw) = self
            .windows
            .get(&window)
            .and_then(|known| known.raw.as_ref())
        {
            raw.pong(serial);
        }
    }

    fn is_asked(&mut self, message: &ClientMessageEvent) -> Result<()> {
        const IN_THE_ROW: u32 = 0;

        let atoms = self.atoms;
        let data = message.data.as_data32();

        if message.window == self.root
            && message.type_ == atoms.WM_PROTOCOLS
            && data[0] == atoms._NET_WM_PING
        {
            self.has_answered(data[1], data[2]);
            return Ok(());
        }

        let Some(known) = self.windows.get_mut(&message.window) else {
            return Ok(());
        };
        let kind = message.type_;

        if kind == atoms.WL_SURFACE_SERIAL {
            known.serial = Some((data[0], data[1]));

            if let Some(raw) = &known.raw {
                raw.drawn_on(data[0], data[1]);
            }

            return Ok(());
        }

        if kind == atoms._NET_REQUEST_FRAME_EXTENTS {
            return self.says_how_high_the_bar_is(message.window);
        }

        if kind == atoms._NET_CLOSE_WINDOW {
            return self.closes(message.window);
        }

        let Some(raw) = &known.raw else {
            return Ok(());
        };

        if kind == atoms._NET_ACTIVE_WINDOW {
            raw.asks_to_be_seen();
        } else if kind == atoms.WM_CHANGE_STATE && data[IN_THE_ROW as usize] == IS_ICONIC {
            raw.wants(State::Minimized, 1);
        } else if kind == atoms._NET_WM_MOVERESIZE {
            match way_of(data[2]) {
                Some(Way::Moves) => raw._move(),
                Some(Way::Resizes(edges)) => raw.resize(edges),
                None => {}
            }
        } else if kind == atoms._NET_WM_STATE {
            let named: BTreeSet<Atom> = data[1..3].iter().copied().collect();

            for name in named {
                if name == atoms._NET_WM_STATE_DEMANDS_ATTENTION && data[0] != 0 {
                    raw.asks_to_be_seen();
                } else if let Some(state) = state_named(&atoms, name) {
                    let is_wanted = match data[0] {
                        0 => false,
                        1 => true,
                        _ => !known.is.contains(state),
                    };

                    raw.wants(state, is_wanted.into());
                }
            }
        }

        Ok(())
    }

    fn does(&mut self, window: Window, wish: Wish) -> Result<()> {
        match wish {
            Wish::Closes => self.closes(window),
            Wish::Is(states) => self.is_now(window, states),
            Wish::Pings(serial) => self.pings(window, serial),
            Wish::Ends => self.ends(window),

            Wish::Lies { at: (x, y), size } => {
                let Some(known) = self.windows.get_mut(&window) else {
                    return Ok(());
                };
                let before = known
                    .paced
                    .as_ref()
                    .map_or(known.lies, |paced| paced.pace.wanted());
                let (width, height) = size.unwrap_or((before.width, before.height));

                let told = Area {
                    x,
                    y,
                    width,
                    height,
                };
                let fills = known.is.contains(State::Fullscreen);

                known.is_to_fill = fills.then_some(told);

                let wanted = if fills {
                    as_large_as_it_set_the_screen(
                        told,
                        &smaller_screens(&self.x11, &self.atoms, window)?,
                    )
                } else {
                    told
                };

                if wanted == before {
                    return self.says_where_it_lies(window);
                }

                self.goes_to(window, wanted)
            }
        }
    }

    fn fills_what_it_was_told_to(&mut self, window: Window) -> Result<()> {
        let Some(Area {
            x,
            y,
            width,
            height,
        }) = self.windows.get(&window).and_then(|known| known.is_to_fill)
        else {
            return Ok(());
        };

        self.does(
            window,
            Wish::Lies {
                at: (x, y),
                size: Some((width, height)),
            },
        )
    }

    fn goes_to(&mut self, window: Window, to: Area) -> Result<()> {
        self.paces(window, to)?;

        let Some(known) = self.windows.get_mut(&window) else {
            return Ok(());
        };
        let step = match &mut known.paced {
            Some(paced) => paced.pace.goes_to(to, Instant::now()),
            None => Some(Step { to, drawn_at: None }),
        };

        match step {
            Some(step) => self.takes(window, step),
            None => Ok(()),
        }
    }

    fn paces(&mut self, window: Window, to: Area) -> Result<()> {
        let Some(known) = self.windows.get(&window) else {
            return Ok(());
        };
        let can_be_paced = known.raw.is_some() && !known.is_loose;

        let counter = known
            .told
            .as_ref()
            .and_then(|told| told.counter)
            .filter(|_| can_be_paced);

        if known
            .paced
            .as_ref()
            .is_some_and(|paced| paced.by.counter() == counter)
        {
            return Ok(());
        }

        let lies = known.lies;

        self.stops_pacing(window)?;

        if !can_be_paced || (to.width, to.height) == (lies.width, lies.height) {
            return Ok(());
        }

        let Some(counter) = counter else {
            return self.paces_by_frames(window, lies);
        };

        let value = match self.x11.sync_query_counter(counter)?.reply() {
            Ok(reply) => whole(reply.counter_value),
            Err(ReplyError::X11Error(_)) => return Ok(()),
            Err(ReplyError::ConnectionError(error)) => return Err(error.into()),
        };
        let alarm = self.x11.generate_id()?;

        self.x11.sync_create_alarm(
            alarm,
            &CreateAlarmAux::new()
                .counter(counter)
                .value_type(VALUETYPE::ABSOLUTE)
                .value(halves(value.wrapping_add(1)))
                .test_type(TESTTYPE::POSITIVE_COMPARISON)
                .delta(halves(1))
                .events(1),
        )?;

        if let Some(known) = self.windows.get_mut(&window) {
            known.paced = Some(Paced {
                by: Drawn::Counted { counter, alarm },
                pace: Pace::from(value, lies),
            });
        }

        Ok(())
    }

    fn paces_by_frames(&mut self, window: Window, lies: Area) -> Result<()> {
        if !self.tells_of_frames {
            return Ok(());
        }

        let watch = self.x11.generate_id()?;

        if let Some(known) = self.windows.get_mut(&window) {
            known.paced = Some(Paced {
                by: Drawn::Presented { watch, since: None },
                pace: Pace::by_frames(lies),
            });
        }

        Ok(())
    }

    fn stops_pacing(&mut self, window: Window) -> Result<()> {
        let Some(paced) = self
            .windows
            .get_mut(&window)
            .and_then(|known| known.paced.take())
        else {
            return Ok(());
        };

        match paced.by {
            Drawn::Counted { alarm, .. } => {
                self.x11.sync_destroy_alarm(alarm)?;
            }

            Drawn::Presented { watch, .. } => {
                self.x11
                    .present_select_input(watch, window, present::EventMask::NO_EVENT)?;
            }
        }

        self.may_be_shown(window, true)
    }

    fn may_be_shown(&self, window: Window, may: bool) -> Result<()> {
        self.says_number(window, self.atoms._XWAYLAND_ALLOW_COMMITS, may.into())
    }

    fn takes(&mut self, window: Window, Step { to, drawn_at }: Step) -> Result<()> {
        if let Some(value) = drawn_at {
            self.may_be_shown(window, false)?;
            self.awaits(window, value)?;
        }

        if let Some(known) = self.windows.get_mut(&window) {
            known.lies = to;
        }

        self.x11.configure_window(window, &to.aux())?;
        Ok(())
    }

    fn awaits(&mut self, window: Window, value: i64) -> Result<()> {
        let paced = self
            .windows
            .get_mut(&window)
            .and_then(|known| known.paced.as_mut());

        match paced.map(|paced| &mut paced.by) {
            Some(Drawn::Counted { alarm, .. }) => {
                let Int64 { hi, lo } = halves(value);

                let asked = [
                    self.atoms._NET_WM_SYNC_REQUEST,
                    CURRENT_TIME,
                    lo,
                    hi as u32,
                    0,
                ];

                self.x11.sync_change_alarm(
                    *alarm,
                    &ChangeAlarmAux::new()
                        .value_type(VALUETYPE::ABSOLUTE)
                        .value(halves(value))
                        .test_type(TESTTYPE::POSITIVE_COMPARISON)
                        .delta(halves(1)),
                )?;
                self.sends(window, asked)
            }

            Some(Drawn::Presented { watch, since }) => {
                *since = None;
                self.x11.present_select_input(
                    *watch,
                    window,
                    present::EventMask::COMPLETE_NOTIFY,
                )?;
                Ok(())
            }

            None => Ok(()),
        }
    }

    fn goes_on(&mut self, window: Window, next: Option<Step>) -> Result<()> {
        self.may_be_shown(window, true)?;

        match next {
            Some(step) => {
                self.x11.get_input_focus()?.reply()?;
                self.takes(window, step)
            }

            None => Ok(()),
        }
    }

    fn is_counted(&mut self, alarm: u32, counted: i64) -> Result<()> {
        let now = Instant::now();
        let drawn = self.windows.iter_mut().find_map(|(window, known)| {
            let paced = known.paced.as_mut().filter(
                |paced| matches!(paced.by, Drawn::Counted { alarm: known, .. } if known == alarm),
            )?;

            Some((*window, paced.pace.is_drawn(counted, now)?))
        });

        match drawn {
            Some((window, next)) => self.goes_on(window, next),
            None => Ok(()),
        }
    }

    fn is_presented(&mut self, shown: &CompleteNotifyEvent) -> Result<()> {
        const UNTIL_ONE_OF_THE_NEW_SIZE: u32 = 2;

        let Some(Paced {
            by:
                Drawn::Presented {
                    watch,
                    since: Some(since),
                },
            pace,
        }) = self
            .windows
            .get_mut(&shown.window)
            .and_then(|known| known.paced.as_mut())
        else {
            return Ok(());
        };

        *since += u32::from(shown.kind == CompleteKind::PIXMAP);

        if *since < UNTIL_ONE_OF_THE_NEW_SIZE {
            return Ok(());
        }

        let watch = *watch;
        let next = pace.is_presented(Instant::now()).flatten();

        if next.is_none() {
            self.x11
                .present_select_input(watch, shown.window, present::EventMask::NO_EVENT)?;
        }

        self.goes_on(shown.window, next)
    }

    fn gives_up_on_the_slow(&mut self) -> Result<()> {
        let now = Instant::now();
        let given_up: Vec<(Window, Option<Step>)> = self
            .windows
            .iter_mut()
            .filter_map(|(window, known)| {
                Some((*window, known.paced.as_mut()?.pace.gives_up(now)?))
            })
            .collect();

        for (window, next) in given_up {
            self.goes_on(window, next)?;
        }

        Ok(())
    }

    fn pings(&mut self, window: Window, serial: u32) -> Result<()> {
        self.says_its_process(window)?;

        let answers = self
            .windows
            .get(&window)
            .and_then(|known| known.told.as_ref())
            .is_some_and(|told| told.answers_pings);

        if answers {
            self.sends(window, [self.atoms._NET_WM_PING, serial, window, 0, 0])
        } else {
            self.has_answered(serial, window);
            Ok(())
        }
    }

    fn says_its_process(&mut self, window: Window) -> Result<()> {
        let is_said = self
            .windows
            .get(&window)
            .is_none_or(|known| known.is_its_process_said);

        if is_said {
            return Ok(());
        }

        let process = self.process_of(window)?;
        let Some(known) = self.windows.get_mut(&window) else {
            return Ok(());
        };

        known.is_its_process_said = true;

        if let (Some(raw), Some(process)) = (&known.raw, process)
            && raw.version() >= vde_x11_window_v1::REQ_PROCESS_SINCE
        {
            raw.process(process.as_raw_nonzero().get().unsigned_abs());
        }

        Ok(())
    }

    fn ends(&self, window: Window) -> Result<()> {
        if let Some(process) = self.process_of(window)?
            && let Err(errno) = kill_process(process, Signal::KILL)
        {
            tracing::warn!(%errno, "a program that does not answer was not ended");
        }

        self.x11.kill_client(window)?;
        Ok(())
    }

    fn process_of(&self, window: Window) -> Result<Option<Pid>> {
        const LONGEST_NAME: u32 = 64;

        let machine = self
            .x11
            .get_property(
                false,
                window,
                AtomEnum::WM_CLIENT_MACHINE,
                AtomEnum::ANY,
                0,
                LONGEST_NAME,
            )?
            .reply();
        let asked = [ClientIdSpec {
            client: window,
            mask: ClientIdMask::LOCAL_CLIENT_PID,
        }];
        let known = self.x11.res_query_client_ids(&asked)?.reply();

        let (machine, known) = match (machine, known) {
            (Ok(machine), Ok(known)) => (machine, known),
            (Err(ReplyError::ConnectionError(error)), _)
            | (_, Err(ReplyError::ConnectionError(error))) => return Err(error.into()),
            _ => return Ok(None),
        };
        let here = fs::read("/proc/sys/kernel/hostname").unwrap_or_default();
        let process = known.ids.iter().find_map(|id| id.value.first().copied());

        Ok(process
            .filter(|process| is_to_be_killed(*process, &machine.value, &here))
            .and_then(|process| Pid::from_raw(i32::try_from(process).ok()?)))
    }

    fn is_now(&mut self, window: Window, states: State) -> Result<()> {
        let Some(known) = self.windows.get_mut(&window) else {
            return Ok(());
        };
        let before = std::mem::replace(&mut known.is, states);

        if before == states {
            return self.takes_the_keys_from_a_menu(window);
        }

        self.says_its_states(window)?;

        if before.contains(State::Fullscreen) != states.contains(State::Fullscreen) {
            self.says_how_high_the_bar_is(window)?;
        }

        if before.contains(State::Minimized) != states.contains(State::Minimized) {
            self.is_in_state(
                window,
                if states.contains(State::Minimized) {
                    IS_ICONIC
                } else {
                    IS_NORMAL
                },
            )?;
        }

        Ok(())
    }

    fn says_its_states(&self, window: Window) -> Result<()> {
        let Some(known) = self.windows.get(&window) else {
            return Ok(());
        };
        let states = known.is;
        let is_modal = known
            .told
            .as_ref()
            .is_some_and(|told| told.manners.contains(Manner::Modal));
        let atoms = &self.atoms;

        let named: Vec<Atom> = [
            (states.contains(State::Focused), atoms._NET_WM_STATE_FOCUSED),
            (
                states.contains(State::Maximized),
                atoms._NET_WM_STATE_MAXIMIZED_VERT,
            ),
            (
                states.contains(State::Maximized),
                atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            ),
            (
                states.contains(State::Fullscreen),
                atoms._NET_WM_STATE_FULLSCREEN,
            ),
            (
                states.contains(State::Minimized),
                atoms._NET_WM_STATE_HIDDEN,
            ),
            (states.contains(State::OnTop), atoms._NET_WM_STATE_ABOVE),
            (is_modal, atoms._NET_WM_STATE_MODAL),
        ]
        .into_iter()
        .filter(|(holds, _)| *holds)
        .map(|(_, name)| name)
        .collect();

        self.says_atoms(window, atoms._NET_WM_STATE, &named)
    }

    fn gives_the_keys(&mut self, _: &Desktop) -> Result<()> {
        let wanted = self
            .windows
            .iter()
            .find(|(_, known)| known.raw.is_some() && known.is.contains(State::Focused))
            .map(|(window, _)| *window);

        if wanted == self.focused {
            return Ok(());
        }

        if let Some(before) = self.focused
            && self.has_a_menu_open(before)
        {
            self.takes_the_keys_anew(before)?;
        }

        self.focused = wanted;
        self.says_window(
            self.root,
            self.atoms._NET_ACTIVE_WINDOW,
            &[wanted.unwrap_or(NONE)],
        )?;
        self.focuses(wanted)
    }

    fn who_has_the_keys(&self, window: Window) -> WithTheKeys {
        if Some(window) == self.focused {
            WithTheKeys::TheOneInFront
        } else if window == self.root {
            WithTheKeys::Nobody
        } else if self
            .windows
            .get(&window)
            .is_some_and(|known| known.is_loose)
        {
            WithTheKeys::AMenu
        } else {
            WithTheKeys::Another
        }
    }

    fn takes_the_keys_from_a_menu(&self, clicked: Window) -> Result<()> {
        if self.focused != Some(clicked) {
            return Ok(());
        }

        if self.has_a_menu_open(clicked) {
            self.takes_the_keys_anew(clicked)?;
            return self.says_its_states(clicked);
        }

        let with_the_keys = self.x11.get_input_focus()?.reply()?.focus;

        if matches!(self.who_has_the_keys(with_the_keys), WithTheKeys::AMenu) {
            self.focuses(Some(clicked))?;
        }

        Ok(())
    }

    fn has_a_menu_open(&self, window: Window) -> bool {
        let within_a_program = self.x11.setup().resource_id_mask;

        self.windows.iter().any(|(other, known)| {
            known.is_loose
                && known.raw.is_some()
                && are_of_one_program(*other, window, within_a_program)
                && known
                    .told
                    .as_ref()
                    .is_some_and(|told| told.is_a_menu && told.wants_the_keys)
        })
    }

    fn takes_the_keys_anew(&self, window: Window) -> Result<()> {
        self.x11
            .set_input_focus(InputFocus::NONE, NONE, CURRENT_TIME)?;
        self.focuses(Some(window))
    }

    fn focuses(&self, window: Option<Window>) -> Result<()> {
        let Some(window) = window else {
            self.x11
                .set_input_focus(InputFocus::POINTER_ROOT, NONE, CURRENT_TIME)?;
            return Ok(());
        };
        let told = self
            .windows
            .get(&window)
            .and_then(|known| known.told.as_ref());

        self.x11.configure_window(
            window,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;

        if told.is_none_or(|told| told.wants_the_keys) {
            self.x11
                .set_input_focus(InputFocus::POINTER_ROOT, window, CURRENT_TIME)?;
        }

        if told.is_some_and(|told| told.takes_the_keys_itself) {
            self.asks(window, self.atoms.WM_TAKE_FOCUS)?;
        }

        Ok(())
    }

    fn asks(&self, window: Window, what: Atom) -> Result<()> {
        self.sends(window, [what, CURRENT_TIME, 0, 0, 0])
    }

    fn sends(&self, window: Window, asked: [u32; 5]) -> Result<()> {
        let message = ClientMessageEvent::new(32, window, self.atoms.WM_PROTOCOLS, asked);

        self.x11
            .send_event(false, window, EventMask::NO_EVENT, message)?;
        Ok(())
    }

    fn closes(&self, window: Window) -> Result<()> {
        let is_asked = self
            .windows
            .get(&window)
            .and_then(|known| known.told.as_ref())
            .is_some_and(|told| told.closes_when_asked);

        if is_asked {
            self.asks(window, self.atoms.WM_DELETE_WINDOW)
        } else {
            self.x11.kill_client(window)?;
            Ok(())
        }
    }
}

fn halves(value: i64) -> Int64 {
    Int64 {
        hi: (value >> 32) as i32,
        lo: value as u32,
    }
}

fn whole(Int64 { hi, lo }: Int64) -> i64 {
    i64::from(hi) << 32 | i64::from(lo)
}

fn is_to_be_killed(process: u32, machine: &[u8], here: &[u8]) -> bool {
    let name = |name: &[u8]| {
        name.split(|byte| *byte == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii()
            .to_vec()
    };
    let here = name(here);

    process > 1 && process != process::id() && !here.is_empty() && name(machine) == here
}

fn ends_without_programs(x11: &RustConnection) -> Result<()> {
    const SINCE: (u32, u32) = (6, 0);

    let told = x11.xfixes_query_version(SINCE.0, SINCE.1)?.reply()?;

    if (told.major_version, told.minor_version) >= SINCE {
        x11.xfixes_set_client_disconnect_mode(ClientDisconnectFlags::TERMINATE)?;
    }

    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Moves,
    Resizes(Edge),
}

fn way_of(direction: u32) -> Option<Way> {
    Some(match direction {
        0 => Way::Resizes(Edge::Top | Edge::Left),
        1 => Way::Resizes(Edge::Top),
        2 => Way::Resizes(Edge::Top | Edge::Right),
        3 => Way::Resizes(Edge::Right),
        4 => Way::Resizes(Edge::Bottom | Edge::Right),
        5 => Way::Resizes(Edge::Bottom),
        6 => Way::Resizes(Edge::Bottom | Edge::Left),
        7 => Way::Resizes(Edge::Left),
        8 => Way::Moves,
        _ => return None,
    })
}

fn state_named(atoms: &Atoms, name: Atom) -> Option<State> {
    [
        (atoms._NET_WM_STATE_MAXIMIZED_VERT, State::Maximized),
        (atoms._NET_WM_STATE_MAXIMIZED_HORZ, State::Maximized),
        (atoms._NET_WM_STATE_FULLSCREEN, State::Fullscreen),
        (atoms._NET_WM_STATE_HIDDEN, State::Minimized),
        (atoms._NET_WM_STATE_ABOVE, State::OnTop),
    ]
    .into_iter()
    .find(|(known, _)| *known == name)
    .map(|(_, state)| state)
}

fn describe(raw: &VdeX11WindowV1, told: &Told, parent: Option<&VdeX11WindowV1>) {
    let [left, top, right, bottom] = told.margins;

    raw.title(told.title.clone());
    raw.app(told.app.clone());
    raw.bounds(told.least.0, told.least.1, told.most.0, told.most.1);
    raw.manners(told.manners);
    raw.margins(left, top, right, bottom);
    raw.belongs_to(parent);
}

fn gives_the_icon(raw: &VdeX11WindowV1, icon: Option<&Icon>) {
    let Some(Icon { side, pixels }) = icon else {
        return;
    };

    match held_in_memory(pixels) {
        Ok(memory) => raw.icon(*side, memory.as_fd()),
        Err(errno) => tracing::warn!(%errno, "the icon of a window was not passed on"),
    }
}

fn held_in_memory(pixels: &[u8]) -> std::result::Result<OwnedFd, Errno> {
    let memory = memfd_create("vde-x11-icon", MemfdFlags::CLOEXEC)?;
    let mut written = 0;

    while written < pixels.len() {
        written += rustix::io::write(&memory, &pixels[written..])?;
    }

    Ok(memory)
}

fn latest(wishes: Vec<(Window, Wish)>) -> Vec<(Window, Wish)> {
    let mut kept: Vec<(Window, Wish)> = Vec::with_capacity(wishes.len());

    for (window, wish) in wishes {
        let before = kept.iter_mut().rev().find(|(known, before)| {
            *known == window && matches!((before, &wish), (Wish::Lies { .. }, Wish::Lies { .. }))
        });

        match (before, wish) {
            (
                Some((_, Wish::Lies { at, size })),
                Wish::Lies {
                    at: now,
                    size: now_sized,
                },
            ) => {
                *at = now;
                *size = now_sized.or(*size);
            }

            _ => kept.push((window, wish)),
        }
    }

    kept
}

fn as_large_as_it_set_the_screen(told: Area, screens: &[Area]) -> Area {
    screens
        .iter()
        .find(|screen| (screen.x, screen.y) == (told.x, told.y))
        .map_or(told, |screen| *screen)
}

const fn are_of_one_program(one: Window, other: Window, within_a_program: u32) -> bool {
    one & !within_a_program == other & !within_a_program
}

fn bar_above(is_bare: bool, is: State, bar: u32) -> u32 {
    if is_bare || is.contains(State::Fullscreen) {
        0
    } else {
        bar
    }
}

#[cfg(test)]
mod tests {
    use vde_protocol::x11::client::vde_x11_window_v1::{Edge, State};
    use x11rb::protocol::xproto::NotifyDetail;

    use super::{
        Area, Way, WithTheKeys, are_of_one_program, as_large_as_it_set_the_screen, bar_above,
        halves, is_to_be_killed, latest, way_of, whole,
    };
    use crate::desktop::Wish;

    #[test]
    fn only_a_program_of_this_machine_that_is_not_the_window_manager_is_killed() {
        let other = std::process::id() + 1;

        assert!(is_to_be_killed(other, b"here\0", b"here\n"));
        assert!(!is_to_be_killed(other, b"there", b"here\n"));
        assert!(!is_to_be_killed(other, b"", b"here\n"));
        assert!(!is_to_be_killed(other, b"", b""));
        assert!(!is_to_be_killed(1, b"here", b"here"));
        assert!(!is_to_be_killed(std::process::id(), b"here", b"here"));
    }

    #[test]
    fn a_menu_keeps_the_keys_it_takes_and_they_come_back_once_it_is_gone() {
        let gives_back = |who: WithTheKeys, detail| who.gives_them_back(detail);

        assert!(!gives_back(WithTheKeys::AMenu, NotifyDetail::NONLINEAR));
        assert!(!gives_back(
            WithTheKeys::Nobody,
            NotifyDetail::NONLINEAR_VIRTUAL
        ));
        assert!(gives_back(WithTheKeys::Nobody, NotifyDetail::INFERIOR));
        assert!(gives_back(WithTheKeys::Nobody, NotifyDetail::POINTER_ROOT));
    }

    #[test]
    fn a_menu_is_known_to_be_of_the_window_of_the_same_program() {
        let within_a_program = 0x001f_ffff;

        assert!(are_of_one_program(
            0x01e0_003f,
            0x01e0_0097,
            within_a_program
        ));
        assert!(!are_of_one_program(
            0x01e0_003f,
            0x0160_0003,
            within_a_program
        ));
    }

    #[test]
    fn a_window_that_is_not_in_front_does_not_keep_the_keys_it_takes() {
        let another = WithTheKeys::Another;

        assert!(another.gives_them_back(NotifyDetail::NONLINEAR));
        assert!(!another.gives_them_back(NotifyDetail::POINTER));
        assert!(!WithTheKeys::TheOneInFront.gives_them_back(NotifyDetail::NONLINEAR));
    }

    #[test]
    fn a_count_of_the_x_server_is_whole_again_from_its_halves() {
        for value in [0, 1, -1, i64::from(u32::MAX) + 5, i64::MIN, i64::MAX] {
            assert_eq!(whole(halves(value)), value);
        }
    }

    #[test]
    fn only_the_last_place_of_many_is_followed_and_no_size_is_lost() {
        let lies = |at, size| Wish::Lies { at, size };
        let wishes = vec![
            (1, lies((0, 0), Some((10, 10)))),
            (2, lies((5, 5), None)),
            (1, Wish::Is(State::Focused)),
            (1, lies((3, 0), Some((20, 10)))),
            (1, lies((4, 0), None)),
        ];

        assert_eq!(
            latest(wishes),
            [
                (1, lies((4, 0), Some((20, 10)))),
                (2, lies((5, 5), None)),
                (1, Wish::Is(State::Focused)),
            ]
        );
    }

    #[test]
    fn a_program_that_draws_its_own_edges_says_which_one_is_held() {
        assert_eq!(way_of(8), Some(Way::Moves));
        assert_eq!(way_of(4), Some(Way::Resizes(Edge::Bottom | Edge::Right)));
        assert_eq!(way_of(11), None);
    }

    #[test]
    fn a_window_that_fills_the_screen_is_told_that_no_bar_is_above_it() {
        assert_eq!(bar_above(false, State::Focused, 34), 34);
        assert_eq!(bar_above(false, State::Maximized, 34), 34);
        assert_eq!(bar_above(false, State::Focused | State::Fullscreen, 34), 0);
        assert_eq!(bar_above(true, State::Focused, 34), 0);
    }

    #[test]
    fn a_window_that_fills_the_screen_is_as_large_as_its_program_set_that_screen() {
        let left = Area {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        let right = Area { x: 2560, ..left };
        let smaller = Area {
            width: 1024,
            height: 768,
            ..right
        };

        assert_eq!(as_large_as_it_set_the_screen(right, &[smaller]), smaller);
        assert_eq!(as_large_as_it_set_the_screen(left, &[smaller]), left);
        assert_eq!(as_large_as_it_set_the_screen(left, &[]), left);
    }
}
