use std::time::Instant;

use vde_core::{Key, KeyEvent, Modifiers};
use vde_widgets::{
    Answer, Coming, Entrance, Glider, Ink, Measure, Menu, Question, Rect, Sketch, mixed, named,
};

use super::{Face, Holding, Over, all_by_the_app};
use crate::{
    app::App,
    desk::Wish,
    element::{Dialog, Element, Leaf, Offers, Text, Tone},
    page::{AROUND, Deed, Look, Page, around_of},
    words,
};

const BAR: f32 = 40.0;
const FROM_THE_WINDOW: f32 = 12.0;
const ROUND: f32 = 12.0;
const BESIDE_THE_BAR: f32 = 14.0;
const SIGN: f32 = 17.0;
const AFTER_THE_SIGN: f32 = 9.0;
const CLOSING_SIGN: f32 = 15.0;
const CLOSING_BUTTON: f32 = 28.0;
const DIM: f32 = 0.55;
const BELOW_THE_WORD: f32 = 4.0;
const NARROWEST_LIST_OF_A_WORD: f32 = 180.0;
const BEFORE_THE_WORD: f32 = 16.0;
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
    icon: vde_widgets::Icon,
    pub view: Element<M>,
    wide: f32,
    tall: Option<f32>,
    tallest: Option<f32>,
    closing: Deed<M>,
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
        }
    }
}

impl<M: Clone> Front<M> {
    fn asking(question: &Question<M>, title: String) -> Self {
        const WIDE: f32 = 420.0;

        let means = || question.means.clone();
        let mut parts = vec![Element::Prose(Text {
            text: question.asked.clone(),
            is_bold: true,
            ..Text::default()
        })];

        if !question.about.is_empty() {
            parts.push(Element::prose(question.about.clone(), Tone::Faint));
        }

        parts.extend(question.lines().iter().map(Element::text));
        parts.push(Element::answers(
            question
                .names_of_its_answers()
                .into_iter()
                .map(|(answer, name)| match answer {
                    Answer::Yes => Element::main_button(name, means()),
                    Answer::Other | Answer::No => Element::button(name, means()),
                })
                .collect(),
        ));

        Self {
            of: Of::AQuestion,
            title,
            icon: vde_widgets::Icon::Info,
            view: Element::column(parts),
            wide: WIDE,
            tall: None,
            tallest: None,
            closing: Deed::Answer(Answer::No),
        }
    }

    fn of_a_leaf(name: &'static str, leaf: Leaf<M>, title: String) -> Self {
        Self {
            of: Of::ALeaf(name),
            title,
            icon: vde_widgets::Icon::Info,
            view: leaf.view,
            wide: leaf.wide,
            tall: None,
            tallest: Some(leaf.tallest),
            closing: Deed::LeaveTheLeaf,
        }
    }

    fn height(&self, wide: f32, measure: &Measure) -> f32 {
        let around = around_of(&self.view, (AROUND, AROUND));
        let fitted = || {
            let height = Page::height_unscrolled(&self.view, wide, around, measure)
                .unwrap_or_else(|| Page::height_of(&self.view, wide, around, measure));

            measure.of(BAR) + height
        };
        let height = self.tall.map_or_else(fitted, |tall| measure.of(tall));

        self.tallest.map_or(height, |tallest| {
            height.min(measure.of(BAR) + measure.of(tallest))
        })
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
                icon: vde_widgets::Icon::Info,
                view: about.view(),
                wide: AS_WIDE_AS_THE_ABOUT,
                tall: None,
                tallest: None,
                closing: Deed::LeaveTheAbout,
            })
            .or_else(|| self.app.dialog().map(Front::from))
    }

    pub(super) fn dialog_title(&self) -> Option<&str> {
        self.dialog.as_ref().map(|dialog| dialog.title.as_str())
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
                self.focused = None;
                self.rests();
                self.hint = None;
                self.was_there.clear();
            }

            (true, false) => {
                self.scrolled = std::mem::take(&mut self.scrolled_behind);
                self.focused = None;
                self.rests();
                self.hint = None;
                self.dialog_card = None;
                self.was_there.clear();
                self.leave_what_is_raised();
            }

            _ if turns_to_another => {
                self.scrolled = 0.0;
                self.focused = None;
                self.rests();
                self.hint = None;
                self.was_there.clear();
                self.leave_what_is_raised();
            }

            _ => {}
        }

        self.dialog = dialog;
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

        on.faded(body, wear.floor, DIM, 0.0);
        on.come(Coming {
            is_held: matches!(self.holding, Some(Holding::Dialog { .. })),
            ..Coming::from(Entrance::Of(named("dialog")), (0.0, on.of(8.0)))
                .at((moved_across, moved_down))
        });
        on.card(card, wear.ground, round);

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
        let wear = *on.wear;
        let bar = Rect {
            height: on.of(BAR).min(card.height),
            ..card
        };

        let content = Rect {
            y: bar.bottom(),
            height: card.height - bar.height,
            ..card
        };
        let (round, thin) = (on.of(ROUND), on.thin());
        let is_covered = self.over.is_some();

        let outer = on.clip_within(bar);

        on.fill(
            Rect {
                height: bar.height + round,
                ..bar
            },
            wear.bar,
            round,
        );
        on.clip_to(outer);
        on.fill(
            Rect {
                y: bar.bottom() - thin,
                height: thin,
                ..bar
            },
            wear.line,
            0.0,
        );

        let sign = Rect {
            x: bar.x + on.of(BESIDE_THE_BAR),
            width: on.of(SIGN),
            ..bar
        };
        let closing = Rect {
            x: bar.right() - on.of(BESIDE_THE_BAR) - on.of(CLOSING_SIGN),
            width: on.of(CLOSING_SIGN),
            ..bar
        };
        let button = closing.centered(on.of(CLOSING_BUTTON), on.of(CLOSING_BUTTON));
        let left = sign.right() + on.of(AFTER_THE_SIGN);

        on.icon_within(sign, SIGN, dialog.icon, wear.accent_ink, wear.bar);
        on.left(
            Rect {
                x: left,
                width: (button.x - left).max(0.0),
                ..bar
            },
            &dialog.title,
            Ink::of(wear.text, wear.bar).small().bold(),
        );

        let closer = who_closes_the_dialog();
        let pointed = self.pointed.filter(|_| !is_covered);
        let is_pointed = pointed.is_some_and(|(x, y)| button.holds(x, y));
        let behind = if is_pointed { wear.raised } else { wear.bar };

        on.glow(closer, button, wear.raised, on.of(7.0), is_pointed);
        on.icon_within(
            closing,
            CLOSING_SIGN,
            vde_widgets::Icon::Close,
            mixed(wear.text, wear.faint, 0.65),
            behind,
        );

        let opened = self
            .menu_of
            .filter(|_| matches!(self.over, Some(Over::Menu(_))));
        let mut page = Page::drawn_in_a_dialog(
            &dialog.view,
            content,
            self.scrolled,
            opened,
            &Look {
                around: (AROUND, AROUND),
                is_in_the_middle: false,
                is_a_list: false,
                pointed,
                focused: self.focused.filter(|_| !is_covered),
                is_led_by_keys: self.is_led_by_keys,
                held: self.held().filter(|_| !is_covered),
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
                marked: self.marked(),
                is_heard: self.is_heard,
                fields: &self.fields,
                editors: &self.editors,
                rows: &self.rows,
                regions: &self.regions,
                turned: &self.turned,
                canvases: &self.canvases,
                band: self.band(),
                hung: self.hung_in_light(),
                landing: self.lands_in_a_field,
                striking: self.striking,
                shuffled: self.shuffled(),
                bar_held: self.bar_held(),
                raised: None,
                widened: None,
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

        page.take_a_button(bar, button, closer, dialog.closing.clone());

        if self.is_led_by_keys && self.focused == Some(closer) && !is_covered {
            on.ring(Glider::Ring, button, on.of(7.0));
        }

        page
    }

    pub(super) fn is_on_the_bar_of_the_dialog(&self, (x, y): (f32, f32)) -> bool {
        let Some(card) = self.dialog_card.filter(|_| self.dialog.is_some()) else {
            return false;
        };
        let bar = Rect {
            height: self.measure_for_the_page().of(BAR),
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

        let is_a_word = rect.height < measure.of(crate::page::TALL_DROP_DOWN);
        let wide = if is_a_word {
            rect.width.max(measure.of(NARROWEST_LIST_OF_A_WORD))
        } else {
            rect.width
        };
        let left = if is_a_word {
            rect.x - measure.of(BEFORE_THE_WORD)
        } else {
            rect.x
        };
        let at = (left, rect.bottom() + measure.of(BELOW_THE_WORD));
        let entries = offers
            .all
            .iter()
            .map(|offer| vde_widgets::Entry {
                means: offer.means.clone(),
                icon: vde_widgets::Icon::Blank,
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
        let menu = menu.as_a_list(offers.chosen, pictures, wide);
        let menu = if self.is_led_by_keys {
            menu.led_by_keys()
        } else {
            menu
        };

        if self.lays_on_the_leaf(&menu, at) {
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

fn kept_inside((across, down): (f32, f32), centred: Rect, body: Rect) -> (f32, f32) {
    let most_across = ((body.width - centred.width) / 2.0).floor().max(0.0);
    let most_down = ((body.height - centred.height) / 2.0).floor().max(0.0);

    (
        across.round().clamp(-most_across, most_across),
        down.round().clamp(-most_down, most_down),
    )
}
