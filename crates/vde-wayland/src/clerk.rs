use std::{
    collections::HashMap,
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, mpsc::Sender},
};

use parking_lot::Mutex;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::{
    primary_selection::zv1::client::{
        zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
        zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
        zwp_primary_selection_offer_v1::{self, ZwpPrimarySelectionOfferV1},
        zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
    },
    text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
    },
};

use crate::{
    Arrived, Clipboard, Dragged, Error, Event, Gift, Result, Source, Waker,
    carrying::{kind_of_a_card, kind_of_a_tab},
    gift::{self, Bringing},
    given::{ARE_CUT, FILES, Files, Given, kind_of_ours},
    hearing::Queue,
    transfer::{self, Kind, Reading},
};

#[derive(Debug)]
struct Offered {
    kinds: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hanging {
    Tab,
    Card,
    Other,
}

#[derive(Debug)]
struct Drop {
    surface: WlSurface,
    offer: WlDataOffer,
    serial: u32,
    at: (f64, f64),
    hanging: Hanging,
    is_accepted: bool,
    is_wanted: bool,
    is_moved: bool,
}

#[derive(Clone, Debug)]
enum AnyOffer {
    Data(WlDataOffer),
    Primary(ZwpPrimarySelectionOfferV1),
}

impl AnyOffer {
    fn receive(&self, kind: String, into: &OwnedFd) {
        match self {
            Self::Data(offer) => offer.receive(kind, into.as_fd()),
            Self::Primary(offer) => offer.receive(kind, into.as_fd()),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Data(offer) => offer.destroy(),
            Self::Primary(offer) => offer.destroy(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writes {
    #[default]
    Prose,
    Commands,
    Secrets,
}

impl Writes {
    const fn purpose(self) -> ContentPurpose {
        match self {
            Self::Prose => ContentPurpose::Normal,
            Self::Commands => ContentPurpose::Terminal,
            Self::Secrets => ContentPurpose::Password,
        }
    }
}

type Caret = (i32, i32, i32, i32);

#[derive(Debug, Default)]
struct Composing {
    on: Option<WlSurface>,
    at: Option<(Caret, Writes)>,
    text: Option<String>,
    committed: Option<String>,
    shown: String,
}

#[derive(Debug)]
pub(crate) struct Addressee {
    pub surface: WlSurface,
    pub mail: Sender<Event>,
    pub arrived: Sender<Arrived>,
    pub waker: Waker,
    pub takes_cards: bool,
    pub brings: Option<Sender<Gift>>,
}

impl Addressee {
    fn would_take<'a>(&self, kinds: &'a [String]) -> Option<&'a str> {
        transfer::preferred_for_a_drop(kinds)
            .or_else(|| gift::kind_to_keep(kinds).filter(|_| self.brings.is_some()))
    }
}

#[derive(Debug, Default)]
pub(crate) struct Desk {
    data: Option<WlDataDevice>,
    primary: Option<ZwpPrimarySelectionDeviceV1>,
    input: Option<ZwpTextInputV3>,
    composing: Composing,
    carets: Vec<(WlSurface, (Caret, Writes))>,
    writes: Writes,
    windows: Vec<Addressee>,
    copied: HashMap<Clipboard, Arc<Given>>,
    holds: Option<WlDataSource>,
    offers: HashMap<Clipboard, (AnyOffer, Offered)>,
    arriving: HashMap<u32, Offered>,
    drop: Option<Drop>,
    dropped_on: Option<WlSurface>,
}

#[derive(Debug)]
struct Office {
    queue: Queue<Desk>,
    desk: Desk,
}

#[derive(Clone, Debug)]
pub(crate) struct Clerk {
    office: Arc<Mutex<Office>>,
}

impl Clerk {
    pub fn at(connection: &Connection) -> Self {
        Self {
            office: Arc::new(Mutex::new(Office {
                queue: Queue::on(connection),
                desk: Desk::default(),
            })),
        }
    }

    pub fn writes(&self, what: Writes) {
        self.office.lock().desk.writes = what;
    }

    pub fn serve(
        &self,
        window: Addressee,
        seat: &WlSeat,
        data: &WlDataDeviceManager,
        primary: Option<&ZwpPrimarySelectionDeviceManagerV1>,
        inputs: Option<&ZwpTextInputManagerV3>,
    ) {
        let mut office = self.office.lock();

        let handle = office.queue.handle();
        let desk = &mut office.desk;

        desk.windows.push(window);
        desk.data
            .get_or_insert_with(|| data.get_data_device(seat, &handle, ()));

        if desk.primary.is_none() {
            desk.primary = primary.map(|primary| primary.get_device(seat, &handle, ()));
        }

        if desk.input.is_none() {
            desk.input = inputs.map(|inputs| inputs.get_text_input(seat, &handle, ()));
        }
    }

    pub fn takes_cards(&self, on: &WlSurface) {
        for window in &mut self.office.lock().desk.windows {
            if window.surface == *on {
                window.takes_cards = true;
            }
        }
    }

    pub fn keeps_what_is_brought(&self, on: &WlSurface, brings: &Sender<Gift>) {
        for window in &mut self.office.lock().desk.windows {
            if window.surface == *on {
                window.brings = Some(brings.clone());
            }
        }
    }

    pub fn is_brought_something_to_keep(&self, on: &WlSurface) -> bool {
        gift::kind_to_keep(self.office.lock().desk.kinds_brought(on)).is_some()
    }

    pub fn is_brought_a_card(&self, on: &WlSurface) -> bool {
        self.office
            .lock()
            .desk
            .drop
            .as_ref()
            .is_some_and(|drop| drop.surface == *on && drop.hanging == Hanging::Card)
    }

    pub fn forget_the_window(&self, surface: &WlSurface) {
        let desk = &mut self.office.lock().desk;

        desk.windows.retain(|window| window.surface != *surface);
        desk.carets.retain(|(known, _)| known != surface);

        if desk.composing.on.as_ref() == Some(surface) {
            desk.composing = Composing::default();
        }
    }

    pub fn is_composing_on(&self, surface: &WlSurface) -> bool {
        self.office.lock().desk.composing.on.as_ref() == Some(surface)
    }

    pub fn is_offered_to(&self, surface: &WlSurface) -> bool {
        self.office
            .lock()
            .desk
            .drop
            .as_ref()
            .is_some_and(|drop| drop.surface == *surface && drop.is_wanted)
    }

    pub fn compose_at(&self, on: &WlSurface, at: Caret, writes: Option<Writes>) {
        let desk = &mut self.office.lock().desk;
        let writes = writes.unwrap_or(desk.writes);

        match desk.carets.iter_mut().find(|(known, _)| known == on) {
            Some((_, caret)) => *caret = (at, writes),
            None => desk.carets.push((on.clone(), (at, writes))),
        }

        if desk.composing.on.as_ref() == Some(on) {
            desk.write_at(at, writes);
        }
    }

    pub fn compose_nowhere(&self, on: &WlSurface) {
        let desk = &mut self.office.lock().desk;

        desk.carets.retain(|(known, _)| known != on);

        if desk.composing.on.as_ref() == Some(on) {
            desk.write_nowhere();
        }
    }

    pub fn copy(&self, from: &WlDataDeviceManager, given: Given, serial: u32) {
        let mut office = self.office.lock();
        let given = Arc::new(given);

        let source = from.create_data_source(&office.queue.handle(), Arc::clone(&given));

        for kind in given.kinds() {
            source.offer(kind);
        }

        if let Some(data) = &office.desk.data {
            data.set_selection(Some(&source), serial);
        }

        office.desk.copied.insert(Clipboard::Clipboard, given);
        office.desk.holds = Some(source);
    }

    pub fn copy_as_primary(
        &self,
        from: &ZwpPrimarySelectionDeviceManagerV1,
        given: Given,
        serial: u32,
    ) {
        let mut office = self.office.lock();
        let given = Arc::new(given);

        let source = from.create_source(&office.queue.handle(), Arc::clone(&given));

        for kind in given.kinds() {
            source.offer(kind);
        }

        if let Some(primary) = &office.desk.primary {
            primary.set_selection(Some(&source), serial);
        }

        office.desk.copied.insert(Clipboard::Primary, given);
    }

    pub fn has_a_cut(&self) -> bool {
        self.office.lock().desk.has_a_cut()
    }

    pub fn takes_back_the_secret(&self, serial: u32) {
        let desk = &mut self.office.lock().desk;

        if desk.forgets_the_secret()
            && let Some(data) = &desk.data
        {
            data.set_selection(None, serial);
        }
    }

    pub fn forget_the_cut(&self, serial: u32) {
        let desk = &mut self.office.lock().desk;

        if desk.has_a_cut() {
            desk.copied.remove(&Clipboard::Clipboard);

            if let Some(data) = &desk.data {
                data.set_selection(None, serial);
            }

            if let Some(source) = desk.holds.take() {
                source.destroy();
            }
        }
    }

    pub fn carry(
        &self,
        from: &WlDataDeviceManager,
        given: Given,
        (window, icon): (&WlSurface, Option<&WlSurface>),
        serial: u32,
    ) {
        let office = self.office.lock();
        let given = Arc::new(given);

        let source = from.create_data_source(&office.queue.handle(), Arc::clone(&given));

        for kind in given.kinds() {
            source.offer(kind);
        }

        source.set_actions(DndAction::Copy | DndAction::Move);

        if let Some(data) = &office.desk.data {
            data.start_drag(Some(&source), window, icon, serial);
        }
    }

    pub fn paste_files(&self, arrived: &Sender<Arrived>, waker: &Waker) -> Option<Files> {
        let desk = &self.office.lock().desk;

        if let Some(given) = desk.copied.get(&Clipboard::Clipboard) {
            return given.files.clone();
        }

        let (offer, offered) = desk.offers.get(&Clipboard::Clipboard)?;
        let (name, kind) = transfer::preferred_for_files(&offered.kinds)?;

        let are_cut = (kind == Kind::Files && transfer::says_whether_they_are_cut(&offered.kinds))
            .then(transfer::pipe)
            .flatten()
            .map(|(from, into)| {
                offer.receive(ARE_CUT.to_owned(), &into);
                from
            });
        let (from, into) = transfer::pipe()?;

        offer.receive(name.to_owned(), &into);
        transfer::receive(
            Reading {
                from,
                are_cut,
                kind,
            },
            Source::Pasted(Clipboard::Clipboard),
            arrived.clone(),
            waker.clone(),
            |_| {},
        );

        None
    }

    pub fn paste(
        &self,
        clipboard: Clipboard,
        arrived: &Sender<Arrived>,
        waker: &Waker,
    ) -> Option<String> {
        let desk = &self.office.lock().desk;

        if let Some(given) = desk.copied.get(&clipboard) {
            return Some(given.text.reveal().to_owned()).filter(|text| !text.is_empty());
        }

        let (offer, offered) = desk.offers.get(&clipboard)?;
        let kind = transfer::preferred(&offered.kinds)?;
        let (from, into) = transfer::pipe()?;

        offer.receive(kind.to_owned(), &into);
        transfer::receive(
            Reading::of(from, kind == FILES),
            Source::Pasted(clipboard),
            arrived.clone(),
            waker.clone(),
            |_| {},
        );

        None
    }

    pub fn start_a_drag(
        &self,
        source: &WlDataSource,
        (from, icon): (&WlSurface, Option<&WlSurface>),
        serial: u32,
    ) {
        if let Some(data) = &self.office.lock().desk.data {
            data.start_drag(Some(source), from, icon, serial);
        }
    }

    pub fn accept_the_drag(&self, on: &WlSurface, accepts: bool) {
        self.office.lock().desk.accept_the_drag(on, accepts);
    }

    pub fn take_what_hangs(&self, on: &WlSurface, takes: bool) {
        self.office.lock().desk.take_what_hangs(on, takes);
    }

    pub fn is_brought_files(&self, on: &WlSurface) -> bool {
        self.office.lock().desk.is_brought_files(on)
    }

    pub fn is_brought_what_it_gave(&self, on: &WlSurface) -> bool {
        self.office.lock().desk.is_brought_what_it_gave(on)
    }

    pub fn move_what_hangs(&self, on: &WlSurface, is_moved: bool) {
        self.office.lock().desk.move_what_hangs(on, is_moved);
    }

    pub fn took_a_drop(&self, on: &WlSurface) -> bool {
        self.office
            .lock()
            .desk
            .dropped_on
            .take_if(|surface| surface == on)
            .is_some()
    }

    pub fn work(&self) -> Result<usize> {
        let mut office = self.office.lock();

        let Office { queue, desk } = &mut *office;

        queue
            .dispatch_pending(desk)
            .map_err(|source| Error::NotUnderstood {
                source: Box::new(source),
            })
    }
}

impl Hanging {
    fn of(kinds: &[String], takes_cards: bool) -> Self {
        if kinds.contains(&kind_of_a_tab()) {
            Self::Tab
        } else if takes_cards && kinds.contains(&kind_of_a_card()) {
            Self::Card
        } else {
            Self::Other
        }
    }

    fn kind(self) -> Option<String> {
        match self {
            Self::Tab => Some(kind_of_a_tab()),
            Self::Card => Some(kind_of_a_card()),
            Self::Other => None,
        }
    }
}

impl Desk {
    fn has_a_cut(&self) -> bool {
        self.copied
            .get(&Clipboard::Clipboard)
            .and_then(|given| given.files.as_ref())
            .is_some_and(|files| files.are_cut)
    }

    fn forgets_the_secret(&mut self) -> bool {
        let is_still_ours = self
            .copied
            .get(&Clipboard::Clipboard)
            .is_some_and(|given| given.is_a_secret());

        if is_still_ours {
            self.copied.remove(&Clipboard::Clipboard);
        }

        is_still_ours
    }

    fn accept_the_drag(&mut self, from: &WlSurface, accepts: bool) {
        let Some(drop) = self
            .drop
            .as_mut()
            .filter(|drop| drop.surface == *from && drop.is_accepted != accepts)
        else {
            return;
        };
        let Some(kind) = drop.hanging.kind() else {
            return;
        };
        let actions = if accepts {
            DndAction::Move
        } else {
            DndAction::None
        };

        drop.is_accepted = accepts;
        drop.offer.accept(drop.serial, accepts.then_some(kind));
        drop.offer.set_actions(actions, actions);
    }

    fn kinds_brought(&self, on: &WlSurface) -> &[String] {
        self.drop
            .as_ref()
            .filter(|drop| drop.surface == *on)
            .and_then(|drop| self.arriving.get(&drop.offer.id().protocol_id()))
            .map_or(&[], |offered| &offered.kinds)
    }

    fn is_brought_files(&self, on: &WlSurface) -> bool {
        transfer::preferred_for_a_drop(self.kinds_brought(on)) == Some(FILES)
    }

    fn is_brought_what_it_gave(&self, on: &WlSurface) -> bool {
        self.kinds_brought(on).contains(&kind_of_ours())
    }

    fn move_what_hangs(&mut self, on: &WlSurface, is_moved: bool) {
        let is_its_own = self.is_brought_what_it_gave(on);

        if let Some(drop) = self
            .drop
            .as_mut()
            .filter(|drop| is_its_own && drop.is_accepted && drop.is_moved != is_moved)
        {
            let preferred = if is_moved {
                DndAction::Move
            } else {
                DndAction::Copy
            };

            drop.is_moved = is_moved;
            drop.offer
                .set_actions(DndAction::Copy | DndAction::Move, preferred);
        }
    }

    fn take_what_hangs(&mut self, on: &WlSurface, takes: bool) {
        let Self {
            drop,
            arriving,
            windows,
            ..
        } = self;
        let window = windows.iter().find(|window| window.surface == *on);
        let Some(drop) = drop
            .as_mut()
            .filter(|drop| drop.surface == *on && drop.is_wanted && drop.is_accepted != takes)
        else {
            return;
        };

        let kind = arriving
            .get(&drop.offer.id().protocol_id())
            .zip(window)
            .and_then(|(offered, window)| window.would_take(&offered.kinds))
            .filter(|_| takes)
            .map(str::to_owned);
        let (actions, preferred) = if takes {
            (DndAction::Copy | DndAction::Move, DndAction::Copy)
        } else {
            (DndAction::None, DndAction::None)
        };

        drop.is_accepted = takes;
        drop.is_moved = false;
        drop.offer.accept(drop.serial, kind);
        drop.offer.set_actions(actions, preferred);
    }

    fn offer(&mut self, clipboard: Clipboard, offer: Option<(AnyOffer, Offered)>) {
        let is_ours = offer
            .as_ref()
            .is_some_and(|(_, offered)| offered.kinds.contains(&kind_of_ours()));

        if !is_ours {
            self.copied.remove(&clipboard);
        }

        let before = match offer {
            Some(offer) => self.offers.insert(clipboard, offer),
            None => self.offers.remove(&clipboard),
        };

        if let Some((before, _)) = before {
            before.destroy();
        }
    }

    fn forget(&mut self, clipboard: Clipboard, given: &Arc<Given>) {
        if self
            .copied
            .get(&clipboard)
            .is_some_and(|copied| Arc::ptr_eq(copied, given))
        {
            self.copied.remove(&clipboard);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Desk {
    event_created_child!(Desk, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);

    fn event(
        desk: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                desk.arriving
                    .insert(id.id().protocol_id(), Offered { kinds: Vec::new() });
            }

            wl_data_device::Event::Selection { id } => {
                let offer = id.and_then(|offer| {
                    let offered = desk.arriving.remove(&offer.id().protocol_id())?;

                    Some((AnyOffer::Data(offer), offered))
                });

                desk.offer(Clipboard::Clipboard, offer);
            }

            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(offer),
            } => {
                let kinds = desk
                    .arriving
                    .get(&offer.id().protocol_id())
                    .map(|offered| offered.kinds.as_slice())
                    .unwrap_or_default();
                let window = desk.window_of(&surface);

                let takes_cards = window.is_some_and(|window| window.takes_cards);
                let wanted = match window {
                    Some(window) => window.would_take(kinds),
                    None => transfer::preferred_for_a_drop(kinds),
                };
                let hanging = Hanging::of(kinds, takes_cards);

                let is_wanted = hanging == Hanging::Other && wanted.is_some();

                if hanging == Hanging::Other {
                    if is_wanted {
                        offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                    }

                    offer.accept(serial, wanted.map(str::to_owned));
                }

                let drop = Drop {
                    surface,
                    offer,
                    serial,
                    at: (x, y),
                    hanging,
                    is_accepted: is_wanted,
                    is_wanted,
                    is_moved: false,
                };

                desk.tell_where_it_hangs(&drop);
                desk.drop = Some(drop);
            }

            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(mut drop) = desk.drop.take() {
                    drop.at = (x, y);
                    desk.tell_where_it_hangs(&drop);
                    desk.drop = Some(drop);
                }
            }

            wl_data_device::Event::Leave => {
                if let Some(Drop {
                    surface,
                    offer,
                    hanging,
                    ..
                }) = desk.drop.take()
                {
                    desk.arriving.remove(&offer.id().protocol_id());
                    offer.destroy();

                    desk.tell(
                        &surface,
                        match hanging {
                            Hanging::Tab | Hanging::Card => Event::Dragged(Dragged::Left),
                            Hanging::Other => Event::Offered { at: None },
                        },
                    );
                }
            }

            wl_data_device::Event::Drop => desk.take_the_drop(),
            _ => {}
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for Desk {
    fn event(
        desk: &mut Self,
        input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { surface } => {
                let caret = desk
                    .carets
                    .iter()
                    .find(|(known, _)| *known == surface)
                    .map(|(_, caret)| *caret);

                desk.composing = Composing {
                    on: Some(surface),
                    ..Composing::default()
                };

                if let Some((caret, writes)) = caret {
                    desk.write_at(caret, writes);
                }
            }

            zwp_text_input_v3::Event::Leave { .. } => {
                input.disable();
                input.commit();
                desk.compose(String::new());
                desk.composing = Composing::default();
            }

            zwp_text_input_v3::Event::PreeditString { text, .. } => {
                desk.composing.text = text;
            }

            zwp_text_input_v3::Event::CommitString { text } => {
                desk.composing.committed = text;
            }

            zwp_text_input_v3::Event::Done { .. } => {
                let text = desk.composing.text.take().unwrap_or_default();

                if let Some(text) = desk.composing.committed.take()
                    && let Some(on) = &desk.composing.on
                {
                    desk.tell(on, Event::Committed { text });
                }

                desk.compose(text);
            }

            _ => {}
        }
    }
}

impl Desk {
    fn write_nowhere(&mut self) {
        if self.composing.at.take().is_none() {
            return;
        }

        self.composing.text = None;
        self.composing.committed = None;
        self.compose(String::new());

        if let Some(input) = &self.input {
            input.disable();
            input.commit();
        }
    }

    fn write_at(&mut self, at: Caret, writes: Writes) {
        let Some(input) = &self.input else {
            return;
        };

        if self.composing.at == Some((at, writes)) {
            return;
        }

        if self.composing.at.is_none_or(|(_, before)| before != writes) {
            input.enable();
            input.set_content_type(ContentHint::None, writes.purpose());
        }

        let (x, y, width, height) = at;

        self.composing.at = Some((at, writes));
        input.set_cursor_rectangle(x, y, width, height);
        input.commit();
    }

    fn compose(&mut self, text: String) {
        if text != self.composing.shown
            && let Some(on) = &self.composing.on
        {
            self.tell(on, Event::Composing { text: text.clone() });
            self.composing.shown = text;
        }
    }

    fn window_of(&self, surface: &WlSurface) -> Option<&Addressee> {
        self.windows
            .iter()
            .find(|window| window.surface == *surface)
    }

    fn tell(&self, surface: &WlSurface, event: Event) {
        if let Some(window) = self.window_of(surface)
            && window.mail.send(event).is_ok()
        {
            window.waker.wake();
        }
    }

    fn tell_where_it_hangs(&self, drop: &Drop) {
        let (x, y) = drop.at;

        match drop.hanging {
            Hanging::Tab | Hanging::Card => {
                self.tell(&drop.surface, Event::Dragged(Dragged::Over { x, y }));
            }

            Hanging::Other if drop.is_wanted => {
                self.tell(&drop.surface, Event::Offered { at: Some((x, y)) });
            }

            Hanging::Other => {}
        }
    }

    fn take_the_drop(&mut self) {
        let Some(Drop {
            surface,
            offer,
            at: (x, y),
            hanging,
            is_accepted,
            ..
        }) = self.drop.take()
        else {
            return;
        };

        let offered = self.arriving.remove(&offer.id().protocol_id());

        if hanging != Hanging::Other {
            if is_accepted {
                offer.finish();
            }

            offer.destroy();
            self.tell(
                &surface,
                Event::Dragged(if hanging == Hanging::Tab && is_accepted {
                    Dragged::Dropped
                } else {
                    Dragged::Left
                }),
            );
            return;
        }

        self.dropped_on = Some(surface.clone());
        self.tell(&surface, Event::Offered { at: None });

        let at = Source::Dropped {
            x: x as i32,
            y: y as i32,
        };
        let kind = offered
            .as_ref()
            .and_then(|offered| transfer::preferred_for_a_drop(&offered.kinds));
        let patience = offered
            .as_ref()
            .map(|offered| transfer::patience_for(&offered.kinds))
            .unwrap_or_default();
        let finished = {
            let offer = offer.clone();

            move |is_whole| {
                if is_whole {
                    offer.finish();
                }

                offer.destroy();
            }
        };

        if let Some(window) = self.window_of(&surface)
            && let Some(brings) = &window.brings
            && let Some(offered) = &offered
            && gift::kind_to_keep(&offered.kinds)
                .or(kind.filter(|kind| *kind == FILES))
                .is_some()
        {
            let pipes = gift::pieces_of(&offered.kinds)
                .into_iter()
                .filter_map(|(piece, kind)| {
                    let (from, into) = transfer::pipe()?;

                    offer.receive(kind.to_owned(), into.as_fd());
                    Some((piece, from))
                })
                .collect();

            gift::receive(
                pipes,
                Bringing {
                    at,
                    arrived: window.arrived.clone(),
                    brings: brings.clone(),
                    waker: window.waker.clone(),
                },
                patience,
                finished,
            );
            return;
        }

        if let Some(kind) = kind
            && let Some(window) = self.window_of(&surface)
            && let Some((from, into)) = transfer::pipe()
        {
            offer.receive(kind.to_owned(), into.as_fd());
            transfer::receive_within(
                Reading::of(from, kind == FILES),
                at,
                window.arrived.clone(),
                window.waker.clone(),
                patience,
                finished,
            );
        } else {
            offer.destroy();
        }
    }
}

impl Dispatch<WlDataOffer, ()> for Desk {
    fn event(
        desk: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event
            && let Some(offered) = desk.arriving.get_mut(&offer.id().protocol_id())
        {
            offered.kinds.push(mime_type);
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for Desk {
    event_created_child!(Desk, ZwpPrimarySelectionDeviceV1, [
        zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (ZwpPrimarySelectionOfferV1, ()),
    ]);

    fn event(
        desk: &mut Self,
        _: &ZwpPrimarySelectionDeviceV1,
        event: zwp_primary_selection_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_primary_selection_device_v1::Event::DataOffer { offer } => {
                desk.arriving
                    .insert(offer.id().protocol_id(), Offered { kinds: Vec::new() });
            }

            zwp_primary_selection_device_v1::Event::Selection { id } => {
                let offer = id.and_then(|offer| {
                    let offered = desk.arriving.remove(&offer.id().protocol_id())?;

                    Some((AnyOffer::Primary(offer), offered))
                });

                desk.offer(Clipboard::Primary, offer);
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionOfferV1, ()> for Desk {
    fn event(
        desk: &mut Self,
        offer: &ZwpPrimarySelectionOfferV1,
        event: zwp_primary_selection_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_primary_selection_offer_v1::Event::Offer { mime_type } = event
            && let Some(offered) = desk.arriving.get_mut(&offer.id().protocol_id())
        {
            offered.kinds.push(mime_type);
        }
    }
}

impl Dispatch<WlDataSource, Arc<Given>> for Desk {
    fn event(
        desk: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        given: &Arc<Given>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                if let Some(lazy) = given.lazy_files() {
                    std::thread::spawn(move || {
                        if let Some(said) = lazy.said_as(&mime_type) {
                            transfer::send(said, fd);
                        }
                    });
                } else if let Some(said) = given.said_as(&mime_type) {
                    transfer::send(said, fd);
                }
            }

            wl_data_source::Event::DndFinished => source.destroy(),

            wl_data_source::Event::Cancelled => {
                desk.forget(Clipboard::Clipboard, given);
                source.destroy();
            }

            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, Arc<Given>> for Desk {
    fn event(
        desk: &mut Self,
        source: &ZwpPrimarySelectionSourceV1,
        event: zwp_primary_selection_source_v1::Event,
        given: &Arc<Given>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_primary_selection_source_v1::Event::Send { mime_type, fd } => {
                if let Some(said) = given.said_as(&mime_type) {
                    transfer::send(said, fd);
                }
            }

            zwp_primary_selection_source_v1::Event::Cancelled => {
                desk.forget(Clipboard::Primary, given);
                source.destroy();
            }

            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_core::Secret;

    use super::{Desk, Hanging};
    use crate::{
        Clipboard,
        carrying::{kind_of_a_card, kind_of_a_tab},
        given::Given,
    };

    #[test]
    fn a_card_or_a_tab_that_is_carried_is_told_apart_from_all_else() {
        let kinds = |kind: String| vec!["text/plain".to_owned(), kind];

        assert_eq!(Hanging::of(&kinds(kind_of_a_card()), true), Hanging::Card);
        assert_eq!(Hanging::of(&kinds(kind_of_a_card()), false), Hanging::Other);
        assert_eq!(Hanging::of(&kinds(kind_of_a_tab()), false), Hanging::Tab);
        assert_eq!(
            Hanging::of(&["text/plain".to_owned()], true),
            Hanging::Other
        );
        assert_eq!(Hanging::Card.kind(), Some(kind_of_a_card()));
        assert_eq!(Hanging::Other.kind(), None);
    }

    #[test]
    fn a_secret_is_taken_back_only_while_the_clipboard_still_holds_it() {
        let holding = |given: Given| {
            let mut desk = Desk::default();

            desk.copied.insert(Clipboard::Clipboard, Arc::new(given));
            desk
        };
        let mut ours = holding(Given::of_a_secret(&Secret::of("hunter2")));
        let mut text = holding(Given::of_text("hello"));
        let mut taken_over = holding(Given::of_a_secret(&Secret::of("hunter2")));

        taken_over.offer(Clipboard::Clipboard, None);

        assert!(ours.forgets_the_secret());
        assert!(!ours.forgets_the_secret());
        assert!(!text.forgets_the_secret());
        assert!(text.copied.contains_key(&Clipboard::Clipboard));
        assert!(!taken_over.forgets_the_secret());
    }
}
