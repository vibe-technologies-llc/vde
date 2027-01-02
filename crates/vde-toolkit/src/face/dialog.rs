use std::time::Instant;

use vde_core::{Key, KeyEvent, Modifiers, Rgb};
use vde_theme::Wear;
use vde_widgets::{
    Answer as Answering, Coming, Entrance, Glider, Icon, Ink, Measure, Menu, Question, Rect,
    Sketch, draw_the_closer_of, named,
};

use super::{Face, Holding, Over, all_by_the_app};
use crate::{
    app::App,
    desk::Wish,
    element::{Dialog, Element, Heading, Leaf, Offers},
    page::{
        AROUND, BAR_OF_A_PROMPT as BAR, Deed, Look, Page, ROUND_OF_A_PROMPT as ROUND, around_of,
        draw_the_bar, touch_of_a_closer,
    },
    plea::spaced,
    prompt::{Answer, Answered, Emblem, OnTheFoot},
    words,
};

const ABOVE_THE_HEADING: f32 = 14.0;
const BELOW_THE_HEADING: f32 = 10.0;
const TITLE: f32 = 18.0;
const ABOUT: f32 = 16.0;
const FROM_THE_WINDOW: f32 = 12.0;
const BELOW_THE_WORD: f32 = 4.0;
const NARROWEST_LIST_OF_A_WORD: f32 = 128.0;
const AS_WIDE_AS_THE_ABOUT: f32 = 440.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    TheProgram,
    TheAbout,
    AQuestion,
    ALeaf(&'static str),
}

pub(super) struct Front<M> {
    of: Of,
    title: String,
    icon: Icon,
    pub view: Element<M>,
    wide: f32,
    tall: Option<f32>,
    tallest: Option<f32>,
    closing: Deed<M>,
    heading: Option<Heading>,
}

impl<M> From<Dialog<M>> for Front<M> {
    fn from(dialog: Dialog<M>) -> Self {
        Self {
            of: Of::TheProgram,
            tallest: None,
            title: dialog.title,
            icon: dialog.icon,
            view: dialog.view,
            wide: dialog.wide,
            tall: Some(dialog.tall).filter(|tall| *tall > 0.0),
            closing: Deed::Say(dialog.closed),
            heading: None,
        }
    }
}

impl<M: Clone + 'static> Front<M> {
    fn asking(question: &Question<M>, title: String) -> Self {
        const WIDE: f32 = 440.0;

        let destroyed = question.sign_of_what_it_destroys();
        let (icon, emblem) = match destroyed {
            Some(sign) => (sign, Emblem::Danger(sign)),
            None => (Icon::Info, Emblem::Sign(Icon::Info)),
        };
        let head = Element::asked(emblem, question.asked.clone(), vec![question.about.clone()]);
        let lines = (!question.lines().is_empty()).then(|| Element::quoted(question.lines()));
        let (mut aside, mut answers) = (None, Vec::new());

        for (answer, name) in question.names_of_its_answers() {
            let means = question.means.clone();

            match answer {
                Answering::Yes if destroyed.is_some() => {
                    answers.push(Answer::deletes(name, means));
                }

                Answering::Yes => answers.push(Answer::main(name, Some(means))),
                Answering::No => answers.push(Answer::quiet(name, means)),
                Answering::Other => aside = Some(OnTheFoot::Answer(Answer::quiet(name, means))),
            }
        }

        Self {
            of: Of::AQuestion,
            title,
            icon,
            view: Answered {
                is_careful: question.rests_on_no(),
                aside,
                ..Answered::asking(spaced([head].into_iter().chain(lines).collect()), answers)
            }
            .into(),
            wide: WIDE,
            tall: None,
            tallest: None,
            closing: Deed::Answer(Answering::No),
            heading: None,
        }
    }

    fn of_a_leaf(name: &'static str, leaf: Leaf<M>, title: String) -> Self {
        Self {
            of: Of::ALeaf(name),
            title,
            icon: Icon::Info,
            view: leaf.view,
            wide: leaf.wide,
            tall: None,
            tallest: Some(leaf.tallest),
            closing: Deed::LeaveTheLeaf,
            heading: None,
        }
    }

    fn is_bare(&self) -> bool {
        matches!(&self.view, Element::Answered(answered) if answered.is_a_question)
    }

    fn bar(&self, measure: &Measure) -> f32 {
        if self.is_bare() {
            return 0.0;
        }

        if self.heading.is_none() {
            return measure.of(BAR);
        }

        let (title, about) = lines_of_a_heading(measure);

        measure.of(ABOVE_THE_HEADING) + title + about + measure.of(BELOW_THE_HEADING)
    }

    fn around(&self) -> (f32, f32) {
        if self.heading.is_some() {
            (AROUND, 0.0)
        } else {
            (AROUND, AROUND)
        }
    }

    pub(super) fn ground(&self, wear: &Wear) -> Rgb {
        if self.heading.is_some() {
            wear.raised
        } else {
            wear.ground
        }
    }

    fn height(&self, wide: f32, measure: &Measure) -> f32 {
        let around = around_of(&self.view, self.around());
        let fitted = || {
            let height = Page::height_unscrolled(&self.view, wide, around, measure)
                .unwrap_or_else(|| Page::height_of(&self.view, wide, around, measure));

            self.bar(measure) + height
        };
        let height = match self.tall {
            None => fitted(),
            Some(tall) if self.heading.is_some() => measure.of(tall).max(fitted()),
            Some(tall) => measure.of(tall),
        };

        self.tallest.map_or(height, |tallest| {
            height.min(self.bar(measure) + measure.of(tallest))
        })
    }

    fn with_its_answers_on_a_foot(self) -> Self {
        Self {
            view: self.view.with_its_answers_on_a_foot(),
            ..self
        }
    }
}

impl<A: App> Face<A> {
    pub(super) fn dialog_is_of(&self) -> Option<Of> {
        self.dialog.as_ref().map(|dialog| dialog.of)
    }

    pub(super) fn size_of_the_dialog(&self, tallest: Option<u32>) -> (u32, u32) {
        let Some(dialog) = &self.dialog else {
            return (1, 1);
        };
        let factor = self.extent.factor();
        let logical = |length: f32| ((length / factor).ceil() as u32).max(1);

        let wide = logical(self.measure.of(dialog.wide));
        let height = logical(dialog.height(self.extent.pixels(wide) as f32, &self.measure));

        (
            wide,
            tallest.map_or(height, |tallest| height.min(tallest.max(1))),
        )
    }

    fn name_of_the_program(&self) -> String {
        self.app
            .about()
            .map_or_else(|| self.app.title(), |about| about.name.to_owned())
    }

    fn what_stands_in_front(&self) -> Option<Front<A::Message>> {
        if let Some(question) = &self.asked_apart {
            return Some(Front::asking(question, self.name_of_the_program()));
        }

        if let Some((name, leaf)) = self
            .leaf_apart
            .and_then(|name| Some((name, self.app.leaf(name)?)))
        {
            return Some(Front::of_a_leaf(name, leaf, self.name_of_the_program()));
        }

        self.about
            .as_ref()
            .map(|about| Front {
                of: Of::TheAbout,
                title: words::about().to_owned(),
                icon: Icon::Info,
                view: about.view(),
                wide: AS_WIDE_AS_THE_ABOUT,
                tall: None,
                tallest: None,
                closing: Deed::LeaveTheAbout,
                heading: None,
            })
            .or_else(|| {
                let dialog = self.app.dialog()?;

                Some(Front {
                    heading: self.app.heading_of_the_dialog(),
                    ..Front::from(dialog)
                })
            })
    }

    pub(super) fn dialog_title(&self) -> Option<&str> {
        self.dialog.as_ref().map(|dialog| dialog.title.as_str())
    }

    pub(super) fn dialog_about(&self) -> Option<&str> {
        let heading = self.dialog.as_ref()?.heading.as_ref()?;

        Some(&heading.about)
    }

    pub(super) fn take_the_dialog(&mut self) {
        let dialog = self.what_stands_in_front();
        let turns_to_another = self
            .dialog_is_of()
            .zip(dialog.as_ref())
            .is_some_and(|(before, dialog)| before != dialog.of);

        if self.dialog_title() != dialog.as_ref().map(|dialog| dialog.title.as_str()) {
            self.dialog_moved = (0.0, 0.0);
        }

        match (self.dialog.is_some(), dialog.is_some()) {
            (false, true) => {
                self.scrolled_behind = std::mem::take(&mut self.scrolled);
                self.focused_behind = self.focused.take();
                self.was_led_by_keys_behind = self.is_led_by_keys;
                self.focus_lost_after_dialog = None;
                self.rests();
                self.hint = None;
                self.forgets_what_was_there();
            }

            (true, false) => {
                self.scrolled = std::mem::take(&mut self.scrolled_behind);
                self.focused = self.focused_behind.take();
                self.is_led_by_keys = std::mem::take(&mut self.was_led_by_keys_behind);
                self.dialog_just_closed = true;
                self.rests();
                self.hint = None;
                self.dialog_card = None;
                self.forgets_what_was_there();
                self.leave_what_is_raised();
            }

            _ if turns_to_another => {
                self.scrolled = 0.0;
                self.focused = None;
                self.rests();
                self.hint = None;
                self.forgets_what_was_there();
                self.leave_what_is_raised();
            }

            _ => {}
        }

        self.dialog = dialog.map(Front::with_its_answers_on_a_foot);
    }

    pub(super) fn draw_the_dialog(
        &self,
        dialog: &Front<A::Message>,
        on: &mut Sketch<'_>,
    ) -> (Page<A::Message>, Rect) {
        let wear = *on.wear;
        let body = self.room.body;
        let room = body.inset(on.of(FROM_THE_WINDOW));
        let wide = on.of(dialog.wide).min(room.width).max(1.0);

        let tall = dialog.height(wide, on.measure).min(room.height).max(1.0);
        let centred = body.centered(wide, tall);
        let (moved_across, moved_down) = kept_inside(
            (on.of(self.dialog_moved.0), on.of(self.dialog_moved.1)),
            centred,
            body,
        );

        let card = Rect {
            x: centred.x.round() + moved_across,
            y: centred.y.round() + moved_down,
            ..centred
        };
        let (round, thin) = (on.of(ROUND), on.thin());

        on.come(Coming {
            is_held: matches!(self.holding, Some(Holding::Dialog { .. })),
            ..Coming::from(Entrance::Of(named("dialog")), (0.0, on.of(8.0)))
                .at((moved_across, moved_down))
        });
        on.card(card, dialog.ground(&wear), round);

        let page = self.draw_what_the_dialog_holds(dialog, card, on);

        on.border(card, wear.line, round, thin);
        on.entered();

        (page, card)
    }

    pub(super) fn draw_what_the_dialog_holds(
        &self,
        dialog: &Front<A::Message>,
        card: Rect,
        on: &mut Sketch<'_>,
    ) -> Page<A::Message> {
        let bar = Rect {
            height: dialog.bar(on.measure).min(card.height),
            ..card
        };

        let content = Rect {
            y: bar.bottom(),
            height: card.height - bar.height,
            ..card
        };
        let is_covered = self.over.is_some();

        let closer = who_closes_the_dialog();
        let pointed = self.pointed.filter(|_| !is_covered);
        let is_held = self.held() == Some(closer);

        let touch = |button: Rect| touch_of_a_closer(button, pointed, is_held);

        let button = match &dialog.heading {
            _ if dialog.is_bare() => None,

            None => Some(draw_the_bar(
                bar,
                (dialog.icon, &dialog.title),
                (closer, touch),
                on,
            )),

            Some(heading) => {
                let corner = Rect {
                    height: on.of(BAR).min(bar.height),
                    ..bar
                };
                let button = draw_the_closer_of(corner, on.of(ROUND), (closer, touch), on);

                draw_the_heading((&dialog.title, heading), bar, button.x, on);
                Some(button)
            }
        };

        let opened = self
            .menu_of
            .filter(|_| matches!(self.over, Some(Over::Menu(_))));
        let mut page = Page::drawn_in_a_dialog(
            &dialog.view,
            content,
            self.scrolled,
            opened,
            &Look {
                around: dialog.around(),
                is_in_the_middle: false,
                is_a_list: dialog.heading.is_some(),
                pointed,
                focused: self.focused.filter(|_| !is_covered),
                is_led_by_keys: self.is_led_by_keys,
                held: self.held().filter(|_| !is_covered),
                slid: self.slid().filter(|_| !is_covered),
                copied: self.copied.map(|(who, _)| who),
                hovered: None,
                swiped: None,
                lifted: None,
                takes_a_card: None,
                slides: 0.0,
                pages_come_from: self.pages_come_from,
                is_adrift: false,
                shows_live_windows: false,
                peeked: None,
                previewed: None,
                marked: self.marked(),
                is_heard: self.is_heard,
                fields: &self.fields,
                editors: &self.editors,
                rows: &self.rows,
                regions: &self.regions,
                turned: &self.turned,
                canvases: &self.canvases,
                flight: self.flight(),
                band: self.band(),
                hung: self.hung_in_light(),
                landing: self.lands_in_a_field,
                striking: self.striking,
                shuffled: self.shuffled(),
                bar_held: self.bar_held(),
                raised: None,
                widened: None,
                lower_edge: self.is_apart().then(|| self.extent.window().height),
                joined: None,
                is_of_the_bar: false,
            },
            on,
        );

        if let Some(question) = self
            .asked_apart
            .as_ref()
            .filter(|_| dialog.of == Of::AQuestion)
        {
            for (target, (answer, _)) in
                page.targets.iter_mut().zip(question.names_of_its_answers())
            {
                target.deed = Deed::Answer(answer);
            }
        }

        let Some(button) = button else {
            return page;
        };

        page.take_a_button(bar, button, closer, dialog.closing.clone());

        if self.is_led_by_keys && self.focused == Some(closer) && !is_covered {
            on.ring(Glider::Ring, button.inset(on.of(6.0)), on.of(5.0));
        }

        page
    }

    pub(super) fn is_on_the_bar_of_the_dialog(&self, (x, y): (f32, f32)) -> bool {
        let Some(card) = self.dialog_card.filter(|_| self.dialog.is_some()) else {
            return false;
        };

        if self.dialog.as_ref().is_some_and(Front::is_bare) {
            return !self.has_a_leaf() && card.holds(x, y) && self.page.at(x, y).is_none();
        }

        let bar = Rect {
            height: self
                .dialog
                .as_ref()
                .map_or(0.0, |dialog| dialog.bar(self.measure_for_the_page())),
            ..card
        };
        let is_on_the_closer = self
            .page
            .at(x, y)
            .is_some_and(|target| target.who == who_closes_the_dialog());

        !self.has_a_leaf() && bar.holds(x, y) && !is_on_the_closer
    }

    pub(super) fn take_the_dialog_by_its_bar(
        &mut self,
        (x, y): (f32, f32),
        is_again: bool,
    ) -> bool {
        if !self.is_on_the_bar_of_the_dialog((x, y)) {
            return false;
        }

        if self.is_apart() {
            self.desk.wishes.push(Wish::Move);
            return true;
        }

        if self.about.is_some() {
            return true;
        }

        if is_again {
            self.dialog_moved = (0.0, 0.0);
        } else {
            self.holding = Some(Holding::Dialog {
                from: (x, y),
                began: self.dialog_offset(),
            });
        }

        true
    }

    pub(super) fn move_the_dialog_to(&mut self, wanted: (f32, f32)) {
        let Some(card) = self.dialog_card else {
            return;
        };
        let body = self.room.body;

        let centred = body.centered(card.width, card.height);
        let scale = self.measure_for_the_page().scale;
        let (across, down) = kept_inside(wanted, centred, body);

        self.dialog_moved = (across / scale, down / scale);
        self.is_stale = true;
    }

    fn dialog_offset(&self) -> (f32, f32) {
        let measure = self.measure_for_the_page();

        (
            measure.of(self.dialog_moved.0),
            measure.of(self.dialog_moved.1),
        )
    }

    pub(super) fn moves_the_dialog(&mut self, event: &KeyEvent) -> bool {
        const STEP: f32 = 32.0;

        let is_for_the_dialog = self.dialog.is_some()
            && !self.is_apart()
            && self.about.is_none()
            && self.over.is_none()
            && !self.is_writing()
            && event.modifiers.without_locks() == Modifiers::ALT;

        if !is_for_the_dialog {
            return false;
        }

        let step = self.measure_for_the_page().of(STEP);
        let (across, down) = self.dialog_offset();

        let forward = if vde_words::spoken().is_leftward() {
            -step
        } else {
            step
        };

        let wanted = match event.key {
            Key::Left => (across - forward, down),
            Key::Right => (across + forward, down),
            Key::Up => (across, down - step),
            Key::Down => (across, down + step),
            Key::Home => (0.0, 0.0),
            _ => return false,
        };

        self.move_the_dialog_to(wanted);
        true
    }

    pub(super) fn open_the_list(&mut self, who: u64, offers: &Offers<A::Message>) {
        let Some(rect) = self.page.of(who).map(|target| target.rect) else {
            return;
        };
        let measure = self.measure_for_the_page();

        let wide = rect.width.max(measure.of(NARROWEST_LIST_OF_A_WORD));
        let holder = self.page.prompt.unwrap_or(self.page.view);

        let begins_with_its_word = rect.right() - wide < holder.x;
        let left = if begins_with_its_word {
            rect.x
        } else {
            rect.right() - wide
        };
        let at = (left, rect.bottom() + measure.of(BELOW_THE_WORD));
        let entries = offers
            .all
            .iter()
            .map(|offer| vde_widgets::Entry {
                means: offer.means.clone(),
                icon: Icon::Blank,
                text: offer.text.clone(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();
        let pictures = offers
            .all
            .iter()
            .map(|offer| offer.picture.clone())
            .collect();

        let Some(menu) = Menu::of(all_by_the_app(vec![entries]), at) else {
            return;
        };
        let menu = menu
            .as_a_list(offers.chosen, pictures, wide)
            .searched_where_it_is_long(self.measure_for_what_is_raised());
        let menu = if begins_with_its_word {
            menu.beginning_with_its_word()
        } else {
            menu
        };
        let menu = if self.is_led_by_keys {
            menu.led_by_keys()
        } else {
            menu
        };

        if self.lays_on_the_leaf(&menu) {
            return;
        }

        self.begin_to_rise();
        self.menu_of = Some(who);
        self.menu_beside = Some(self.beside(rect));
        self.menu_at = Some(at);
        self.menu_owner_at = None;
        self.menu_takes_the_keys = self.takes_the_keys_now();
        self.over = Some(Over::Menu(menu));
        self.is_stale = true;
    }

    pub(crate) fn close_the_dialog(&mut self, now: Instant) -> bool {
        let Some(closing) = self.dialog.as_ref().map(|dialog| dialog.closing.clone()) else {
            return false;
        };

        match closing {
            Deed::Say(means) => self.say(means, now),
            Deed::Answer(answer) => self.answer_the_question(answer, now),
            Deed::LeaveTheLeaf => self.back_out_of_the_leaf_apart(now),
            _ => self.leave_the_about(now),
        }

        true
    }

    pub(super) fn back_out_of_the_leaf_apart(&mut self, now: Instant) {
        match self.leaf_apart.and_then(|name| self.app.backs_out(name)) {
            Some(back) => self.say(back, now),

            None => {
                self.leave_the_leaf_apart();
                self.take_back(now);
            }
        }
    }

    pub(super) fn is_outside_the_dialog(&self, (x, y): (f32, f32)) -> bool {
        let is_the_front = self.dialog.is_some() && !self.has_a_leaf() && !self.is_apart();

        is_the_front && !self.dialog_card.is_some_and(|card| card.holds(x, y))
    }
}

pub(super) fn who_closes_the_dialog() -> u64 {
    named("close the dialog")
}

fn draw_the_heading(
    (title, heading): (&str, &Heading),
    bar: Rect,
    until: f32,
    on: &mut Sketch<'_>,
) {
    const PICTURE: f32 = 32.0;
    const AFTER_THE_PICTURE: f32 = 12.0;
    const BESIDE_THE_CLOSER: f32 = 8.0;

    let wear = *on.wear;
    let (title_tall, about_tall) = lines_of_a_heading(on.measure);

    let words = Rect {
        x: bar.x + on.of(AROUND),
        y: bar.y + on.of(ABOVE_THE_HEADING),
        width: bar.width - 2.0 * on.of(AROUND),
        height: title_tall + about_tall,
    };
    let mut left = words.x;

    if let Some(picture) = &heading.picture {
        let side = on.of(PICTURE);
        let at = Rect {
            width: side,
            ..words
        };

        on.picture_amid(at, side, picture);
        left += side + on.of(AFTER_THE_PICTURE);
    }

    let line = Rect {
        x: left,
        width: (until - on.of(BESIDE_THE_CLOSER) - left).max(0.0),
        ..words
    };

    on.left(
        Rect {
            height: title_tall,
            ..line
        },
        title,
        Ink::of(wear.text, wear.raised).bold(),
    );
    on.left(
        Rect {
            y: line.y + title_tall,
            height: about_tall,
            ..line
        },
        &heading.about,
        Ink::of(wear.faint, wear.raised).small(),
    );
}

fn lines_of_a_heading(measure: &Measure) -> (f32, f32) {
    (
        measure.of(TITLE).max(measure.plain.height),
        measure.of(ABOUT).max(measure.small.height),
    )
}

fn kept_inside((across, down): (f32, f32), centred: Rect, body: Rect) -> (f32, f32) {
    let most_across = ((body.width - centred.width) / 2.0).floor().max(0.0);
    let most_down = ((body.height - centred.height) / 2.0).floor().max(0.0);

    (
        across.round().clamp(-most_across, most_across),
        down.round().clamp(-most_down, most_down),
    )
}
