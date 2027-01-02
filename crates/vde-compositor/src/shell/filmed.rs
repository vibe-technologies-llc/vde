use vde_core::{Point, Rect};
use vde_protocol::server::{
    vde_film_frame_v1::{self, VdeFilmFrameV1},
    vde_film_frames_v1::{self, VdeFilmFramesV1},
};
use vde_wm::WindowId;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
};

use super::{Shell, carried::Fade, offering::Audience, toplevels::identifier_of};

const LASTS: u32 = 200;

#[derive(Clone, Debug)]
pub(super) enum Around {
    Part { screen: String, part: Rect },
    Window(WindowId),
    Nothing,
}

#[derive(Debug)]
pub struct FilmFrame {
    raw: Option<VdeFilmFrameV1>,
    around: Around,
    fade: Fade,
}

impl Shell {
    pub fn frames_on(&self, screen: &str) -> Vec<(Rect, f32)> {
        if self.is_locked() {
            return Vec::new();
        }

        self.film_frames
            .iter()
            .filter_map(|frame| {
                let part = self.framed_on(screen, &frame.around)?;

                Some((part, frame.fade.at(self.seen_at())))
            })
            .collect()
    }

    fn framed_on(&self, screen: &str, around: &Around) -> Option<Rect> {
        match around {
            Around::Part { screen: on, part } => (on == screen).then_some(*part),
            Around::Window(window) => self.window_in_the_open_on(screen, *window),
            Around::Nothing => None,
        }
    }

    fn window_in_the_open_on(&self, screen: &str, id: WindowId) -> Option<Rect> {
        if self.overview.is_some() {
            return None;
        }

        let screen = self
            .screens
            .iter()
            .find(|known| known.shown.name == screen)?;
        let mut from_there = self
            .desktop
            .lowest_first()
            .skip_while(|window| window.id != id);

        let area = self.area_of_window(from_there.next()?);
        let family = self.desktop.head_of(id);

        let is_covered = from_there.any(|above| {
            self.desktop.head_of(above.id) != family && self.area_of_window(above).meets(&area)
        });
        let is_in_the_open = !is_covered && area.meets(&screen.area) && area != screen.area;

        is_in_the_open.then(|| {
            screen.shown.scale.area(Rect {
                origin: Point {
                    x: area.origin.x.saturating_sub(screen.area.origin.x),
                    y: area.origin.y.saturating_sub(screen.area.origin.y),
                },
                ..area
            })
        })
    }

    pub(super) fn is_a_film_frame_on(&self, screen: &str) -> bool {
        self.film_frames
            .iter()
            .any(|frame| self.framed_on(screen, &frame.around).is_some())
    }

    pub(super) fn is_a_film_frame_fading(&self) -> bool {
        self.film_frames
            .iter()
            .any(|frame| !frame.fade.is_over(self.now))
    }

    pub(super) fn around_the_window_called(&self, window: &str) -> Around {
        self.toplevels
            .keys()
            .copied()
            .find(|known| identifier_of(*known) == window)
            .map_or(Around::Nothing, Around::Window)
    }

    fn frame_what_is_filmed(&mut self, raw: VdeFilmFrameV1, around: Around) {
        self.film_frames.push(FilmFrame {
            raw: Some(raw),
            around,
            fade: Fade {
                from: 0.0,
                to: 1.0,
                began: self.now,
                lasts: self.moving.lasts(LASTS),
            },
        });
        self.is_stale = true;
    }

    pub(super) fn forget_the_film_frames_once_unseen(&mut self) {
        let now = self.now;
        let before = self.film_frames.len();

        self.film_frames
            .retain(|frame| frame.raw.is_some() || !frame.fade.is_over(now));
        self.is_stale |= self.film_frames.len() != before;
    }
}

impl GlobalDispatch<VdeFilmFramesV1, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeFilmFramesV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(new, ());
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeFilmFramesV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &VdeFilmFramesV1,
        request: vde_film_frames_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let (id, around) = match request {
            vde_film_frames_v1::Request::GetFrame {
                id,
                screen,
                x,
                y,
                width,
                height,
            } => {
                let part = Rect::new(x, y, width, height);

                (id, Around::Part { screen, part })
            }

            vde_film_frames_v1::Request::GetFrameOfAWindow { id, window } => {
                (id, shell.around_the_window_called(&window))
            }

            vde_film_frames_v1::Request::GetFilm { id, kind, program } => {
                let made = data.init(id, ());

                shell.is_told_what_a_film_is_for(made, client, (kind, program));
                return;
            }

            _ => return,
        };
        let made = data.init(id, ());

        shell.frame_what_is_filmed(made, around);
    }
}

impl Dispatch<VdeFilmFrameV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &VdeFilmFrameV1,
        _: vde_film_frame_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeFilmFrameV1, (): &()) {
        let now = shell.now;
        let lasts = shell.moving.lasts(LASTS);

        let gone = shell
            .film_frames
            .iter_mut()
            .find(|frame| frame.raw.as_ref() == Some(raw));

        if let Some(frame) = gone {
            frame.raw = None;
            frame.fade = Fade {
                from: frame.fade.at(now),
                to: 0.0,
                began: now,
                lasts,
            };
            shell.is_stale = true;
        }
    }
}
