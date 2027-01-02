use std::{collections::HashMap, time::Duration};

use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_unanswering_v1::{self, VdeUnansweringV1};
use vde_wm::{Placement, Window, WindowId};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{
    Placed, Shell,
    answering::Stands,
    carried::Fade,
    frames::{Piece, Round},
    seat::Grab,
    surface::SurfaceId,
    toplevels::identifier_of,
};
use crate::words;

#[derive(Clone, Copy, Debug)]
struct Veil {
    fade: Fade,
    is_pale: bool,
    left_at: Option<Rect>,
    pressed: u32,
}

#[derive(Debug, Default)]
pub struct Veils {
    of: HashMap<WindowId, Veil>,
    asked: HashMap<WindowId, Duration>,
    asker: Option<VdeUnansweringV1>,
}

impl Shell {
    pub(super) fn is_veiled(&self, window: WindowId) -> bool {
        self.veils
            .of
            .get(&window)
            .is_some_and(|veil| veil.left_at.is_none())
    }

    pub(super) fn is_or_was_veiled(&self, window: WindowId) -> bool {
        self.veils.of.contains_key(&window)
    }

    pub(super) fn is_a_veil_below(&self, frame: SurfaceId) -> bool {
        !self.veils.of.is_empty()
            && self
                .window_framed_by(frame)
                .is_some_and(|window| self.is_veiled(window))
    }

    pub(super) fn is_of_a_veiled_window(&self, surface: SurfaceId) -> bool {
        !self.veils.of.is_empty()
            && self
                .window_of(surface)
                .is_some_and(|window| self.is_veiled(window))
    }

    pub(super) fn is_a_veil_fading(&self) -> bool {
        self.veils
            .of
            .values()
            .any(|veil| !veil.fade.is_over(self.now))
    }

    pub(super) fn size_while_veiled(&self, window: &Window) -> Option<Size> {
        let veil = self.veils.of.get(&window.id)?;

        Some(
            veil.left_at
                .map_or_else(|| self.area_of_window(window).size, |left_at| left_at.size),
        )
    }

    pub(super) fn says_how_it_stands(&self, window: WindowId, title: &str) -> String {
        match self.stands(window) {
            Stands::Answers => title.to_owned(),
            Stands::Hangs => words::not_responding(title),
            Stands::IsPaused => words::paused(title),
        }
    }

    pub(super) fn veil_those_that_hang(&mut self) {
        let hang: Vec<WindowId> = self
            .toplevels
            .iter()
            .filter(|(window, toplevel)| toplevel.is_tried && self.is_silent(**window))
            .filter(|(window, _)| self.desktop.window(**window).is_some())
            .map(|(window, _)| *window)
            .collect();
        let answer: Vec<WindowId> = self
            .veils
            .of
            .keys()
            .copied()
            .filter(|window| self.is_veiled(*window) && !hang.contains(window))
            .collect();

        for window in answer {
            self.unveil(window);
        }

        for window in hang {
            if !self.is_veiled(window) {
                self.veil(window);
            }
        }
    }

    fn veil(&mut self, window: WindowId) {
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };

        toplevel.has_hung = true;

        let surface = toplevel.surface;
        let asked = toplevel.asked.filter(|_| toplevel.is_resized);

        let from = self.share_of_the_veil(window);

        self.veils.of.insert(
            window,
            Veil {
                fade: self.fades_over(from, 1.0),
                is_pale: self.is_unanswering(window),
                left_at: None,
                pressed: 0,
            },
        );

        self.dismiss_the_menus_of(window);
        self.give_up_what_is_dragged_from(surface);

        if let Some(asked) = asked {
            self.is_as_large_as_asked(window, asked);
        }

        self.moving.are_there_at_once([window]);
        self.looks_below_anew();
    }

    fn unveil(&mut self, window: WindowId) {
        let lies = self
            .desktop
            .window(window)
            .and_then(|known| self.where_a_window_lies(&self.as_it_is_shown(known)));
        let from = self.share_of_the_veil(window);
        let fade = self.fades_over(from, 0.0);

        if let Some(veil) = self.veils.of.get_mut(&window) {
            veil.fade = fade;
            veil.left_at = Some(lies.unwrap_or_default());
        }

        self.moving.are_there_at_once([window]);
        self.tell(window);
        self.looks_below_anew();
    }

    fn looks_below_anew(&mut self) {
        self.is_stale = true;
        self.focus();
        self.look_below_the_pointer(self.now.as_millis() as u32);
        self.look_at_the_frame();
    }

    fn fades_over(&self, from: f32, to: f32) -> Fade {
        const LASTS: u32 = 200;

        Fade {
            from,
            to,
            began: self.begins_now(),
            lasts: self.moving.lasts(LASTS),
        }
    }

    fn share_of_the_veil(&self, window: WindowId) -> f32 {
        self.veils
            .of
            .get(&window)
            .map_or(0.0, |veil| veil.fade.at(self.seen_at()))
    }

    pub(super) fn forget_the_veils_that_are_gone(&mut self) {
        let (now, before) = (self.now, self.veils.of.len());

        self.veils
            .of
            .retain(|_, veil| veil.left_at.is_none() || !veil.fade.is_over(now));
        self.is_stale |= self.veils.of.len() != before;
    }

    pub(super) fn veils_without(&mut self, gone: WindowId) {
        self.veils.of.remove(&gone);
        self.veils.asked.remove(&gone);
        self.close_what_hangs_at(gone);
    }

    pub(super) fn is_as_large_as_asked(&mut self, window: WindowId, size: Size) {
        let held = match self.grabs() {
            Some(Grab::Resizes {
                window: held,
                edges,
                from,
                ..
            }) if held == window => Some((edges, from)),
            _ => None,
        };

        let Some(known) = self.desktop.window(window).copied() else {
            return;
        };

        if known.placement != Placement::Floating || !self.is_veiled(window) {
            return;
        }

        let origin = held.map_or(known.floating.origin, |(edges, from)| {
            edges.origin(from, size)
        });

        self.desktop.lies_at(window, Rect { origin, size });
        self.is_stale = true;
    }

    fn dismiss_the_menus_of(&mut self, window: WindowId) {
        let open: Vec<SurfaceId> = self
            .popups
            .iter()
            .rev()
            .map(|popup| popup.surface)
            .filter(|popup| self.window_of(*popup) == Some(window))
            .collect();

        for popup in open {
            self.dismiss(popup);
        }
    }

    pub(super) fn is_pressed_in_vain(&mut self) {
        const AGAIN_AND_AGAIN: u32 = 3;

        let pressed = self
            .seat
            .pointed_at
            .filter(|frame| self.is_a_veil_below(*frame))
            .and_then(|frame| self.window_framed_by(frame));
        let Some((window, veil)) =
            pressed.and_then(|window| Some((window, self.veils.of.get_mut(&window)?)))
        else {
            return;
        };

        veil.pressed += 1;

        let is_asked_about = veil.pressed >= AGAIN_AND_AGAIN;

        if let Some(surface) = self.toplevels.get(&window).map(|known| known.surface) {
            self.feel_the_pulse_of(surface);
        }

        if is_asked_about && self.is_silent(window) {
            self.asks_whether_to_end(window);
        }
    }

    pub(super) fn ask_about_those_asked_to_close(&mut self) {
        let asked: Vec<WindowId> = self
            .toplevels
            .iter()
            .filter(|(_, toplevel)| toplevel.is_asked_to_close)
            .map(|(window, _)| *window)
            .filter(|window| self.stands(*window) != Stands::Answers)
            .collect();

        for window in asked {
            if let Some(toplevel) = self.toplevels.get_mut(&window) {
                toplevel.is_asked_to_close = false;
            }

            self.asks_whether_to_end(window);
        }
    }

    fn asks_whether_to_end(&mut self, window: WindowId) {
        const IS_THERE_WITHIN: Duration = Duration::from_secs(2);

        let is_in_sight = self
            .desktop
            .window(window)
            .is_some_and(|known| self.desktop.is_seen(known));

        if !is_in_sight {
            self.bring(window);
        }

        let was_just_asked = self
            .veils
            .asked
            .get(&window)
            .is_some_and(|asked| self.now < *asked + IS_THERE_WITHIN);

        if self.asking.hangs_at(window) || was_just_asked {
            return;
        }

        let (Some(asker), Some(toplevel)) = (&self.veils.asker, self.toplevels.get(&window)) else {
            return;
        };
        let is_paused = self.stands(window) == Stands::IsPaused;

        asker.asks(
            identifier_of(window),
            toplevel.app_id.clone(),
            toplevel.title.clone(),
            is_paused.into(),
        );
        self.veils.asked.insert(window, self.now);
    }

    pub(super) fn is_answered_about(&mut self, window: WindowId) {
        self.veils.asked.remove(&window);

        if let Some(veil) = self.veils.of.get_mut(&window) {
            veil.pressed = 0;
        }
    }

    pub(super) fn is_silent(&self, window: WindowId) -> bool {
        self.stands(window) != Stands::Answers
    }

    pub(super) fn window_told_apart_by(&self, identifier: &str) -> Option<WindowId> {
        self.toplevels
            .keys()
            .copied()
            .find(|window| identifier_of(*window) == identifier)
    }

    pub(super) fn asks_about_those_that_hang(&mut self, asker: VdeUnansweringV1) {
        self.veils.asker = Some(asker);
        self.veils.asked.clear();
    }

    pub(super) fn place_the_veil(
        &self,
        window: &Window,
        (lies, round): (Rect, Round),
        placed: &mut Vec<Placed>,
    ) {
        let (Some(toplevel), Some(veil)) = (
            self.toplevels.get(&window.id),
            self.veils.of.get(&window.id),
        ) else {
            return;
        };

        placed.push(Placed {
            opacity: if veil.is_pale {
                self.share_of_the_veil(window.id)
            } else {
                0.0
            },
            ..Placed::of_a_frame(toplevel.frame, Piece::Veil, lies, round)
        });
    }

    pub(super) fn clearness_of_what_says_that_it_hangs(&self, window: WindowId) -> f32 {
        self.share_of_the_veil(window)
    }

    pub(super) fn picture_stays_at(&self, window: &Window, lies: Rect) -> Point {
        let fills = self
            .desktop
            .window(window.id)
            .filter(|known| known.placement == Placement::Fullscreen)
            .filter(|_| self.is_or_was_veiled(window.id))
            .and_then(|known| self.screen_below(known.floating));

        fills.map_or(lies.origin, |screen| screen.area.origin)
    }
}

impl Dispatch<VdeUnansweringV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeUnansweringV1,
        request: vde_unanswering_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let vde_unanswering_v1::Request::End { window } = request
            && let Some(window) = shell.window_told_apart_by(&window)
            && shell.is_silent(window)
        {
            shell.end(window);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeUnansweringV1, (): &()) {
        shell.veils.asker.take_if(|known| known == raw);
    }
}
