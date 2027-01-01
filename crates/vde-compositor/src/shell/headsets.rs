use std::{
    mem,
    os::fd::{AsFd, OwnedFd},
};

use parking_lot::Mutex;
use vde_core::DeviceNumber;
use vde_edid::Edid;
use vde_kms::{Headset, LeaseId, Lent};
use wayland_protocols::wp::drm_lease::v1::server::{
    wp_drm_lease_connector_v1::{self, WpDrmLeaseConnectorV1},
    wp_drm_lease_device_v1::{self, WpDrmLeaseDeviceV1},
    wp_drm_lease_request_v1::{self, WpDrmLeaseRequestV1},
    wp_drm_lease_v1::{self, WpDrmLeaseV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
};

use super::{Shell, offering::Audience};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadsetsOf<'a> {
    pub card: DeviceNumber,
    pub is_ours: bool,
    pub here: &'a [Headset],
}

#[derive(Clone, Copy, Debug)]
pub struct OfACard {
    audience: Audience,
    card: DeviceNumber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    card: DeviceNumber,
    headset: u32,
    number: u64,
}

#[derive(Debug)]
pub struct Wanted {
    card: DeviceNumber,
    offers: Mutex<Vec<Offer>>,
}

#[derive(Debug)]
pub struct Wish {
    raw: WpDrmLeaseV1,
    card: DeviceNumber,
    offers: Vec<Offer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sight {
    Waits,
    Looks,
    Blind,
}

#[derive(Debug)]
struct Looking {
    raw: WpDrmLeaseDeviceV1,
    card: DeviceNumber,
    sight: Sight,
}

#[derive(Debug)]
struct Lender {
    card: DeviceNumber,
    is_ours: bool,
    here: Vec<Headset>,
    offered: Vec<(Headset, Offer)>,
}

#[derive(Debug)]
struct Lease {
    raw: WpDrmLeaseV1,
    card: DeviceNumber,
    id: LeaseId,
    headsets: Vec<u32>,
    is_given_back: bool,
}

#[derive(Debug, Default)]
pub struct Headsets {
    lenders: Vec<Lender>,
    looking: Vec<Looking>,
    told: Vec<(WpDrmLeaseConnectorV1, Offer)>,
    wishes: Vec<Wish>,
    leases: Vec<Lease>,
    last_offer: u64,
}

impl Lender {
    fn as_told(&self) -> HeadsetsOf<'_> {
        HeadsetsOf {
            card: self.card,
            is_ours: self.is_ours,
            here: &self.here,
        }
    }
}

impl Lease {
    fn ends(&mut self) {
        if !mem::replace(&mut self.is_given_back, true) {
            self.raw.finished();
        }
    }
}

impl Wish {
    pub fn headsets(&self) -> Vec<u32> {
        self.offers.iter().map(|offer| offer.headset).collect()
    }

    fn is_still_offered(&self, headsets: &Headsets) -> bool {
        self.offers.iter().all(|offer| headsets.is_offered(offer))
    }

    pub fn refuse(self) {
        self.raw.finished();
    }
}

impl Headsets {
    fn know_already<'a>(&self, cards: impl Iterator<Item = HeadsetsOf<'a>> + Clone) -> bool {
        self.lenders.len() == cards.clone().count()
            && self
                .lenders
                .iter()
                .zip(cards)
                .all(|(lender, told)| lender.as_told() == told)
    }

    fn is_offered(&self, offer: &Offer) -> bool {
        self.lenders
            .iter()
            .flat_map(|lender| &lender.offered)
            .any(|(_, offered)| offered == offer)
    }

    fn withdraws(&mut self, gone: impl Fn(&Offer) -> bool) {
        for (raw, _) in self.told.extract_if(.., |(_, offer)| gone(offer)) {
            raw.withdrawn();
        }
    }

    fn is_done_with(&self, card: DeviceNumber) {
        for looking in &self.looking {
            if looking.card == card && looking.sight != Sight::Waits {
                looking.raw.done();
            }
        }
    }

    fn offers_what_is_free(&mut self, handle: &DisplayHandle, card: DeviceNumber) {
        let Some(lender) = self.lenders.iter_mut().find(|lender| lender.card == card) else {
            return;
        };
        let is_lent = |headset: &Headset| {
            self.leases
                .iter()
                .any(|lease| lease.card == card && lease.headsets.contains(&headset.number))
        };

        let free: Vec<&Headset> = lender
            .here
            .iter()
            .filter(|headset| lender.is_ours && !is_lent(headset))
            .collect();

        let gone: Vec<Offer> = lender
            .offered
            .extract_if(.., |(headset, _)| !free.contains(&&*headset))
            .map(|(_, offer)| offer)
            .collect();
        let new: Vec<(Headset, Offer)> = free
            .into_iter()
            .filter(|headset| lender.offered.iter().all(|(known, _)| known != *headset))
            .map(|headset| {
                self.last_offer += 1;

                let offer = Offer {
                    card,
                    headset: headset.number,
                    number: self.last_offer,
                };

                (headset.clone(), offer)
            })
            .collect();

        if gone.is_empty() && new.is_empty() {
            return;
        }

        lender.offered.extend(new.iter().cloned());
        self.withdraws(|offer| gone.contains(offer));

        for looking in &self.looking {
            if looking.card == card && looking.sight == Sight::Looks {
                self.told.extend(introduced(handle, &looking.raw, &new));
            }
        }

        self.is_done_with(card);
    }
}

impl Shell {
    pub fn knows_the_headsets<'a>(&mut self, cards: impl Iterator<Item = HeadsetsOf<'a>> + Clone) {
        const LEASES: u32 = 1;

        if self.headsets.know_already(cards.clone()) {
            return;
        }

        let gone: Vec<DeviceNumber> = self
            .headsets
            .lenders
            .iter()
            .map(|lender| lender.card)
            .filter(|known| cards.clone().all(|told| told.card != *known))
            .collect();

        for card in gone {
            self.lends_nothing_of(card);
        }

        for HeadsetsOf {
            card,
            is_ours,
            here,
        } in cards
        {
            let lenders = &mut self.headsets.lenders;

            match lenders.iter_mut().find(|lender| lender.card == card) {
                Some(lender) => {
                    lender.is_ours = is_ours;
                    here.clone_into(&mut lender.here);
                }

                None => {
                    lenders.push(Lender {
                        card,
                        is_ours,
                        here: here.to_vec(),
                        offered: Vec::new(),
                    });
                    self.offering.offer_of_a_card::<WpDrmLeaseDeviceV1, _>(
                        &self.handle,
                        LEASES,
                        card,
                        move |audience| OfACard { audience, card },
                    );
                }
            }

            let is_here = |number: &u32| here.iter().any(|headset| headset.number == *number);

            for lease in &mut self.headsets.leases {
                if lease.card == card && !lease.headsets.iter().all(is_here) {
                    lease.ends();
                }
            }

            self.headsets.offers_what_is_free(&self.handle, card);
        }
    }

    fn lends_nothing_of(&mut self, card: DeviceNumber) {
        let headsets = &mut self.headsets;

        headsets.lenders.retain(|lender| lender.card != card);

        for mut lease in headsets.leases.extract_if(.., |lease| lease.card == card) {
            lease.ends();
        }

        for looking in &mut headsets.looking {
            if looking.card == card {
                looking.sight = Sight::Blind;
            }
        }

        for wish in headsets.wishes.extract_if(.., |wish| wish.card == card) {
            wish.refuse();
        }

        headsets.withdraws(|offer| offer.card == card);
        headsets.is_done_with(card);
        self.offering
            .offers_no_more_of(&self.handle, self.now, card);
    }

    pub fn who_wants_to_look_through(&self, card: DeviceNumber) -> Option<WpDrmLeaseDeviceV1> {
        self.headsets
            .looking
            .iter()
            .find(|looking| looking.card == card && looking.sight == Sight::Waits)
            .map(|looking| looking.raw.clone())
    }

    pub fn lets_look_through(&mut self, device: &WpDrmLeaseDeviceV1, file: Option<&OwnedFd>) {
        let Self {
            headsets, handle, ..
        } = self;

        let Some(looking) = headsets
            .looking
            .iter_mut()
            .find(|looking| looking.raw == *device)
        else {
            return;
        };

        looking.sight = Sight::Blind;

        if let Some(file) = file {
            let offered = headsets
                .lenders
                .iter()
                .find(|lender| lender.card == looking.card)
                .map(|lender| lender.offered.as_slice())
                .unwrap_or_default();

            looking.sight = Sight::Looks;
            looking.raw.drm_fd(file.as_fd());
            headsets
                .told
                .extend(introduced(handle, &looking.raw, offered));
        }

        looking.raw.done();
    }

    pub fn next_wish_for_a_headset(&mut self, card: DeviceNumber) -> Option<Wish> {
        loop {
            let headsets = &mut self.headsets;
            let wish = headsets
                .wishes
                .extract_if(.., |wish| wish.card == card)
                .next()?;

            if !wish.raw.is_alive() {
                continue;
            }

            if wish.is_still_offered(headsets) {
                return Some(wish);
            }

            wish.refuse();
        }
    }

    pub fn lends_headsets(&mut self, wish: Wish, lent: &Lent) {
        let headsets = wish.headsets();
        let Wish { raw, card, .. } = wish;

        raw.lease_fd(lent.file.as_fd());

        self.headsets.leases.push(Lease {
            is_given_back: !raw.is_alive(),
            raw,
            card,
            id: lent.id,
            headsets,
        });
        self.headsets.offers_what_is_free(&self.handle, card);
    }

    pub fn leases_to_take_back(&self, card: DeviceNumber) -> Vec<LeaseId> {
        self.headsets
            .leases
            .iter()
            .filter(|lease| lease.card == card && lease.is_given_back)
            .map(|lease| lease.id)
            .collect()
    }

    pub fn only_these_leases_go_on(&mut self, card: DeviceNumber, going_on: &[LeaseId]) {
        for lease in &mut self.headsets.leases {
            if lease.card == card && !going_on.contains(&lease.id) {
                lease.ends();
            }
        }
    }

    pub fn lease_was_taken_back(&mut self, card: DeviceNumber, id: LeaseId) {
        self.headsets
            .leases
            .retain(|lease| lease.card != card || lease.id != id);
        self.headsets.offers_what_is_free(&self.handle, card);
    }

    pub(super) fn take_back_the_headsets(&mut self) {
        let wishes = mem::take(&mut self.headsets.wishes);
        let mut leases = mem::take(&mut self.headsets.leases);
        let (kept, refused): (Vec<Wish>, Vec<Wish>) = wishes
            .into_iter()
            .partition(|wish| self.still_lets::<WpDrmLeaseDeviceV1>(&wish.raw));

        for lease in &mut leases {
            if !lease.is_given_back && !self.still_lets::<WpDrmLeaseDeviceV1>(&lease.raw) {
                lease.ends();
            }
        }

        self.headsets.wishes = kept;
        self.headsets.leases = leases;

        for wish in refused {
            wish.refuse();
        }
    }
}

fn introduced(
    handle: &DisplayHandle,
    device: &WpDrmLeaseDeviceV1,
    offered: &[(Headset, Offer)],
) -> Vec<(WpDrmLeaseConnectorV1, Offer)> {
    let Some(client) = device.client() else {
        return Vec::new();
    };

    offered
        .iter()
        .filter_map(|(headset, offer)| {
            let raw: WpDrmLeaseConnectorV1 = client
                .create_resource::<_, Offer, Shell>(handle, device.version(), *offer)
                .ok()?;

            device.connector(&raw);
            raw.name(headset.connector.name.clone());
            raw.description(described(headset));
            raw.connector_id(headset.number);
            raw.done();
            Some((raw, *offer))
        })
        .collect()
}

fn described(headset: &Headset) -> String {
    let connector = &headset.connector;
    let model = connector
        .edid
        .as_deref()
        .and_then(|edid| Edid::parsed(edid).ok())
        .and_then(|edid| edid.name);

    match model {
        Some(model) => format!("{model} ({})", connector.name),
        None => connector.name.clone(),
    }
}

impl GlobalDispatch<WpDrmLeaseDeviceV1, OfACard> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpDrmLeaseDeviceV1>,
        of: &OfACard,
        data: &mut DataInit<'_, Self>,
    ) {
        let raw = data.init(new, of.card);
        let headsets = &mut shell.headsets;
        let is_gone = headsets.lenders.iter().all(|lender| lender.card != of.card);

        if is_gone {
            raw.done();
        }

        headsets.looking.push(Looking {
            raw,
            card: of.card,
            sight: if is_gone { Sight::Blind } else { Sight::Waits },
        });
    }

    fn can_view(client: Client, of: &OfACard) -> bool {
        of.audience.holds(&client)
    }
}

impl Dispatch<WpDrmLeaseDeviceV1, DeviceNumber> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &WpDrmLeaseDeviceV1,
        request: wp_drm_lease_device_v1::Request,
        card: &DeviceNumber,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wp_drm_lease_device_v1::Request::CreateLeaseRequest { id } => {
                data.init(
                    id,
                    Wanted {
                        card: *card,
                        offers: Mutex::default(),
                    },
                );
            }

            wp_drm_lease_device_v1::Request::Release => {
                shell.headsets.looking.retain(|looking| looking.raw != *raw);
                raw.released();
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpDrmLeaseDeviceV1, _: &DeviceNumber) {
        shell.headsets.looking.retain(|looking| looking.raw != *raw);
    }
}

impl Dispatch<WpDrmLeaseConnectorV1, Offer> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpDrmLeaseConnectorV1,
        _: wp_drm_lease_connector_v1::Request,
        _: &Offer,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpDrmLeaseConnectorV1, _: &Offer) {
        shell.headsets.told.retain(|(told, _)| told != raw);
    }
}

impl Dispatch<WpDrmLeaseRequestV1, Wanted> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &WpDrmLeaseRequestV1,
        request: wp_drm_lease_request_v1::Request,
        wanted: &Wanted,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        use wp_drm_lease_request_v1::{Error, Request};

        match request {
            Request::RequestConnector { connector } => {
                let Some(offer) = connector.data::<Offer>() else {
                    return;
                };
                let mut offers = wanted.offers.lock();

                if offer.card != wanted.card {
                    raw.post_error(
                        Error::WrongDevice,
                        "the headset is at another graphics card",
                    );
                } else if offers.contains(offer) {
                    raw.post_error(Error::DuplicateConnector, "the headset was named already");
                } else {
                    offers.push(*offer);
                }
            }

            Request::Submit { id } => {
                let lease = data.init(id, ());
                let card = wanted.card;
                let offers = mem::take(&mut *wanted.offers.lock());

                if offers.is_empty() {
                    raw.post_error(Error::EmptyLease, "no headset was named");
                    return;
                }

                shell.gives_or_asks::<WpDrmLeaseDeviceV1>(client, move |shell, may| {
                    let wish = Wish {
                        raw: lease,
                        card,
                        offers,
                    };

                    let headsets = &mut shell.headsets;

                    if may && wish.is_still_offered(headsets) {
                        headsets.wishes.push(wish);
                    } else {
                        wish.refuse();
                    }
                });
            }

            _ => {}
        }
    }
}

impl Dispatch<WpDrmLeaseV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpDrmLeaseV1,
        _: wp_drm_lease_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &WpDrmLeaseV1, (): &()) {
        for lease in &mut shell.headsets.leases {
            lease.is_given_back |= lease.raw == *raw;
        }
    }
}
