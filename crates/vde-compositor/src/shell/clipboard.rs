use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
    sync::Arc,
    time::Duration,
};

use rustix::fs::OFlags;
use vde_kin::of_a_process;
use vde_protocol::server::vde_copies_v1::{self, VdeCopiesV1};
use wayland_protocols::{
    ext::data_control::v1::server::{
        ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
        ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
        ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
        ext_data_control_source_v1::{self, ExtDataControlSourceV1},
    },
    wp::primary_selection::zv1::server::{
        zwp_primary_selection_device_manager_v1::{self, ZwpPrimarySelectionDeviceManagerV1},
        zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
        zwp_primary_selection_offer_v1::{self, ZwpPrimarySelectionOfferV1},
        zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
    },
};
use wayland_protocols_wlr::data_control::v1::server::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::{self, ZwlrDataControlManagerV1},
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{self, DndAction, WlDataDeviceManager},
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
    },
};

use super::{
    Shell,
    dragging::Offered,
    sandbox::{Guest, Visitor},
    surface::SurfaceId,
};

const PRIMARY_SINCE: u32 = 2;
const NOT_TO_BE_KEPT: &str = "x-kde-passwordManagerHint";
const KEPT_ALREADY: &str = "application/x-vde-kept";
const GIVEN_BACK: &str = "application/x-vde-given-back";
const KINDS_LENT: [&str; 6] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    NOT_TO_BE_KEPT,
    KEPT_ALREADY,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Copied,
    Selected,
}

const SHELVES: [Shelf; 2] = [Shelf::Copied, Shelf::Selected];

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Source {
    Data(WlDataSource),
    Primary(ZwpPrimarySelectionSourceV1),
    Control(ExtDataControlSourceV1),
    OlderControl(ZwlrDataControlSourceV1),
    Lent(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Device {
    Data(WlDataDevice),
    Primary(ZwpPrimarySelectionDeviceV1),
    Control(ExtDataControlDeviceV1),
    OlderControl(ZwlrDataControlDeviceV1),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    Always,
    WithTheKeys,
}

#[derive(Debug)]
struct Known {
    device: Device,
    reach: Reach,
}

#[derive(Debug)]
pub struct Given {
    pub kinds: Vec<String>,
    pub actions: DndAction,
    is_used: bool,
}

#[derive(Debug)]
struct Lent {
    source: Source,
    until: Duration,
    takes_the_place_for_good: bool,
}

#[derive(Default)]
pub struct Clipboard {
    devices: Vec<Known>,
    heard_where_from: Vec<VdeCopiesV1>,
    given: HashMap<Source, Given>,
    copied: Option<Source>,
    selected: Option<Source>,
    lent: Option<Lent>,
}

impl Default for Given {
    fn default() -> Self {
        Self {
            kinds: Vec::new(),
            actions: DndAction::None,
            is_used: false,
        }
    }
}

impl Source {
    pub fn send(&self, kind: String, to: BorrowedFd<'_>) {
        match self {
            Self::Data(source) => source.send(kind, to),
            Self::Primary(source) => source.send(kind, to),
            Self::Control(source) => source.send(kind, to),
            Self::OlderControl(source) => source.send(kind, to),
            Self::Lent(text) => written_down(text, &kind, to),
        }
    }

    pub fn is_there(&self) -> bool {
        match self {
            Self::Data(source) => source.is_alive(),
            Self::Primary(source) => source.is_alive(),
            Self::Control(source) => source.is_alive(),
            Self::OlderControl(source) => source.is_alive(),
            Self::Lent(_) => true,
        }
    }

    fn client(&self) -> Option<Client> {
        match self {
            Self::Data(source) => source.client(),
            Self::Primary(source) => source.client(),
            Self::Control(source) => source.client(),
            Self::OlderControl(source) => source.client(),
            Self::Lent(_) => None,
        }
    }

    fn is_of(&self, other: &impl Resource) -> bool {
        match self {
            Self::Data(source) => source.id().same_client_as(&other.id()),
            Self::Primary(source) => source.id().same_client_as(&other.id()),
            Self::Control(source) => source.id().same_client_as(&other.id()),
            Self::OlderControl(source) => source.id().same_client_as(&other.id()),
            Self::Lent(_) => false,
        }
    }

    fn cancelled(&self) {
        match self {
            Self::Data(source) => source.cancelled(),
            Self::Primary(source) => source.cancelled(),
            Self::Control(source) => source.cancelled(),
            Self::OlderControl(source) => source.cancelled(),
            Self::Lent(_) => {}
        }
    }
}

impl Device {
    fn is_of(&self, other: &impl Resource) -> bool {
        match self {
            Self::Data(device) => device.id().same_client_as(&other.id()),
            Self::Primary(device) => device.id().same_client_as(&other.id()),
            Self::Control(device) => device.id().same_client_as(&other.id()),
            Self::OlderControl(device) => device.id().same_client_as(&other.id()),
        }
    }

    fn shows_nothing(&self) {
        match self {
            Self::Data(device) => device.selection(None),
            Self::Primary(device) => device.selection(None),

            Self::Control(device) => {
                device.selection(None);
                device.primary_selection(None);
            }

            Self::OlderControl(device) => {
                device.selection(None);

                if device.version() >= PRIMARY_SINCE {
                    device.primary_selection(None);
                }
            }
        }
    }
}

impl Clipboard {
    const fn on(&mut self, shelf: Shelf) -> &mut Option<Source> {
        match shelf {
            Shelf::Copied => &mut self.copied,
            Shelf::Selected => &mut self.selected,
        }
    }

    const fn shown_on(&self, shelf: Shelf) -> Option<&Source> {
        match (shelf, &self.lent) {
            (Shelf::Copied, Some(lent)) => Some(&lent.source),
            (Shelf::Copied, None) => self.copied.as_ref(),
            (Shelf::Selected, _) => self.selected.as_ref(),
        }
    }

    pub(super) fn takes_back_at(&self) -> Option<Duration> {
        self.lent.as_ref().map(|lent| lent.until)
    }

    pub(super) fn hears_where_from(&mut self, listener: VdeCopiesV1) {
        self.heard_where_from.push(listener);
    }

    pub fn given(&self, source: &Source) -> Option<&Given> {
        self.given.get(source)
    }

    pub fn devices_of<'a>(
        &'a self,
        of: &'a impl Resource,
    ) -> impl Iterator<Item = &'a WlDataDevice> {
        self.devices.iter().filter_map(|known| match &known.device {
            Device::Data(raw) if known.device.is_of(of) => Some(raw),
            _ => None,
        })
    }

    fn forgets(&mut self, device: &Device) {
        self.devices.retain(|known| known.device != *device);
    }

    fn may_give(&mut self, source: &Source, kind: String) {
        const MOST_KINDS: usize = 1024;

        if let Some(given) = self.given.get_mut(source)
            && given.kinds.len() < MOST_KINDS
        {
            given.kinds.push(kind);
        }
    }
}

impl Shell {
    pub(super) fn take_back_the_clipboard(&mut self) {
        for known in std::mem::take(&mut self.clipboard.devices) {
            let is_let = match &known.device {
                Device::Control(raw) => self.still_lets::<ExtDataControlManagerV1>(raw),
                Device::OlderControl(raw) => self.still_lets::<ZwlrDataControlManagerV1>(raw),
                Device::Data(_) | Device::Primary(_) => false,
            };

            match (known.reach, &known.device) {
                (Reach::Always, Device::Control(raw)) if !is_let => raw.finished(),
                (Reach::Always, Device::OlderControl(raw)) if !is_let => raw.finished(),
                (Reach::WithTheKeys, _) if is_let => self.is_known_now(known.device, Reach::Always),
                _ => self.clipboard.devices.push(known),
            }
        }
    }

    pub(super) fn offer_what_was_copied(&self) {
        for Known { device, reach } in &self.clipboard.devices {
            if *reach == Reach::WithTheKeys && self.has_the_keys(device) {
                self.offer_to(device, Shelf::Copied);
                self.offer_to(device, Shelf::Selected);
            }
        }
    }

    fn offer_to(&self, device: &Device, shelf: Shelf) {
        let source = self.clipboard.shown_on(shelf);

        match (device, shelf) {
            (Device::Data(device), Shelf::Copied) => {
                let offered = source.map(|source| Offered::copied(source.clone()));
                let offer = offered.and_then(|offered| self.data_offer(device, offered));

                device.selection(offer.as_ref());
            }

            (Device::Primary(device), Shelf::Selected) => {
                let offer = self.made(
                    device,
                    source,
                    |offer: &ZwpPrimarySelectionOfferV1, kinds| {
                        device.data_offer(offer);
                        kinds.iter().for_each(|kind| offer.offer(kind.clone()));
                    },
                );

                device.selection(offer.as_ref());
            }

            (Device::Control(device), shelf) if !self.is_locked() => {
                let offer = self.made(device, source, |offer: &ExtDataControlOfferV1, kinds| {
                    device.data_offer(offer);
                    kinds.iter().for_each(|kind| offer.offer(kind.clone()));
                });

                match shelf {
                    Shelf::Copied => device.selection(offer.as_ref()),
                    Shelf::Selected => device.primary_selection(offer.as_ref()),
                }
            }

            (Device::OlderControl(device), Shelf::Selected) if device.version() < PRIMARY_SINCE => {
            }

            (Device::OlderControl(device), shelf) if !self.is_locked() => {
                let offer = self.made(device, source, |offer: &ZwlrDataControlOfferV1, kinds| {
                    device.data_offer(offer);
                    kinds.iter().for_each(|kind| offer.offer(kind.clone()));
                });

                match shelf {
                    Shelf::Copied => device.selection(offer.as_ref()),
                    Shelf::Selected => device.primary_selection(offer.as_ref()),
                }
            }

            _ => {}
        }
    }

    pub(super) fn data_offer(
        &self,
        device: &WlDataDevice,
        offered: Offered,
    ) -> Option<WlDataOffer> {
        let given = self.clipboard.given(&offered.source)?;
        let offer = device
            .client()?
            .create_resource::<WlDataOffer, _, Self>(&self.handle, device.version(), offered)
            .ok()?;

        device.data_offer(&offer);

        for kind in &given.kinds {
            offer.offer(kind.clone());
        }

        Some(offer)
    }

    fn made<O>(
        &self,
        device: &impl Resource,
        source: Option<&Source>,
        announced: impl FnOnce(&O, &[String]),
    ) -> Option<O>
    where
        O: Resource + 'static,
        Self: Dispatch<O, Source>,
    {
        let source = source?;
        let given = self.clipboard.given(source)?;
        let offer = device
            .client()?
            .create_resource::<O, _, Self>(
                &self.handle,
                device.version().min(O::interface().version),
                source.clone(),
            )
            .ok()?;

        announced(&offer, &given.kinds);
        Some(offer)
    }

    pub(super) fn tell_the_controllers(&self) {
        for Known { device, reach } in &self.clipboard.devices {
            if *reach == Reach::Always {
                self.offer_to(device, Shelf::Copied);
                self.offer_to(device, Shelf::Selected);
            }
        }
    }

    pub(super) fn lend_as_if_copied(&mut self, text: Arc<str>) {
        const UNTIL_ASKED_FOR: Duration = Duration::from_secs(2);

        let source = Source::Lent(text);

        if self
            .clipboard
            .lent
            .as_ref()
            .is_some_and(|lent| lent.source == source)
        {
            return;
        }

        let of_x11 = self
            .seat
            .typed_into
            .and_then(|surface| self.window_of(surface))
            .and_then(|window| self.toplevels.get(&window)?.of_x11());
        let takes_the_place_for_good = self
            .clipboard
            .copied
            .as_ref()
            .zip(of_x11)
            .is_some_and(|(copied, x11)| copied.is_of(x11));

        self.forget_what_was_lent();
        self.clipboard.given.insert(
            source.clone(),
            Given {
                kinds: KINDS_LENT.map(str::to_owned).into(),
                ..Given::default()
            },
        );
        self.clipboard.lent = Some(Lent {
            source,
            until: self.now + UNTIL_ASKED_FOR,
            takes_the_place_for_good,
        });
        self.tell_of(Shelf::Copied);
    }

    pub(super) fn is_asked_for(&mut self, source: &Source) {
        const UNTIL_ASKED_AGAIN: Duration = Duration::from_millis(300);

        if let Some(lent) = &mut self.clipboard.lent
            && lent.source == *source
        {
            lent.until = self.now + UNTIL_ASKED_AGAIN;
        }
    }

    pub(super) fn take_back_what_was_lent_when_due(&mut self) {
        let is_due = self
            .clipboard
            .takes_back_at()
            .is_some_and(|until| until <= self.now);

        if is_due {
            let is_for_good = self
                .clipboard
                .lent
                .as_ref()
                .is_some_and(|lent| lent.takes_the_place_for_good);

            self.forget_what_was_lent();

            if is_for_good && let Some(copied) = self.clipboard.copied.take() {
                copied.cancelled();
            }

            self.tell_of(Shelf::Copied);
        }
    }

    fn forget_what_was_lent(&mut self) {
        if let Some(lent) = self.clipboard.lent.take() {
            self.clipboard.given.remove(&lent.source);
        }
    }

    fn put_on(&mut self, shelf: Shelf, source: Option<Source>) {
        if shelf == Shelf::Copied {
            self.forget_what_was_lent();
        }

        if let Some(given) = source
            .as_ref()
            .and_then(|source| self.clipboard.given.get_mut(source))
        {
            given.is_used = true;
        }

        let known = self.clipboard.on(shelf);
        let is_the_same = *known == source;
        let before = std::mem::replace(known, source);

        if let Some(before) = before.filter(|_| !is_the_same) {
            before.cancelled();
        }

        if shelf == Shelf::Copied && self.clipboard.on(shelf).is_some() {
            self.tell_where_it_was_copied();
        }

        self.tell_of(shelf);
    }

    fn tell_where_it_was_copied(&self) {
        let Some(app_id) = self
            .helper_that_copied()
            .or_else(|| self.program_typed_into().map(str::to_owned))
            .filter(|app_id| !app_id.is_empty())
        else {
            return;
        };

        for listener in &self.clipboard.heard_where_from {
            listener.made_in(app_id.clone());
        }
    }

    fn helper_that_copied(&self) -> Option<String> {
        let source = self.clipboard.copied.as_ref()?;
        let client = source.client()?;
        let has_a_window = self.toplevels.values().any(|toplevel| {
            self.surfaces
                .get(&toplevel.surface)
                .is_some_and(|surface| source.is_of(&surface.raw))
        });

        if Guest::of(&client) != Some(Guest::Helper) || has_a_window {
            return None;
        }

        let process = client.get_credentials(&self.handle).ok()?.pid;
        let program = of_a_process(u32::try_from(process).ok()?)?;

        Some(Path::new(&program).file_name()?.to_str()?.to_owned())
    }

    fn program_typed_into(&self) -> Option<&str> {
        let typed_into = self.seat.typed_into?;
        let window = self.window_typed_within(typed_into)?;

        self.toplevels
            .get(&window)
            .map(|toplevel| toplevel.app_id.as_str())
    }

    fn tell_of(&self, shelf: Shelf) {
        for Known { device, reach } in &self.clipboard.devices {
            if self.is_told(device, *reach, shelf) {
                self.offer_to(device, shelf);
            }
        }
    }

    fn is_told(&self, device: &Device, reach: Reach, shelf: Shelf) -> bool {
        let shows_its_own = || match device {
            Device::Data(_) | Device::Primary(_) => false,
            Device::Control(raw) => self.holds_what_it_copied(raw, shelf),
            Device::OlderControl(raw) => self.holds_what_it_copied(raw, shelf),
        };

        reach == Reach::Always || self.has_the_keys(device) || shows_its_own()
    }

    fn has_the_keys(&self, device: &Device) -> bool {
        match device {
            Device::Data(raw) => self.is_typed_into(raw),
            Device::Primary(raw) => self.is_typed_into(raw),
            Device::Control(raw) => self.is_typed_into_elsewhere_too(raw),
            Device::OlderControl(raw) => self.is_typed_into_elsewhere_too(raw),
        }
    }

    fn is_handed_a_device(&mut self, device: Device, may: bool) {
        let reach = if may {
            Reach::Always
        } else {
            Reach::WithTheKeys
        };

        if !SHELVES
            .into_iter()
            .all(|shelf| self.is_told(&device, reach, shelf))
        {
            device.shows_nothing();
        }

        self.is_known_now(device, reach);
    }

    fn is_known_now(&mut self, device: Device, reach: Reach) {
        for shelf in SHELVES {
            if self.is_told(&device, reach, shelf) {
                self.offer_to(&device, shelf);
            }
        }

        self.clipboard.devices.push(Known { device, reach });
    }

    fn is_typed_into(&self, device: &impl Resource) -> bool {
        self.seat
            .typed_into
            .and_then(|id| self.surfaces.get(&id))
            .is_some_and(|surface| surface.raw.id().same_client_as(&device.id()))
    }

    fn is_typed_into_elsewhere_too(&self, control: &impl Resource) -> bool {
        self.seat
            .typed_into
            .and_then(|id| self.surfaces.get(&id))
            .is_some_and(|surface| are_of_one_process(control.client(), surface.raw.client()))
    }

    fn holds_what_it_copied(&self, control: &impl Resource, shelf: Shelf) -> bool {
        self.clipboard
            .shown_on(shelf)
            .is_some_and(|source| are_of_one_process(control.client(), source.client()))
    }

    fn may_put_without_leave(&self, control: &impl Resource, shelf: Shelf) -> bool {
        self.is_typed_into_elsewhere_too(control) || self.holds_what_it_copied(control, shelf)
    }

    fn may_read_without_leave(&self, offer: &impl Resource, source: &Source) -> bool {
        self.is_typed_into_elsewhere_too(offer)
            || are_of_one_process(offer.client(), source.client())
    }

    fn put_if_typed_into(&mut self, device: &impl Resource, shelf: Shelf, source: Option<Source>) {
        if self.is_typed_into(device) {
            self.put_on(shelf, source);
        } else if let Some(source) = source {
            source.cancelled();
        }
    }

    fn is_given(&mut self, source: Source) {
        self.clipboard.given.insert(source, Given::default());
    }

    fn is_given_no_more(&mut self, source: &Source) {
        self.clipboard.given.remove(source);

        for shelf in SHELVES {
            if self.clipboard.on(shelf).as_ref() == Some(source) {
                *self.clipboard.on(shelf) = None;
                self.tell_of(shelf);
            }
        }
    }

    fn is_put_already(&self, source: &Source) -> bool {
        self.clipboard
            .given
            .get(source)
            .is_some_and(|given| given.is_used)
    }

    fn offer_from_control(&mut self, source: Source, mime_type: String) -> bool {
        if self.is_put_already(&source) {
            return false;
        }

        self.clipboard.may_give(&source, mime_type);
        true
    }

    fn set_from_control(&mut self, shelf: Shelf, source: Option<Source>) -> bool {
        let is_gone = source.as_ref().is_some_and(|source| !source.is_there());

        if is_gone {
            return true;
        }

        if source
            .as_ref()
            .is_some_and(|source| self.is_put_already(source))
        {
            return false;
        }

        if self.is_locked() || self.comes_back_too_late(shelf, source.as_ref()) {
            if let Some(source) = source {
                source.cancelled();
            }

            return true;
        }

        self.put_on(shelf, source);
        true
    }

    fn comes_back_too_late(&mut self, shelf: Shelf, source: Option<&Source>) -> bool {
        let is_given_back = source
            .and_then(|source| self.clipboard.given(source))
            .is_some_and(|given| given.kinds.iter().any(|kind| kind == GIVEN_BACK));

        is_given_back && self.clipboard.on(shelf).is_some()
    }

    pub(super) fn receive_from_offer(&mut self, source: &Source, mime_type: String, fd: OwnedFd) {
        if !self.is_locked() {
            self.is_asked_for(source);
            source.send(mime_type, fd.as_fd());
        }
    }
}

fn are_of_one_process(one: Option<Client>, other: Option<Client>) -> bool {
    let process = |client: &Client| client.get_data::<Visitor>()?.process;

    one.zip(other).is_some_and(|(one, other)| {
        one.id() == other.id() || process(&one).is_some_and(|known| process(&other) == Some(known))
    })
}

fn written_down(text: &str, kind: &str, to: BorrowedFd<'_>) {
    const LONGEST: usize = 4096;

    let said = match kind {
        NOT_TO_BE_KEPT => "secret",
        KEPT_ALREADY => "",
        _ => text,
    };

    if KINDS_LENT.contains(&kind) && said.len() <= LONGEST {
        let _ = rustix::fs::fcntl_setfl(to, OFlags::NONBLOCK)
            .and_then(|()| rustix::io::write(to, said.as_bytes()));
    }
}

impl Dispatch<VdeCopiesV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeCopiesV1,
        _: vde_copies_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, listener: &VdeCopiesV1, (): &()) {
        shell
            .clipboard
            .heard_where_from
            .retain(|known| known != listener);
    }
}

impl Dispatch<WlDataDeviceManager, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WlDataDeviceManager,
        request: wl_data_device_manager::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_data_device_manager::Request::CreateDataSource { id } => {
                shell.is_given(Source::Data(data.init(id, ())));
            }

            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                shell.is_known_now(Device::Data(data.init(id, ())), Reach::WithTheKeys);
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpPrimarySelectionDeviceManagerV1,
        request: zwp_primary_selection_device_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_primary_selection_device_manager_v1::Request::CreateSource { id } => {
                shell.is_given(Source::Primary(data.init(id, ())));
            }

            zwp_primary_selection_device_manager_v1::Request::GetDevice { id, .. } => {
                shell.is_known_now(Device::Primary(data.init(id, ())), Reach::WithTheKeys);
            }

            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ExtDataControlManagerV1,
        request: ext_data_control_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            ext_data_control_manager_v1::Request::CreateDataSource { id } => {
                shell.is_given(Source::Control(data.init(id, ())));
            }

            ext_data_control_manager_v1::Request::GetDataDevice { id, .. } => {
                let raw = data.init(id, ());

                shell.gives_or_asks::<ExtDataControlManagerV1>(client, move |shell, may| {
                    if raw.is_alive() {
                        shell.is_handed_a_device(Device::Control(raw), may);
                    }
                });
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwlrDataControlManagerV1,
        request: zwlr_data_control_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_data_control_manager_v1::Request::CreateDataSource { id } => {
                shell.is_given(Source::OlderControl(data.init(id, ())));
            }

            zwlr_data_control_manager_v1::Request::GetDataDevice { id, .. } => {
                let raw = data.init(id, ());

                shell.gives_or_asks::<ZwlrDataControlManagerV1>(client, move |shell, may| {
                    if raw.is_alive() {
                        shell.is_handed_a_device(Device::OlderControl(raw), may);
                    }
                });
            }

            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        source: &WlDataSource,
        request: wl_data_source::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let given = Source::Data(source.clone());

        match request {
            wl_data_source::Request::Offer { mime_type } => {
                shell.clipboard.may_give(&given, mime_type);
            }

            wl_data_source::Request::SetActions { dnd_actions } => {
                if let (Some(given), Ok(actions)) = (
                    shell.clipboard.given.get_mut(&given),
                    dnd_actions.into_result(),
                ) {
                    given.actions = actions;
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, source: &WlDataSource, (): &()) {
        let source = Source::Data(source.clone());

        shell.is_dragged_no_more(&source);
        shell.is_given_no_more(&source);
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        source: &ZwpPrimarySelectionSourceV1,
        request: zwp_primary_selection_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_primary_selection_source_v1::Request::Offer { mime_type } = request {
            shell
                .clipboard
                .may_give(&Source::Primary(source.clone()), mime_type);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, source: &ZwpPrimarySelectionSourceV1, (): &()) {
        shell.is_given_no_more(&Source::Primary(source.clone()));
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        source: &ExtDataControlSourceV1,
        request: ext_data_control_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_data_control_source_v1::Request::Offer { mime_type } = request
            && !shell.offer_from_control(Source::Control(source.clone()), mime_type)
        {
            source.post_error(
                ext_data_control_source_v1::Error::InvalidOffer,
                "the source is in use already",
            );
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, source: &ExtDataControlSourceV1, (): &()) {
        shell.is_given_no_more(&Source::Control(source.clone()));
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        source: &ZwlrDataControlSourceV1,
        request: zwlr_data_control_source_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_data_control_source_v1::Request::Offer { mime_type } = request
            && !shell.offer_from_control(Source::OlderControl(source.clone()), mime_type)
        {
            source.post_error(
                zwlr_data_control_source_v1::Error::InvalidOffer,
                "the source is in use already",
            );
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, source: &ZwlrDataControlSourceV1, (): &()) {
        shell.is_given_no_more(&Source::OlderControl(source.clone()));
    }
}

impl Dispatch<WlDataDevice, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        device: &WlDataDevice,
        request: wl_data_device::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_data_device::Request::SetSelection { source, .. } => {
                shell.put_if_typed_into(device, Shelf::Copied, source.map(Source::Data));
            }

            wl_data_device::Request::StartDrag {
                source,
                origin,
                icon,
                ..
            } => {
                let known = |surface: &wayland_server::protocol::wl_surface::WlSurface| {
                    surface.data::<SurfaceId>().copied()
                };
                let icon = icon.as_ref().and_then(known);

                if icon.is_some_and(|icon| !shell.is_a_dragged_picture(icon)) {
                    device.post_error(
                        wl_data_device::Error::Role,
                        "the surface is something else already",
                    );
                } else if let Some(origin) = known(&origin) {
                    shell.begin_to_drag(source, origin, icon);
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, device: &WlDataDevice, (): &()) {
        shell.clipboard.forgets(&Device::Data(device.clone()));
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        device: &ZwpPrimarySelectionDeviceV1,
        request: zwp_primary_selection_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_primary_selection_device_v1::Request::SetSelection { source, .. } = request {
            shell.put_if_typed_into(device, Shelf::Selected, source.map(Source::Primary));
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, device: &ZwpPrimarySelectionDeviceV1, (): &()) {
        shell.clipboard.forgets(&Device::Primary(device.clone()));
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        device: &ExtDataControlDeviceV1,
        request: ext_data_control_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (shelf, source) = match request {
            ext_data_control_device_v1::Request::SetSelection { source } => {
                (Shelf::Copied, source.map(Source::Control))
            }

            ext_data_control_device_v1::Request::SetPrimarySelection { source } => {
                (Shelf::Selected, source.map(Source::Control))
            }

            _ => return,
        };

        let device = device.clone();

        shell.after_the_question::<ExtDataControlManagerV1>(client, move |shell, may| {
            if !may && !shell.may_put_without_leave(&device, shelf) {
                if let Some(source) = source {
                    source.cancelled();
                }
            } else if !shell.set_from_control(shelf, source) {
                device.post_error(
                    ext_data_control_device_v1::Error::UsedSource,
                    "the source is in use already",
                );
            }
        });
    }

    fn destroyed(shell: &mut Self, _: ClientId, device: &ExtDataControlDeviceV1, (): &()) {
        shell.clipboard.forgets(&Device::Control(device.clone()));
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        device: &ZwlrDataControlDeviceV1,
        request: zwlr_data_control_device_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (shelf, source) = match request {
            zwlr_data_control_device_v1::Request::SetSelection { source } => {
                (Shelf::Copied, source.map(Source::OlderControl))
            }

            zwlr_data_control_device_v1::Request::SetPrimarySelection { source } => {
                (Shelf::Selected, source.map(Source::OlderControl))
            }

            _ => return,
        };

        let device = device.clone();

        shell.after_the_question::<ZwlrDataControlManagerV1>(client, move |shell, may| {
            if !may && !shell.may_put_without_leave(&device, shelf) {
                if let Some(source) = source {
                    source.cancelled();
                }
            } else if !shell.set_from_control(shelf, source) {
                device.post_error(
                    zwlr_data_control_device_v1::Error::UsedSource,
                    "the source is in use already",
                );
            }
        });
    }

    fn destroyed(shell: &mut Self, _: ClientId, device: &ZwlrDataControlDeviceV1, (): &()) {
        shell
            .clipboard
            .forgets(&Device::OlderControl(device.clone()));
    }
}

impl Dispatch<ZwpPrimarySelectionOfferV1, Source> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpPrimarySelectionOfferV1,
        request: zwp_primary_selection_offer_v1::Request,
        source: &Source,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_primary_selection_offer_v1::Request::Receive { mime_type, fd } = request {
            shell.receive_from_offer(source, mime_type, fd);
        }
    }
}

impl Dispatch<ExtDataControlOfferV1, Source> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        offer: &ExtDataControlOfferV1,
        request: ext_data_control_offer_v1::Request,
        source: &Source,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let ext_data_control_offer_v1::Request::Receive { mime_type, fd } = request
            && (shell.lets::<ExtDataControlManagerV1>(client)
                || shell.may_read_without_leave(offer, source))
        {
            shell.receive_from_offer(source, mime_type, fd);
        }
    }
}

impl Dispatch<ZwlrDataControlOfferV1, Source> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        offer: &ZwlrDataControlOfferV1,
        request: zwlr_data_control_offer_v1::Request,
        source: &Source,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_data_control_offer_v1::Request::Receive { mime_type, fd } = request
            && (shell.lets::<ZwlrDataControlManagerV1>(client)
                || shell.may_read_without_leave(offer, source))
        {
            shell.receive_from_offer(source, mime_type, fd);
        }
    }
}
