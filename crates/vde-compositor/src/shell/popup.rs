use std::{
    collections::{BTreeMap, HashMap, HashSet},
    iter, mem,
};

use vde_core::{Point, Rect, Size};
use vde_wm::{Placement, Rules, Toward, WindowId};
use wayland_protocols::xdg::shell::server::{
    xdg_popup::{self, XdgPopup},
    xdg_positioner::{self, Anchor, ConstraintAdjustment, Gravity, XdgPositioner},
    xdg_surface::{self, XdgSurface},
    xdg_wm_base::{self, XdgWmBase},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
};

use super::{
    Shell,
    parts::moved_by,
    styles::Hinge,
    surface::{Role, SurfaceId},
    window::Toplevel,
};

const DEEPEST: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Told {
    serial: u32,
    area: Rect,
}

#[derive(Debug, Default)]
pub struct Popups {
    ordered: BTreeMap<u64, Popup>,
    places: HashMap<SurfaceId, u64>,
    next: u64,
}

impl Popups {
    fn push(&mut self, popup: Popup) {
        let place = self.next;

        self.next += 1;
        self.places.insert(popup.surface, place);
        self.ordered.insert(place, popup);
    }

    fn remove(&mut self, id: SurfaceId) -> Option<Popup> {
        let place = self.places.remove(&id)?;

        self.ordered.remove(&place)
    }

    pub fn get(&self, id: SurfaceId) -> Option<&Popup> {
        let place = self.places.get(&id)?;

        self.ordered.get(place)
    }

    pub fn get_mut(&mut self, id: SurfaceId) -> Option<&mut Popup> {
        let place = self.places.get(&id)?;

        self.ordered.get_mut(place)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Popup> {
        self.ordered.values()
    }
}

#[derive(Debug)]
pub struct Popup {
    pub surface: SurfaceId,
    pub geometry: Option<Rect>,
    pub is_shown: bool,
    of: Option<SurfaceId>,
    raw: XdgPopup,
    shell: XdgSurface,
    base: Option<XdgWmBase>,
    rules: Rules,
    told: Vec<Told>,
    accepted: Option<Rect>,
    area: Rect,
    wants_the_keys: bool,
    is_over: bool,
}

impl Popup {
    pub fn accept(&mut self, serial: u32) -> bool {
        let Some(at) = self.told.iter().position(|told| told.serial == serial) else {
            return false;
        };

        self.accepted = Some(self.told[at].area);
        self.told.drain(..at);
        true
    }
}

impl Shell {
    pub(super) fn open_popup(
        &mut self,
        surface: SurfaceId,
        raw: XdgPopup,
        shell: XdgSurface,
        of: Option<&XdgSurface>,
        positioner: &XdgPositioner,
    ) {
        let rules = self.positions.get(positioner).copied().unwrap_or_default();
        let base = positioner.data::<XdgWmBase>().cloned();
        let parent = of
            .and_then(|of| of.data::<SurfaceId>().copied())
            .filter(|of| self.is_a_window(*of));

        let fault = if of.is_some() && parent.is_none() {
            Some((
                xdg_wm_base::Error::InvalidPopupParent,
                "a popup belongs to a window or another popup",
            ))
        } else if parent.is_some_and(|parent| self.popup_depth(parent) >= DEEPEST) {
            Some((
                xdg_wm_base::Error::InvalidPopupParent,
                "a popup is not nested past thirty-two",
            ))
        } else if rules.are_whole() {
            None
        } else {
            Some((
                xdg_wm_base::Error::InvalidPositioner,
                "a popup has a size and something it is beside",
            ))
        };

        if let Some((error, why)) = fault {
            if let Some(base) = base {
                base.post_error(error, why);
            }

            return;
        }

        self.popups.push(Popup {
            surface,
            geometry: None,
            is_shown: false,
            of: parent,
            raw,
            shell,
            base,
            rules,
            told: Vec::new(),
            accepted: None,
            area: Rect::default(),
            wants_the_keys: false,
            is_over: false,
        });
    }

    pub(super) fn settle_popup(&mut self, id: SurfaceId, geometry: Option<Rect>) {
        let has_a_picture = self.size_of(id).is_some();
        let Some(popup) = self.popup_mut(id).filter(|popup| !popup.is_over) else {
            return;
        };

        popup.geometry = geometry.or(popup.geometry);

        if popup.of.is_none() {
            if let Some(base) = &popup.base {
                base.post_error(
                    xdg_wm_base::Error::InvalidPopupParent,
                    "a popup is nowhere without a parent",
                );
            }

            return;
        }

        if !has_a_picture {
            if mem::replace(&mut popup.is_shown, false) {
                popup.told.clear();
                popup.accepted = None;
                self.dismiss_those_of(id);
                self.focus();
            } else if popup.told.is_empty() {
                self.tell_popup(id);
            }

            return;
        }

        let Some(area) = popup.accepted else {
            popup.shell.post_error(
                xdg_surface::Error::UnconfiguredBuffer,
                "a popup has a picture only after it was told its place",
            );
            return;
        };

        popup.area = area;

        let is_a_menu = popup.wants_the_keys;

        if !mem::replace(&mut popup.is_shown, true) {
            self.focus();

            if is_a_menu && self.is_of_a_part(id) {
                self.has_come(id);
            }
        }
    }

    pub(super) fn adjust_popups(&mut self) {
        let moved: Vec<SurfaceId> = self
            .popups
            .iter()
            .filter(|popup| popup.rules.is_reactive && popup.is_shown)
            .filter(|popup| popup.told.last().map(|told| told.area) != self.area_for(popup))
            .map(|popup| popup.surface)
            .collect();

        for popup in moved {
            self.tell_popup(popup);
        }
    }

    pub(super) fn dismiss_strays(&mut self) {
        let focused = self.desktop.focused().map(|window| window.id);
        let overlay = self
            .overlay()
            .filter(|overlay| !self.asking.waits(*overlay));
        let keeps_the_keys = self.prompt_that_has_the_keys().is_some();
        let open: HashSet<WindowId> = self.desktop.lowest_first().map(|open| open.id).collect();

        let strays: Vec<SurfaceId> = self
            .popups
            .iter()
            .rev()
            .filter(|popup| {
                let window = self.window_of(popup.surface);
                let is_of_a_part = self.is_of_a_part(popup.surface);

                let is_open = is_of_a_part || window.is_some_and(|window| open.contains(&window));
                let is_in_front = match overlay {
                    Some(overlay) => self.root_of(popup.surface) == overlay,
                    None => is_of_a_part || window == focused && !keeps_the_keys,
                };

                popup.wants_the_keys && (self.is_asleep() || !is_in_front)
                    || popup.is_shown && !is_open
            })
            .map(|popup| popup.surface)
            .collect();

        self.dismiss_all(strays);
    }

    pub(super) fn dismiss_menus(&mut self) {
        let menus: Vec<SurfaceId> = self
            .popups
            .iter()
            .rev()
            .filter(|popup| popup.wants_the_keys && popup.is_shown)
            .map(|popup| popup.surface)
            .collect();

        self.dismiss_all(menus);
    }

    pub(super) fn close_the_menus_of_parts(&mut self) -> bool {
        let is_open = self
            .menu()
            .is_some_and(|menu| self.is_of_a_part(menu.surface));

        if is_open {
            self.dismiss_menus();
            self.focus();
        }

        is_open
    }

    pub(super) fn close_popup(&mut self, id: SurfaceId) {
        if self.popups.get(id).is_none() {
            return;
        }

        self.dismiss_those_of(id);
        self.popups.remove(id);
        self.is_stale = true;
        self.focus();
        self.look_at_the_miniatures();
    }

    pub(super) fn dismiss_those_of(&mut self, id: SurfaceId) {
        let direct: Vec<SurfaceId> = self
            .popups
            .iter()
            .rev()
            .filter(|popup| popup.of == Some(id))
            .map(|popup| popup.surface)
            .collect();

        self.dismiss_all(direct.iter().copied());

        for popup in direct {
            if let Some(popup) = self.popup_mut(popup) {
                popup.of = None;
            }
        }
    }

    pub(super) fn menu(&self) -> Option<&Popup> {
        self.popups
            .iter()
            .rev()
            .find(|popup| popup.wants_the_keys && popup.is_shown)
    }

    pub(super) fn popup_mut(&mut self, id: SurfaceId) -> Option<&mut Popup> {
        self.popups.get_mut(id)
    }

    pub(super) fn origin_of(&self, id: SurfaceId) -> Option<Point> {
        let mut origin = Point::default();
        let mut root = id;

        for id in self.lineage(id) {
            root = id;

            if let Some(popup) = self.popup(id) {
                origin.x = origin.x.saturating_add(popup.area.origin.x);
                origin.y = origin.y.saturating_add(popup.area.origin.y);
            }
        }

        let root = self
            .origin_of_a_window(root)
            .or_else(|| self.origin_of_a_part(root))
            .or_else(|| self.origin_of_the_loose(root))?;

        Some(Point {
            x: origin.x.saturating_add(root.x),
            y: origin.y.saturating_add(root.y),
        })
    }

    pub(super) fn what_it_is_beside(&self, popup: &Popup) -> Option<Point> {
        let parent = self.origin_of(popup.of?)?;
        let origin = self.origin_of(popup.surface)?;

        let beside = popup.rules.beside();
        let Size { width, height } = popup.area.size;

        Some(Point {
            x: (parent.x + beside.origin.x + beside.size.width / 2)
                .clamp(origin.x, origin.x + width.max(0)),
            y: (parent.y + beside.origin.y + beside.size.height / 2)
                .clamp(origin.y, origin.y + height.max(0)),
        })
    }

    pub(super) fn hinge_of(&self, popup: &Popup, area: Rect, screen: Rect) -> Option<Hinge> {
        let beside = popup.rules.beside();
        let is_a_button = beside.size.width > 1 && beside.size.height > 1;

        if !is_a_button || !self.is_a_panel(popup.of?) {
            return None;
        }

        self.hinge_at(area, moved_by(beside, self.origin_of(popup.of?)?), screen)
    }

    fn origin_of_a_window(&self, id: SurfaceId) -> Option<Point> {
        let window = self.window_at(id)?;

        self.desktop
            .lowest_first()
            .find(|open| open.id == window)
            .map(|open| {
                let shown = self.as_it_is_shown(open);
                let Point { x, y } = Some(&shown)
                    .filter(|shown| shown.placement == Placement::Fullscreen)
                    .and_then(|shown| self.where_a_window_lies(shown))
                    .unwrap_or_else(|| self.area_of_window(&shown))
                    .origin;
                let bar = self.toplevels.get(&window).map_or(0, Toplevel::bar);

                Point {
                    x,
                    y: y.saturating_add(bar),
                }
            })
    }

    pub(super) fn root_of(&self, id: SurfaceId) -> SurfaceId {
        let whole = self.above(id).last().copied().unwrap_or(id);

        self.lineage(whole).last().unwrap_or(whole)
    }

    pub(super) fn window_without_its_menus(&self, id: SurfaceId) -> Option<WindowId> {
        let whole = self.above(id).last().copied().unwrap_or(id);

        self.window_at(whole).or_else(|| self.window_framed_by(id))
    }

    pub(super) fn is_of_a_part(&self, id: SurfaceId) -> bool {
        self.origin_of_a_part(self.root_of(id)).is_some()
    }

    pub(super) fn give_to_a_part(&mut self, popup: &XdgPopup, part: SurfaceId) {
        let Some(id) = popup.data::<SurfaceId>().copied() else {
            return;
        };

        let is_free = self
            .popup(id)
            .is_some_and(|popup| popup.of.is_none() && popup.told.is_empty());

        if !is_free {
            if let Some(base) = self.popup(id).and_then(|popup| popup.base.as_ref()) {
                base.post_error(
                    xdg_wm_base::Error::InvalidPopupParent,
                    "the popup has a parent already",
                );
            }

            return;
        }

        let above = self.popup_depth(part);
        let is_too_deep = above > 0 && above + self.depth_below(id) > DEEPEST;
        let is_cycle = self.lineage(part).any(|ancestor| ancestor == id);

        if is_cycle || is_too_deep {
            if let Some(base) = self.popup(id).and_then(|popup| popup.base.as_ref()) {
                base.post_error(
                    xdg_wm_base::Error::InvalidPopupParent,
                    "a popup is not nested past thirty-two",
                );
            }

            return;
        }

        if let Some(popup) = self.popup_mut(id) {
            popup.of = Some(part);
        }
    }

    pub(super) fn window_of(&self, id: SurfaceId) -> Option<WindowId> {
        self.window_at(self.root_of(id))
            .or_else(|| self.window_framed_by(id))
    }

    pub(super) fn window_typed_within(&self, id: SurfaceId) -> Option<WindowId> {
        self.lineage(self.root_of(id))
            .find_map(|id| self.window_of(id))
    }

    fn window_at(&self, root: SurfaceId) -> Option<WindowId> {
        match self.surfaces.get(&root)?.role {
            Some(Role::Toplevel { window }) => Some(window),
            _ => None,
        }
    }

    pub(super) fn is_the_picture_of_a_window(&self, id: SurfaceId) -> bool {
        self.window_at(id).is_some()
    }

    pub(super) fn geometry_of_a_popup(&self, id: SurfaceId) -> Option<Rect> {
        self.popup(id)?.geometry
    }

    fn is_a_window(&self, id: SurfaceId) -> bool {
        self.popup(id).is_some()
            || self
                .window_at(id)
                .is_some_and(|window| self.toplevels.contains_key(&window))
    }

    fn lineage(&self, id: SurfaceId) -> impl Iterator<Item = SurfaceId> {
        iter::successors(Some(id), |id| self.popup(*id)?.of)
    }

    fn popup_depth(&self, id: SurfaceId) -> usize {
        self.lineage(id)
            .take_while(|id| self.popup(*id).is_some())
            .count()
    }

    fn depth_below(&self, root: SurfaceId) -> usize {
        let mut children: HashMap<SurfaceId, Vec<SurfaceId>> = HashMap::new();

        for popup in self.popups.iter() {
            if let Some(of) = popup.of {
                children.entry(of).or_default().push(popup.surface);
            }
        }

        let mut stack = vec![(root, 1)];
        let mut deepest = 1;

        while let Some((node, depth)) = stack.pop() {
            deepest = deepest.max(depth);

            if let Some(below) = children.get(&node) {
                stack.extend(below.iter().map(|child| (*child, depth + 1)));
            }
        }

        deepest
    }

    fn popup(&self, id: SurfaceId) -> Option<&Popup> {
        self.popups.get(id)
    }

    pub(super) fn dismiss(&mut self, id: SurfaceId) {
        self.dismiss_all(iter::once(id));
    }

    pub(super) fn dismiss_all(&mut self, ids: impl IntoIterator<Item = SurfaceId>) {
        let targets: HashSet<SurfaceId> = ids.into_iter().collect();

        if targets.is_empty() {
            return;
        }

        let over: Vec<SurfaceId> = self
            .popups
            .iter()
            .rev()
            .map(|popup| popup.surface)
            .filter(|popup| self.lineage(*popup).any(|above| targets.contains(&above)))
            .collect();

        for popup in over {
            if let Some(popup) = self.popup_mut(popup)
                && !mem::replace(&mut popup.is_over, true)
            {
                popup.is_shown = false;
                popup.wants_the_keys = false;
                popup.raw.popup_done();
            }
        }

        self.is_stale = true;
        self.look_at_the_miniatures();
    }

    fn area_for(&self, popup: &Popup) -> Option<Rect> {
        let of = popup.of?;
        let parent = self.origin_of(of)?;
        let is_of_a_part = self.is_of_a_part(of);
        let beside = popup.rules.beside();

        let middle = Point {
            x: parent
                .x
                .saturating_add(beside.origin.x)
                .saturating_add(beside.size.width / 2),
            y: parent
                .y
                .saturating_add(beside.origin.y)
                .saturating_add(beside.size.height / 2),
        };
        let free = self
            .screens
            .iter()
            .find(|screen| screen.area.holds(middle))
            .map_or_else(
                || self.free_at_home(),
                |screen| {
                    let free = self.free_on(screen);
                    let kept = screen.area.inset(self.kept_from_the_edge(of, beside));

                    free.shared_with(&kept)
                        .filter(|_| is_of_a_part)
                        .unwrap_or(free)
                },
            );

        Some(popup.rules.area(parent, free))
    }

    fn kept_from_the_edge(&self, part: SurfaceId, beside: Rect) -> i32 {
        const AWAY: i32 = 6;

        let floats = self
            .parts
            .iter()
            .find(|known| known.surface == part)
            .map_or(0, |known| known.bearing.floats);

        if self.grows_out_of_its_panel(part, beside) {
            0
        } else {
            AWAY.max(floats)
        }
    }

    fn grows_out_of_its_panel(&self, part: SurfaceId, beside: Rect) -> bool {
        let Some(size) = self.size_of(part).filter(|_| self.is_a_panel(part)) else {
            return false;
        };

        let covers_its_height = beside.origin.y == 0 && beside.size.height == size.height;
        let covers_its_width = beside.origin.x == 0 && beside.size.width == size.width;

        covers_its_height || covers_its_width
    }

    fn tell_popup(&mut self, id: SurfaceId) {
        let area = self.popup(id).and_then(|popup| self.area_for(popup));
        let Some(area) = area else {
            self.dismiss(id);
            return;
        };
        let serial = self.next_serial();

        self.tell_likely_scale(id);

        if let Some(popup) = self.popup_mut(id) {
            popup.raw.configure(
                area.origin.x,
                area.origin.y,
                area.size.width,
                area.size.height,
            );
            popup.shell.configure(serial);
            popup.told.push(Told { serial, area });
        }
    }

    fn give_the_keys_to(&mut self, id: SurfaceId) {
        let Some(popup) = self.popup(id).filter(|popup| !popup.is_over) else {
            return;
        };

        if popup.is_shown {
            popup.raw.post_error(
                xdg_popup::Error::InvalidGrab,
                "a popup asks for the keys before it is shown",
            );
            return;
        }

        let window = self.window_of(id);
        let is_in_front = window.is_some()
            && window == self.desktop.focused().map(|window| window.id)
            || self.is_of_a_part(id);
        let is_focused = is_in_front && !self.is_asleep();
        let is_of_a_menu = popup
            .of
            .and_then(|of| self.popup(of))
            .is_none_or(|parent| parent.wants_the_keys);

        if !is_focused || !is_of_a_menu {
            self.dismiss(id);
        } else if let Some(popup) = self.popup_mut(id) {
            popup.wants_the_keys = true;
        }
    }
}

impl Dispatch<XdgPositioner, XdgWmBase> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgPositioner,
        request: xdg_positioner::Request,
        _: &XdgWmBase,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let rules = shell.positions.entry(raw.clone()).or_default();
        let is_sound = match request {
            xdg_positioner::Request::SetSize { width, height } => {
                (rules.across.length, rules.down.length) = (width, height);
                width > 0 && height > 0
            }

            xdg_positioner::Request::SetAnchorRect {
                x,
                y,
                width,
                height,
            } => {
                (rules.across.beside, rules.down.beside) = (x, y);
                (rules.across.beside_length, rules.down.beside_length) = (width, height);
                width >= 0 && height >= 0
            }

            xdg_positioner::Request::SetAnchor { anchor } => {
                let sides = sides(match anchor {
                    WEnum::Value(Anchor::None) => Some(Gravity::None),
                    WEnum::Value(anchor) => Gravity::try_from(u32::from(anchor)).ok(),
                    WEnum::Unknown(_) => None,
                });

                (rules.across.anchor, rules.down.anchor) = sides.unwrap_or_default();
                sides.is_some()
            }

            xdg_positioner::Request::SetGravity { gravity } => {
                let sides = sides(gravity.into_result().ok());

                (rules.across.gravity, rules.down.gravity) = sides.unwrap_or_default();
                sides.is_some()
            }

            xdg_positioner::Request::SetConstraintAdjustment {
                constraint_adjustment: WEnum::Value(adjustment),
            } => {
                rules.across.flips = adjustment.contains(ConstraintAdjustment::FlipX);
                rules.across.slides = adjustment.contains(ConstraintAdjustment::SlideX);
                rules.across.shrinks = adjustment.contains(ConstraintAdjustment::ResizeX);
                rules.down.flips = adjustment.contains(ConstraintAdjustment::FlipY);
                rules.down.slides = adjustment.contains(ConstraintAdjustment::SlideY);
                rules.down.shrinks = adjustment.contains(ConstraintAdjustment::ResizeY);
                true
            }

            xdg_positioner::Request::SetOffset { x, y } => {
                (rules.across.offset, rules.down.offset) = (x, y);
                true
            }

            xdg_positioner::Request::SetReactive => {
                rules.is_reactive = true;
                true
            }

            _ => true,
        };

        if !is_sound {
            raw.post_error(
                xdg_positioner::Error::InvalidInput,
                "a popup is not placed by that",
            );
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &XdgPositioner, _: &XdgWmBase) {
        shell.positions.remove(raw);
    }
}

fn sides(gravity: Option<Gravity>) -> Option<(Toward, Toward)> {
    Some(match gravity? {
        Gravity::None => (Toward::Middle, Toward::Middle),
        Gravity::Top => (Toward::Middle, Toward::Start),
        Gravity::Bottom => (Toward::Middle, Toward::End),
        Gravity::Left => (Toward::Start, Toward::Middle),
        Gravity::Right => (Toward::End, Toward::Middle),
        Gravity::TopLeft => (Toward::Start, Toward::Start),
        Gravity::BottomLeft => (Toward::Start, Toward::End),
        Gravity::TopRight => (Toward::End, Toward::Start),
        Gravity::BottomRight => (Toward::End, Toward::End),
        _ => return None,
    })
}

impl Dispatch<XdgPopup, SurfaceId> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &XdgPopup,
        request: xdg_popup::Request,
        id: &SurfaceId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_popup::Request::Grab { .. } => shell.give_the_keys_to(*id),

            xdg_popup::Request::Reposition { positioner, token } => {
                let rules = shell
                    .positions
                    .get(&positioner)
                    .copied()
                    .unwrap_or_default();

                if !rules.are_whole() {
                    if let Some(base) = positioner.data::<XdgWmBase>() {
                        base.post_error(
                            xdg_wm_base::Error::InvalidPositioner,
                            "a popup has a size and something it is beside",
                        );
                    }

                    return;
                }

                if let Some(popup) = shell.popup_mut(*id).filter(|popup| !popup.is_over) {
                    popup.rules = rules;
                    raw.repositioned(token);
                    shell.tell_popup(*id);
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &XdgPopup, id: &SurfaceId) {
        if shell.popup(*id).is_some_and(|popup| popup.raw == *raw) {
            shell.close_popup(*id);
        }
    }
}
