use std::rc::Rc;

use vde_core::Key;
use vde_toolkit::{
    Area, Closeness, Drawn, Element, Ground, Look, Menus, Nearness, Room, Tone, Way, Wide,
    widgets::{Icon, Rect, Sketch},
};
use vde_words::numbers;
use vde_work::name_of;

use super::{
    Message, Viewer,
    commands::{checked, plain},
};
use crate::{thumbs, words};

pub(super) const FOOT: f32 = 58.0;
pub(super) const BETWEEN: f32 = 6.0;
const BEFORE_IT: usize = 3;
const AROUND_THE_SHOWN: f32 = 4.0;
const BESIDE: f32 = 10.0;
const BEFORE_THE_ZOOM: f32 = 14.0;
const ZOOM: f32 = 216.0;
const SMALL_ZOOM: f32 = 54.0;
const WORD_OF_THE_ZOOM: f32 = 74.0;
const NARROWEST_SEEN: f32 = 12.0;

impl Viewer {
    pub(super) fn room_for_the_strip(&self) -> f32 {
        let zoom = if self.is_narrow() { SMALL_ZOOM } else { ZOOM };

        (self.wide - zoom - WORD_OF_THE_ZOOM * (self.settings.text.size as f32).max(1.0)).max(0.0)
    }

    pub(super) fn in_the_strip(&self) -> impl Iterator<Item = (usize, f32, f32)> {
        let first = self.at.saturating_sub(BEFORE_IT);
        let room = self.room_for_the_strip();

        (first..self.all.len())
            .scan(BESIDE, move |left, at| {
                let begins = *left;
                let shape = self.days.shapes.get(at).copied().unwrap_or(thumbs::WIDEST);
                let around = if at == self.at {
                    2.0 * AROUND_THE_SHOWN
                } else {
                    0.0
                };
                let wide = (shape.clamp(thumbs::NARROWEST, thumbs::WIDEST) * thumbs::TALL).round();

                *left += wide + around + BETWEEN;
                Some((at, begins, wide))
            })
            .take_while(move |(_, begins, _)| *begins + NARROWEST_SEEN < room)
    }

    pub(super) fn foot(&self) -> Option<Element<Message>> {
        if self.fills_the_screen
            || self.shown().is_none()
            || self.is_in_the_folder && self.is_narrow()
        {
            return None;
        }

        let left = if self.is_in_the_folder {
            self.span_of_the_folder()
        } else {
            self.strip()
        };
        let inner = Element::Several(
            Way::Joined,
            vec![
                left,
                Element::blank(BEFORE_THE_ZOOM, 1.0),
                self.closeness(),
                Element::blank(BESIDE, 1.0),
            ],
        );

        Some(Element::Area(Box::new(Area {
            ground: Ground::Foot,
            least: FOOT,
            ..Area::of("foot", Element::as_tall_as(FOOT, inner))
        })))
    }

    fn span_of_the_folder(&self) -> Element<Message> {
        const BEFORE: Room = Room {
            before: 16.0,
            after: 0.0,
            above: 0.0,
            below: 0.0,
        };

        let span = self.days.span(&self.dates).unwrap_or_default();

        Element::Area(Box::new(Area::of(
            "span of the folder",
            Element::with_room(BEFORE, Element::toned(span, Tone::Faint)),
        )))
    }

    fn strip(&self) -> Element<Message> {
        let room = self.room_for_the_strip();
        let cells = self
            .in_the_strip()
            .map(|(at, begins, wide)| self.cell(at, wide, room - begins));

        let all = std::iter::once(Element::blank(BESIDE - BETWEEN / 2.0, 1.0))
            .chain(cells)
            .collect();

        Element::Area(Box::new(Area::of(
            "strip",
            Element::Several(Way::Joined, all),
        )))
    }

    fn cell(&self, at: usize, wide: f32, room: f32) -> Element<Message> {
        const RING: f32 = 2.0;
        const APART: f32 = 2.0;
        const SIGN: f32 = 16.0;

        let path = &self.all[at];
        let is_shown = at == self.at;
        let around = if is_shown { AROUND_THE_SHOWN } else { 0.0 };
        let whole = wide + 2.0 * around + BETWEEN;
        let seen = whole.min(room + BETWEEN / 2.0).max(1.0);
        let picture = self.thumbs.of(path);

        let drawn = Element::Drawn(Drawn {
            wide: Some(seen),
            tall: FOOT,
            draw: Rc::new(move |cell, on| {
                let outer = on.clip_within(cell);
                let side = on.of(wide).round();
                let tall = on.of(thumbs::TALL).round();

                let rect = Rect::new(
                    (cell.x + on.of(around + BETWEEN / 2.0)).round(),
                    (cell.y + (cell.height - tall) / 2.0).round(),
                    side,
                    tall,
                );

                match &picture {
                    Some(picture) => on.picture(rect, picture),

                    None => {
                        let (raised, faint) = (on.wear.raised, on.wear.off);

                        on.fill(rect, raised, on.of(thumbs::ROUND));
                        on.icon_within(rect, SIGN, Icon::Image, faint, raised);
                    }
                }

                if is_shown {
                    let (ring, apart) = (on.of(RING), on.of(APART));

                    let away = ring + apart;

                    on.border(
                        rect.inset(-away),
                        on.wear.accent,
                        on.of(thumbs::ROUND) + away,
                        ring,
                    );
                }

                fade_towards(cell.x + on.of(room + BETWEEN / 2.0), cell, on);
                on.clip_to(outer);
            }),
        });
        let name = path.display().to_string();

        Element::gliding(
            name.clone(),
            Element::Area(Box::new(Area {
                wide: Wide::Fixed(seen),
                means: (!is_shown).then(|| Message::Show(path.clone())),
                told: Some(name_of(path)),
                ..Area::of(name, drawn)
            })),
        )
    }

    fn closeness(&self) -> Element<Message> {
        Element::Closeness(Box::new(Closeness {
            canvas: self.canvas(),
            is_out: self.is_in_the_folder,
            is_small: self.is_narrow(),
            leaves: Message::Leaves,
            slid: Rc::new(Message::Along),
            out_told: words::folder().to_owned(),
            whole_told: words::actual_size().to_owned(),
            told: Rc::new(|nearness| (told(nearness), choices(nearness))),
        }))
    }
}

fn told(nearness: Nearness) -> String {
    match nearness {
        Nearness::Out => words::folder().to_owned(),
        Nearness::Fitted => words::fit().to_owned(),
        Nearness::Percent(share) => words::percent(numbers().whole(u64::from(share))),
    }
}

fn choices(nearness: Nearness) -> Menus<Message> {
    const ACTUAL: u32 = 100;
    const SHARES: [u32; 3] = [50, 200, 400];

    Rc::new(move || {
        let named = |is_so: bool, text: &str, key: char, means| {
            let mut entry = checked(is_so, text.to_owned(), means);

            entry.chords = vec![plain(Key::Letter(key)).to_string()];
            entry
        };

        vec![
            vec![
                named(
                    nearness == Nearness::Out,
                    words::folder(),
                    'g',
                    Message::Leaves,
                ),
                named(
                    nearness == Nearness::Fitted,
                    words::whole_picture(),
                    '0',
                    Message::Look(Look::Fitted),
                ),
                named(
                    nearness == Nearness::Percent(ACTUAL),
                    words::actual_size(),
                    '1',
                    Message::Look(Look::PixelByPixel),
                ),
            ],
            SHARES
                .map(|share| {
                    checked(
                        nearness == Nearness::Percent(share),
                        words::percent(numbers().whole(u64::from(share))),
                        Message::Look(Look::Scaled(share as f32 / ACTUAL as f32)),
                    )
                })
                .into(),
        ]
    })
}

fn fade_towards(end: f32, cell: Rect, on: &mut Sketch<'_>) {
    const FADES_OVER: f32 = 28.0;
    const STEPS: usize = 14;

    let (bar, thin) = (on.wear.bar, on.thin());
    let over = on.of(FADES_OVER);
    let step = over / STEPS as f32;

    if cell.right() <= end - over {
        return;
    }

    for place in 0..STEPS {
        let share = (place + 1) as f32 / STEPS as f32;
        let at = |place: usize| (end - over + place as f32 * step).round();
        let (left, right) = (at(place), at(place + 1));

        on.faded(
            Rect::new(left, cell.y + thin, right - left, cell.height - thin),
            bar,
            share,
            0.0,
        );
    }
}
