use std::{os::unix::net::UnixStream, thread};

use vde_core::{Modifiers, Picture, Rect, Size};
use vde_protocol::client::{
    vde_lookout_v1::VdeLookoutV1,
    vde_shell_v1::{self, VdeShellV1},
    vde_stuck_keys_v1::{self, VdeStuckKeysV1},
    vde_window_v1::{self, State, VdeWindowV1},
    vde_windows_v1::{self, VdeWindowsV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Offers, Queue},
    icons::read_icon,
    lookout::Looking,
    summons::{Bell, Reached},
};

#[derive(Clone, Debug)]
pub struct OpenWindow {
    pub identifier: String,
    pub process: Option<u32>,
    pub title: String,
    pub app_id: String,
    pub icon_name: Option<String>,
    pub icon: Option<Picture>,
    pub screen: String,
    pub desk: Option<u32>,
    pub is_here: bool,
    pub size: Size,
    pub lies: Option<Rect>,
    pub is_active: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_filling: bool,
    pub stays_on_top: bool,
    pub is_kept_from_captures: bool,
    pub is_hung: bool,
    pub asks_to_be_seen: bool,
    raw: VdeWindowV1,
    connection: Connection,
}

#[derive(Clone, Debug, Default)]
pub struct Desks {
    pub screen: String,
    pub count: u32,
    pub shown: u32,
    pub asking: u32,
    raw: Option<(VdeWindowsV1, Connection)>,
}

#[derive(Clone, Debug, Default)]
pub struct Open {
    pub windows: Vec<OpenWindow>,
    pub kept_lit_by: Option<String>,
    pub films: u32,
    pub remotes: u32,
    pub layout: u32,
    pub is_sent_elsewhere: bool,
    pub is_locked: bool,
    pub desks: Vec<Desks>,
    pub menu: Option<WantedMenu>,
}

#[derive(Clone, Debug)]
pub struct WantedMenu {
    pub of: Option<OpenWindow>,
    pub screen: String,
    pub at: (i32, i32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StuckKeys {
    pub once: Modifiers,
    pub until_struck_again: Modifiers,
}

#[derive(Debug)]
pub struct OpenWindows {
    queue: Queue<Heard>,
    shell: VdeShellV1,
    heard: Heard,
}

#[derive(Debug)]
struct Heard {
    connection: Connection,
    open: Open,
    stuck: Option<StuckKeys>,
    is_all_said: bool,
}

impl OpenWindow {
    pub fn without_a_desktop(identifier: &str, app_id: &str, title: &str) -> Option<Self> {
        let (ours, _) = UnixStream::pair().ok()?;
        let connection = Connection::from_socket(ours).ok()?;
        let raw = VdeWindowV1::inert(connection.backend().downgrade());

        Some(Self {
            identifier: identifier.to_owned(),
            title: title.to_owned(),
            app_id: app_id.to_owned(),
            ..Self::told_of(raw, connection)
        })
    }

    fn told_of(raw: VdeWindowV1, connection: Connection) -> Self {
        Self {
            identifier: String::new(),
            process: None,
            title: String::new(),
            app_id: String::new(),
            icon_name: None,
            icon: None,
            screen: String::new(),
            desk: None,
            is_here: true,
            size: Size::default(),
            lies: None,
            is_active: false,
            is_minimized: false,
            is_maximized: false,
            is_filling: false,
            stays_on_top: false,
            is_kept_from_captures: false,
            is_hung: false,
            asks_to_be_seen: false,
            raw,
            connection,
        }
    }

    pub fn activate(&self) {
        self.raw.activate();

        let _ = self.connection.flush();
    }

    pub fn activate_and_wait(&self) {
        self.raw.activate();

        let _ = self.connection.roundtrip();
    }

    pub fn close(&self) {
        self.raw.close();

        let _ = self.connection.flush();
    }

    pub fn end(&self) {
        self.raw.end();

        let _ = self.connection.flush();
    }

    pub fn send(&self, desk: Option<u32>) {
        self.raw.send(desk.unwrap_or_default());

        let _ = self.connection.flush();
    }

    pub fn maximize(&self) {
        self.raw.maximize();

        let _ = self.connection.flush();
    }

    pub fn fill(&self) {
        self.raw.fill();

        let _ = self.connection.flush();
    }

    pub fn stay_on_top(&self, stays_on_top: bool) {
        self.raw.stay_on_top(stays_on_top.into());

        let _ = self.connection.flush();
    }

    pub fn put(&self, tile: &str) {
        self.raw.put(tile.to_owned());

        let _ = self.connection.flush();
    }

    pub fn has_its_button_at(&self, screen: &str, at: Rect) {
        let Rect { origin, size } = at;

        self.raw.button(
            screen.to_owned(),
            origin.x,
            origin.y,
            size.width,
            size.height,
        );

        let _ = self.connection.flush();
    }

    pub fn move_to(&self, screen: &str) {
        self.raw.move_to(screen.to_owned());

        let _ = self.connection.flush();
    }

    pub fn press(&self) {
        self.raw.press();

        let _ = self.connection.flush();
    }

    pub fn minimize(&self) {
        self.raw.minimize();

        let _ = self.connection.flush();
    }
}

impl Desks {
    pub fn show(&self, desk: u32) {
        if let Some((raw, connection)) = &self.raw {
            raw.show(desk, self.screen.clone());

            let _ = connection.flush();
        }
    }
}

impl Open {
    pub fn is_filled(&self) -> bool {
        self.windows
            .iter()
            .any(|window| window.is_filling && window.is_active)
    }

    pub fn desks_on(&self, screen: Option<&str>) -> Desks {
        self.desks
            .iter()
            .find(|desks| Some(desks.screen.as_str()) == screen)
            .or_else(|| self.desks.first())
            .cloned()
            .unwrap_or_default()
    }

    fn hears_of(&mut self, desks: Desks) {
        let are_told_alike = desks.screen.is_empty();

        self.desks
            .retain(|known| !are_told_alike && !known.screen.is_empty());

        match self
            .desks
            .iter_mut()
            .find(|known| known.screen == desks.screen)
        {
            Some(known) => *known = desks,
            None => self.desks.push(desks),
        }
    }
}

impl OpenWindows {
    pub fn watched() -> Result<Self> {
        let Reached {
            connection,
            queue,
            shell,
        } = Reached::new()?;

        shell.get_windows(&queue.handle(), ());

        Ok(Self {
            queue,
            shell,
            heard: Heard {
                connection,
                open: Open::default(),
                stuck: None,
                is_all_said: false,
            },
        })
    }

    pub fn bell(&self) -> Bell {
        Bell {
            shell: self.shell.clone(),
            connection: self.heard.connection.clone(),
        }
    }

    pub fn tell(self, told: impl Fn(Open) -> bool + Send + 'static) {
        let Self {
            mut queue, heard, ..
        } = self;

        thread::spawn(move || heard.goes_on(&mut queue, told, |_| true));
    }

    pub fn tell_with_the_stuck_keys(
        self,
        told: impl Fn(Open) -> bool + Send + 'static,
        sticks: impl Fn(StuckKeys) -> bool + Send + 'static,
    ) {
        let Self {
            mut queue,
            shell,
            heard,
        } = self;

        if shell.version() >= vde_shell_v1::REQ_GET_STUCK_KEYS_SINCE {
            shell.get_stuck_keys(&queue.handle(), ());
        }

        thread::spawn(move || heard.goes_on(&mut queue, told, sticks));
    }
}

impl Heard {
    fn goes_on(
        mut self,
        queue: &mut Queue<Self>,
        told: impl Fn(Open) -> bool,
        sticks: impl Fn(StuckKeys) -> bool,
    ) {
        while queue.hear(&mut self).is_ok() {
            if let Some(stuck) = self.stuck.take()
                && !sticks(stuck)
            {
                return;
            }

            if std::mem::take(&mut self.is_all_said) {
                let open = self.open.clone();

                self.open.menu = None;

                if !told(open) {
                    return;
                }
            }
        }
    }
}

pub fn tell_of_the_open_windows(told: impl Fn(Open) -> bool + Send + 'static) -> Result<()> {
    let (heard, mut queue) = looking_out()?;

    thread::spawn(move || heard.goes_on(&mut queue, told, |_| true));
    Ok(())
}

pub fn open_windows_now() -> Result<Vec<OpenWindow>> {
    let (mut heard, mut queue) = looking_out()?;

    while !heard.is_all_said {
        queue
            .hear(&mut heard)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;
    }

    Ok(heard.open.windows)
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
delegate_noop!(Heard: VdeLookoutV1);

impl Dispatch<VdeStuckKeysV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeStuckKeysV1,
        event: vde_stuck_keys_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_stuck_keys_v1::Event::Stuck {
            once,
            until_struck_again,
        } = event
        {
            heard.stuck = Some(StuckKeys {
                once: modifiers_in(once),
                until_struck_again: modifiers_in(until_struck_again),
            });
        }
    }
}

impl Dispatch<VdeWindowsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeWindowsV1,
        event: vde_windows_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_windows_v1::Event::Window { id } => {
                let window = OpenWindow::told_of(id, heard.connection.clone());

                heard.open.windows.push(window);
            }

            vde_windows_v1::Event::Films { count } => heard.open.films = count,
            vde_windows_v1::Event::Remotes { count } => heard.open.remotes = count,
            vde_windows_v1::Event::Layout { layout } => heard.open.layout = layout,

            vde_windows_v1::Event::Elsewhere { is_sent } => {
                heard.open.is_sent_elsewhere = is_sent != 0;
            }

            vde_windows_v1::Event::Locked { state } => heard.open.is_locked = state != 0,

            vde_windows_v1::Event::Desks {
                screen,
                count,
                shown,
                asking,
            } => {
                heard.open.hears_of(Desks {
                    screen,
                    count,
                    shown,
                    asking,
                    raw: Some((raw.clone(), heard.connection.clone())),
                });
            }

            vde_windows_v1::Event::KeptLit { program } => {
                heard.open.kept_lit_by = Some(program).filter(|program| !program.is_empty());
            }

            vde_windows_v1::Event::Menu { output, x, y } => {
                heard.open.menu = Some(WantedMenu {
                    of: None,
                    screen: output,
                    at: (x, y),
                });
            }

            vde_windows_v1::Event::Done => heard.is_all_said = true,
            _ => {}
        }
    }

    event_created_child!(Self, VdeWindowsV1, [
        vde_windows_v1::EVT_WINDOW_OPCODE => (VdeWindowV1, ()),
    ]);
}

impl Dispatch<VdeWindowV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeWindowV1,
        event: vde_window_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(at) = heard
            .open
            .windows
            .iter()
            .position(|window| window.raw == *raw)
        else {
            return;
        };
        let window = &mut heard.open.windows[at];

        match event {
            vde_window_v1::Event::Title { title } => window.title = title,
            vde_window_v1::Event::AppId { app_id } => window.app_id = app_id,

            vde_window_v1::Event::IconName { name } => {
                window.icon_name = (!name.is_empty()).then_some(name);
            }

            vde_window_v1::Event::Icon {
                width,
                height,
                pixels,
            } => {
                window.icon = read_icon(pixels, Size { width, height }).ok().flatten();
            }

            vde_window_v1::Event::NoIcon => window.icon = None,
            vde_window_v1::Event::Screen { name } => window.screen = name,

            vde_window_v1::Event::Desk { number, is_here } => {
                window.desk = Some(number).filter(|number| *number > 0);
                window.is_here = is_here == 1;
            }

            vde_window_v1::Event::State {
                state: WEnum::Value(state),
            } => {
                window.is_active = state == State::Active;
                window.is_minimized = state == State::Minimized;
            }

            vde_window_v1::Event::Answers { is_answering } => window.is_hung = is_answering == 0,
            vde_window_v1::Event::Asks { is_asking } => window.asks_to_be_seen = is_asking == 1,

            vde_window_v1::Event::Size { width, height } => window.size = Size { width, height },

            vde_window_v1::Event::Lies {
                x,
                y,
                width,
                height,
            } => window.lies = Some(Rect::new(x, y, width, height)),

            vde_window_v1::Event::Maximized { is_maximized } => {
                window.is_maximized = is_maximized == 1;
            }

            vde_window_v1::Event::Fills { is_filling } => window.is_filling = is_filling == 1,

            vde_window_v1::Event::OnTop { stays_on_top } => {
                window.stays_on_top = stays_on_top == 1;
            }

            vde_window_v1::Event::KeptFromCaptures { is_kept } => {
                window.is_kept_from_captures = is_kept == 1;
            }

            vde_window_v1::Event::Identifier { identifier } => window.identifier = identifier,

            vde_window_v1::Event::Process { number } => window.process = Some(number),

            vde_window_v1::Event::Menu { output, x, y } => {
                heard.open.menu = Some(WantedMenu {
                    of: Some(window.clone()),
                    screen: output,
                    at: (x, y),
                });
            }

            vde_window_v1::Event::Closed => {
                raw.destroy();
                heard.open.windows.remove(at);
            }

            _ => {}
        }
    }
}

fn looking_out() -> Result<(Heard, Queue<Heard>)> {
    let Looking {
        connection,
        queue,
        lookout,
    } = Looking::out()?;

    lookout.get_windows(&queue.handle());

    let heard = Heard {
        connection,
        open: Open::default(),
        stuck: None,
        is_all_said: false,
    };

    Ok((heard, queue))
}

fn modifiers_in(told: u32) -> Modifiers {
    [
        Modifiers::SHIFT,
        Modifiers::ALT,
        Modifiers::CONTROL,
        Modifiers::SUPER,
    ]
    .into_iter()
    .filter(|modifier| told & u32::from(modifier.bits()) != 0)
    .fold(Modifiers::NONE, Modifiers::with)
}
