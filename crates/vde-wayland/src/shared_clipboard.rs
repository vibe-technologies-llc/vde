use std::{
    collections::HashMap,
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::{ObjectId, WaylandError},
    delegate_noop, event_created_child,
    protocol::{
        wl_callback::{self, WlCallback},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use crate::{
    Error, Result,
    copied::is_for_the_desktop_alone,
    given::SECRET,
    hearing::{Globals, Offers, Queue},
};

#[derive(Debug)]
pub enum FromTheClipboard {
    Holds { kinds: Vec<String>, is_ours: bool },
    Wants { kind: String, into: OwnedFd },
    Over,
}

#[derive(Debug)]
pub struct SharedClipboard {
    queue: Queue<Heard>,
    heard: Heard,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    connection: Connection,
}

#[derive(Debug, Default)]
struct Heard {
    offers: HashMap<ObjectId, (ExtDataControlOfferV1, Vec<String>)>,
    shown: Option<(ExtDataControlOfferV1, Vec<String>)>,
    is_a_secret: bool,
    ours: Option<ExtDataControlSourceV1>,
    unsettled: u32,
    told: Option<(Vec<String>, bool)>,
    news: Vec<FromTheClipboard>,
}

impl SharedClipboard {
    pub fn taken() -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;

        Self::asked_over(connection)
    }

    pub fn over(socket: UnixStream) -> Result<Self> {
        let connection =
            Connection::from_socket(socket).map_err(|source| Error::NoCompositor { source })?;

        Self::asked_over(connection)
    }

    fn asked_over(connection: Connection) -> Result<Self> {
        let (globals, mut queue) = Globals::offered::<Heard>(&connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();

        let manager: ExtDataControlManagerV1 =
            globals
                .bind(&handle, 1..=1, ())
                .map_err(|_| Error::NotOffered {
                    interface: ExtDataControlManagerV1::interface().name,
                })?;
        let seat: WlSeat = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| Error::NotOffered {
                interface: WlSeat::interface().name,
            })?;

        let device = manager.get_data_device(&seat, &handle, ());
        let mut heard = Heard::default();

        queue
            .catch_up(&mut heard)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(Self {
            queue,
            heard,
            manager,
            device,
            connection,
        })
    }

    pub fn holds(&mut self, kinds: &[String]) {
        const MOST_KINDS: usize = 128;
        const LONGEST: usize = 256;

        let handle = self.queue.handle();
        let carried: Vec<&String> = kinds
            .iter()
            .filter(|kind| kind.len() <= LONGEST && !is_for_the_desktop_alone(kind))
            .take(MOST_KINDS)
            .collect();

        if carried.is_empty() {
            if self.heard.ours.is_some() {
                self.device.set_selection(None);
            }
        } else {
            let source = self.manager.create_data_source(&handle, ());

            for kind in carried {
                source.offer(kind.clone());
            }

            self.device.set_selection(Some(&source));
            self.heard.ours = Some(source);
        }

        self.heard.unsettled += 1;
        self.connection.display().sync(&handle, ());
    }

    pub fn reads(&self, kind: &str, into: BorrowedFd<'_>) -> bool {
        let holds = self
            .heard
            .shown
            .as_ref()
            .filter(|(_, kinds)| kinds.iter().any(|known| known == kind));

        if let Some((offer, _)) = holds {
            offer.receive(kind.to_owned(), into);
        }

        holds.is_some()
    }

    pub fn flush(&self) -> Result<()> {
        match self.queue.flush() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            flushed => flushed.map_err(|source| Error::ConnectionLost { source }),
        }
    }

    pub fn hears(&mut self) -> Result<Vec<FromTheClipboard>> {
        if let Some(reading) = self.queue.prepare_read() {
            match reading.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(source) => return Err(Error::ConnectionLost { source }),
            }
        }

        self.queue
            .dispatch_pending(&mut self.heard)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })?;

        Ok(std::mem::take(&mut self.heard.news))
    }
}

impl AsFd for SharedClipboard {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.queue.as_fd()
    }
}

impl Heard {
    fn is_shown(&mut self, offered: Option<(ExtDataControlOfferV1, Vec<String>)>) {
        self.is_a_secret = offered
            .as_ref()
            .is_some_and(|(_, kinds)| kinds.iter().any(|kind| kind == SECRET));

        let (shown, hidden) = if self.is_a_secret {
            (None, offered)
        } else {
            (offered, None)
        };
        let before = std::mem::replace(
            &mut self.shown,
            shown.map(|(offer, mut kinds)| {
                kinds.retain(|kind| !is_for_the_desktop_alone(kind));
                (offer, kinds)
            }),
        );

        for (offer, _) in before.into_iter().chain(hidden) {
            offer.destroy();
        }

        self.tells_what_is_held();
    }

    fn tells_what_is_held(&mut self) {
        let is_ours = self.ours.is_some();
        let is_only_lent = self.is_a_secret && is_ours;

        if self.unsettled > 0 || is_only_lent {
            return;
        }

        let kinds = self
            .shown
            .as_ref()
            .map(|(_, kinds)| kinds.clone())
            .unwrap_or_default();
        let now = Some((kinds.clone(), is_ours));

        if self.told != now {
            self.told = now;
            self.news.push(FromTheClipboard::Holds { kinds, is_ours });
        }
    }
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

impl Dispatch<WlCallback, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.unsettled = heard.unsettled.saturating_sub(1);
        heard.tells_what_is_held();
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                heard.offers.insert(id.id(), (id, Vec::new()));
            }

            ext_data_control_device_v1::Event::Selection { id } => {
                let offered = id.and_then(|id| heard.offers.remove(&id.id()));

                heard.is_shown(offered);
            }

            ext_data_control_device_v1::Event::PrimarySelection { id: Some(id) } => {
                if let Some((offer, _)) = heard.offers.remove(&id.id()) {
                    offer.destroy();
                }
            }

            ext_data_control_device_v1::Event::Finished => {
                heard.news.push(FromTheClipboard::Over);
            }

            _ => {}
        }
    }

    event_created_child!(Heard, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some((_, kinds)) = heard.offers.get_mut(&offer.id())
        {
            kinds.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                heard.news.push(FromTheClipboard::Wants {
                    kind: mime_type,
                    into: fd,
                });
            }

            ext_data_control_source_v1::Event::Cancelled => {
                heard.ours.take_if(|ours| ours == source);
                source.destroy();

                if heard.is_a_secret {
                    heard.tells_what_is_held();
                }
            }

            _ => {}
        }
    }
}

delegate_noop!(Heard: ExtDataControlManagerV1);
delegate_noop!(Heard: ignore WlSeat);
