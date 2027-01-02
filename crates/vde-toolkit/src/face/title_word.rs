use vde_widgets::{Glider, Icon, Ink, Rect, Size, Sketch, named};

use super::{Face, Over};
use crate::{
    app::{App, TitleWord},
    page::{Deed, Page, pressed},
};

const AFTER_THE_TITLE: f32 = 6.0;
const ASIDE: f32 = 8.0;
const BEFORE_THE_CARET: f32 = 7.0;
const CARET: f32 = 10.0;
const TALL: f32 = 28.0;
const ROUND: f32 = 7.0;

pub(super) struct LaidWord<M> {
    whole: Rect,
    word: TitleWord<M>,
}

impl<A: App> Face<A> {
    pub(super) fn word_of_the_title(&self) -> Option<LaidWord<A::Message>> {
        const LEAST: f32 = 64.0;

        let word = self
            .app
            .title_word()
            .filter(|_| self.app.title_before().is_none())?;
        let strip = self.chrome.as_ref()?.strip_of_the_title();
        let measure = &self.measure;

        let named = measure
            .width_as(Size::Plain, true, &self.app.title_over_the_side())
            .ceil();
        let left = strip.x + named + measure.of(AFTER_THE_TITLE);
        let wanted = measure.width_of(&word.text).ceil()
            + measure.of(2.0 * ASIDE + room_of_the_caret(&word));

        let wide = wanted.min(strip.right() - left);
        let tall = measure.of(TALL).round().min(strip.height);

        (wide >= measure.of(LEAST)).then(|| LaidWord {
            whole: Rect {
                x: left.round(),
                width: wide.round(),
                ..strip
            }
            .centered(wide.round(), tall),
            word,
        })
    }

    pub(super) fn is_on_the_word_of_the_title(&self, (x, y): (f32, f32)) -> bool {
        self.word_of_the_title()
            .filter(|laid| laid.word.menu.is_some())
            .is_some_and(|laid| laid.whole.holds(x, y))
    }

    pub(super) fn take_the_word_of_the_title(&self, page: &mut Page<A::Message>) {
        let Some((laid, chrome)) = self
            .word_of_the_title()
            .filter(|laid| laid.word.menu.is_some())
            .zip(self.chrome.as_ref())
        else {
            return;
        };

        page.take_a_button(
            chrome.whole,
            laid.whole,
            who_of_the_word(),
            Deed::OpenTheMenu,
        );
        page.tell_of_the_last(laid.word.told);

        if let Some(target) = page.targets.last_mut() {
            target.menu = laid.word.menu;
        }
    }

    pub(super) fn draw_the_word_of_the_title(
        &self,
        laid: &LaidWord<A::Message>,
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let who = who_of_the_word();
        let is_open = matches!(self.over, Some(Over::Menu(_))) && self.menu_of == Some(who);
        let can_be_pressed = laid.word.menu.is_some();
        let is_pointed = can_be_pressed
            && self.over.is_none()
            && self.dialog.is_none()
            && self.pointed.is_some_and(|(x, y)| laid.whole.holds(x, y));

        let behind = if is_pointed && self.held() == Some(who) {
            pressed(wear.raised, &wear)
        } else if is_open {
            wear.lifted
        } else if is_pointed {
            wear.raised
        } else {
            wear.bar
        };
        let (aside, caret, round) = (on.of(ASIDE), on.of(CARET), on.of(ROUND));
        let words = Rect {
            x: laid.whole.x + aside,
            width: (laid.whole.width - 2.0 * aside - on.of(room_of_the_caret(&laid.word))).max(0.0),
            ..laid.whole
        };

        let sign = Rect {
            x: laid.whole.right() - aside - caret,
            width: caret,
            ..laid.whole
        };

        on.glow(
            "the word of the title",
            laid.whole,
            behind,
            round,
            is_open || is_pointed,
        );
        on.left(words, &laid.word.text, Ink::of(wear.text, behind));

        if can_be_pressed {
            on.icon_within(sign, CARET, Icon::Down, wear.faint, behind);
        }

        if self.is_led_by_keys && self.focused == Some(who) && self.over.is_none() {
            on.ring(Glider::Ring, laid.whole, round);
        }
    }
}

const fn room_of_the_caret<M>(word: &TitleWord<M>) -> f32 {
    if word.menu.is_some() {
        BEFORE_THE_CARET + CARET
    } else {
        0.0
    }
}

pub(super) fn who_of_the_word() -> u64 {
    named("the word of the title")
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_config::Settings;
    use vde_core::Edge;
    use vde_wayland::{Pointed, PointerButton};
    use vde_widgets::{Entry, Icon, Measure, Rect};

    use crate::{
        app::{App, TitleWord},
        desk::Desk,
        element::{Area, Element, Menus},
        offscreen::Offscreen,
    };

    const WORD: &str = "Which one";
    const LOW: &str = "Low";
    const GAP: f32 = 11.0;

    #[derive(Default)]
    struct Worded {
        chosen: usize,
        is_settled: bool,
        opens_above: bool,
    }

    impl App for Worded {
        type Message = usize;

        fn title(&self) -> String {
            "Worded".to_owned()
        }

        fn title_word(&self) -> Option<TitleWord<usize>> {
            Some(TitleWord {
                text: format!("The one of number {}", self.chosen),
                told: WORD.to_owned(),
                menu: (!self.is_settled).then(numbers),
            })
        }

        fn opens_above(&self) -> Option<f32> {
            self.opens_above.then_some(GAP)
        }

        fn view(&self) -> Element<usize> {
            let low = Area {
                told: Some(LOW.to_owned()),
                menu: Some(numbers()),
                ..Area::of("low", Element::text("Low"))
            };

            Element::stacked(vec![Element::gap(340.0), low.into()])
        }

        fn update(&mut self, message: usize, _: &mut Desk<usize>) {
            self.chosen = message;
        }
    }

    fn numbers() -> Menus<usize> {
        Rc::new(|| {
            let entries = (1..=3).map(|number| Entry {
                means: number,
                icon: Icon::Blank,
                text: number.to_string(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            });

            vec![entries.collect()]
        })
    }

    fn window(app: Worded) -> Offscreen<Worded> {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let mut window = Offscreen::of(app, &Settings::default(), measure);

        window.raises_what_opens();
        window
    }

    fn presses(window: &mut Offscreen<Worded>, at: Rect, button: PointerButton) {
        let (x, y) = window.on_the_surface((at.x + at.width / 2.0, at.y + at.height / 2.0));

        window.points(Pointed::Moved { x, y });
        window.points(Pointed::Pressed { button, at: 1 });
        window.points(Pointed::Released { button });
    }

    #[test]
    fn the_word_of_the_title_opens_its_menu_right_below_it() {
        let mut window = window(Worded::default());

        let word = window.lies_at(WORD).unwrap();

        presses(&mut window, word, PointerButton::Left);

        let menu = window.raised().unwrap();

        assert!(menu.y >= word.bottom());
        assert!((menu.x - word.x).abs() <= 1.0);
    }

    #[test]
    fn a_word_without_a_menu_is_shown_but_cannot_be_pressed() {
        let window = window(Worded {
            is_settled: true,
            ..Worded::default()
        });

        assert!(format!("{:?}", window.shapes()).contains("The one of number 0"));
        assert!(window.lies_at(WORD).is_none());
    }

    #[test]
    fn what_opens_low_in_a_window_opens_above_where_the_app_wants_it() {
        let opened = |opens_above| {
            let mut window = window(Worded {
                opens_above,
                ..Worded::default()
            });

            let low = window.lies_at(LOW).unwrap();

            presses(&mut window, low, PointerButton::Left);
            (low, window.opens_beside().unwrap())
        };

        let (low, (beside, edge)) = opened(true);
        let (_, (_, usual)) = opened(false);

        assert_eq!(edge, Edge::Top);
        assert!((low.y - beside.y - GAP).abs() <= 1.0);
        assert_eq!(usual, Edge::Bottom);
    }
}
