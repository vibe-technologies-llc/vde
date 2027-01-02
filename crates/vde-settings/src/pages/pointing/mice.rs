use std::{rc::Rc, thread};

use vde_config::{MOST_MOUSE_STEPS, MouseSettings, Settings};
use vde_toolkit::{
    Area, Choice, Desk, DropDown, Element, Ground, Offer, Offers, Post, Stroke, Tone, Wide,
    in_a_card,
    widgets::{Icon, Number},
};
use vde_work::{
    DpiChoices, DpiState, DpiStorage, ListedMouse, Mouse, MouseAddress, MouseDone, MouseErrand,
    MouseTrouble, ProfileControl, UnsupportedMouse,
};

use super::{
    door::{Door, Watching},
    feel::{self, Feel},
    said,
};
use crate::{
    Message,
    sheet::{Change, Sheet},
    words,
};

const CARD_PAD_X: f32 = 12.0;
const CARD_PAD_Y: f32 = 12.0;
const SECTION_GAP: f32 = 10.0;
const SLIDER_WIDE: f32 = 280.0;
const RATE_WIDE: f32 = 116.0;
const COMMON_STEPS: [u16; 11] = [
    400, 800, 1200, 1600, 2400, 3200, 4800, 6400, 8000, 12000, 16000,
];

#[derive(Clone, Debug)]
pub enum Asked {
    Listed {
        turn: u64,
        result: Result<Vec<ListedMouse>, MouseTrouble>,
    },
    Plugged,
    SelectStep(MouseAddress, usize),
    SlideDpi(MouseAddress, f64),
    AddStep(MouseAddress),
    RemoveStep(MouseAddress),
    SetReportRate(MouseAddress, u16),
    SetProfileControl(MouseAddress, ProfileControl),
    Retry(MouseAddress),
    Feel(MouseAddress, Stroke),
    Done(Box<Done>),
}

#[derive(Clone, Debug)]
pub struct Done {
    pub turn: u64,
    pub address: MouseAddress,
    pub errand: MouseErrand,
    pub result: Result<MouseDone, MouseTrouble>,
}

#[derive(Clone, Copy, Debug)]
struct InFlight {
    turn: u64,
}

#[derive(Clone, Debug)]
struct TroubleSeen {
    trouble: MouseTrouble,
    errand: MouseErrand,
}

#[derive(Clone, Debug)]
struct ShownMouse {
    mouse: Mouse,
    steps: Vec<u16>,
    active: usize,
    previous_dpi: Option<u16>,
    draft_dpi: Option<u16>,
    in_flight: Option<InFlight>,
    queued_dpi: Option<u16>,
    is_unkept: bool,
    trouble: Option<TroubleSeen>,
    had_onboard_memory: bool,
    feel_pointer: Option<(f32, f32)>,
}

#[derive(Clone, Debug)]
enum ShownEntry {
    Supported(Box<ShownMouse>),
    Unsupported(UnsupportedMouse),
}

#[derive(Default)]
pub struct Mice {
    door: Option<Door>,
    is_in_sight: bool,
    watching: Option<Watching>,
    turns: u64,
    list_turn: u64,
    is_listing: bool,
    entries: Vec<ShownEntry>,
    list_trouble: Option<MouseTrouble>,
}

fn message(asked: Asked) -> Message {
    Message::Mice(asked)
}

impl Mice {
    pub fn of_this_computer() -> Self {
        Self::through(Door::of_this_computer())
    }

    pub fn through(door: Door) -> Self {
        Self {
            door: Some(door),
            ..Self::default()
        }
    }

    pub fn turn_to(&mut self, is_in_sight: bool, post: &Post<Message>) {
        let was_in_sight = self.is_in_sight;

        self.is_in_sight = is_in_sight;

        if !is_in_sight {
            return;
        }

        self.listen(post);

        if !was_in_sight {
            self.request_list(post);
        }
    }

    pub fn take(
        &mut self,
        asked: Asked,
        settings: &Settings,
        desk: &mut Desk<Message>,
    ) -> Option<Change> {
        let post = desk.post();

        match asked {
            Asked::Listed { turn, result } => {
                if turn < self.list_turn {
                    return None;
                }

                self.is_listing = false;

                match result {
                    Ok(listed) => {
                        self.list_trouble = None;
                        self.apply_listed(listed, settings);
                    }

                    Err(trouble) => {
                        self.list_trouble = Some(trouble);
                    }
                }

                None
            }

            Asked::Plugged => {
                if self.is_in_sight {
                    self.request_list(&post);
                }

                None
            }

            Asked::SelectStep(address, index) => {
                self.select_step(&address, index, &post);
                None
            }

            Asked::SlideDpi(address, raw) => {
                self.slide_dpi(&address, raw, &post);
                None
            }

            Asked::AddStep(address) => {
                self.add_step(&address, &post);
                None
            }

            Asked::RemoveStep(address) => {
                self.remove_step(&address, &post);
                None
            }

            Asked::SetReportRate(address, hz) => {
                self.set_report_rate(&address, hz, &post);
                None
            }

            Asked::SetProfileControl(address, control) => {
                self.set_profile_control(&address, control, &post);
                None
            }

            Asked::Retry(address) => {
                self.retry(&address, &post);
                None
            }

            Asked::Feel(address, stroke) => {
                if let Some(entry) = self.mouse_mut(&address) {
                    entry.feel_pointer = match stroke {
                        Stroke::Over { across, down }
                        | Stroke::Begins { across, down }
                        | Stroke::Goes { across, down } => Some((across, down)),
                        Stroke::Ends => None,
                    };
                }

                None
            }

            Asked::Done(done) => self.hears_done(*done, &post),
        }
    }

    #[cfg(test)]
    pub fn has_loaded(&self) -> bool {
        !self.is_listing && self.list_turn > 0
    }

    #[cfg(test)]
    pub fn is_busy(&self) -> bool {
        self.is_listing
            || self.entries.iter().any(
                |entry| matches!(entry, ShownEntry::Supported(mouse) if mouse.in_flight.is_some()),
            )
    }

    fn listen(&mut self, post: &Post<Message>) {
        if let Some(door) = &self.door
            && self.watching.is_none()
        {
            let watch_post = post.clone();

            self.watching = door.watch(move || watch_post.send(message(Asked::Plugged)));
        }
    }

    fn request_list(&mut self, post: &Post<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };

        let turn = door.next_number();

        self.list_turn = turn;
        self.is_listing = true;

        let post = post.clone();

        thread::spawn(move || {
            let result = match door.ask(&MouseErrand::List) {
                Ok(MouseDone::Listed(listed)) => Ok(listed),
                Ok(_) => Err(MouseTrouble::BadAnswer),
                Err(trouble) => Err(trouble),
            };

            post.send(message(Asked::Listed { turn, result }));
        });
    }

    fn apply_listed(&mut self, listed: Vec<ListedMouse>, settings: &Settings) {
        let mut previous = std::mem::take(&mut self.entries);
        let mut next = Vec::with_capacity(listed.len());

        for item in listed {
            match item {
                ListedMouse::Supported(mouse) => {
                    let prior = previous.iter_mut().find_map(|entry| match entry {
                        ShownEntry::Supported(shown) if shown.mouse.address == mouse.address => {
                            Some(shown)
                        }

                        _ => None,
                    });
                    let saved = mouse.stable_id().and_then(|id| settings.mice.get(&id));
                    let (steps, active) = mouse
                        .dpi
                        .as_ref()
                        .map_or((Vec::new(), 0), |dpi| initial_steps(dpi, saved));
                    let had_onboard = matches!(mouse.storage, DpiStorage::OnboardMemory { .. })
                        || prior.as_ref().is_some_and(|p| p.had_onboard_memory);

                    let previous_dpi = prior
                        .as_ref()
                        .and_then(|p| p.previous_dpi)
                        .or_else(|| default_comparison_dpi(&steps, active, mouse.dpi.as_ref()));

                    let in_flight = prior.as_ref().and_then(|p| p.in_flight);
                    let queued_dpi = prior.as_ref().and_then(|p| p.queued_dpi);
                    let is_unkept = prior.as_ref().is_some_and(|p| p.is_unkept);
                    let feel_pointer = prior.as_ref().and_then(|p| p.feel_pointer);

                    next.push(ShownEntry::Supported(Box::new(ShownMouse {
                        mouse,
                        steps,
                        active,
                        previous_dpi,
                        draft_dpi: None,
                        in_flight,
                        queued_dpi,
                        is_unkept,
                        trouble: None,
                        had_onboard_memory: had_onboard,
                        feel_pointer,
                    })));
                }

                ListedMouse::Unsupported(mouse) => {
                    next.push(ShownEntry::Unsupported(mouse));
                }
            }
        }

        self.entries = next;
    }

    fn mouse_mut(&mut self, address: &MouseAddress) -> Option<&mut ShownMouse> {
        self.entries.iter_mut().find_map(|entry| match entry {
            ShownEntry::Supported(mouse) if mouse.mouse.address == *address => Some(mouse.as_mut()),
            _ => None,
        })
    }

    fn select_step(&mut self, address: &MouseAddress, index: usize, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.mouse.storage != DpiStorage::Host
                || entry.in_flight.is_some()
                || index >= entry.steps.len()
                || index == entry.active
            {
                return;
            }

            if let Some(current) = entry.mouse.dpi.as_ref().map(|dpi| dpi.current) {
                entry.previous_dpi = Some(current);
            }

            let (steps, active) = in_order(&entry.steps, index);

            entry.queued_dpi = None;
            entry.draft_dpi = Some(steps[active]);

            MouseErrand::SetSteps {
                target: address.clone(),
                steps,
                active,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn slide_dpi(&mut self, address: &MouseAddress, raw: f64, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.mouse.storage != DpiStorage::Host {
                return;
            }

            let Some(dpi_state) = &entry.mouse.dpi else {
                return;
            };
            let Some(snapped) = snap_dpi(&dpi_state.supported, raw) else {
                return;
            };

            entry.draft_dpi = Some(snapped);

            if entry.in_flight.is_some() {
                entry.queued_dpi = Some(snapped);
                return;
            }

            if snapped == dpi_state.current {
                entry.draft_dpi = None;
                return;
            }

            MouseErrand::SetDpi {
                target: address.clone(),
                dpi: snapped,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn add_step(&mut self, address: &MouseAddress, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.mouse.storage != DpiStorage::Host || entry.in_flight.is_some() {
                return;
            }

            let Some(dpi_state) = &entry.mouse.dpi else {
                return;
            };
            let (steps, active) = in_order(&entry.steps, entry.active);

            let Some((next_steps, new_active)) =
                next_new_step(&dpi_state.supported, &steps, active)
            else {
                return;
            };

            entry.previous_dpi = Some(dpi_state.current);
            entry.queued_dpi = None;
            entry.draft_dpi = Some(next_steps[new_active]);

            MouseErrand::SetSteps {
                target: address.clone(),
                steps: next_steps,
                active: new_active,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn remove_step(&mut self, address: &MouseAddress, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.mouse.storage != DpiStorage::Host || entry.in_flight.is_some() {
                return;
            }

            let (steps, active) = in_order(&entry.steps, entry.active);

            let Some((next_steps, new_active)) = remove_active_step(&steps, active) else {
                return;
            };

            if let Some(current) = entry.mouse.dpi.as_ref().map(|dpi| dpi.current) {
                entry.previous_dpi = Some(current);
            }

            entry.queued_dpi = None;
            entry.draft_dpi = Some(next_steps[new_active]);

            MouseErrand::SetSteps {
                target: address.clone(),
                steps: next_steps,
                active: new_active,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn set_report_rate(&mut self, address: &MouseAddress, hz: u16, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.mouse.storage != DpiStorage::Host || entry.in_flight.is_some() {
                return;
            }

            let Some(rate) = &entry.mouse.report_rate else {
                return;
            };

            if rate.current_hz == hz || !rate.supported_hz.contains(&hz) {
                return;
            }

            MouseErrand::SetReportRate {
                target: address.clone(),
                hz,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn set_profile_control(
        &mut self,
        address: &MouseAddress,
        control: ProfileControl,
        post: &Post<Message>,
    ) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.in_flight.is_some() {
                return;
            }

            entry.queued_dpi = None;
            entry.trouble = None;

            MouseErrand::SetProfileControl {
                target: address.clone(),
                control,
            }
        };

        self.send_errand(address, errand, post);
    }

    fn retry(&mut self, address: &MouseAddress, post: &Post<Message>) {
        let errand = {
            let Some(entry) = self.mouse_mut(address) else {
                return;
            };

            if entry.in_flight.is_some() {
                return;
            }

            entry
                .trouble
                .take()
                .map(|seen| seen.errand)
                .unwrap_or_else(|| MouseErrand::Read {
                    target: address.clone(),
                })
        };

        self.send_errand(address, errand, post);
    }

    fn send_errand(&mut self, address: &MouseAddress, errand: MouseErrand, post: &Post<Message>) {
        let Some(door) = self.door.clone() else {
            return;
        };

        self.turns += 1;

        let turn = self.turns;

        if let Some(entry) = self.mouse_mut(address) {
            entry.in_flight = Some(InFlight { turn });
        }

        let address = address.clone();
        let post = post.clone();

        thread::spawn(move || {
            let result = door.ask(&errand);

            post.send(message(Asked::Done(Box::new(Done {
                turn,
                address,
                errand,
                result,
            }))));
        });
    }

    fn hears_done(&mut self, done: Done, post: &Post<Message>) -> Option<Change> {
        let Done {
            turn,
            address,
            errand,
            result,
        } = done;

        let mut follow_up: Option<MouseErrand> = None;
        let mut change: Option<Change> = None;

        if let Some(entry) = self.mouse_mut(&address) {
            if entry
                .in_flight
                .as_ref()
                .is_some_and(|flight| flight.turn == turn)
            {
                entry.in_flight = None;
            }

            match result {
                Ok(MouseDone::DpiSet(applied)) => {
                    entry.trouble = None;

                    if let Some(dpi) = &mut entry.mouse.dpi {
                        if dpi.current != applied.current {
                            entry.previous_dpi = Some(dpi.current);
                        }

                        dpi.current = applied.current;
                    }

                    if let Some(step) = entry.steps.get_mut(entry.active) {
                        *step = applied.current;
                    }

                    if entry.queued_dpi.is_none() {
                        entry.draft_dpi = None;
                    }

                    entry.is_unkept = true;
                }

                Ok(MouseDone::StepsSet(applied)) => {
                    entry.trouble = None;
                    entry.draft_dpi = None;

                    if let Some(dpi) = &mut entry.mouse.dpi {
                        if dpi.current != applied.current {
                            entry.previous_dpi = Some(dpi.current);
                        }

                        dpi.current = applied.current;
                    }

                    entry.steps = applied.steps;
                    entry.active = applied.active;
                    entry.is_unkept = true;
                }

                Ok(MouseDone::ReportRateSet(applied)) => {
                    entry.trouble = None;

                    if let Some(rate) = &mut entry.mouse.report_rate {
                        rate.current_hz = applied.current_hz;
                    }

                    change = keep_rate_change(&entry.mouse, applied.current_hz);
                }

                Ok(MouseDone::ProfileControlSet(storage)) => {
                    entry.trouble = None;
                    entry.draft_dpi = None;
                    entry.mouse.storage = storage;

                    if matches!(storage, DpiStorage::OnboardMemory { .. }) {
                        entry.had_onboard_memory = true;
                        entry.queued_dpi = None;
                    } else {
                        follow_up = Some(MouseErrand::Read {
                            target: address.clone(),
                        });
                    }
                }

                Ok(MouseDone::Read(mouse)) => {
                    entry.trouble = None;
                    entry.draft_dpi = None;
                    entry.mouse = mouse;

                    if let Some(dpi) = &entry.mouse.dpi {
                        sync_steps_after_dpi(&mut entry.steps, &mut entry.active, dpi.current);
                    }
                }

                Ok(MouseDone::Listed(_)) => {}

                Err(trouble) => {
                    entry.draft_dpi = None;
                    entry.trouble = Some(TroubleSeen {
                        trouble,
                        errand: errand.clone(),
                    });

                    match trouble {
                        MouseTrouble::NotConfirmed { read_back, .. } => match errand {
                            MouseErrand::SetReportRate { .. } => {
                                if let Some(rate) = &mut entry.mouse.report_rate {
                                    rate.current_hz = read_back;
                                }
                            }

                            MouseErrand::SetDpi { .. } | MouseErrand::SetSteps { .. } => {
                                if let Some(dpi) = &mut entry.mouse.dpi {
                                    dpi.current = read_back;
                                }

                                sync_steps_after_dpi(
                                    &mut entry.steps,
                                    &mut entry.active,
                                    read_back,
                                );
                            }

                            _ => {}
                        },

                        MouseTrouble::HeldByMouse => {
                            entry.had_onboard_memory = true;
                            entry.queued_dpi = None;

                            if entry.mouse.storage == DpiStorage::Host {
                                entry.mouse.storage = DpiStorage::OnboardMemory {
                                    active_profile: 0,
                                    profile_count: 1,
                                };
                            }
                        }

                        MouseTrouble::Gone
                        | MouseTrouble::NotFound
                        | MouseTrouble::NotAllowed
                        | MouseTrouble::Dismissed
                        | MouseTrouble::NoHelper => {
                            entry.queued_dpi = None;
                        }

                        _ => {}
                    }
                }
            }

            if follow_up.is_none()
                && entry.in_flight.is_none()
                && let Some(next_dpi) = entry.queued_dpi.take()
            {
                let differs = entry
                    .mouse
                    .dpi
                    .as_ref()
                    .is_some_and(|dpi| dpi.current != next_dpi);

                if differs && entry.mouse.storage == DpiStorage::Host {
                    entry.draft_dpi = Some(next_dpi);
                    follow_up = Some(MouseErrand::SetDpi {
                        target: address.clone(),
                        dpi: next_dpi,
                    });
                } else {
                    entry.draft_dpi = None;
                }
            }

            if follow_up.is_none()
                && change.is_none()
                && std::mem::take(&mut entry.is_unkept)
                && let Some(dpi) = &entry.mouse.dpi
            {
                let (steps, active) = in_order(&entry.steps, entry.active);

                change = keep_dpi_change(&entry.mouse, &steps, active, dpi.current);
            }
        }

        if let Some(next_errand) = follow_up {
            self.send_errand(&address, next_errand, post);
        }

        change
    }
}

pub fn fill(sheet: &mut Sheet, mice: &Mice, is_narrow: bool, is_large: bool) {
    if let Some(trouble) = mice.list_trouble
        && mice.entries.is_empty()
    {
        let text = said::trouble_text(trouble, &MouseErrand::List);
        let strip = notice_strip(
            "mice list trouble",
            Icon::Warning,
            Tone::Warning,
            text,
            None,
        );

        sheet.free("", strip);
        return;
    }

    for entry in &mice.entries {
        match entry {
            ShownEntry::Supported(shown) => fill_supported(sheet, shown, is_narrow, is_large),
            ShownEntry::Unsupported(mouse) => fill_unsupported(sheet, mouse),
        }
    }
}

fn fill_supported(sheet: &mut Sheet, shown: &ShownMouse, is_narrow: bool, is_large: bool) {
    let mouse = &shown.mouse;
    let name = said::clean_shown(&mouse.name);
    let badge = heading_badge(mouse);
    let mut parts = Vec::new();

    if matches!(mouse.storage, DpiStorage::OnboardMemory { .. }) {
        let is_switching = shown.in_flight.is_some();
        let button = in_a_card::button(
            format!("use vde {}", mouse.address.node),
            if is_switching {
                words::pointing_dpi_switching()
            } else {
                words::pointing_dpi_use_vde()
            },
            (Tone::Accent, None),
            (!is_switching).then(|| {
                message(Asked::SetProfileControl(
                    mouse.address.clone(),
                    ProfileControl::Host,
                ))
            }),
        );

        parts.push(notice_strip(
            format!("onboard {}", mouse.address.node),
            Icon::Info,
            Tone::Warning,
            words::pointing_dpi_onboard().to_owned(),
            Some(button),
        ));
    }

    if let Some(seen) = &shown.trouble
        && seen.trouble != MouseTrouble::HeldByMouse
    {
        let retry = (said::can_retry(seen.trouble) && shown.in_flight.is_none()).then(|| {
            in_a_card::button(
                format!("retry {}", mouse.address.node),
                words::pointing_dpi_try_again(),
                (Tone::Plain, None),
                Some(message(Asked::Retry(mouse.address.clone()))),
            )
        });

        parts.push(notice_strip(
            format!("trouble {}", mouse.address.node),
            Icon::Warning,
            Tone::Warning,
            said::trouble_text(seen.trouble, &seen.errand),
            retry,
        ));
    }

    let controls_enabled = mouse.storage == DpiStorage::Host;

    if let Some(dpi) = &mouse.dpi {
        let shown_dpi = shown.draft_dpi.unwrap_or(dpi.current);
        let steps_row = steps_strip(shown, dpi, controls_enabled, is_narrow);
        let tune_row = tuning_row(
            shown,
            dpi,
            shown_dpi,
            controls_enabled,
            is_narrow || is_large,
        );
        let feel_pad = feel::view(
            &name,
            Feel {
                current_dpi: shown_dpi,
                previous_dpi: shown.previous_dpi,
                pointer: shown.feel_pointer,
            },
            is_large,
            {
                let address = mouse.address.clone();

                move |stroke| message(Asked::Feel(address.clone(), stroke))
            },
        );

        let dpi_block = Element::stacked(vec![
            steps_row,
            Element::gap(SECTION_GAP),
            tune_row,
            Element::gap(SECTION_GAP),
            feel_pad,
        ]);

        parts.push(if controls_enabled {
            dpi_block
        } else {
            Element::Off(Box::new(dpi_block))
        });
    } else if let Some(rate) = &mouse.report_rate {
        let rate_control = report_rate_control(mouse, rate, controls_enabled);

        parts.push(if controls_enabled {
            rate_control
        } else {
            Element::Off(Box::new(rate_control))
        });
    }

    if shown.had_onboard_memory && mouse.storage == DpiStorage::Host {
        let is_switching = shown.in_flight.is_some();
        let back_button = in_a_card::button(
            format!("use mouse memory {}", mouse.address.node),
            if is_switching {
                words::pointing_dpi_switching()
            } else {
                words::pointing_dpi_use_mouse()
            },
            (Tone::Plain, None),
            (!is_switching).then(|| {
                message(Asked::SetProfileControl(
                    mouse.address.clone(),
                    ProfileControl::Onboard,
                ))
            }),
        );

        parts.push(Element::apart(8, vec![Element::Spread, back_button]));
    }

    let mut spaced = Vec::new();

    for (index, part) in parts.into_iter().enumerate() {
        if index > 0 {
            spaced.push(Element::gap(SECTION_GAP));
        }

        spaced.push(part);
    }

    let body = Element::around(CARD_PAD_X, CARD_PAD_Y, Element::stacked(spaced));
    let card = in_a_card::card(
        format!("mouse {} {:?}", mouse.address.node, mouse.address.slot),
        vec![body],
    );

    sheet.headed(name, Some(badge), card);
}

fn fill_unsupported(sheet: &mut Sheet, mouse: &UnsupportedMouse) {
    let name = said::clean_shown(&mouse.name);
    let badge = in_a_card::small(said::transport_name(mouse.transport), Tone::Faint);
    let content = Element::around(
        CARD_PAD_X,
        10.0,
        Element::apart(
            10,
            vec![
                in_a_card::sign(Icon::Info, Tone::Faint),
                Element::prose(words::pointing_dpi_unsupported(), Tone::Faint),
            ],
        ),
    );

    let card = in_a_card::card(
        format!(
            "unsupported {} {:04x}:{:04x}",
            name, mouse.vendor, mouse.product
        ),
        vec![content],
    );

    sheet.headed(name, Some(badge), card);
}

fn heading_badge(mouse: &Mouse) -> Element<Message> {
    let transport = said::transport_name(mouse.transport);

    let Some(battery) = mouse.battery else {
        return in_a_card::small(transport, Tone::Faint);
    };
    let tone = said::battery_tone(battery);

    let icon = in_a_card::small_sign(said::battery_icon(battery), tone);
    let label = match said::battery_text(battery) {
        Some(text) => format!("{text} · {transport}"),
        None => transport.to_owned(),
    };

    Element::apart(6, vec![icon, in_a_card::small(label, tone)])
}

fn notice_strip(
    key: impl Into<String>,
    icon: Icon,
    tone: Tone,
    text: String,
    action: Option<Element<Message>>,
) -> Element<Message> {
    let mut parts = vec![in_a_card::sign(icon, tone), Element::prose(text, tone)];

    if let Some(button) = action {
        parts.push(button);
    }

    Area {
        ground: Ground::Warning,
        around: (12.0, 9.0),
        ..Area::of(key, Element::apart(10, parts))
    }
    .into()
}

fn steps_strip(
    shown: &ShownMouse,
    dpi: &DpiState,
    enabled: bool,
    is_narrow: bool,
) -> Element<Message> {
    let address = &shown.mouse.address;
    let can_remove = enabled && shown.in_flight.is_none() && shown.steps.len() > 1;
    let can_add = enabled
        && shown.in_flight.is_none()
        && shown.steps.len() < MOST_MOUSE_STEPS
        && next_new_step(&dpi.supported, &shown.steps, shown.active).is_some();

    let remove = Element::icon(
        Icon::Minus,
        can_remove.then(|| message(Asked::RemoveStep(address.clone()))),
    )
    .told(words::pointing_dpi_remove_step());
    let add = Element::icon(
        Icon::Plus,
        can_add.then(|| message(Asked::AddStep(address.clone()))),
    )
    .told(words::pointing_dpi_add_step());

    let make_choices = |range: std::ops::Range<usize>| -> Vec<Choice<Message>> {
        range
            .map(|index| Choice {
                text: said::dpi_number(shown.steps[index]),
                tone: Tone::Plain,
                means: message(Asked::SelectStep(address.clone(), index)),
            })
            .collect()
    };

    let tiles = if is_narrow && shown.steps.len() > 4 {
        let mid = shown.steps.len().div_ceil(2);
        let first = Element::Tiles(
            make_choices(0..mid),
            (shown.active < mid).then_some(shown.active),
        )
        .called(words::pointing_dpi_active_step());
        let second = Element::Tiles(
            make_choices(mid..shown.steps.len()),
            shown.active.checked_sub(mid),
        )
        .called(words::pointing_dpi_active_step());

        Element::stacked(vec![first, Element::gap(6.0), second])
    } else {
        Element::Tiles(make_choices(0..shown.steps.len()), Some(shown.active))
            .called(words::pointing_dpi_active_step())
    };

    Element::apart(8, vec![tiles, remove, add])
}

fn tuning_row(
    shown: &ShownMouse,
    dpi: &DpiState,
    shown_dpi: u16,
    enabled: bool,
    is_narrow: bool,
) -> Element<Message> {
    let mouse = &shown.mouse;
    let name = said::clean_shown(&mouse.name);
    let (least, most, step) = slider_bounds(&dpi.supported, shown_dpi);
    let address = mouse.address.clone();

    let slider = Element::Slider(
        Number {
            value: f64::from(shown_dpi),
            least: f64::from(least),
            most: f64::from(most),
            step: f64::from(step),
            unit: "DPI",
            is_whole: true,
            is_slid: true,
            is_said_at_the_end: false,
        },
        Rc::new(move |value| message(Asked::SlideDpi(address.clone(), value))),
    )
    .called(words::pointing_dpi_slider_name(&name));

    let slider_part = if is_narrow {
        Element::apart(
            10,
            vec![
                in_a_card::small(words::pointing_dpi_active_step(), Tone::Faint),
                slider,
            ],
        )
    } else {
        Element::apart(
            10,
            vec![
                in_a_card::small(words::pointing_dpi_active_step(), Tone::Faint),
                Area {
                    wide: Wide::Fixed(SLIDER_WIDE),
                    ..Area::of(format!("dpi slider {}", mouse.address.node), slider)
                }
                .into(),
            ],
        )
    };

    let Some(rate) = &mouse.report_rate else {
        return slider_part;
    };

    if rate.supported_hz.is_empty() {
        return slider_part;
    }

    let rate_part = report_rate_control(mouse, rate, enabled);

    if is_narrow {
        Element::stacked(vec![slider_part, Element::gap(8.0), rate_part])
    } else {
        Element::apart(12, vec![slider_part, Element::Spread, rate_part])
    }
}

fn report_rate_control(
    mouse: &Mouse,
    rate: &vde_work::ReportRateState,
    _enabled: bool,
) -> Element<Message> {
    let address = mouse.address.clone();
    let chosen = rate
        .supported_hz
        .iter()
        .position(|&hz| hz == rate.current_hz);
    let all: Vec<Offer<Message>> = rate
        .supported_hz
        .iter()
        .copied()
        .map(|hz| Offer {
            text: said::hz_label(hz),
            picture: None,
            means: message(Asked::SetReportRate(address.clone(), hz)),
        })
        .collect();

    let drop = Element::DropDown(DropDown {
        name: words::pointing_dpi_report_rate().to_owned(),
        wide: RATE_WIDE,
        offers: Offers {
            all,
            chosen,
            unless_chosen: said::hz_label(rate.current_hz),
        },
    });

    Element::apart(
        8,
        vec![
            in_a_card::small(words::pointing_dpi_report_rate(), Tone::Faint),
            drop,
        ],
    )
}

fn initial_steps(dpi: &DpiState, saved: Option<&MouseSettings>) -> (Vec<u16>, usize) {
    let mut steps: Vec<u16> = saved
        .map(MouseSettings::chosen_steps)
        .unwrap_or_default()
        .into_iter()
        .filter(|&step| dpi.supported.contains(step))
        .collect();

    if steps.is_empty() {
        steps = default_steps(&dpi.supported, dpi.current, dpi.default);
    }

    if let Some(pos) = steps.iter().position(|&step| step == dpi.current) {
        return (steps, pos);
    }

    if steps.len() < MOST_MOUSE_STEPS {
        steps.push(dpi.current);
        steps.sort_unstable();
        steps.dedup();
    } else if let Some(first) = steps.first_mut() {
        *first = dpi.current;
        steps.sort_unstable();
        steps.dedup();
    }

    let active = steps
        .iter()
        .position(|&step| step == dpi.current)
        .unwrap_or(0);

    (steps, active)
}

fn default_steps(supported: &DpiChoices, current: u16, default: Option<u16>) -> Vec<u16> {
    let mut steps = Vec::new();

    match supported {
        DpiChoices::List(values) => {
            let mut valid: Vec<u16> = values.iter().copied().filter(|&v| v > 0).collect();

            valid.sort_unstable();
            valid.dedup();

            if valid.len() <= 5 {
                steps = valid;
            } else {
                for preset in [400, 800, 1600, 3200, 6400] {
                    if valid.contains(&preset) {
                        steps.push(preset);
                    }
                }

                if steps.is_empty() {
                    steps.extend(valid.iter().copied().take(4));
                }
            }
        }

        DpiChoices::Range(_) | DpiChoices::Ranges(_) => {
            for preset in [400, 800, 1600, 3200, 6400] {
                if supported.contains(preset) {
                    steps.push(preset);
                }
            }

            if let Some(def) = default.filter(|&d| supported.contains(d))
                && !steps.contains(&def)
                && steps.len() < 5
            {
                steps.push(def);
            }
        }
    }

    if !steps.contains(&current) {
        steps.push(current);
    }

    steps.sort_unstable();
    steps.dedup();
    steps.truncate(MOST_MOUSE_STEPS);

    if !steps.contains(&current)
        && let Some(last) = steps.last_mut()
    {
        *last = current;
        steps.sort_unstable();
        steps.dedup();
    }

    steps
}

fn default_comparison_dpi(steps: &[u16], active: usize, dpi: Option<&DpiState>) -> Option<u16> {
    let current = dpi?.current;

    if active > 0 {
        return steps.get(active - 1).copied().filter(|&v| v != current);
    }

    steps
        .iter()
        .copied()
        .find(|&v| v != current)
        .or_else(|| dpi.and_then(|d| d.default).filter(|&v| v != current))
}

pub fn snap_dpi(choices: &DpiChoices, raw: f64) -> Option<u16> {
    let target = raw.round().clamp(1.0, f64::from(u16::MAX)) as u16;

    match choices {
        DpiChoices::List(values) => values
            .iter()
            .copied()
            .filter(|&v| v > 0)
            .min_by_key(|&v| v.abs_diff(target)),

        DpiChoices::Range(range) => snap_in_range(*range, target),

        DpiChoices::Ranges(ranges) => ranges
            .iter()
            .filter_map(|&range| snap_in_range(range, target))
            .min_by_key(|&v| v.abs_diff(target)),
    }
}

fn snap_in_range(range: vde_work::DpiRange, target: u16) -> Option<u16> {
    if !range.is_valid() {
        return None;
    }

    let clamped = target.clamp(range.min, range.max);
    let offset = clamped - range.min;
    let step = range.step;

    let down = range.min + (offset / step) * step;
    let up = down.saturating_add(step).min(range.max);

    if range.contains(up) && up.abs_diff(target) < down.abs_diff(target) {
        Some(up)
    } else {
        Some(down)
    }
}

fn slider_bounds(choices: &DpiChoices, fallback: u16) -> (u16, u16, u16) {
    let min = choices.min().unwrap_or(fallback);
    let max = choices.max().unwrap_or(fallback).max(min);
    let step = match choices {
        DpiChoices::Range(range) => {
            if range.is_valid() {
                range.step
            } else {
                50
            }
        }

        DpiChoices::Ranges(ranges) => ranges
            .iter()
            .filter(|range| range.is_valid())
            .map(|range| range.step)
            .min()
            .unwrap_or(50),

        DpiChoices::List(values) => {
            let mut sorted = values.clone();

            sorted.sort_unstable();
            sorted.dedup();
            sorted
                .windows(2)
                .map(|pair| pair[1].saturating_sub(pair[0]))
                .filter(|&diff| diff > 0)
                .min()
                .unwrap_or(50)
        }
    };

    (min, max, step.max(1))
}

pub fn next_new_step(
    supported: &DpiChoices,
    steps: &[u16],
    active: usize,
) -> Option<(Vec<u16>, usize)> {
    if steps.len() >= MOST_MOUSE_STEPS {
        return None;
    }

    let current = steps.get(active).copied().unwrap_or(800);
    let candidate = COMMON_STEPS
        .iter()
        .copied()
        .find(|&dpi| dpi > current && supported.contains(dpi) && !steps.contains(&dpi))
        .or_else(|| {
            COMMON_STEPS
                .iter()
                .copied()
                .find(|&dpi| supported.contains(dpi) && !steps.contains(&dpi))
        })
        .or_else(|| find_any_unused_dpi(supported, steps, current))?;

    let mut next = steps.to_vec();

    next.push(candidate);
    next.sort_unstable();

    let new_active = next
        .iter()
        .position(|&dpi| dpi == candidate)
        .unwrap_or(next.len() - 1);

    Some((next, new_active))
}

fn find_any_unused_dpi(supported: &DpiChoices, steps: &[u16], near: u16) -> Option<u16> {
    match supported {
        DpiChoices::List(values) => values
            .iter()
            .copied()
            .filter(|&v| v > 0 && !steps.contains(&v))
            .min_by_key(|&v| v.abs_diff(near)),

        DpiChoices::Range(range) => first_unused_in_range(*range, steps, near),

        DpiChoices::Ranges(ranges) => ranges
            .iter()
            .find_map(|&range| first_unused_in_range(range, steps, near)),
    }
}

fn first_unused_in_range(range: vde_work::DpiRange, steps: &[u16], near: u16) -> Option<u16> {
    if !range.is_valid() {
        return None;
    }

    let base = snap_in_range(range, near)?;
    let mut delta = range.step;

    for _ in 0..=MOST_MOUSE_STEPS {
        if let Some(up) = base.checked_add(delta)
            && range.contains(up)
            && !steps.contains(&up)
        {
            return Some(up);
        }

        if let Some(down) = base.checked_sub(delta)
            && range.contains(down)
            && !steps.contains(&down)
        {
            return Some(down);
        }

        delta = delta.saturating_add(range.step);
    }

    None
}

pub fn remove_active_step(steps: &[u16], active: usize) -> Option<(Vec<u16>, usize)> {
    if steps.len() <= 1 || active >= steps.len() {
        return None;
    }

    let mut next = steps.to_vec();

    next.remove(active);

    let new_active = active.min(next.len() - 1);

    Some((next, new_active))
}

fn in_order(steps: &[u16], active: usize) -> (Vec<u16>, usize) {
    let chosen = steps.get(active).copied();
    let mut ordered = steps.to_vec();

    ordered.sort_unstable();
    ordered.dedup();

    let active = ordered
        .iter()
        .position(|&step| Some(step) == chosen)
        .unwrap_or(0);

    (ordered, active)
}

fn sync_steps_after_dpi(steps: &mut Vec<u16>, active: &mut usize, current: u16) {
    if let Some(existing) = steps.iter().position(|&step| step == current) {
        *active = existing;
        return;
    }

    if let Some(slot) = steps.get_mut(*active) {
        *slot = current;
    } else if steps.len() < MOST_MOUSE_STEPS {
        steps.push(current);
        *active = steps.len() - 1;
    }
}

fn keep_dpi_change(mouse: &Mouse, steps: &[u16], active: usize, dpi: u16) -> Option<Change> {
    let stable_id = mouse.stable_id()?;
    let steps = steps.to_vec();

    Some(Change::by(move |settings| {
        let entry = settings.mice.entry(stable_id.clone()).or_default();

        entry.dpi = Some(dpi);
        entry.steps = steps.clone();
        entry.active_step = Some(active);
    }))
}

fn keep_rate_change(mouse: &Mouse, hz: u16) -> Option<Change> {
    let stable_id = mouse.stable_id()?;

    Some(Change::by(move |settings| {
        let entry = settings.mice.entry(stable_id.clone()).or_default();

        entry.report_rate = Some(hz);
    }))
}
