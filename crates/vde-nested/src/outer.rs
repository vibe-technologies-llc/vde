use std::{
    cell::{OnceCell, RefCell, RefMut},
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
};

use rustix::event::epoll;
use vde_core::Size;
use vde_input::PlaceInAWindow;
use wayland_client::{
    Connection, EventQueue, Proxy, QueueHandle,
    backend::WaylandError,
    globals::{GlobalList, registry_queue_init},
    protocol::wl_output::WlOutput,
};
use wayland_protocols::xdg::decoration::zv1::client::zxdg_toplevel_decoration_v1::Mode;

use crate::{
    error::{Error, Result},
    told::{Globals, Told},
    window::{Held, SCALE_ONE, Showing, Window},
    wished::Wished,
};

thread_local! {
    static HERE: OnceCell<Rc<Outer>> = const { OnceCell::new() };
}

pub struct Outer {
    pub globals: Globals,
    pub queue: QueueHandle<Told>,
    connection: Connection,
    wakes: OwnedFd,
    events: RefCell<EventQueue<Told>>,
    told: RefCell<Told>,
    showings: RefCell<u64>,
}

impl AsFd for Outer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wakes.as_fd()
    }
}

impl Outer {
    pub fn opened() -> Result<Rc<Self>> {
        let outer = Rc::new(Self::on(Wished::said()?)?);

        HERE.with(|here| here.set(Rc::clone(&outer)))
            .map_err(|_| Error::OpenAlready)?;
        Ok(outer)
    }

    pub fn here() -> Result<Rc<Self>> {
        HERE.with(|here| here.get().cloned())
            .ok_or(Error::NothingOpen)
    }

    fn on(wished: Wished) -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoDesktop { source })?;
        let (offers, mut events) =
            registry_queue_init(&connection).map_err(|source| Error::NoOffers { source })?;
        let queue = events.handle();

        let globals = globals_of(&offers, &queue)?;
        let mut told = Told::default();

        globals.pictures.get_default_feedback(&queue, ());
        told.windows = (0..wished.count)
            .map(|at| Some(window(at, wished, &globals, &queue)))
            .collect();

        while told.open().any(|(_, window)| !window.is_configured) {
            events
                .blocking_dispatch(&mut told)
                .map_err(|source| Error::Unheard {
                    source: Box::new(source),
                })?;
        }

        events
            .roundtrip(&mut told)
            .map_err(|source| Error::Unheard {
                source: Box::new(source),
            })?;
        told.has_other_screens = false;

        let failed = |errno: rustix::io::Errno| Error::Waiting {
            source: errno.into(),
        };
        let wakes = epoll::create(epoll::CreateFlags::CLOEXEC).map_err(failed)?;

        epoll::add(
            &wakes,
            connection.as_fd(),
            epoll::EventData::new_u64(0),
            epoll::EventFlags::IN,
        )
        .map_err(failed)?;

        Ok(Self {
            globals,
            queue,
            connection,
            wakes,
            events: RefCell::new(events),
            told: RefCell::new(told),
            showings: RefCell::default(),
        })
    }

    pub fn told(&self) -> RefMut<'_, Told> {
        self.told.borrow_mut()
    }

    pub fn next_showing(&self) -> Showing {
        let mut last = self.showings.borrow_mut();

        *last += 1;
        Showing(*last)
    }

    pub fn hear(&self) -> Result<()> {
        let mut events = self.events.borrow_mut();
        let mut told = self.told.borrow_mut();
        let unheard = |source| Error::Unheard {
            source: Box::new(source),
        };

        events.dispatch_pending(&mut told).map_err(unheard)?;

        if let Some(reading) = events.prepare_read() {
            match reading.read() {
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(unheard(error.into())),
                Ok(_) => {}
            }
        }

        events.dispatch_pending(&mut told).map_err(unheard)?;
        told.holds_the_pointer(&self.globals, &self.queue);
        self.show_what_is_drawn(&mut told);
        self.send()
    }

    pub fn holds_the_pointer(&self) {
        let mut told = self.told.borrow_mut();

        told.is_held = true;
        told.holds_the_pointer(&self.globals, &self.queue);
        told.is_over |= self.send().is_err();
    }

    pub fn lets_go_of_the_pointer(&self, places: &[PlaceInAWindow]) {
        let mut told = self.told.borrow_mut();

        told.is_held = false;
        told.lets_go_of_the_pointer(places);
        told.is_over |= self.send().is_err();
    }

    pub fn show(&self, at: usize, held: Held) -> Result<()> {
        let mut told = self.told.borrow_mut();

        if let Some(fence) = held.awaits().filter(|_| !held.is_drawn()) {
            epoll::add(
                &self.wakes,
                fence,
                epoll::EventData::new_u64(0),
                epoll::EventFlags::IN,
            )
            .map_err(|errno| Error::Waiting {
                source: errno.into(),
            })?;
        }

        if let Some(window) = told.window(at) {
            window.waits = Some(held);
        }

        self.show_what_is_drawn(&mut told);
        self.send()
    }

    pub fn darken(&self, at: usize) -> Result<()> {
        if let Some(window) = self.told.borrow_mut().window(at) {
            window.waits = None;
            window.goes_dark(&self.globals, &self.queue);
        }

        self.send()
    }

    fn show_what_is_drawn(&self, told: &mut Told) {
        for window in told.windows.iter_mut().flatten() {
            if let Some(held) = window.waits.take_if(|held| held.is_drawn()) {
                window.shows(&held.buffer, held.crtc, &self.globals, &self.queue);
            }
        }
    }

    fn send(&self) -> Result<()> {
        match self.connection.flush() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),

            Err(source) => Err(Error::Unsent {
                source: Box::new(source),
            }),

            Ok(()) => Ok(()),
        }
    }
}

fn globals_of(offers: &GlobalList, queue: &QueueHandle<Told>) -> Result<Globals> {
    let outputs = offers.contents().with_list(|all| {
        all.iter()
            .filter(|global| global.interface == WlOutput::interface().name)
            .map(|global| global.name)
            .collect::<Vec<_>>()
    });

    for name in outputs {
        offers.registry().bind::<WlOutput, _, _>(name, 1, queue, ());
    }

    Ok(Globals {
        compositor: offers
            .bind(queue, 4..=6, ())
            .map_err(lacks("wl_compositor"))?,
        shell: offers
            .bind(queue, 1..=6, ())
            .map_err(lacks("xdg_wm_base"))?,
        viewporter: offers
            .bind(queue, 1..=1, ())
            .map_err(lacks("wp_viewporter"))?,
        presentation: offers
            .bind(queue, 1..=1, ())
            .map_err(lacks("wp_presentation"))?,
        pictures: offers
            .bind(queue, 4..=5, ())
            .map_err(lacks("zwp_linux_dmabuf_v1"))?,
        seat: offers.bind(queue, 5..=9, ()).ok(),
        scaling: offers.bind(queue, 1..=1, ()).ok(),
        frames: offers.bind(queue, 1..=1, ()).ok(),
        plain: offers.bind(queue, 1..=1, ()).ok(),
        shortcuts: offers.bind(queue, 1..=1, ()).ok(),
        holds: offers.bind(queue, 1..=1, ()).ok(),
        movements: offers.bind(queue, 1..=1, ()).ok(),
    })
}

fn lacks(name: &'static str) -> impl Fn(wayland_client::globals::BindError) -> Error {
    move |source| Error::Lacks { name, source }
}

fn window(at: usize, wished: Wished, globals: &Globals, queue: &QueueHandle<Told>) -> Window {
    let surface = globals.compositor.create_surface(queue, ());
    let shell = globals.shell.get_xdg_surface(&surface, queue, at);
    let toplevel = shell.get_toplevel(queue, at);

    let window = Window {
        viewport: globals.viewporter.get_viewport(&surface, queue, ()),
        scaling: globals
            .scaling
            .as_ref()
            .map(|scaling| scaling.get_fractional_scale(&surface, queue, at)),
        frame: globals.frames.as_ref().map(|frames| {
            let frame = frames.get_toplevel_decoration(&toplevel, queue, ());

            frame.set_mode(Mode::ServerSide);
            frame
        }),
        size: Size { ..wished.size },
        asked: None,
        scale: SCALE_ONE,
        stretches: wished.stretches,
        is_configured: false,
        waits: None,
        surface,
        shell,
        toplevel,
    };

    if let (Some(shortcuts), Some(seat)) = (&globals.shortcuts, &globals.seat) {
        shortcuts.inhibit_shortcuts(&window.surface, seat, queue, ());
    }

    window.toplevel.set_app_id("vde-nested".to_owned());
    window.toplevel.set_title(match wished.count {
        1 => "VDE".to_owned(),
        _ => format!("VDE {}", at + 1),
    });
    window.keeps_its_size();
    window.surface.commit();
    window
}
