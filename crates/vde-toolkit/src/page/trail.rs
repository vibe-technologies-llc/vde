use vde_widgets::{Icon, Ink, Rect, Size, named};

use super::{Deed, Pen, RADIUS};
use crate::{
    element::{Crumb, Trail},
    heard::Label,
};

const AROUND: f32 = 5.0;
const APART: f32 = 14.0;
const APART_WHEN_LARGE: f32 = 26.0;
const BEFORE_THE_ARROW: f32 = 5.0;
const ARROW: f32 = 14.0;
const BEFORE_WHAT_IS_TOLD: f32 = 12.0;
const KEPT_FOR_WHAT_IS_TOLD: f32 = 120.0;
const MOST_PARENTS: usize = 2;
const LOWER_THAN_THE_NAME: f32 = 2.0;
const LEFT_OUT: &str = "…";

struct Steps {
    first: usize,
    wides: Vec<f32>,
    is_cut: bool,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_trail(&mut self, trail: &Trail<M>, rect: Rect, who: u64) {
        let wear = *self.on.wear;
        let around = self.on.of(AROUND);
        let wide_as = |size, is_bold, text: &str| {
            self.on.measure.width_as(size, is_bold, text).ceil() + 2.0 * around
        };

        let name_wide = wide_as(Size::Large, true, &trail.name);
        let told = if trail.about.is_empty() {
            0.0
        } else {
            wide_as(Size::Plain, false, &trail.about) - 2.0 * around
                + self.on.of(BEFORE_WHAT_IS_TOLD)
        };
        let kept = if trail.leads_to_others || trail.about.is_empty() {
            told
        } else {
            told.max(self.on.of(KEPT_FOR_WHAT_IS_TOLD))
        };

        let arrow = if trail.leads_to_others {
            self.on.of(BEFORE_THE_ARROW + ARROW)
        } else {
            0.0
        };
        let steps = self.steps_shown(
            (&trail.parents, trail.parents_as),
            rect.width - name_wide - arrow - kept,
        );
        let mut left = rect.x - around;

        if steps.is_cut {
            let hidden = steps.first.saturating_sub(1);

            left = self.draw_a_parent(
                (LEFT_OUT, trail.parents_as, &trail.parents[hidden]),
                Rect {
                    x: left,
                    width: wide_of_what_is_left_out(self, trail.parents_as, around),
                    ..rect
                },
                named((who, "step", hidden)),
            );
        }

        for (place, parent) in trail.parents.iter().enumerate().skip(steps.first) {
            left = self.draw_a_parent(
                (&parent.text, trail.parents_as, parent),
                Rect {
                    x: left,
                    width: steps.wides[place],
                    ..rect
                },
                named((who, "step", place)),
            );
        }

        let most = (rect.right() - told - left).max(0.0);
        let name = Rect {
            x: left,
            width: (name_wide + arrow).min(most),
            ..rect
        };
        let who = named((who, "name"));
        let deed = self.deed_of(trail.means.as_ref(), None);
        let can_be_pressed = !matches!(deed, Deed::Nothing);

        let behind = self.light(
            who,
            name,
            (self.behind, self.behind),
            self.on.of(RADIUS),
            can_be_pressed,
        );

        let words = within(
            Rect {
                width: name.width - arrow,
                ..name
            },
            around,
        );

        self.on.left(
            words,
            &trail.name,
            Ink::of(wear.text, behind).sized(Size::Large).bold(),
        );

        if trail.leads_to_others {
            let at = Rect {
                x: words.right() + around + self.on.of(BEFORE_THE_ARROW),
                width: self.on.of(ARROW),
                ..self.lower(name)
            };

            self.on
                .icon_within(at, ARROW, Icon::Down, wear.faint, behind);
        }

        self.call(who, || {
            Label::named(trail.name.clone()).about(trail.about.clone())
        });
        self.target(who, name, deed, trail.menu.clone());
        self.ring(who, name);

        if told > 0.0 {
            let after = if trail.leads_to_others { 0.0 } else { around };
            let x = name.right() + self.on.of(BEFORE_WHAT_IS_TOLD) - after;

            self.on.left(
                self.lower(Rect {
                    x,
                    width: (rect.right() - x).max(0.0),
                    ..rect
                }),
                &trail.about,
                Ink::of(self.colour_of(trail.about_tone), self.behind),
            );
        }
    }

    fn lower(&self, rect: Rect) -> Rect {
        Rect {
            y: rect.y + self.on.of(LOWER_THAN_THE_NAME).round(),
            ..rect
        }
    }

    fn steps_shown(&self, (parents, size): (&[Crumb<M>], Size), room: f32) -> Steps {
        let around = self.on.of(AROUND);
        let apart = self.on.of(apart_as(size));

        let wides: Vec<f32> = parents
            .iter()
            .map(|parent| self.on.measure.width_as(size, false, &parent.text).ceil() + 2.0 * around)
            .collect();
        let whole: f32 = wides.iter().map(|wide| wide + apart).sum();

        if whole <= room && parents.len() <= MOST_PARENTS {
            return Steps {
                first: 0,
                wides,
                is_cut: false,
            };
        }

        let cut = wide_of_what_is_left_out(self, size, around) + apart;
        let mut left = room - cut;
        let mut first = parents.len();

        while first > 0 && parents.len() - first < MOST_PARENTS && wides[first - 1] + apart <= left
        {
            first -= 1;
            left -= wides[first] + apart;
        }

        Steps {
            is_cut: first > 0 && room >= cut,
            first,
            wides,
        }
    }

    fn draw_a_parent(
        &mut self,
        (text, size, step): (&str, Size, &Crumb<M>),
        rect: Rect,
        who: u64,
    ) -> f32 {
        const SIGN: f32 = 9.0;
        const SIGN_WHEN_LARGE: f32 = 14.0;

        let wear = *self.on.wear;
        let around = self.on.of(AROUND);
        let apart = self.on.of(apart_as(size));
        let (lower, sign) = if size == Size::Large {
            (rect, SIGN_WHEN_LARGE)
        } else {
            (self.lower(rect), SIGN)
        };

        let pressed = lower.centered(
            rect.width,
            (self.on.measure.letters(size).height + around).max(self.on.of(24.0)),
        );
        let behind = self.light(
            who,
            pressed,
            (self.behind, self.behind),
            self.on.of(RADIUS),
            true,
        );
        let ink = if self.is_pointed(pressed) {
            wear.text
        } else {
            wear.faint
        };

        self.on.left(
            within(lower, around),
            text,
            Ink::of(ink, behind).sized(size),
        );
        self.on.icon_within(
            Rect {
                x: rect.right(),
                width: apart,
                ..self.lower(rect)
            },
            sign,
            Icon::Right,
            wear.faint,
            self.behind,
        );
        self.call(who, || Label::named(step.text.clone()));
        self.target(
            who,
            pressed,
            Deed::Say(step.means.clone()),
            step.menu.clone(),
        );
        self.ring(who, pressed);
        rect.right() + apart
    }
}

fn wide_of_what_is_left_out<M: Clone + 'static>(
    pen: &Pen<'_, '_, M>,
    size: Size,
    around: f32,
) -> f32 {
    pen.on.measure.width_as(size, false, LEFT_OUT).ceil() + 2.0 * around
}

const fn apart_as(size: Size) -> f32 {
    match size {
        Size::Large => APART_WHEN_LARGE,
        _ => APART,
    }
}

fn within(rect: Rect, around: f32) -> Rect {
    Rect {
        x: rect.x + around,
        width: (rect.width - 2.0 * around).max(0.0),
        ..rect
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;
    use vde_widgets::{Icon, Measure, Shape, Size};

    use crate::{App, Crumb, Desk, Element, Offscreen, Tone, Trail};

    struct Way {
        parents: &'static [&'static str],
        leads_to_others: bool,
    }

    impl App for Way {
        type Message = ();

        fn title(&self) -> String {
            "Way".to_owned()
        }

        fn view(&self) -> Element<()> {
            Element::Trail(Box::new(Trail {
                parents: self
                    .parents
                    .iter()
                    .map(|text| Crumb {
                        picture: None,
                        text: (*text).to_owned(),
                        means: (),
                        menu: None,
                    })
                    .collect(),
                parents_as: Size::Large,
                leads_to_others: self.leads_to_others,
                name: "Videos".to_owned(),
                about: "118 GB".to_owned(),
                about_tone: Tone::Faint,
                means: Some(()),
                menu: None,
            }))
        }

        fn update(&mut self, (): (), _: &mut Desk<()>) {}
    }

    fn drawn(parents: &'static [&'static str], leads_to_others: bool, width: u32) -> Vec<Shape> {
        let mut window = Offscreen::of(
            Way {
                parents,
                leads_to_others,
            },
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        window.is_sized(width, 200);
        window.shapes()
    }

    fn has_words(shapes: &[Shape], words: &str) -> bool {
        shapes
            .iter()
            .any(|shape| matches!(shape, Shape::Text { text, .. } if text.as_str() == words))
    }

    fn has_an_arrow(shapes: &[Shape]) -> bool {
        shapes.iter().any(|shape| {
            matches!(
                shape,
                Shape::Icon {
                    icon: Icon::Down,
                    ..
                }
            )
        })
    }

    fn narrowest_with_its_parent(leads_to_others: bool) -> u32 {
        (200..600)
            .step_by(4)
            .find(|width| has_words(&drawn(&["Home"], leads_to_others, *width), "Home"))
            .unwrap()
    }

    #[test]
    fn a_name_that_leads_to_others_has_an_arrow_and_leaves_its_room_to_what_holds_it() {
        assert!(!has_an_arrow(&drawn(&["Home"], false, 400)));
        assert!(has_an_arrow(&drawn(&["Home"], true, 400)));
        assert!(narrowest_with_its_parent(true) < narrowest_with_its_parent(false));
    }

    #[test]
    fn what_is_left_out_of_a_long_way_is_told_by_dots_that_are_seen_whole() {
        let shapes = drawn(&["Home", "Videos", "Harbour film", "Footage"], true, 270);

        assert!(has_words(&shapes, "…"));
    }
}
