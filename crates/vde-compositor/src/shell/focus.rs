use std::time::Duration;

use vde_core::{Point, Rect};
use vde_protocol::server::vde_focus_v1::{self, VdeFocusV1};
use vde_wm::Placement;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{Piece, Shell, Subject};

const CLICK_GRACE: Duration = Duration::from_millis(350);
const MOST_EXTENT: i32 = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportedFocus {
    pub area: Rect,
    pub serial: u64,
}

#[derive(Debug, Default)]
pub struct Focus {
    listener: Option<VdeFocusV1>,
    is_wanted: bool,
    reported: Option<ReportedFocus>,
    serial: u64,
    clicked_at: Option<Duration>,
}

impl Focus {
    pub fn is_heard_by(&mut self, raw: VdeFocusV1) {
        raw.wanted(u32::from(self.is_wanted));
        self.listener = Some(raw);
    }

    pub fn wants(&mut self, is_wanted: bool) {
        if self.is_wanted == is_wanted {
            return;
        }

        self.is_wanted = is_wanted;

        if !is_wanted {
            self.reported = None;
        }

        if let Some(listener) = &self.listener {
            listener.wanted(u32::from(is_wanted));
        }
    }

    pub fn forget_the_report(&mut self) {
        self.reported = None;
    }

    pub const fn clicked(&mut self, at: Duration) {
        self.clicked_at = Some(at);
    }

    pub const fn keyed(&mut self) {
        self.clicked_at = None;
    }

    pub const fn reported(&self) -> Option<ReportedFocus> {
        self.reported
    }

    fn was_clicked_just_now(&self, now: Duration) -> bool {
        self.clicked_at
            .is_some_and(|at| now.saturating_sub(at) <= CLICK_GRACE)
    }
}

impl Shell {
    pub fn wants_the_focus(&mut self, is_wanted: bool) {
        self.focus.wants(is_wanted);
    }

    pub const fn reported_focus(&self) -> Option<ReportedFocus> {
        self.focus.reported()
    }

    fn focused_window_for(&self, process: i32) -> Option<(Point, Rect, bool)> {
        let surface = self.seat.typed_into?;
        let root = self.root_of(surface);

        if let Some(window_id) = self.window_of(root) {
            let raw = &self.surfaces.get(&root)?.raw;
            let is_x11 = self.x11.is_of_the_server(raw);
            let owner = if is_x11 {
                self.x11.process_of(window_id)?
            } else {
                self.process_of(root)?
            };

            if owner != process {
                return None;
            }

            let window = self.desktop.window(window_id)?;
            let toplevel = self.toplevels.get(&window_id)?;
            let whole = self.where_a_window_lies(window)?;

            let lies = (window.placement == Placement::Arranged)
                .then(|| self.area_of_window(window))
                .filter(|place| !place.contains(&whole))
                .and_then(|place| whole.shared_with(&place))
                .unwrap_or(whole);
            let picture = Rect {
                origin: self.picture_stays_at(window, whole),
                size: self.size_drawn(toplevel).unwrap_or(whole.size),
            };

            let bounds = picture.shared_with(&lies)?;

            return Some((picture.origin, bounds, is_x11));
        }

        if self.process_of(surface)? != process {
            return None;
        }

        let area = self
            .placed_of(Subject::AllAtRest)
            .into_iter()
            .find(|placed| placed.surface == surface && placed.piece == Piece::Picture)?
            .area;

        Some((area.origin, area, false))
    }

    fn accepts_the_focus(&mut self, process: i32, x: i32, y: i32, width: i32, height: i32) {
        if !self.focus.is_wanted || self.focus.was_clicked_just_now(self.now) {
            return;
        }

        let is_valid = process > 0
            && width > 0
            && height > 0
            && (-MOST_EXTENT..=MOST_EXTENT).contains(&x)
            && (-MOST_EXTENT..=MOST_EXTENT).contains(&y)
            && width <= MOST_EXTENT
            && height <= MOST_EXTENT;

        if !is_valid {
            return;
        }

        let Some((origin, bounds, is_x11)) = self.focused_window_for(process) else {
            return;
        };

        let relative = if is_x11 {
            let density = self
                .seat
                .typed_into
                .and_then(|surface| self.surfaces.get(&self.root_of(surface)))
                .map(|surface| self.x11.density_for(&surface.raw));

            match density {
                Some(density) => density.within(Rect::new(x, y, width, height)),
                None => Rect::new(x, y, width, height),
            }
        } else {
            Rect::new(x, y, width, height)
        };

        let Some(left) = origin.x.checked_add(relative.origin.x) else {
            return;
        };
        let Some(top) = origin.y.checked_add(relative.origin.y) else {
            return;
        };

        let on_screen = Rect::new(left, top, relative.size.width, relative.size.height);
        let Some(cut) = on_screen.shared_with(&bounds) else {
            return;
        };

        if cut.size.width <= 0 || cut.size.height <= 0 {
            return;
        }

        self.focus.serial = self.focus.serial.wrapping_add(1);
        self.focus.reported = Some(ReportedFocus {
            area: cut,
            serial: self.focus.serial,
        });
    }
}

impl Dispatch<VdeFocusV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeFocusV1,
        request: vde_focus_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let is_the_listener = shell
            .focus
            .listener
            .as_ref()
            .is_some_and(|listener| *listener == *raw);

        if !is_the_listener {
            return;
        }

        if let vde_focus_v1::Request::Focused {
            process,
            x,
            y,
            width,
            height,
        } = request
        {
            shell.accepts_the_focus(process, x, y, width, height);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeFocusV1, (): &()) {
        let is_the_listener = shell
            .focus
            .listener
            .as_ref()
            .is_some_and(|listener| *listener == *raw);

        if is_the_listener {
            shell.focus.listener = None;
            shell.focus.reported = None;
        }
    }
}
