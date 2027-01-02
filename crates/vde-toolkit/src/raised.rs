use std::time::{Duration, Instant};

use vde_core::{Edge, Point, Secret, Size};
use vde_render::{Framed, Renderer};
use vde_wayland::{Event, Files, Margins, Pointed, SCALE_ONE, Shown, Source, Spot, Touched};
use vde_widgets::{GrowsFrom, Measure, Rect, Stand, Tiles};

use crate::{
    app::App,
    error::Result,
    extent::Extent,
    face::{Face, Rise},
    mirror::{self, Mirror},
    stage::{Picture, Stage},
    touch::{Surface, Touch},
};

const AROUND: u32 = 32;

pub struct Raised {
    pub wire: vde_wayland::Window,
    pub stage: Stage,
    rise: Rise,
    above: Option<usize>,
    spot: Spot,
    at: vde_core::Rect,
    scale: Option<u32>,
    mirror: Mirror,
    last_at: Option<(f64, f64)>,
    drawn_at: Option<vde_core::Rect>,
    awaits_its_place: bool,
    shrinks: Option<Shrinking>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shrinking {
    to: i32,
    since: Instant,
}

#[derive(Clone, Copy, Debug)]
pub struct Follows {
    pub now: Instant,
    pub shows_windows: bool,
    pub glides: bool,
    pub has_news: bool,
}

impl Raised {
    pub fn over<A: App>(
        face: &mut Face<A>,
        rise: Rise,
        below: &vde_wayland::Window,
        format: u32,
        beneath: &Mirror,
    ) -> Result<Self> {
        let is_leftward = beneath.is_leftward;
        let spot = spot_of(&rise, face.extent.factor(), face.risen_factor(), beneath);
        let wire = below.popup(spot)?;
        let at = wire.put_at();

        let face_at = mirror_put_at(at, face.extent.width, is_leftward);

        face.is_put(within(face_at, face.risen_factor()));

        Ok(Self {
            stage: Stage::on(wire.canvas(), format),
            wire,
            rise,
            above: None,
            spot,
            at,
            scale: None,
            mirror: Mirror::for_window(is_leftward, 0.0),
            last_at: None,
            drawn_at: None,
            awaits_its_place: false,
            shrinks: None,
        })
    }

    pub fn beside_a_row<A: App>(
        face: &mut Face<A>,
        (above, rise): (usize, Rise),
        below: &Self,
        format: u32,
    ) -> Result<Self> {
        let is_leftward = below.mirror.is_leftward;
        let scale = face.risen_scale();
        let spot = below.spot_beside_a_row(&rise, face.extent, face.risen_factor());
        let wire = below.wire.popup(spot)?;

        let raised = Self {
            stage: Stage::on(wire.canvas(), format),
            at: moved_by(wire.put_at(), below.at.origin),
            wire,
            rise,
            above: Some(above),
            spot,
            scale: Some(scale),
            mirror: Mirror::for_window(is_leftward, 0.0),
            last_at: None,
            drawn_at: None,
            awaits_its_place: false,
            shrinks: None,
        };

        raised.tells_the_submenu_its_place(above, face);
        Ok(raised)
    }

    pub fn follows_its_row<A: App>(
        &mut self,
        face: &mut Face<A>,
        (above, rise): (usize, Rise),
        below: &Self,
    ) {
        let spot = below.spot_beside_a_row(&rise, face.extent, face.risen_factor());

        if spot != self.spot {
            self.wire.put_anew(spot);
            self.spot = spot;
        }

        self.rise = rise;
        self.scale = Some(face.risen_scale());
        self.mirror.is_leftward = below.mirror.is_leftward;
        self.at = moved_by(self.wire.put_at(), below.at.origin);
        self.tells_the_submenu_its_place(above, face);
    }

    fn tells_the_submenu_its_place<A: App>(&self, above: usize, face: &mut Face<A>) {
        let card = within(self.face_at(face.extent), self.factor(face.extent));

        face.submenu_is_put(above, card);
    }

    fn spot_beside_a_row(&self, rise: &Rise, extent: Extent, factor: f32) -> Spot {
        let is_leftward = self.mirror.is_leftward;
        let face_at = self.face_at(extent);
        let row = rise.beside.map(|(beside, _)| beside).unwrap_or_default();
        let logical = |length: f32| (length / factor).round() as i32;

        let (left, width) = (logical(row.x) - face_at.origin.x, logical(row.width).max(1));

        Spot {
            beside: vde_core::Rect::new(
                if is_leftward {
                    face_at.size.width - left - width
                } else {
                    left
                },
                logical(row.y) - face_at.origin.y,
                width,
                logical(row.height).max(1),
            ),
            toward: Some(if is_leftward { Edge::Left } else { Edge::Right }),
            along: rise.along,
            size: Size {
                width: (rise.card.width / factor).ceil() as i32,
                height: (rise.card.height / factor).ceil() as i32,
            },
            takes_the_keys: rise.takes_the_keys,
        }
    }

    pub const fn is_drawn(&self) -> bool {
        self.drawn_at.is_some()
    }

    pub const fn can_go_on(&self) -> bool {
        self.stage.can_draw() && !self.awaits_its_place
    }

    pub const fn is_of(&self, number: u64) -> bool {
        self.rise.number == number
    }

    pub fn scale_for(&self, extent: Extent) -> u32 {
        self.scale.unwrap_or(extent.scale)
    }

    pub fn factor(&self, extent: Extent) -> f32 {
        self.scale_for(extent) as f32 / SCALE_ONE as f32
    }

    fn face_at(&self, extent: Extent) -> vde_core::Rect {
        mirror_put_at(self.at, extent.width, self.mirror.is_leftward)
    }

    pub fn follow(
        &mut self,
        rise: Rise,
        window_factor: f32,
        risen_factor: f32,
        beneath: &Mirror,
        follows: Follows,
    ) {
        self.mirror.is_leftward = beneath.is_leftward;

        let mut spot = spot_of(&rise, window_factor, risen_factor, beneath);

        spot.size.height = self.height_while_it_glides(spot.size, follows);

        if spot != self.spot {
            let grows = spot.size.height > self.spot.size.height;
            let is_moved = self.wire.put_anew(spot);

            self.awaits_its_place |= is_moved && (follows.shows_windows || grows);
            self.spot = spot;
        }

        self.rise = rise;
    }

    fn height_while_it_glides(&mut self, wanted: Size, follows: Follows) -> i32 {
        const AT_MOST: Duration = Duration::from_millis(500);

        let given = self.spot.size;
        let shrinks = follows.glides && wanted.width == given.width && wanted.height < given.height;

        if !shrinks {
            self.shrinks = None;
            return wanted.height;
        }

        let Shrinking { since, .. } = self
            .shrinks
            .filter(|shrinks| shrinks.to == wanted.height)
            .unwrap_or(Shrinking {
                to: wanted.height,
                since: follows.now,
            });

        self.shrinks = Some(Shrinking {
            to: wanted.height,
            since,
        });

        let has_come_to_rest = !follows.has_news && self.stage.moves_at.is_none();

        if has_come_to_rest || follows.now.saturating_duration_since(since) > AT_MOST {
            self.shrinks = None;
            wanted.height
        } else {
            given.height
        }
    }

    pub fn picture_extent(&self, extent: Extent) -> Extent {
        let (width, height) = (
            self.at.size.width.unsigned_abs(),
            self.at.size.height.unsigned_abs(),
        );

        Extent {
            width: width + 2 * AROUND,
            height: height + 2 * AROUND,
            scale: self.scale_for(extent),
            ..extent
        }
    }

    pub fn draw<A: App>(
        &mut self,
        face: &Face<A>,
        renderer: &Renderer,
        now: Instant,
        (is_leftward, seen_through): (bool, Option<f32>),
    ) -> Result<bool> {
        if self.awaits_its_place {
            return Ok(false);
        }

        let (width, height) = (
            self.at.size.width.unsigned_abs(),
            self.at.size.height.unsigned_abs(),
        );
        let extent = self.picture_extent(face.extent);
        let size = Size {
            width: extent.pixels(extent.width) as i32,
            height: extent.pixels(extent.height) as i32,
        };
        let card = within(self.face_at(face.extent), extent.factor());
        let around = extent.pixels(AROUND) as f32;

        self.mirror.set(is_leftward, card.x, card.width);

        let risen = match self.above {
            Some(above) => face.shapes_of_the_submenu(above),
            None => &face.risen,
        };
        let turned = is_leftward.then(|| {
            let measure = renderer.letters().measure(extent.factor());

            self.mirror.shapes(risen, &measure)
        });

        let shapes = turned.as_deref().unwrap_or(risen);
        let is_a_leaf = self.above.is_none() && face.has_a_leaf();

        let is_drawn = self.stage.draw(
            &Picture {
                cells: &[],
                shapes,
                tiles: &Tiles::NONE,
                from: (around - card.x, around - card.y),
                framed: Some(Framed::see_through(size)),
                size,
                grows_from: is_a_leaf.then_some(GrowsFrom::Above),
                stand: Stand {
                    size: (size.width as u32, size.height as u32),
                    scale: extent.factor(),
                },
                is_still: face.is_still,
                only_fades: face.only_fades,
                pace: face.pace,
                shown: Shown {
                    serial: None,
                    width,
                    height,
                    margins: Margins::all(AROUND),
                    grip: if is_a_leaf {
                        face.grip_of_the_leaf()
                    } else {
                        0
                    },
                    scale: extent.scale,
                    is_opaque: false,
                    blur_radius: None,
                },
                seen_through,
            },
            renderer,
            &mut self.wire,
            now,
        )?;

        if is_drawn {
            self.drawn_at = Some(self.at);

            if is_a_leaf && face.shows_windows_on_what_is_raised() {
                let seen: Vec<(String, vde_core::Rect)> = face
                    .risen_miniatures
                    .iter()
                    .map(|(window, at)| {
                        let (x, y, width, height) = self.composing_rect(*at, face.extent);

                        (window.clone(), vde_core::Rect::new(x, y, width, height))
                    })
                    .collect();

                self.wire.shows_windows(&seen);
            }
        }

        Ok(is_drawn)
    }

    pub fn hear<A: App>(
        &mut self,
        event: Event,
        face: &mut Face<A>,
        touch: &mut Touch,
        measure: impl FnOnce(f32) -> Measure,
        now: Instant,
    ) {
        if let Some(above) = self.above {
            match event {
                Event::CloseAsked => {
                    face.keeps_submenus(above);
                    return;
                }

                Event::Seen => {
                    self.stage.is_seen();
                    return;
                }

                Event::Recoloured => {
                    face.submenu_needs_a_frame(above);
                    return;
                }

                Event::Configured(configured) => {
                    self.stage.serial = Some(configured.serial);
                    face.submenu_needs_a_frame(above);
                    return;
                }

                Event::Scaled(_) => return,
                _ => {}
            }
        }

        match event {
            Event::CloseAsked => face.has_what_is_raised_taken_away(now),

            Event::Seen => {
                self.stage.is_seen();

                if self.drawn_at == Some(self.at) {
                    face.is_seen_where_it_was_put();
                }
            }

            Event::Freed { buffer } => self.stage.was_freed(buffer),
            Event::Recoloured => face.what_is_raised_needs_a_frame(),

            Event::Configured(configured) => {
                self.at = self.wire.put_at();
                self.awaits_its_place = false;
                self.stage.serial = Some(configured.serial);
                face.is_put(within(self.face_at(face.extent), self.factor(face.extent)));
                face.what_is_raised_needs_a_frame();
            }

            Event::Scaled(scale) => {
                self.scale = Some(scale);

                let factor = self.factor(face.extent);

                face.risen_scaled(scale, measure(factor));
                face.is_put(within(self.face_at(face.extent), factor));
            }

            Event::Key(event) => {
                let turns = self.mirror.is_leftward && face.turns_its_arrows(event.modifiers);
                let event = mirror::key_event(event, turns);

                face.typed(&event, now);
                drop(Secret::new(event.text));
            }

            Event::Held(held) => face.is_told_what_is_held(held, now),
            Event::Composing { text } => face.compose(text, now),

            Event::Committed { text } => {
                let text = Secret::new(text);

                face.insert(text.reveal(), now);
            }

            Event::Pointer(Pointed::Moved { x, y }) => {
                self.last_at = Some((x, y));

                let (x, y) = self.on_window(face.extent, x, y);

                face.point(Pointed::Moved { x, y }, now);
            }

            Event::Pointer(Pointed::Pressed { button, at }) => {
                if button == vde_wayland::PointerButton::Left
                    && let Some(at) = self.last_at
                {
                    self.press_at(face.extent, at);
                }

                face.point(Pointed::Pressed { button, at }, now);
            }

            Event::Pointer(Pointed::Released { button }) => {
                if button == vde_wayland::PointerButton::Left {
                    self.mirror.release();
                }

                face.point(Pointed::Released { button }, now);
            }

            Event::Pointer(pointed) => {
                if pointed == Pointed::Left {
                    self.mirror.release();
                }

                face.point(pointed, now);
            }

            Event::Touch(touched) => {
                let extent = face.extent;
                let factor = self.factor(extent);

                if let Touched::Down { x, y, .. } = touched
                    && touch.on().is_none()
                {
                    self.press_at(extent, (x, y));
                }

                touch.hear(
                    Surface::Popup,
                    touched,
                    face,
                    |x, y| self.on_window(extent, x, y),
                    factor,
                    now,
                );

                if touch.on().is_none() {
                    self.mirror.release();
                }
            }

            Event::Offered { at } => {
                let at = at.map(|(x, y)| self.on_window(face.extent, x, y));

                if at.is_some() {
                    face.is_brought_files(self.wire.is_brought_files());

                    if !self.wire.is_brought_what_it_gave() {
                        face.forget_what_it_carried();
                    }
                }

                let takes = face.hangs(at, now);

                self.wire.take_what_hangs(takes);
                self.wire.move_what_hangs(face.moves_what_hangs());
            }

            Event::Arrived(arrived) if matches!(arrived.from, Source::Pasted(_)) => {
                if arrived.files.is_empty() {
                    let text = Secret::new(arrived.text);

                    face.paste(text.reveal(), now);
                } else {
                    let files = Files {
                        paths: arrived.files,
                        are_cut: arrived.are_cut,
                    };

                    face.pasted(files, arrived.text, now);
                }
            }

            Event::Arrived(mut arrived) => {
                if let Source::Dropped { x, y } = arrived.from {
                    let (x, y) = self.on_window(face.extent, f64::from(x), f64::from(y));

                    arrived.from = Source::Dropped {
                        x: x.round() as i32,
                        y: y.round() as i32,
                    };
                }

                face.dropped(arrived, now);
            }

            Event::Presented { .. } | Event::Focused(_) | Event::Carried(_) | Event::Dragged(_) => {
            }
        }
    }

    fn press_at(&mut self, extent: Extent, (x, y): (f64, f64)) {
        let factor = f64::from(self.factor(extent));
        let x = ((x - f64::from(AROUND)) * factor) as f32 + self.mirror.origin;
        let y = ((y - f64::from(AROUND)) * factor) as f32;

        self.mirror.press_at(x, y);
    }

    pub fn on_window(&self, extent: Extent, x: f64, y: f64) -> (f64, f64) {
        let margins = extent.margins();
        let face_at = self.face_at(extent);

        let across = f64::from(face_at.origin.x) + f64::from(margins.left);
        let down = f64::from(face_at.origin.y) + f64::from(margins.top);
        let local_x = x - f64::from(AROUND);
        let local_y = y - f64::from(AROUND);

        let turned_x = if self.mirror.is_leftward {
            self.mirror.x_in(
                local_x,
                local_y,
                f64::from(self.at.size.width),
                self.factor(extent),
            )
        } else {
            local_x
        };

        (turned_x + across, local_y + down)
    }

    pub fn composing_rect(&self, at: Rect, extent: Extent) -> (i32, i32, i32, i32) {
        let factor = self.factor(extent);
        let card = within(self.face_at(extent), factor);
        let at = self.mirror.seen(at);

        (
            ((at.x - card.x) / factor).round() as i32 + AROUND as i32,
            ((at.y - card.y) / factor).round() as i32 + AROUND as i32,
            (at.width / factor).ceil() as i32,
            (at.height / factor).ceil() as i32,
        )
    }

    pub fn composing_rect_on_window(&self, at: Rect, extent: Extent) -> (i32, i32, i32, i32) {
        let factor = self.factor(extent);
        let card = within(self.face_at(extent), factor);
        let margins = if self.mirror.is_leftward {
            mirror::margins(extent.margins())
        } else {
            extent.margins()
        };
        let at = self.mirror.seen(at);

        (
            ((at.x - card.x) / factor).round() as i32 + self.at.origin.x + margins.left as i32,
            ((at.y - card.y) / factor).round() as i32 + self.at.origin.y + margins.top as i32,
            (at.width / factor).ceil() as i32,
            (at.height / factor).ceil() as i32,
        )
    }
}

fn moved_by(at: vde_core::Rect, by: Point) -> vde_core::Rect {
    vde_core::Rect::new(
        at.origin.x + by.x,
        at.origin.y + by.y,
        at.size.width,
        at.size.height,
    )
}

fn mirror_put_at(at: vde_core::Rect, window_width: u32, is_leftward: bool) -> vde_core::Rect {
    if !is_leftward {
        return at;
    }

    vde_core::Rect::new(
        window_width as i32 - at.origin.x - at.size.width,
        at.origin.y,
        at.size.width,
        at.size.height,
    )
}

pub(crate) fn spot_of(
    rise: &Rise,
    window_factor: f32,
    risen_factor: f32,
    beneath: &Mirror,
) -> Spot {
    let is_leftward = beneath.is_leftward;
    let logical = |rect: Rect| {
        let rect = beneath.seen(rect);
        let (left, top) = (
            (rect.x / window_factor).round(),
            (rect.y / window_factor).round(),
        );

        vde_core::Rect::new(
            left as i32,
            top as i32,
            ((rect.right() / window_factor).round() - left) as i32,
            ((rect.bottom() / window_factor).round() - top) as i32,
        )
    };
    let card = rise.card;

    Spot {
        beside: match (rise.beside, rise.at) {
            (Some((beside, _)), _) => logical(beside),

            (None, Some((x, y))) => {
                let at = beneath.seen(Rect::new(x, y, 0.0, 0.0));

                vde_core::Rect::new(
                    (at.x / window_factor).round() as i32,
                    (at.y / window_factor).round() as i32,
                    1,
                    1,
                )
            }

            (None, None) => {
                let x = card.x / risen_factor;
                let x = if is_leftward {
                    beneath.axis() / window_factor - x
                } else {
                    x
                };

                vde_core::Rect::new(
                    x.round() as i32,
                    (card.y / risen_factor).round() as i32,
                    1,
                    1,
                )
            }
        },
        toward: rise.beside.map(|(_, toward)| {
            if is_leftward {
                mirror::edge(toward)
            } else {
                toward
            }
        }),
        along: if is_leftward {
            mirror::along(rise.along)
        } else {
            rise.along
        },
        size: Size {
            width: (card.width / risen_factor).ceil() as i32,
            height: (card.height / risen_factor).ceil() as i32,
        },
        takes_the_keys: rise.takes_the_keys,
    }
}

fn within(at: vde_core::Rect, factor: f32) -> Rect {
    let pixels = |length: i32| length as f32 * factor;

    Rect::new(
        pixels(at.origin.x),
        pixels(at.origin.y),
        pixels(at.size.width),
        pixels(at.size.height),
    )
}

#[cfg(test)]
mod tests;
