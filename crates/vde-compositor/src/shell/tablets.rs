use std::collections::BTreeMap;

use vde_config::DrawingTablet;
use vde_core::Point;
use vde_input::{Pad, PadShape, Pen, Tablet, TabletDevice, TabletId, Tool, ToolKind};
use wayland_protocols::wp::tablet::zv2::server::{
    zwp_tablet_manager_v2::{self, ZwpTabletManagerV2},
    zwp_tablet_pad_dial_v2::{self, ZwpTabletPadDialV2},
    zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
    zwp_tablet_pad_ring_v2::{self, Source as RingSource, ZwpTabletPadRingV2},
    zwp_tablet_pad_strip_v2::{self, Source as StripSource, ZwpTabletPadStripV2},
    zwp_tablet_pad_v2::{self, ButtonState as PadButtonState, ZwpTabletPadV2},
    zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
    zwp_tablet_tool_v2::{self, ButtonState, Capability, Type, ZwpTabletToolV2},
    zwp_tablet_v2::{self, Bustype, ZwpTabletV2},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{
    Piece, Shell,
    screens::{Screen, placed_within},
    seat::{LEFT, Look},
    surface::{Role, SurfaceId},
};

const A_NOTCH: i32 = 120;
const DIALS_SINCE: u32 = 2;
const BUSTYPE_SINCE: u32 = 2;

#[derive(Clone, Debug)]
enum Way {
    Nowhere,
    Pointer,
    Program { surface: SurfaceId, raw: WlSurface },
}

#[derive(Debug)]
struct Plugged {
    about: Tablet,
    wished: DrawingTablet,
    raws: Vec<(ZwpTabletSeatV2, ZwpTabletV2)>,
}

#[derive(Debug)]
struct Stylus {
    number: u32,
    tool: Tool,
    home: TabletId,
    raws: Vec<(ZwpTabletSeatV2, ZwpTabletToolV2)>,
    last: Option<Pen>,
    at: (f64, f64),
    was_at: (f64, f64),
    told_within: (f64, f64),
    way: Way,
    pressed: Vec<u16>,
    look: Look,
}

#[derive(Debug)]
struct Bound {
    seat: ZwpTabletSeatV2,
    pad: ZwpTabletPadV2,
    sides: Vec<ZwpTabletPadGroupV2>,
    rings: Vec<ZwpTabletPadRingV2>,
    strips: Vec<ZwpTabletPadStripV2>,
    dials: Vec<ZwpTabletPadDialV2>,
}

#[derive(Debug)]
struct KnownPad {
    shape: PadShape,
    raws: Vec<Bound>,
    focus: Option<(SurfaceId, WlSurface, TabletId)>,
    modes: Vec<u32>,
}

#[derive(Debug, Default)]
pub struct Tablets {
    seats: Vec<ZwpTabletSeatV2>,
    plugged: Vec<Plugged>,
    styluses: Vec<Stylus>,
    pads: Vec<KnownPad>,
    leader: Option<u32>,
    last_number: u32,
    wished: BTreeMap<String, DrawingTablet>,
}

impl Stylus {
    fn is_held(&self) -> bool {
        match self.way {
            Way::Program { .. } => self.last.is_some_and(|pen| pen.is_down),
            Way::Pointer => !self.pressed.is_empty(),
            Way::Nowhere => false,
        }
    }

    fn raws_of<'a>(
        &'a self,
        of: &'a WlSurface,
    ) -> impl Iterator<Item = &'a (ZwpTabletSeatV2, ZwpTabletToolV2)> {
        self.raws
            .iter()
            .filter(|(_, tool)| tool.id().same_client_as(&of.id()))
    }
}

impl Plugged {
    fn raw_for(&self, seat: &ZwpTabletSeatV2) -> Option<&ZwpTabletV2> {
        let of_the_seat = self.raws.iter().find(|(known, _)| known == seat);
        let of_the_program = || {
            self.raws
                .iter()
                .find(|(_, tablet)| Resource::id(tablet).same_client_as(&seat.id()))
        };

        of_the_seat
            .or_else(of_the_program)
            .map(|(_, tablet)| tablet)
    }
}

impl Tablets {
    fn wished_of(&self, tablet: &Tablet) -> DrawingTablet {
        self.wished
            .get(&tablet.about.name)
            .cloned()
            .unwrap_or_default()
    }

    fn stylus(&self, number: u32) -> Option<&Stylus> {
        self.styluses.iter().find(|stylus| stylus.number == number)
    }

    fn stylus_mut(&mut self, number: u32) -> Option<&mut Stylus> {
        self.styluses
            .iter_mut()
            .find(|stylus| stylus.number == number)
    }

    fn plugged_tablet(&self, id: TabletId) -> Option<&Plugged> {
        self.plugged
            .iter()
            .find(|plugged_tablet| plugged_tablet.about.about.id == id)
    }

    fn tablet_beside(&self, shape: &PadShape) -> Option<&Plugged> {
        let is_beside_it = |plugged_tablet: &&Plugged| {
            let about = &plugged_tablet.about.about;

            !about.group.is_empty()
                && about.group == shape.about.group
                && about.vendor == shape.about.vendor
        };

        self.plugged
            .iter()
            .find(is_beside_it)
            .or_else(|| self.plugged.first())
    }

    pub fn leads_a_program(&self) -> bool {
        self.leader
            .and_then(|number| self.stylus(number))
            .is_some_and(|stylus| matches!(stylus.way, Way::Program { .. }))
    }
}

impl Shell {
    pub fn has_tablets(&mut self, wished: &BTreeMap<String, DrawingTablet>) {
        self.tablets.wished.clone_from(wished);

        for place in 0..self.tablets.plugged.len() {
            self.tablets.plugged[place].wished =
                self.tablets.wished_of(&self.tablets.plugged[place].about);
        }
    }

    pub fn a_tablet_comes(&mut self, device: TabletDevice) {
        self.a_tablet_goes(device.about().id);

        let seats = self.tablets.seats.clone();

        match device {
            TabletDevice::Tablet(about) => {
                self.tablets.plugged.push(Plugged {
                    wished: self.tablets.wished_of(&about),
                    about,
                    raws: Vec::new(),
                });

                for seat in &seats {
                    self.show_the_tablet(seat, self.tablets.plugged.len() - 1);
                }
            }

            TabletDevice::Pad(shape) => {
                let modes = shape.sides.iter().map(|side| side.mode).collect();

                self.tablets.pads.push(KnownPad {
                    shape,
                    raws: Vec::new(),
                    focus: None,
                    modes,
                });

                for seat in &seats {
                    self.show_the_pad(seat, self.tablets.pads.len() - 1);
                }
            }
        }

        self.focus_the_pads();
    }

    pub fn a_tablet_goes(&mut self, id: TabletId) {
        if let Some(place) = self
            .tablets
            .pads
            .iter()
            .position(|known| known.shape.about.id == id)
        {
            self.leave_with_the_pad(place);

            for bound in self.tablets.pads.remove(place).raws {
                bound.pad.removed();
            }
        }

        if self.tablets.plugged_tablet(id).is_none() {
            return;
        }

        let near: Vec<u32> = self
            .tablets
            .styluses
            .iter()
            .filter(|stylus| stylus.last.is_some_and(|pen| pen.tablet == id))
            .map(|stylus| stylus.number)
            .collect();

        for number in near {
            self.a_pen_leaves(number, self.now.as_millis() as u32);
        }

        let gone: Vec<Plugged> = self
            .tablets
            .plugged
            .extract_if(.., |plugged_tablet| plugged_tablet.about.about.id == id)
            .collect();
        let is_the_last = self.tablets.plugged.is_empty();

        for stylus in self.tablets.styluses.extract_if(.., |stylus| {
            is_the_last || stylus.tool.serial == 0 && stylus.home == id
        }) {
            for (_, tool) in stylus.raws {
                tool.removed();
            }
        }

        for (_, tablet) in gone
            .into_iter()
            .flat_map(|plugged_tablet| plugged_tablet.raws)
        {
            tablet.removed();
        }

        self.focus_the_pads();
    }

    pub(super) fn penned(&mut self, pen: Pen) {
        let time = pen.at.as_millis() as u32;
        let Some(plugged_tablet) = self.tablets.plugged_tablet(pen.tablet) else {
            return;
        };
        let known = self.tablets.styluses.iter().find(|stylus| {
            stylus.tool.kind == pen.tool.kind
                && stylus.tool.serial == pen.tool.serial
                && stylus.tool.hardware_id == pen.tool.hardware_id
                && (pen.tool.serial != 0 || stylus.home == pen.tablet)
        });
        let number = known.map(|stylus| stylus.number);

        if !pen.is_near {
            if let Some(number) = number {
                self.a_pen_leaves(number, time);
            }

            return;
        }

        let at = self.pen_place(plugged_tablet, [pen.across, pen.down]);
        let number = number.unwrap_or_else(|| self.a_pen_is_new(pen));
        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return;
        };
        let before = stylus.last.replace(pen);

        stylus.was_at = if before.is_some() { stylus.at } else { at };
        stylus.at = at;
        self.serve_the_pen(number, before, time);

        if let Some(last) = self
            .tablets
            .stylus_mut(number)
            .and_then(|stylus| stylus.last.as_mut())
        {
            last.turned = 0;
        }
    }

    fn a_pen_is_new(&mut self, pen: Pen) -> u32 {
        self.tablets.last_number += 1;

        let number = self.tablets.last_number;
        let seats = self.tablets.seats.clone();

        self.tablets.styluses.push(Stylus {
            number,
            tool: pen.tool,
            home: pen.tablet,
            raws: Vec::new(),
            last: None,
            at: (0.0, 0.0),
            was_at: (0.0, 0.0),
            told_within: (0.0, 0.0),
            way: Way::Nowhere,
            pressed: Vec::new(),
            look: Look::ARROW,
        });

        for seat in &seats {
            self.show_the_tool(seat, self.tablets.styluses.len() - 1);
        }

        number
    }

    pub(super) fn screen_of_the_pen(&self, pen: Pen) -> Option<&Screen> {
        let tablet = self.tablets.plugged_tablet(pen.tablet)?;
        let (x, y) = self.pen_place(tablet, [pen.across, pen.down]);

        let point = Point {
            x: x as i32,
            y: y as i32,
        };

        self.screens.iter().find(|screen| screen.area.holds(point))
    }

    fn pen_place(&self, tablet: &Plugged, share: [f64; 2]) -> (f64, f64) {
        let Plugged { about, wished, .. } = tablet;
        let chosen = wished
            .screen
            .as_deref()
            .and_then(|name| self.screen_named(name));

        if about.is_a_screen {
            let own = chosen.or_else(|| self.screen_of_the_tablet(about));

            return self.placed_on_the_screen(own, share);
        }

        let area = chosen
            .map(|screen| screen.area)
            .or_else(|| self.whole_desk())
            .unwrap_or_default();
        let share = wished.part_used(about.millimetres, area.size).found(share);

        if chosen.is_some() {
            placed_within(area, share)
        } else {
            self.placed_on_the_desk(share)
        }
    }

    fn may_still_hear(&self, surface: SurfaceId) -> bool {
        !self.is_asleep() && self.placed_as(surface).is_some()
    }

    fn way_for_the_pen(&self, number: u32) -> Way {
        const LEFT_AND_RIGHT_SUPER: [u16; 2] = [125, 126];

        let Some(stylus) = self.tablets.stylus(number) else {
            return Way::Nowhere;
        };
        let is_the_desktops = self.is_dragging()
            || self.grabs().is_some()
            || self.seat.is_pressed()
            || self.is_asleep()
            || self.is_a_control_at(stylus.at)
            || LEFT_AND_RIGHT_SUPER
                .iter()
                .any(|key| self.holds_the_key(*key));

        let below = self
            .below(stylus.at)
            .filter(|placed| !is_the_desktops && placed.piece == Piece::Picture)
            .map(|placed| placed.surface)
            .filter(|below| !self.is_kept_out_by_a_menu(*below));
        let program = below.and_then(|id| {
            let raw = &self.surfaces.get(&id)?.raw;
            let knows_the_tablet = stylus.last.is_some_and(|pen| {
                self.tablets
                    .plugged_tablet(pen.tablet)
                    .is_some_and(|plugged_tablet| {
                        stylus
                            .raws_of(raw)
                            .any(|(seat, _)| plugged_tablet.raw_for(seat).is_some())
                    })
            });

            knows_the_tablet.then(|| Way::Program {
                surface: id,
                raw: raw.clone(),
            })
        });

        program.unwrap_or(Way::Pointer)
    }

    fn serve_the_pen(&mut self, number: u32, before: Option<Pen>, time: u32) {
        let Some(stylus) = self.tablets.stylus(number) else {
            return;
        };
        let was_held = match stylus.way {
            Way::Program { .. } => before.is_some_and(|pen| pen.is_down),
            _ => stylus.is_held(),
        };

        let keeps = was_held
            && match stylus.way {
                Way::Program { surface, .. } => self.may_still_hear(surface),
                _ => true,
            };
        let wanted = if keeps {
            stylus.way.clone()
        } else {
            self.way_for_the_pen(number)
        };

        match wanted {
            Way::Program { surface, raw } => {
                let has_entered = self.the_pen_is_the_programs(number, surface, raw, before, time);
                let heard = before.filter(|_| !has_entered);

                self.tell_the_tool(number, heard, time);
            }

            Way::Pointer => self.the_pen_is_the_pointer(number, before, time),
            Way::Nowhere => {}
        }
    }

    fn the_pen_is_the_programs(
        &mut self,
        number: u32,
        surface: SurfaceId,
        raw: WlSurface,
        before: Option<Pen>,
        time: u32,
    ) -> bool {
        let is_there = self.tablets.stylus(number).is_some_and(
            |stylus| matches!(stylus.way, Way::Program { surface: known, .. } if known == surface),
        );

        if !is_there {
            self.leave_the_way(number, before, time);
        }

        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return false;
        };

        if !is_there {
            stylus.look = Look::ARROW;
            stylus.way = Way::Program {
                surface,
                raw: raw.clone(),
            };
        }

        let (at, look) = (stylus.at, stylus.look);

        self.tablets.leader = Some(number);
        self.has_the_pointer_moved |= self.seat.place() != Some(at);
        self.seat.put(at);
        self.look_below_the_pointer(time);
        self.seat.look = look;

        if is_there {
            return false;
        }

        let serial = self.next_serial();
        let Some(stylus) = self.tablets.stylus(number) else {
            return false;
        };
        let Some(plugged_tablet) = stylus
            .last
            .and_then(|pen| self.tablets.plugged_tablet(pen.tablet))
        else {
            return false;
        };

        for (seat, tool) in stylus.raws_of(&raw) {
            if let Some(tablet) = plugged_tablet.raw_for(seat) {
                tool.proximity_in(serial, tablet, &raw);
            }
        }

        true
    }

    fn tell_the_tool(&mut self, number: u32, since: Option<Pen>, time: u32) {
        const DEGREES_OF_A_CLICK: f64 = 15.0;

        let Some(stylus) = self.tablets.stylus(number) else {
            return;
        };
        let (Way::Program { surface, raw }, Some(pen)) = (&stylus.way, stylus.last) else {
            return;
        };

        let (surface, raw) = (*surface, raw.clone());
        let place = self.place_on(Some(surface), stylus.at);
        let touches = pen.is_down && !since.is_some_and(|since| since.is_down);
        let lifts = !pen.is_down && since.is_some_and(|since| since.is_down);

        if touches {
            self.a_tool_touches(surface);
        }

        let down = self.next_serial();
        let button = self.next_serial();
        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return;
        };
        let has_moved = since.is_none() || place != stylus.told_within;

        stylus.told_within = place;

        let changed = |of: fn(&Pen) -> i32| since.is_none_or(|since| of(&since) != of(&pen));
        let was = since.map(|since| since.buttons).unwrap_or_default();

        for (_, tool) in stylus.raws_of(&raw) {
            if has_moved {
                tool.motion(place.0, place.1);
            }

            if pen.tool.can.pressure && changed(|pen| pen.pressure.into()) {
                tool.pressure(pen.pressure.into());
            }

            if pen.tool.can.distance && changed(|pen| pen.distance.into()) {
                tool.distance(pen.distance.into());
            }

            if pen.tool.can.tilt && since.is_none_or(|since| since.tilt != pen.tilt) {
                tool.tilt(pen.tilt.0, pen.tilt.1);
            }

            if let Some(degrees) = pen.rotation
                && since.is_none_or(|since| since.rotation != pen.rotation)
            {
                tool.rotation(degrees);
            }

            if pen.tool.can.slider && changed(|pen| pen.slider) {
                tool.slider(pen.slider);
            }

            if pen.turned != 0 {
                tool.wheel(f64::from(pen.turned) * DEGREES_OF_A_CLICK, pen.turned);
            }

            if touches {
                tool.down(down);
            }

            if lifts {
                tool.up();
            }

            for code in pen.buttons.codes().filter(|code| !was.holds(*code)) {
                tool.button(button, code.into(), ButtonState::Pressed);
            }

            for code in was.codes().filter(|code| !pen.buttons.holds(*code)) {
                tool.button(button, code.into(), ButtonState::Released);
            }

            tool.frame(time);
        }
    }

    fn a_tool_touches(&mut self, surface: SurfaceId) {
        self.stop_switching(true);
        self.click_a_part(Some(surface));

        if let Some(window) = self.window_of(surface) {
            self.bring(window);
        }

        self.feel_the_pulse_of(surface);
    }

    fn the_pen_is_the_pointer(&mut self, number: u32, before: Option<Pen>, time: u32) {
        const STANDS_FOR: [(u16, u16); 7] = [
            (0x14b, 0x111),
            (0x14c, 0x112),
            (0x110, 0x110),
            (0x111, 0x111),
            (0x112, 0x112),
            (0x113, 0x113),
            (0x114, 0x114),
        ];

        let entering = self
            .tablets
            .stylus(number)
            .is_some_and(|stylus| !matches!(stylus.way, Way::Pointer));

        if entering {
            self.leave_the_way(number, before, time);
            self.seat.look = Look::ARROW;
        }

        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return;
        };
        let Some(pen) = stylus.last else {
            return;
        };
        let (place, was_at) = (stylus.at, stylus.was_at);

        stylus.way = Way::Pointer;
        self.tablets.leader = Some(number);

        if place != was_at {
            let by = (place.0 - was_at.0, place.1 - was_at.1);

            self.moves_by(by, by, pen.at);
        }

        if self.is_the_pointer_locked() {
            self.frame_the_pointers();
        } else if entering || self.seat.place() != Some(place) {
            let stood = self.seat.place();

            self.point_at(place, time);

            if self.seat.place() != stood {
                self.the_pointer_was_moved();
            }
        }

        if pen.is_down && !before.is_some_and(|before| before.is_down) {
            self.press_for_the_pen(number, LEFT, time);
        }

        for (of_the_pen, of_the_pointer) in STANDS_FOR {
            let was = before.is_some_and(|before| before.buttons.holds(of_the_pen));

            if pen.buttons.holds(of_the_pen) && !was {
                self.press_for_the_pen(number, of_the_pointer, time);
            } else if !pen.buttons.holds(of_the_pen) && was {
                self.release_for_the_pen(number, of_the_pointer, time);
            }
        }

        if !pen.is_down && before.is_some_and(|before| before.is_down) {
            self.release_for_the_pen(number, LEFT, time);
        }

        if pen.turned != 0 {
            self.scroll((0, pen.turned * A_NOTCH), false, time);
        }
    }

    fn press_for_the_pen(&mut self, number: u32, code: u16, time: u32) {
        if let Some(stylus) = self.tablets.stylus_mut(number) {
            stylus.pressed.push(code);
            self.click(code, true, time);
        }
    }

    fn release_for_the_pen(&mut self, number: u32, code: u16, time: u32) {
        let is_held = self.tablets.stylus_mut(number).is_some_and(|stylus| {
            let place = stylus.pressed.iter().position(|held| *held == code);

            place.map(|place| stylus.pressed.remove(place)).is_some()
        });

        if is_held {
            self.click(code, false, time);
        }
    }

    fn leave_the_way(&mut self, number: u32, last: Option<Pen>, time: u32) {
        let released = self.next_serial();
        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return;
        };

        match std::mem::replace(&mut stylus.way, Way::Nowhere) {
            Way::Program { raw, .. } => {
                for (_, tool) in stylus.raws_of(&raw) {
                    if let Some(last) = last {
                        for code in last.buttons.codes() {
                            tool.button(released, code.into(), ButtonState::Released);
                        }

                        if last.is_down {
                            tool.up();
                        }
                    }

                    tool.proximity_out();
                    tool.frame(time);
                }

                if self.tablets.leader == Some(number) {
                    self.tablets.leader = None;
                    self.seat.look = Look::ARROW;
                    self.has_the_pointer_moved = true;
                }
            }

            Way::Pointer => {
                for code in std::mem::take(&mut stylus.pressed) {
                    self.click(code, false, time);
                }
            }

            Way::Nowhere => {}
        }
    }

    fn a_pen_leaves(&mut self, number: u32, time: u32) {
        let last = self
            .tablets
            .stylus_mut(number)
            .and_then(|stylus| stylus.last.take());

        self.leave_the_way(number, last, time);
        self.look_below_the_pointer(time);
    }

    pub(super) fn lift_every_pen(&mut self) {
        let near: Vec<u32> = self
            .tablets
            .styluses
            .iter()
            .filter(|stylus| stylus.last.is_some())
            .map(|stylus| stylus.number)
            .collect();

        for number in near {
            self.a_pen_leaves(number, self.now.as_millis() as u32);
        }
    }

    pub(super) fn look_below_the_pen(&mut self, time: u32) {
        let Some(stylus) = self
            .tablets
            .leader
            .and_then(|number| self.tablets.stylus(number))
        else {
            return;
        };
        let Some(last) = stylus.last else {
            return;
        };
        let (number, was) = (stylus.number, stylus.way.clone());

        let is_kept = stylus.is_held()
            && match was {
                Way::Program { surface, .. } => self.may_still_hear(surface),
                _ => true,
            };
        let wanted = if is_kept {
            was.clone()
        } else {
            self.way_for_the_pen(number)
        };

        match (wanted, was) {
            (Way::Program { surface, raw }, _) => {
                let has_entered =
                    self.the_pen_is_the_programs(number, surface, raw, Some(last), time);
                let has_moved = self.tablets.stylus(number).is_some_and(|stylus| {
                    self.place_on(Some(surface), stylus.at) != stylus.told_within
                });

                if has_entered || has_moved {
                    self.tell_the_tool(number, (!has_entered).then_some(last), time);
                }
            }

            (Way::Pointer, Way::Program { .. }) => {
                if let Some(stylus) = self.tablets.stylus_mut(number) {
                    stylus.was_at = stylus.at;
                }

                self.the_pen_is_the_pointer(number, Some(last), time);
            }

            _ => {}
        }
    }

    pub(super) fn steer_with_the_pen_on(&mut self, is_on: impl Fn(&Self, SurfaceId) -> bool) {
        if self.seat.is_pressed() || self.is_dragging() {
            return;
        }

        let Some((number, last, at)) = self.tablets.styluses.iter().find_map(|stylus| {
            let pen = stylus.last.filter(|pen| pen.is_down)?;

            match stylus.way {
                Way::Program { surface, .. } if is_on(self, surface) => {
                    Some((stylus.number, pen, stylus.at))
                }

                _ => None,
            }
        }) else {
            return;
        };

        self.leave_the_way(number, Some(last), self.now.as_millis() as u32);

        if let Some(stylus) = self.tablets.stylus_mut(number) {
            stylus.way = Way::Pointer;
            stylus.was_at = at;
            stylus.pressed.push(LEFT);
        }

        self.point_at(at, self.now.as_millis() as u32);
        self.seat.is_held_by_hand();
    }

    pub(super) fn pads_are_without(&mut self, gone: SurfaceId) {
        for known in &mut self.tablets.pads {
            known.focus.take_if(|(surface, ..)| *surface == gone);
        }
    }

    pub(super) fn focus_the_pads(&mut self) {
        for place in 0..self.tablets.pads.len() {
            let known = &self.tablets.pads[place];
            let wanted = self.typed_into().and_then(|id| {
                let raw = self.surfaces.get(&id)?.raw.clone();
                let plugged_tablet = self.tablets.tablet_beside(&known.shape)?;

                Some((id, raw, plugged_tablet.about.about.id))
            });
            let key = |focus: &Option<(SurfaceId, WlSurface, TabletId)>| {
                focus
                    .as_ref()
                    .map(|(surface, _, tablet)| (*surface, *tablet))
            };

            if key(&wanted) == key(&known.focus) {
                continue;
            }

            self.leave_with_the_pad(place);
            self.tablets.pads[place].focus = wanted;

            for bound in 0..self.tablets.pads[place].raws.len() {
                self.enter_with_the_pad(place, bound);
            }
        }
    }

    fn leave_with_the_pad(&mut self, place: usize) {
        let serial = self.next_serial();
        let known = &mut self.tablets.pads[place];
        let Some((_, raw, _)) = known.focus.take() else {
            return;
        };

        for bound in &known.raws {
            if raw.is_alive() && bound.pad.id().same_client_as(&raw.id()) {
                bound.pad.leave(serial, &raw);
            }
        }
    }

    fn enter_with_the_pad(&mut self, place: usize, bound: usize) {
        let entry = self.next_serial();
        let switch = self.next_serial();
        let time = self.now.as_millis() as u32;
        let known = &self.tablets.pads[place];
        let Some((_, raw, tablet)) = &known.focus else {
            return;
        };
        let bound = &known.raws[bound];

        let Some(tablet) = self
            .tablets
            .plugged_tablet(*tablet)
            .and_then(|plugged_tablet| plugged_tablet.raw_for(&bound.seat))
        else {
            return;
        };

        if bound.pad.id().same_client_as(&raw.id()) {
            bound.pad.enter(entry, tablet, raw);

            for (side, mode) in bound.sides.iter().zip(&known.modes) {
                side.mode_switch(time, switch, *mode);
            }
        }
    }

    pub(super) fn padded(&mut self, pad: Pad) {
        let (Pad::Button { pad: id, at, .. }
        | Pad::Ring { pad: id, at, .. }
        | Pad::Strip { pad: id, at, .. }
        | Pad::Dial { pad: id, at, .. }) = pad;
        let time = at.as_millis() as u32;
        let switch = self.next_serial();
        let Some(known) = self
            .tablets
            .pads
            .iter_mut()
            .find(|known| known.shape.about.id == id)
        else {
            return;
        };
        let switched = match pad {
            Pad::Button { number, mode, .. } => {
                let side = known.shape.side_of_the_button(number);
                let before = known
                    .modes
                    .get_mut(side)
                    .map(|known| std::mem::replace(known, mode));

                before
                    .filter(|before| *before != mode)
                    .map(|_| (side, mode))
            }

            _ => None,
        };
        let Some((_, raw, _)) = &known.focus else {
            return;
        };
        let focused = raw.id();

        for bound in &known.raws {
            if !bound.pad.id().same_client_as(&focused) {
                continue;
            }

            if let Some((side, mode)) = switched
                && let Some(side) = bound.sides.get(side)
            {
                side.mode_switch(time, switch, mode);
            }

            bound.tells(pad, time);
        }
    }

    fn show_the_tablet(&mut self, seat: &ZwpTabletSeatV2, place: usize) {
        let Some(client) = seat.client() else {
            return;
        };
        let Ok(raw) =
            client.create_resource::<ZwpTabletV2, _, Self>(&self.handle, seat.version(), ())
        else {
            return;
        };
        let plugged_tablet = &mut self.tablets.plugged[place];
        let about = &plugged_tablet.about.about;

        seat.tablet_added(&raw);
        raw.name(about.name.clone());
        raw.id(about.vendor.into(), about.product.into());

        if let Some(path) = &about.path {
            raw.path(path.display().to_string());
        }

        if raw.version() >= BUSTYPE_SINCE
            && let Ok(bus) = Bustype::try_from(u32::from(about.bus))
        {
            raw.bustype(bus);
        }

        raw.done();
        plugged_tablet.raws.push((seat.clone(), raw));
    }

    fn show_the_tool(&mut self, seat: &ZwpTabletSeatV2, place: usize) {
        let Some(client) = seat.client() else {
            return;
        };
        let stylus = &mut self.tablets.styluses[place];

        let Ok(raw) = client.create_resource::<ZwpTabletToolV2, _, Self>(
            &self.handle,
            seat.version(),
            stylus.number,
        ) else {
            return;
        };
        let Tool {
            kind,
            serial,
            hardware_id,
            can,
        } = stylus.tool;

        seat.tool_added(&raw);
        raw._type(type_of(kind));

        if serial != 0 {
            raw.hardware_serial(0, serial);
        }

        if hardware_id != 0 {
            raw.hardware_id_wacom(0, hardware_id);
        }

        for (is_able, capability) in [
            (can.tilt, Capability::Tilt),
            (can.pressure, Capability::Pressure),
            (can.distance, Capability::Distance),
            (can.rotation, Capability::Rotation),
            (can.slider, Capability::Slider),
            (can.wheel, Capability::Wheel),
        ] {
            if is_able {
                raw.capability(capability);
            }
        }

        raw.done();
        stylus.raws.push((seat.clone(), raw));
    }

    fn show_the_pad(&mut self, seat: &ZwpTabletSeatV2, place: usize) {
        let Some(client) = seat.client() else {
            return;
        };
        let version = seat.version();
        let shape = self.tablets.pads[place].shape.clone();

        let Some(bound) = self.made_pad(&client, seat, &shape, version) else {
            return;
        };

        self.tablets.pads[place].raws.push(bound);
    }

    fn made_pad(
        &self,
        client: &Client,
        seat: &ZwpTabletSeatV2,
        shape: &PadShape,
        version: u32,
    ) -> Option<Bound> {
        let pad = client
            .create_resource::<ZwpTabletPadV2, _, Self>(&self.handle, version, ())
            .ok()?;

        seat.pad_added(&pad);

        let mut bound = Bound {
            seat: seat.clone(),
            pad: pad.clone(),
            sides: Vec::new(),
            rings: Vec::new(),
            strips: Vec::new(),
            dials: Vec::new(),
        };

        for (place, side) in shape.sides.iter().enumerate() {
            let group = client
                .create_resource::<ZwpTabletPadGroupV2, _, Self>(&self.handle, version, ())
                .ok()?;

            pad.group(&group);
            group.buttons(
                shape
                    .on_the_side(place, shape.buttons)
                    .flat_map(u32::to_ne_bytes)
                    .collect(),
            );

            for _ in shape.on_the_side(place, shape.rings) {
                let ring = client
                    .create_resource::<ZwpTabletPadRingV2, _, Self>(&self.handle, version, ())
                    .ok()?;

                group.ring(&ring);
                bound.rings.push(ring);
            }

            for _ in shape.on_the_side(place, shape.strips) {
                let strip = client
                    .create_resource::<ZwpTabletPadStripV2, _, Self>(&self.handle, version, ())
                    .ok()?;

                group.strip(&strip);
                bound.strips.push(strip);
            }

            let dials = shape.on_the_side(place, shape.dials);

            for _ in dials.filter(|_| version >= DIALS_SINCE) {
                let dial = client
                    .create_resource::<ZwpTabletPadDialV2, _, Self>(&self.handle, version, ())
                    .ok()?;

                group.dial(&dial);
                bound.dials.push(dial);
            }

            if side.modes > 1 {
                group.modes(side.modes);
            }

            group.done();
            bound.sides.push(group);
        }

        if let Some(path) = &shape.about.path {
            pad.path(path.display().to_string());
        }

        if shape.buttons > 0 {
            pad.buttons(shape.buttons);
        }

        pad.done();
        Some(bound)
    }

    fn a_tablet_seat_is_asked_for(&mut self, seat: ZwpTabletSeatV2) {
        for place in 0..self.tablets.plugged.len() {
            self.show_the_tablet(&seat, place);
        }

        for place in 0..self.tablets.styluses.len() {
            self.show_the_tool(&seat, place);
        }

        for place in 0..self.tablets.pads.len() {
            let had = self.tablets.pads[place].raws.len();

            self.show_the_pad(&seat, place);

            if self.tablets.pads[place].raws.len() > had {
                self.enter_with_the_pad(place, had);
            }
        }

        self.tablets.seats.push(seat);
    }

    fn set_the_cursor_of_a_tool(
        &mut self,
        tool: &ZwpTabletToolV2,
        number: u32,
        surface: Option<&WlSurface>,
        tip: Point,
    ) {
        let known = surface.and_then(|surface| surface.data::<SurfaceId>().copied());

        if let Some(surface) = known.and_then(|id| self.surfaces.get_mut(&id)) {
            let is_free = surface.role.is_none_or(|role| role == Role::Tool(number));

            if !is_free || surface.shell.is_some() {
                tool.post_error(
                    zwp_tablet_tool_v2::Error::Role,
                    "the surface is something else already",
                );
                return;
            }

            surface.role = Some(Role::Tool(number));
        }

        let look = known.map_or(Look::Nothing, |surface| Look::Surface { surface, tip });

        self.give_the_tool_a_look(tool, number, look);
    }

    pub(super) fn give_the_tool_a_look(&mut self, tool: &ZwpTabletToolV2, number: u32, look: Look) {
        let Some(stylus) = self.tablets.stylus_mut(number) else {
            return;
        };

        if !matches!(&stylus.way, Way::Program { raw, .. } if tool.id().same_client_as(&raw.id())) {
            return;
        }

        stylus.look = look;

        if self.tablets.leader == Some(number) {
            self.takes_the_look(look);
        }
    }

    pub(super) fn shift_the_looks_of_the_tools(&mut self, of: SurfaceId, by: Point) {
        for stylus in &mut self.tablets.styluses {
            if let Look::Surface { surface, tip } = &mut stylus.look
                && *surface == of
            {
                tip.x = tip.x.saturating_sub(by.x);
                tip.y = tip.y.saturating_sub(by.y);
            }
        }
    }

    pub(super) fn take_the_pointer_from_the_pen(&mut self) {
        if !self.tablets.leads_a_program() {
            self.tablets.leader = None;
            return;
        }

        self.tablets.leader = None;
        self.seat.look = Look::ARROW;
        self.has_the_pointer_moved = true;
        self.look_below_the_pointer(self.now.as_millis() as u32);
    }
}

impl Bound {
    fn tells(&self, pad: Pad, time: u32) {
        match pad {
            Pad::Button {
                number, is_pressed, ..
            } => {
                let state = if is_pressed {
                    PadButtonState::Pressed
                } else {
                    PadButtonState::Released
                };

                self.pad.button(time, number, state);
            }

            Pad::Ring {
                number,
                angle,
                is_a_finger,
                ..
            } => {
                let Some(ring) = self.rings.get(number as usize) else {
                    return;
                };

                if is_a_finger {
                    ring.source(RingSource::Finger);
                }

                match angle {
                    Some(degrees) => ring.angle(degrees),
                    None => ring.stop(),
                }

                ring.frame(time);
            }

            Pad::Strip {
                number, position, ..
            } => {
                let Some(strip) = self.strips.get(number as usize) else {
                    return;
                };

                strip.source(StripSource::Finger);

                match position {
                    Some(position) => strip.position(position.into()),
                    None => strip.stop(),
                }

                strip.frame(time);
            }

            Pad::Dial { number, by, .. } => {
                if let Some(dial) = self.dials.get(number as usize) {
                    dial.delta(by);
                    dial.frame(time);
                }
            }
        }
    }
}

const fn type_of(kind: ToolKind) -> Type {
    match kind {
        ToolKind::Pen => Type::Pen,
        ToolKind::Eraser => Type::Eraser,
        ToolKind::Brush => Type::Brush,
        ToolKind::Pencil => Type::Pencil,
        ToolKind::Airbrush => Type::Airbrush,
        ToolKind::Finger => Type::Finger,
        ToolKind::Mouse => Type::Mouse,
        ToolKind::Lens => Type::Lens,
    }
}

impl Dispatch<ZwpTabletManagerV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpTabletManagerV2,
        request: zwp_tablet_manager_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_tablet_manager_v2::Request::GetTabletSeat { tablet_seat, .. } = request {
            let seat = data.init(tablet_seat, ());

            shell.a_tablet_seat_is_asked_for(seat);
        }
    }
}

impl Dispatch<ZwpTabletSeatV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletSeatV2,
        _: zwp_tablet_seat_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, seat: &ZwpTabletSeatV2, (): &()) {
        shell.tablets.seats.retain(|known| known != seat);
    }
}

impl Dispatch<ZwpTabletV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletV2,
        _: zwp_tablet_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpTabletV2, (): &()) {
        for plugged_tablet in &mut shell.tablets.plugged {
            plugged_tablet.raws.retain(|(_, known)| known != raw);
        }
    }
}

impl Dispatch<ZwpTabletToolV2, u32> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        tool: &ZwpTabletToolV2,
        request: zwp_tablet_tool_v2::Request,
        number: &u32,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zwp_tablet_tool_v2::Request::SetCursor {
            surface,
            hotspot_x: x,
            hotspot_y: y,
            ..
        } = request
        {
            shell.set_the_cursor_of_a_tool(tool, *number, surface.as_ref(), Point { x, y });
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpTabletToolV2, number: &u32) {
        if let Some(stylus) = shell.tablets.stylus_mut(*number) {
            stylus.raws.retain(|(_, known)| known != raw);
        }
    }
}

impl Dispatch<ZwpTabletPadV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletPadV2,
        _: zwp_tablet_pad_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpTabletPadV2, (): &()) {
        for known in &mut shell.tablets.pads {
            known.raws.retain(|bound| bound.pad != *raw);
        }
    }
}

impl Dispatch<ZwpTabletPadGroupV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletPadGroupV2,
        _: zwp_tablet_pad_group_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwpTabletPadRingV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletPadRingV2,
        _: zwp_tablet_pad_ring_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwpTabletPadStripV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletPadStripV2,
        _: zwp_tablet_pad_strip_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwpTabletPadDialV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpTabletPadDialV2,
        _: zwp_tablet_pad_dial_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
