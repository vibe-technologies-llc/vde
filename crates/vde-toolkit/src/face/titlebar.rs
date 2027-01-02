use std::time::Instant;

use vde_widgets::{
    Chrome, Entry, Icon, Ink, Measure, Menu, Part, Rect, Size, Sketch, TabId, TabSign, Tabs, mixed,
    named,
};
use vde_words::common;

use super::{Face, Meant, Over};
use crate::{
    app::{App, Looking, TabAsked, TitleButton},
    element::Tone,
    mirror::is_leftward_now,
    page::{Deed, Page, draw_a_sign_that_answers, pressed, said_of},
    words,
};

const ICON: f32 = 16.0;
const AROUND_WHAT_IS_SAID: f32 = 10.0;
const BEFORE_WHAT_IS_SAID: f32 = 7.0;
const SLOT: f32 = 30.0;
const BETWEEN_SLOTS: f32 = 2.0;
const ROUND: f32 = 8.0;
const AROUND_THE_WAY: f32 = 7.0;
const CHEVRON_OF_THE_WAY: f32 = 11.0;
const BESIDE_THE_TITLE: f32 = 10.0;
const CHOSEN: f32 = 0.28;
const BEHIND_THE_ICON: f32 = 30.0;
const THE_SETTINGS: &str = "Ctrl+,";

pub(super) struct WayToTheTitle<M> {
    whole: Rect,
    text: String,
    is_cut: bool,
    means: M,
    title: Rect,
}

impl<A: App> Face<A> {
    pub(super) fn is_on_the_title_bar(&self) -> bool {
        self.pointed
            .zip(self.chrome.as_ref())
            .is_some_and(|((x, y), chrome)| chrome.whole.holds(x, y))
    }

    pub(super) fn is_on_the_icon_of_a_program(&self) -> bool {
        self.part_at() == Some(Part::Icon) && self.app.about().is_some()
    }

    pub(super) fn way_to_the_title(&self) -> Option<WayToTheTitle<A::Message>> {
        const WIDEST: f32 = 220.0;
        const NARROWEST: f32 = 90.0;
        const LEAST_FOR_THE_TITLE: f32 = 120.0;
        const BEFORE_THE_TITLE: f32 = 6.0;

        let (text, means) = self.app.title_before().filter(|_| !is_leftward_now())?;
        let strip = self.chrome.as_ref()?.strip_of_the_title();
        let measure = &self.measure;
        let (beside, tall) = (measure.of(AROUND_THE_WAY), measure.of(SLOT).round());

        let after = self.app.title_beside().map_or(0.0, |beside| {
            measure.width_of(&beside).ceil() + measure.of(BESIDE_THE_TITLE)
        });
        let between = measure.of(CHEVRON_OF_THE_WAY + BEFORE_THE_TITLE);

        let room = strip.width - after - between - beside;
        let whole_text = measure.width_of(&text).ceil();
        let wanted = whole_text.min(measure.of(WIDEST));
        let named = measure
            .width_as(Size::Plain, true, &self.app.title())
            .ceil();

        let shown = wanted
            .min((room - named).max(measure.of(NARROWEST)))
            .max(1.0);
        let wide = shown + 2.0 * beside;
        let whole = Rect {
            x: strip.x - beside,
            width: wide,
            ..strip
        }
        .centered(wide, tall.min(strip.height));
        let left = (whole.right() + between).round();
        let title = Rect {
            x: left,
            width: strip.right() - left - after,
            ..strip
        };

        (title.width >= measure.of(LEAST_FOR_THE_TITLE)).then_some(WayToTheTitle {
            whole,
            is_cut: whole_text > shown,
            text,
            means,
            title,
        })
    }

    pub(super) fn is_on_the_way_to_the_title(&self, (x, y): (f32, f32)) -> bool {
        self.way_to_the_title()
            .is_some_and(|way| way.whole.holds(x, y))
    }

    pub(super) fn draw_the_way_to_the_title(
        &self,
        way: &WayToTheTitle<A::Message>,
        title: &str,
        is_active: bool,
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let ink = if is_active { wear.text } else { wear.faint };
        let who = who_of_the_way();
        let is_pointed = self.over.is_none()
            && self.dialog.is_none()
            && self.pointed.is_some_and(|(x, y)| way.whole.holds(x, y));

        let behind = if is_pointed && self.held() == Some(who) {
            pressed(wear.raised, &wear)
        } else if is_pointed {
            wear.raised
        } else {
            wear.bar
        };
        let round = on.of(ROUND);
        let words = way.whole.inset(on.of(AROUND_THE_WAY));

        on.glow("the way to the title", way.whole, behind, round, is_pointed);
        on.left(
            Rect {
                y: way.whole.y,
                height: way.whole.height,
                ..words
            },
            &way.text,
            Ink::of(if is_pointed { wear.text } else { wear.faint }, behind),
        );

        if self.is_led_by_keys && self.focused == Some(who) && self.over.is_none() {
            on.ring(vde_widgets::Glider::Ring, way.whole, round);
        }

        on.icon_within(
            Rect {
                x: way.whole.right(),
                width: on.of(CHEVRON_OF_THE_WAY),
                ..way.whole
            },
            CHEVRON_OF_THE_WAY,
            Icon::Right,
            wear.faint,
            wear.bar,
        );

        let written = on.left(way.title, title, Ink::of(ink, wear.bar).bold());
        let Some(beside) = self.app.title_beside() else {
            return;
        };

        let left = Rect {
            x: way.title.x + written + on.of(BESIDE_THE_TITLE),
            width: on.measure.width_of(&beside).ceil(),
            ..way.title
        };

        on.left(left, &beside, Ink::of(wear.faint, wear.bar));
    }

    pub(super) fn take_the_title_bar(&self, page: &mut Page<A::Message>) {
        let Some(chrome) = &self.chrome else {
            return;
        };

        for (place, button) in self.title_buttons.iter().enumerate() {
            let Some(rect) = self.room_of_a_title_button(chrome, place) else {
                continue;
            };
            let deed = match (button.raises, &button.means, &button.menu) {
                _ if let Some(looks) = &button.looks => Deed::Zoom {
                    key: looks.canvas().to_owned(),
                    notches: match looks {
                        Looking::Closer(_, notches) => Some(*notches),
                        Looking::HowClose(_) => None,
                    },
                },
                (Some(leaf), ..) => Deed::Raise(leaf),
                (None, Some(means), _) => Deed::Say(means.clone()),
                (None, None, Some(_)) => Deed::OpenTheMenu,
                (None, None, None) => Deed::Nothing,
            };

            page.take_a_button(chrome.whole, rect, who_of_a_button(place), deed);

            if button.icon == Icon::Copy {
                page.ticks.push(who_of_a_button(place));
            }

            page.tell_of_the_last(button.told());

            if let Some(target) = page.targets.last_mut() {
                target.menu.clone_from(&button.menu);
            }
        }

        if let Some(tabs) = self.strip_tabs() {
            self.take_the_tabs(&tabs, chrome, page);
        } else if let Some(way) = self.way_to_the_title() {
            page.take_a_button(
                chrome.whole,
                way.whole,
                who_of_the_way(),
                Deed::Say(way.means),
            );
            page.name_the_last(&way.text);

            if way.is_cut {
                page.tell_of_the_last(way.text);
            }
        } else {
            self.take_the_word_of_the_title(page);
        }

        if let Some(rect) = chrome.part_rect(Part::OpenTab)
            && !self.app.menu_of_new_tab().is_empty()
        {
            page.take_a_button(chrome.whole, rect, who_of_the_new_tab(), Deed::OpenATab);
        }

        if let Some(rect) = chrome.part_rect(Part::AllTabs) {
            page.take_a_button(chrome.whole, rect, who_of_all_tabs(), Deed::Nothing);
            page.tell_of_the_last(words::all_tabs().to_owned());
        }

        if let Some(rect) = chrome.part_rect(Part::Icon)
            && let Some(about) = self.app.about()
        {
            page.take_a_button(chrome.whole, rect, who_of_the_icon(), Deed::Nothing);
            page.tell_of_the_last(about.name.to_owned());
        }
    }

    fn take_the_tabs(&self, tabs: &Tabs, chrome: &Chrome, page: &mut Page<A::Message>) {
        let shown = tabs.focused().id;
        let cut: Vec<TabId> = chrome
            .names_cut_short(tabs, &self.measure)
            .map(|(tab, _)| tab.id)
            .collect();

        for tab in tabs.open() {
            let is_cut = cut.contains(&tab.id);
            let is_shown = tab.id == shown;

            let Some(rect) = chrome
                .tab_rect(tab.id)
                .filter(|rect| rect.width > 0.0 && (is_cut || is_shown))
            else {
                continue;
            };

            let deed = if is_shown && tabs.open().len() > 1 {
                Deed::GoAlongTheTabs
            } else {
                Deed::Nothing
            };

            page.take_a_button(chrome.whole, rect, who_of_a_tab(tab.id), deed);

            if is_cut {
                page.tell_of_the_last(tab.title().to_owned());
            }
        }
    }

    pub(super) fn goes_along_the_tabs(&mut self, by: isize, now: Instant) -> bool {
        let Some((shown, next)) = self.strip_tabs().and_then(|tabs| {
            let next = tabs.focused_place().checked_add_signed(by)?;

            Some((tabs.focused().id, tabs.open().get(next)?.id))
        }) else {
            return false;
        };

        if self.focused != Some(who_of_a_tab(shown)) {
            return false;
        }

        self.ask_for_a_tab(TabAsked::Focus(next), now);
        self.focused = Some(who_of_a_tab(next));
        self.is_led_by_keys = true;
        true
    }

    pub(super) fn tab_of(&self, who: u64) -> Option<TabId> {
        self.strip_tabs()?
            .open()
            .iter()
            .map(|tab| tab.id)
            .find(|tab| who_of_a_tab(*tab) == who)
    }

    pub(super) fn open_the_list_of_tabs(&mut self) {
        let Some(tabs) = self.strip_tabs() else {
            return;
        };
        let Some(button) = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.part_rect(Part::AllTabs))
        else {
            return;
        };
        let shown = tabs.focused().id;
        let place = tabs.focused_place();

        let entries = tabs
            .open()
            .iter()
            .map(|tab| Entry {
                means: Meant::ShowTheTab(tab.id),
                icon: match self.app.sign_of_tab(tab.id) {
                    _ if tab.id == shown => Icon::Check,
                    Some(TabSign::Icon(icon)) => icon,
                    _ => Icon::File,
                },
                text: tab.name().what.clone(),
                about: tab.name().folder.clone().unwrap_or_default(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        let menu = Menu::of(vec![entries], (button.x, button.bottom()))
            .map(|menu| menu.of_a_few_rows_around(place, self.measure_for_what_is_raised()));

        self.hang_a_menu(menu, button, who_of_all_tabs());
    }

    fn hang_a_menu(&mut self, menu: Option<Menu<Meant<A::Message>>>, below: Rect, who: u64) {
        let Some(menu) = menu else {
            return;
        };

        self.begin_to_rise();
        self.menu_of = Some(who);
        self.menu_beside = Some(self.beside(below));
        self.menu_at = Some((below.x, below.bottom()));
        self.menu_owner_at = None;
        self.menu_takes_the_keys = self.takes_the_keys_now();
        self.over = Some(Over::Menu(menu));
        self.is_stale = true;
    }

    fn room_of_a_title_button(&self, chrome: &Chrome, place: usize) -> Option<Rect> {
        let between = self.measure.of(BETWEEN_SLOTS).round();
        let slots: usize = self
            .title_buttons
            .iter()
            .map(|button| slots_of(button, &self.measure))
            .sum();
        let last = chrome.part_rect(Part::Own(slots.checked_sub(1)?))?;

        let after: f32 = self.title_buttons[place + 1..]
            .iter()
            .map(|button| wide_of(button, last.width, &self.measure) + between)
            .sum();
        let wide = wide_of(&self.title_buttons[place], last.width, &self.measure);

        Some(Rect {
            x: last.right() - after - wide,
            width: wide,
            ..last
        })
    }

    pub(super) fn draw_what_lies_behind_the_icon(&self, on: &mut Sketch<'_>) {
        let Some(icon) = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.part_rect(Part::Icon))
        else {
            return;
        };

        if self.dialog.is_some() || self.app.about().is_none() {
            return;
        }

        let side = on.of(BEHIND_THE_ICON);
        let around = icon.centered(side, side);
        let is_open =
            matches!(self.over, Some(Over::Menu(_))) && self.menu_of == Some(who_of_the_icon());
        let is_pointed = self.over.is_none() && self.part_at() == Some(Part::Icon);
        let colour = if is_open {
            on.wear.lifted
        } else {
            on.wear.raised
        };

        on.glow(
            "behind the icon",
            around,
            colour,
            on.of(ROUND),
            is_open || is_pointed,
        );
    }

    pub(super) fn draw_the_title_buttons(&self, on: &mut Sketch<'_>) {
        let Some(chrome) = &self.chrome else {
            return;
        };

        self.ring_the_tab_with_the_keys(chrome, on);
        self.ring_the_new_tab_with_the_keys(chrome, on);

        let wear = *on.wear;
        let is_behind = self.dialog.is_some()
            || matches!(self.over, Some(Over::Question(_) | Over::Palette(_)));

        for (place, button) in self.title_buttons.iter().enumerate() {
            let Some(rect) = self.room_of_a_title_button(chrome, place) else {
                continue;
            };
            let who = who_of_a_button(place);
            let is_open = match &self.over {
                Some(Over::Leaf(open)) => button.raises == Some(open.name),
                Some(Over::Menu(_)) => self.menu_of == Some(who),
                _ => false,
            };
            let is_pressable = button.means.is_some()
                || button.menu.is_some()
                || button.raises.is_some()
                || button.looks.is_some();

            let is_pointed = is_pressable
                && !is_behind
                && self.over.is_none()
                && self.pointed.is_some_and(|(x, y)| rect.holds(x, y));
            let is_held = is_pointed && self.held() == Some(who);

            let behind = if is_held {
                pressed(wear.raised, &wear)
            } else if button.is_on {
                mixed(wear.bar, wear.accent, CHOSEN)
            } else if is_open {
                wear.lifted
            } else if is_pointed {
                wear.raised
            } else {
                wear.bar
            };
            let ink = match button.tone {
                _ if !is_pressable => wear.off,
                _ if button.is_on => wear.accent_ink,
                Tone::Plain => wear.text,
                Tone::Faint => wear.off,
                Tone::Accent => wear.accent_ink,
                Tone::Danger => wear.danger,
                Tone::Warning => wear.warning,
                Tone::Success => wear.success,
            };

            on.glow(
                ("title button", place),
                rect,
                behind,
                on.of(ROUND),
                behind != wear.bar,
            );

            if let Some(Looking::HowClose(canvas)) = &button.looks {
                if let Some(share) = said_of(&self.easels, canvas) {
                    on.middle(rect, &share, Ink::of(wear.faint, behind).small());
                }

                continue;
            }

            match button.said {
                Some(said) => {
                    let sign = Rect {
                        x: rect.x + on.of(AROUND_WHAT_IS_SAID),
                        width: on.of(ICON),
                        ..rect
                    };
                    let left = sign.right() + on.of(BEFORE_WHAT_IS_SAID);
                    let words = Rect {
                        x: left,
                        width: (rect.right() - left).max(0.0),
                        ..rect
                    };

                    on.icon_within(sign, ICON, button.icon, ink, behind);
                    on.left(words, said, Ink::of(wear.text, behind).small());
                }

                None => draw_a_sign_that_answers(
                    on,
                    (who, rect),
                    (button.icon, ICON),
                    (ink, behind),
                    (
                        is_held,
                        self.copied.is_some_and(|(copied, _)| copied == who),
                    ),
                ),
            }

            if self.is_led_by_keys && self.focused == Some(who) && self.over.is_none() {
                on.ring(vde_widgets::Glider::Ring, rect, on.of(ROUND));
            }
        }
    }

    fn ring_the_new_tab_with_the_keys(&self, chrome: &Chrome, on: &mut Sketch<'_>) {
        const CORNER: f32 = 7.0;

        if self.is_led_by_keys
            && self.over.is_none()
            && self.focused == Some(who_of_the_new_tab())
            && let Some(rect) = chrome.part_rect(Part::OpenTab)
        {
            on.ring(vde_widgets::Glider::Ring, rect, on.of(CORNER));
        }
    }

    fn ring_the_tab_with_the_keys(&self, chrome: &Chrome, on: &mut Sketch<'_>) {
        const CLOSER: f32 = 2.0;
        const CORNER: f32 = 7.0;

        let shown = self.strip_tabs().map(|tabs| tabs.focused().id);

        if let Some(shown) = shown
            && self.is_led_by_keys
            && self.over.is_none()
            && self.focused == Some(who_of_a_tab(shown))
            && let Some(rect) = chrome.tab_rect(shown)
        {
            on.ring(
                vde_widgets::Glider::Ring,
                rect.inset(on.of(CLOSER)),
                on.of(CORNER),
            );
        }
    }

    pub(super) fn open_the_menu_of_the_program(&mut self) {
        let Some(about) = self.app.about() else {
            return;
        };
        let Some(icon) = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.part_rect(Part::Icon))
        else {
            return;
        };
        let entry = |icon, text: String, chords: Vec<String>, means| Entry {
            means,
            icon,
            text,
            about: String::new(),
            chords,
            marked: None,
        };
        let settings = self.app.opens_its_settings().map(|means| {
            entry(
                Icon::Settings,
                common::settings().to_owned(),
                vec![THE_SETTINGS.to_owned()],
                Meant::ByTheApp(means),
            )
        });

        let groups = vec![
            settings.into_iter().collect(),
            vec![entry(
                Icon::Info,
                words::about_name(about.name),
                Vec::new(),
                Meant::TheAbout,
            )],
        ];

        let menu = Menu::of(groups, (icon.x, icon.bottom()));

        self.hang_a_menu(menu, icon, who_of_the_icon());
    }

    pub(super) fn has_just_closed_the_menu_of_the_program(&mut self, now: Instant) -> bool {
        self.has_just_closed(who_of_the_icon(), now)
    }

    pub(super) fn open_the_about(&mut self) {
        let Some(about) = self.app.about() else {
            return;
        };

        self.leave_what_is_raised();
        self.over = None;
        self.hint = None;
        self.about = Some(about);
        self.is_stale = true;
    }

    pub(super) fn leave_the_about(&mut self, now: Instant) {
        if self.about.take().is_some() {
            self.take_back(now);
        }
    }
}

fn wide_of<M>(button: &TitleButton<M>, slot: f32, measure: &Measure) -> f32 {
    if matches!(button.looks, Some(Looking::HowClose(_))) {
        return 2.0 * slot + measure.of(BETWEEN_SLOTS).round();
    }

    button.said.map_or(slot, |said| {
        (measure.of(2.0 * AROUND_WHAT_IS_SAID + ICON + BEFORE_WHAT_IS_SAID)
            + measure.width_in(Size::Small, said))
        .ceil()
    })
}

pub(super) fn slots_of<M>(button: &TitleButton<M>, measure: &Measure) -> usize {
    let (slot, between) = (measure.of(SLOT).round(), measure.of(BETWEEN_SLOTS).round());

    ((wide_of(button, slot, measure) + between) / (slot + between))
        .ceil()
        .max(1.0) as usize
}

pub(super) fn who_of_a_button(place: usize) -> u64 {
    named(("title button", place))
}

fn who_of_the_way() -> u64 {
    named("the way to the title")
}

fn who_of_a_tab(tab: TabId) -> u64 {
    named(("tab", tab))
}

pub(super) fn who_of_the_new_tab() -> u64 {
    named("a new tab")
}

pub(super) fn who_of_all_tabs() -> u64 {
    named("all the tabs")
}

pub(super) fn who_of_the_icon() -> u64 {
    named("title icon")
}

#[cfg(test)]
mod tests {
    use std::{
        rc::Rc,
        time::{Duration, Instant},
    };

    use vde_config::{Settings, TitleBars};
    use vde_core::{Chord, Key, KeyEvent, Modifiers, Pixels, Size};
    use vde_document::{Action, Document, Needle, Selection};
    use vde_wayland::{Pointed, PointerButton, SCALE_ONE};
    use vde_widgets::{Icon, Measure, Part, Picked, Rect, Shape, Tabs, named};

    use super::{Face, Meant, Over};
    use crate::{
        about::About,
        app::{App, Command, TitleButton},
        desk::{Desk, Wish},
        element::{Afloat, Element},
        page::Deed,
    };

    #[derive(Clone, Debug, PartialEq)]
    enum Said {
        Open,
        New,
        Written(Action),
    }

    struct Titled {
        said: Vec<Said>,
        tabs: Tabs,
        is_about_something: bool,
        has_commands: bool,
        document: Document,
        is_finding: bool,
    }

    impl Default for Titled {
        fn default() -> Self {
            Self {
                said: Vec::new(),
                tabs: Tabs::with_one("first".to_owned()),
                is_about_something: true,
                has_commands: true,
                document: Document::default(),
                is_finding: false,
            }
        }
    }

    impl App for Titled {
        type Message = Said;

        fn title(&self) -> String {
            "Titled".to_owned()
        }

        fn tabs(&self) -> Option<&Tabs> {
            Some(&self.tabs)
        }

        fn view(&self) -> Element<Said> {
            let mut editor = Element::editor("text", self.document.snapshot(), |action| {
                Said::Written(action)
            });

            if let Element::Editor(shown) = &mut editor {
                shown.marked = self
                    .is_finding
                    .then(|| Needle::of("needle", false))
                    .flatten();
            }

            if !self.is_finding {
                return editor;
            }

            editor.under(vec![Afloat {
                place: Rc::new(|over, (width, _), _| (over.right() - width, over.y)),
                inner: Element::Floating(300.0, Box::new(Element::gap(90.0))),
            }])
        }

        fn update(&mut self, message: Said, _: &mut Desk<Said>) {
            if let Said::Written(action) = &message {
                self.document.apply(action.clone());
            }

            self.said.push(message);
        }

        fn about(&self) -> Option<About> {
            self.is_about_something.then_some(About {
                name: "Titled",
                sentence: "Is tried.",
                picture: None,
            })
        }

        fn icon(&self) -> Option<vde_core::Picture> {
            Some(
                Pixels::clear(Size {
                    width: 1,
                    height: 1,
                })
                .into(),
            )
        }

        fn commands(&self) -> Vec<Command<Said>> {
            if !self.has_commands {
                return Vec::new();
            }

            vec![
                Command::new(Icon::Plus, "New", Said::New)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('n'))),
            ]
        }

        fn title_buttons(&self) -> Vec<TitleButton<Said>> {
            let open = TitleButton {
                chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
                means: Some(Said::Open),
                ..TitleButton::of(Icon::FolderOpen, "Open")
            };
            let more = TitleButton {
                raises: Some("more"),
                ..TitleButton::of(Icon::More, "More")
            };

            vec![open, more]
        }

        fn leaf(&self, name: &str) -> Option<crate::element::Leaf<Said>> {
            (name == "more").then(|| crate::element::Leaf {
                view: Element::button("New", Said::New),
                wide: 200.0,
                tallest: 200.0,
            })
        }
    }

    fn face_of(app: Titled, settings: &Settings, scale: f32) -> Face<Titled> {
        let measure = Measure::like(scale, 8.0 * scale, 17.0 * scale);
        let mut face = Face::new(app, settings, Desk::default(), measure);

        let extent = crate::extent::Extent {
            scale: (SCALE_ONE as f32 * scale) as u32,
            ..face.extent
        };

        face.is_still = true;
        face.fits(extent, None);
        face.settle(Instant::now());
        face
    }

    fn face(app: Titled) -> Face<Titled> {
        face_of(app, &Settings::default(), 1.0)
    }

    fn middle(rect: Rect) -> (f32, f32) {
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    }

    fn part(face: &Face<Titled>, part: Part) -> (f32, f32) {
        middle(face.chrome.as_ref().unwrap().part_rect(part).unwrap())
    }

    fn point(face: &mut Face<Titled>, (x, y): (f32, f32)) {
        let margins = face.extent.margins();
        let factor = f64::from(face.extent.factor());

        let moved = Pointed::Moved {
            x: f64::from(x) / factor + f64::from(margins.left),
            y: f64::from(y) / factor + f64::from(margins.top),
        };

        face.point(moved, Instant::now());
    }

    fn click(face: &mut Face<Titled>, at: (f32, f32), button: PointerButton, when: u32) {
        point(face, at);
        face.point(Pointed::Pressed { button, at: when }, Instant::now());
        face.point(Pointed::Released { button }, Instant::now());
        face.settle(Instant::now());
    }

    fn is_written(face: &Face<Titled>, wanted: &str) -> bool {
        face.shapes
            .iter()
            .chain(&face.risen)
            .any(|shape| matches!(shape, Shape::Text { text, .. } if text == wanted))
    }

    #[test]
    fn a_title_bar_button_is_pressed_where_it_lies_and_never_moves_the_window() {
        for title_bars in [TitleBars::Small, TitleBars::Usual, TitleBars::Large] {
            for scale in [1.0, 1.5, 2.0] {
                let mut settings = Settings::default();

                settings.windows.title_bars = title_bars;

                let mut face = face_of(Titled::default(), &settings, scale);

                let open = part(&face, Part::Own(0));

                point(&mut face, open);
                face.point(
                    Pointed::Pressed {
                        button: PointerButton::Left,
                        at: 0,
                    },
                    Instant::now(),
                );
                point(&mut face, (open.0 - 60.0, open.1));

                assert_eq!(face.wishes(), [], "{title_bars:?} {scale}");

                face.point(
                    Pointed::Released {
                        button: PointerButton::Left,
                    },
                    Instant::now(),
                );

                assert_eq!(face.app.said, []);

                click(&mut face, open, PointerButton::Left, 1000);

                assert_eq!(face.app.said, [Said::Open], "{title_bars:?} {scale}");
                assert_eq!(face.wishes(), []);

                let empty = (part(&face, Part::OpenTab).0 + 100.0 * scale, open.1);

                click(&mut face, empty, PointerButton::Left, 2000);

                assert_eq!(face.wishes(), [Wish::Move]);
            }
        }
    }

    #[test]
    fn a_title_bar_button_tells_its_key_and_opens_its_list_until_pressed_again() {
        let mut face = face(Titled::default());
        let start = Instant::now();
        let (open, more) = (part(&face, Part::Own(0)), part(&face, Part::Own(1)));

        point(&mut face, open);
        face.go_on(start + Duration::from_secs(1));
        face.settle(Instant::now());

        assert!(is_written(&face, "Open"));
        assert!(face.hint.is_some());

        click(&mut face, more, PointerButton::Left, 0);

        assert!(matches!(face.over, Some(Over::Leaf(_))));
        assert!(is_written(&face, "New"));

        click(&mut face, more, PointerButton::Left, 1000);

        assert!(face.over.is_none());
    }

    #[test]
    fn the_programs_icon_opens_what_is_said_of_it_and_two_clicks_never_close_the_window() {
        let mut face = face(Titled::default());

        let icon = part(&face, Part::Icon);

        click(&mut face, icon, PointerButton::Left, 0);

        assert!(is_written(&face, "About Titled"));
        assert!(!is_written(&face, "All commands"));
        assert_eq!(face.wishes(), []);

        click(&mut face, icon, PointerButton::Left, 100);

        assert_eq!(face.wishes(), []);

        click(&mut face, icon, PointerButton::Left, 2000);
        click(&mut face, icon, PointerButton::Left, 3000);

        assert!(face.over.is_none());

        click(&mut face, icon, PointerButton::Right, 4000);

        assert_eq!(face.wishes(), [Wish::ShowTheMenu]);
    }

    #[test]
    fn a_program_that_says_nothing_of_itself_keeps_the_menu_of_the_window_on_its_icon() {
        let mut face = face(Titled {
            is_about_something: false,
            ..Titled::default()
        });

        let icon = part(&face, Part::Icon);

        click(&mut face, icon, PointerButton::Left, 0);

        assert_eq!(face.wishes(), [Wish::ShowTheMenu]);
    }

    #[test]
    fn a_program_without_commands_offers_only_what_is_said_of_it() {
        let mut face = face(Titled {
            has_commands: false,
            ..Titled::default()
        });

        let icon = part(&face, Part::Icon);

        click(&mut face, icon, PointerButton::Left, 0);

        assert!(is_written(&face, "About Titled"));
        assert!(!is_written(&face, "All commands"));
    }

    #[test]
    fn what_is_said_of_a_program_tells_of_it_alone_and_is_closed_by_escape() {
        let mut face = face(Titled::default());

        face.take(Picked::Taken(Meant::TheAbout), Instant::now());
        face.settle(Instant::now());

        for wanted in ["About", "Titled", "Is tried.", "License"] {
            assert!(is_written(&face, wanted), "{wanted}");
        }

        assert!(!is_written(&face, "This computer"));

        face.typed(
            &KeyEvent::pressed(Key::Escape, Modifiers::NONE),
            Instant::now(),
        );
        face.settle(Instant::now());

        assert!(!is_written(&face, "License"));
        assert_eq!(face.app.said, []);
    }

    #[test]
    fn what_is_found_is_scrolled_out_from_under_the_card_that_lies_over_the_text() {
        let line = format!("{}needle", " ".repeat(60));
        let text = format!("{line}\n{}{line}\n{}", "a\n".repeat(60), "a\n".repeat(60));
        let mut app = Titled {
            is_finding: true,
            ..Titled::default()
        };

        app.document.apply(Action::Paste(text.clone()));

        let mut face = face(app);
        let first = text.find("needle").unwrap();
        let second = text.rfind("needle").unwrap();

        for at in [first, second, first] {
            face.say(
                Said::Written(Action::Select {
                    selection: Selection {
                        anchor: at,
                        head: at + 6,
                    },
                    follows: true,
                }),
                Instant::now(),
            );
            face.settle(Instant::now());

            let target = face.page.of(named(("editor", "text"))).unwrap();
            let Deed::Edit { key, board } = &target.deed else {
                panic!("the text is not there");
            };
            let view = face.editors[key.as_str()];
            let snapshot = face.app.document.snapshot();

            let caret = board.caret_of(&view, &snapshot.text, at).unwrap();
            let card = board.covered.unwrap();

            assert!(caret.y >= card.bottom(), "{at} {caret:?} {card:?}");
            assert!(caret.bottom() <= board.area.bottom(), "{at} {caret:?}");
        }

        face.app.is_finding = false;
        face.say(Said::New, Instant::now());
        face.settle(Instant::now());

        assert_eq!(face.editors["text"].pushed, 0.0);
    }

    #[test]
    fn every_choice_of_double_middle_and_right_click_works_on_a_toolkit_title_bar() {
        use vde_config::TitleBarClick;

        let choices = [
            (TitleBarClick::Maximize, Some(Wish::Maximize)),
            (TitleBarClick::Minimize, Some(Wish::Minimize)),
            (TitleBarClick::SendBehind, Some(Wish::SendBehind)),
            (TitleBarClick::StayOnTop, Some(Wish::StayOnTop)),
            (TitleBarClick::Close, Some(Wish::Close)),
            (TitleBarClick::Menu, Some(Wish::ShowTheMenu)),
            (TitleBarClick::Nothing, None),
        ];

        for (action, expected) in choices {
            let mut settings = Settings::default();

            settings.windows.double_click = action;
            settings.windows.middle_click = action;
            settings.windows.right_click = action;

            let mut face = face_of(Titled::default(), &settings, 1.0);

            let bar = face.chrome.as_ref().unwrap().whole;
            let empty = (bar.x + bar.width / 2.0, bar.y + bar.height / 2.0);

            click(&mut face, empty, PointerButton::Left, 0);

            assert_eq!(
                face.wishes(),
                [Wish::Move],
                "single click before {action:?}"
            );

            click(&mut face, empty, PointerButton::Left, 100);

            let expected_vec: Vec<Wish> = expected.clone().into_iter().collect();

            assert_eq!(face.wishes(), expected_vec, "double click {action:?}");

            click(&mut face, empty, PointerButton::Middle, 600);

            assert_eq!(face.wishes(), expected_vec, "middle click {action:?}");

            click(&mut face, empty, PointerButton::Right, 1100);

            assert_eq!(face.wishes(), expected_vec, "right click {action:?}");
        }
    }

    #[test]
    fn middle_and_right_click_on_title_bar_buttons_do_not_run_the_empty_bar_action() {
        use vde_config::TitleBarClick;

        let mut settings = Settings::default();

        settings.windows.middle_click = TitleBarClick::Close;
        settings.windows.right_click = TitleBarClick::Close;

        let mut face = face_of(Titled::default(), &settings, 1.0);

        for button_part in [Part::Minimize, Part::Maximize, Part::Close] {
            let at = part(&face, button_part);

            click(&mut face, at, PointerButton::Middle, 100);

            assert_eq!(face.wishes(), [], "middle click on {button_part:?}");

            click(&mut face, at, PointerButton::Right, 600);

            assert_eq!(face.wishes(), [], "right click on {button_part:?}");
        }

        let icon = part(&face, Part::Icon);

        click(&mut face, icon, PointerButton::Middle, 1100);

        assert_eq!(face.wishes(), [], "middle click on icon");

        click(&mut face, icon, PointerButton::Right, 1600);

        assert_eq!(face.wishes(), [Wish::ShowTheMenu], "right click on icon");
    }
}
