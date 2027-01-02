use super::{Chrome, ChromeLook, Part, beside, draw_button, own_buttons, window_buttons};
use crate::{Ink, Measure, Rect, Size, Sketch, mixed};

const CHOSEN: f32 = 0.19;
const ASIDE: f32 = 14.0;

pub(super) const ICON_OF_A_STRIP: f32 = 14.0;

impl Chrome {
    pub fn titled(window: Rect, measure: &Measure, look: ChromeLook) -> Self {
        if look.is_a_strip {
            return Self::a_strip(window, measure, look);
        }

        let height = beside::height(measure, look.thickness);
        let (mut parts, right) = window_buttons(look, measure, (window.width, height));
        let icon = look
            .has_an_icon
            .then(|| look.thickness.icon(height, measure));
        let left = icon.map_or(measure.of(ASIDE), |icon| icon.right() + measure.of(8.0));

        let (own, divider, right) = own_buttons(look, measure, height, right);

        parts.extend(own);
        parts.extend(icon.map(|icon| (Part::Icon, icon)));

        Self {
            whole: Rect { height, ..window },
            body: Rect {
                y: height,
                height: (window.height - height).max(1.0),
                ..window
            },
            strip: Rect::new(left, 0.0, (right - left).max(0.0), height),
            tabs: Vec::new(),
            parts,
            settings: None,
            held: None,
            awaited: None,
            divider,
            is_leftward: false,
            is_cut: (false, false),
            signs: Vec::new(),
            pressed: None,
            corner_of_the_page: Rect::default(),
            has_a_side: false,
            name_begins: None,
        }
    }

    fn a_strip(window: Rect, measure: &Measure, look: ChromeLook) -> Self {
        const TALL: f32 = 24.0;
        const AROUND_THE_NAME: f32 = 6.0;
        const ASIDE: f32 = 9.0;
        const BESIDE_THE_ICON: f32 = 7.0;

        let height = measure
            .of(TALL)
            .max((measure.small.height + measure.of(AROUND_THE_NAME)).ceil());
        let side = look.side_of_an_icon(measure.scale);

        let icon = look
            .has_an_icon
            .then(|| Rect::new(measure.of(ASIDE), 0.0, side, height).centered(side, side));
        let left = icon.map_or(measure.of(ASIDE), |icon| {
            icon.right() + measure.of(BESIDE_THE_ICON)
        });
        let right = window.width - measure.of(ASIDE);

        Self {
            whole: Rect { height, ..window },
            body: Rect {
                y: height,
                height: (window.height - height).max(1.0),
                ..window
            },
            strip: Rect::new(left, 0.0, (right - left).max(0.0), height),
            tabs: Vec::new(),
            parts: icon.map(|icon| (Part::Icon, icon)).into_iter().collect(),
            settings: None,
            held: None,
            awaited: None,
            divider: None,
            is_leftward: false,
            is_cut: (false, false),
            signs: Vec::new(),
            pressed: None,
            corner_of_the_page: Rect::default(),
            has_a_side: false,
            name_begins: None,
        }
    }

    pub fn draw_titled(
        &self,
        title: &str,
        pointed: Option<Part>,
        look: ChromeLook,
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let ground = if look.is_tinted {
            mixed(wear.ground, wear.accent, CHOSEN)
        } else {
            wear.bar
        };
        let colour = if look.is_active {
            wear.text
        } else {
            wear.faint
        };

        on.fill(self.whole, ground, 0.0);

        let ink = if look.is_a_strip {
            Ink::of(colour, ground).small().bold_if(look.is_active)
        } else {
            Ink::of(colour, ground).bold()
        };

        if self.is_leftward {
            on.right(self.strip, title, ink);
        } else {
            on.left(self.strip, title, ink);
        }

        for (part, rect) in self.buttons() {
            draw_button(
                *part,
                *rect,
                on.of(6.0),
                ground,
                self.touch_of(*part, pointed),
                look.is_maximized,
                on,
            );
        }

        self.draw_the_divider(on);
    }

    pub const fn strip_of_the_title(&self) -> Rect {
        self.strip
    }

    pub fn draw_beside_the_title(&self, title: &str, beside: &str, on: &mut Sketch<'_>) {
        const APART: f32 = 8.0;

        let taken = on.measure.width_as(Size::Plain, true, title).ceil() + on.of(APART);
        let left = Rect {
            x: self.strip.x + taken,
            width: self.strip.width - taken,
            ..self.strip
        };

        if on.measure.width_of(beside) <= left.width {
            on.left(left, beside, Ink::of(on.wear.faint, on.wear.bar));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Chrome, ChromeLook, Measure, Part, Rect, Thickness};

    #[test]
    fn a_window_without_tabs_is_moved_by_its_title_and_closed_at_its_end() {
        let look = ChromeLook {
            can_maximize: true,
            ..ChromeLook::default()
        };
        let window = Rect::new(0.0, 0.0, 400.0, 300.0);

        let chrome = Chrome::titled(window, &Measure::like(1.0, 8.0, 17.0), look);

        assert_eq!(chrome.part_at(40.0, 10.0), Some(Part::Empty));
        assert_eq!(chrome.part_at(385.0, 15.0), Some(Part::Close));
        assert_eq!(chrome.part_at(355.0, 15.0), Some(Part::Maximize));
        assert_eq!(chrome.part_at(399.0, 0.0), Some(Part::Close));
        assert_eq!(chrome.part_rect(Part::Minimize), None);
        assert_eq!(chrome.part_at(40.0, 60.0), None);
        assert_eq!(chrome.body.bottom(), 300.0);
    }

    #[test]
    fn a_window_with_its_buttons_first_is_closed_at_its_beginning_and_nothing_lies_on_them() {
        let look = ChromeLook {
            can_maximize: true,
            can_minimize: true,
            has_an_icon: true,
            own_buttons: 2,
            ..ChromeLook::default()
        };
        let window = Rect::new(0.0, 0.0, 400.0, 300.0);

        let usual = Chrome::titled(window, &Measure::like(1.0, 8.0, 17.0), look);
        let turned = usual.clone().with_its_buttons_first();
        let left_of = |part| turned.part_rect(part).unwrap().x;

        let in_order = [
            Part::Close,
            Part::Minimize,
            Part::Maximize,
            Part::Icon,
            Part::Own(0),
            Part::Own(1),
        ]
        .map(left_of);

        assert!(in_order.is_sorted());
        assert_eq!(left_of(Part::Close), 0.0);
        assert_eq!(turned.strip.width, usual.strip.width);
        assert!(turned.strip.x >= turned.part_rect(Part::Icon).unwrap().right());
        assert!(turned.strip.right() <= left_of(Part::Own(0)));
        assert!(turned.part_rect(Part::Own(1)).unwrap().right() <= window.right());
    }

    #[test]
    fn a_window_read_from_the_right_begins_there_with_its_icon_and_is_closed_at_the_left() {
        let look = ChromeLook {
            can_maximize: true,
            has_an_icon: true,
            ..ChromeLook::default()
        };
        let window = Rect::new(0.0, 0.0, 400.0, 300.0);

        let usual = Chrome::titled(window, &Measure::like(1.0, 8.0, 17.0), look);
        let turned = usual.clone().read_leftward();

        for part in [Part::Icon, Part::Maximize, Part::Close] {
            let (before, after) = (
                usual.part_rect(part).unwrap(),
                turned.part_rect(part).unwrap(),
            );

            assert_eq!(after.x, window.right() - before.right());
        }

        assert_eq!(turned.part_at(15.0, 15.0), Some(Part::Close));
        assert_eq!(turned.part_at(200.0, 15.0), Some(Part::Empty));
    }

    #[test]
    fn a_strip_holds_the_icon_and_the_name_and_no_button() {
        let look = ChromeLook {
            can_maximize: true,
            can_minimize: true,
            has_an_icon: true,
            is_a_strip: true,
            ..ChromeLook::default()
        };
        let window = Rect::new(0.0, 0.0, 400.0, 300.0);

        let chrome = Chrome::titled(window, &Measure::like(1.0, 8.0, 17.0), look);
        let icon = chrome.part_rect(Part::Icon).unwrap();

        assert_eq!(chrome.whole.height, 24.0);
        assert_eq!((icon.width, icon.height), (14.0, 14.0));
        assert_eq!(chrome.part_rect(Part::Close), None);
        assert_eq!(chrome.part_at(390.0, 12.0), Some(Part::Empty));
        assert_eq!(chrome.strip.right(), 391.0);
    }

    #[test]
    fn a_title_bar_is_as_thick_as_is_wanted_and_begins_with_the_icon() {
        let window = Rect::new(0.0, 0.0, 400.0, 300.0);
        let height = |thickness| {
            let look = ChromeLook {
                thickness,
                has_an_icon: true,
                ..ChromeLook::default()
            };
            let chrome = Chrome::titled(window, &Measure::like(1.0, 8.0, 17.0), look);
            let icon = chrome.part_rect(Part::Icon).unwrap();

            assert_eq!(chrome.part_at(icon.x + 2.0, icon.y + 2.0), Some(Part::Icon));
            assert!(icon.y >= 4.0 && icon.bottom() <= chrome.whole.height - 4.0);
            chrome.whole.height
        };

        assert_eq!(height(Thickness::Small), 32.0);
        assert_eq!(height(Thickness::Usual), 36.0);
        assert_eq!(height(Thickness::Large), 44.0);
    }
}
