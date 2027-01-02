use std::time::Instant;

use jiff::ToSpan;
use vde_core::{Chord, Key, KeyEvent, Keypad, Modifiers, Secret, Stroke};
use vde_document::Action;
use vde_widgets::{Icon, Number, Panel, Rect, TabId};

use super::{Face, Meant, Over, is_for_an_editor, titlebar::who_of_the_new_tab};
use crate::{
    app::{App, Input, Place},
    calendar::A_WEEK,
    desk::Wish,
    element::{ShownField, Steer, Towards, Written, Zoom},
    page::{Deed, Field, Typed},
};

pub(super) const MARGIN: f32 = 16.0;

impl<A: App> Face<A> {
    pub fn typed(&mut self, event: &KeyEvent, now: Instant) {
        if self.who_types_into_cells().is_some() {
            self.type_over_the_cells(event, now);
            return;
        }

        if event.stroke == Stroke::Release {
            return;
        }

        self.settle(now);
        self.is_stale = true;

        self.rests_at = None;
        self.names_next = None;

        if self.strike(event, now) {
            return;
        }

        let as_struck = event;
        let event = &*event.on_the_main_keys();

        if self.type_over(event, now)
            || self.moves_the_dialog(event)
            || self.answers_the_dialog(event, now)
        {
            return;
        }

        self.goes_on_from_what_was_pressed(event);

        if self.tell_the_app_of_a_key(event, now)
            || self.is_a_shortcut(event, now)
            || self.zooms_by_a_key(event, now)
        {
            return;
        }

        self.gives_the_keys_back_to_the_leaf(event);

        if self.is_a_book() && self.dialog.is_none() && self.is_typing_into_the_panel() {
            let asked = self.with_the_panel(|panel, around| panel.typed(as_struck, around));

            self.do_what_is_asked(asked, now);

            if is_marking(event) {
                let marked = self.panel.as_ref().and_then(Panel::marked);

                self.offer_as_primary(marked.map(str::to_owned));
            }
        } else if !self.type_in_a_field(event, now)
            && !self.type_in_an_editor(event, now)
            && !self.walk_through_a_list(event, now)
        {
            self.walk(event, now);
        }
    }

    fn type_over_the_cells(&mut self, event: &KeyEvent, now: Instant) {
        let is_let_go = event.stroke == Stroke::Release;

        self.names_next = None;
        self.rests_at = None;

        let was_kept = self.kept_from_the_cells.contains(&event.key);

        self.kept_from_the_cells.retain(|key| *key != event.key);

        let is_kept = if is_let_go {
            was_kept
        } else {
            self.tell_the_app_of_a_key(event, now)
                || self.is_a_shortcut(event, now)
                || self.zooms_by_a_key(event, now)
        };

        if !is_kept {
            self.type_into_the_cells(event, now);
        } else if !is_let_go {
            self.kept_from_the_cells.push(event.key);
        }
    }

    fn gives_the_keys_back_to_the_leaf(&mut self, event: &KeyEvent) {
        let is_text = event.text.chars().any(|letter| !letter.is_whitespace())
            && !event.text.contains(char::is_control);
        let is_plain = (event.modifiers.without_locks() & !Modifiers::SHIFT).is_empty();

        if !self.has_a_leaf() || !is_text || !is_plain || self.is_typing_in_a_field() {
            return;
        }

        let mut first = None;
        let mut has_an_editor = false;

        self.view_in_use()
            .each_editor(&mut |_| has_an_editor = true);
        self.view_in_use().each_field(&mut |shown| {
            if let ShownField::Plain(typing) = shown
                && typing.takes_the_keys
                && first.is_none()
            {
                first = Some(vde_widgets::named(("typing", &typing.key)));
            }
        });

        if !has_an_editor && first.is_some() {
            self.focused = first;
        }
    }

    fn goes_on_from_what_was_pressed(&mut self, event: &KeyEvent) {
        if matches!(event.key, Key::Held(_)) {
            return;
        }

        let Some(pressed) = self.goes_on_from.take() else {
            return;
        };
        let is_for_what_was_pressed = (event.modifiers.without_locks() & !Modifiers::SHIFT)
            .is_empty()
            && matches!(
                event.key,
                Key::Tab
                    | Key::Up
                    | Key::Down
                    | Key::Left
                    | Key::Right
                    | Key::Home
                    | Key::End
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Enter
                    | Key::Escape
                    | Key::Menu
                    | Key::Letter(' ')
                    | Key::Function(_)
            );

        if is_for_what_was_pressed && self.is_typing_in_a_search() {
            self.focused = Some(pressed);
        }
    }

    fn tell_the_app_of_a_key(&mut self, event: &KeyEvent, now: Instant) -> bool {
        self.is_telling_of_a_key = event.key != Key::Escape;

        let is_heeded = self.tell_the_app(Input::Key(event), now);

        self.is_telling_of_a_key = false;
        is_heeded
    }

    fn strike(&mut self, event: &KeyEvent, now: Instant) -> bool {
        let Some(Deed::Strike(struck)) = self.striking.and_then(|who| self.deed(who)) else {
            return false;
        };
        let held = event.modifiers.without_locks();

        if matches!(event.key, Key::Held(_)) {
            return true;
        }

        self.striking = None;

        match event.key {
            Key::Escape if held.is_empty() => {}
            Key::Backspace if held.is_empty() => self.say(struck(None), now),

            pressed => {
                let chord = Chord::new(held, pressed);

                if chord.to_string().parse::<Chord>().is_ok() {
                    self.say(struck(Some(chord)), now);
                }
            }
        }

        true
    }

    fn type_over(&mut self, event: &KeyEvent, now: Instant) -> bool {
        if let Some(Over::Palette(palette)) = &self.over
            && let Some(Meant::ByTheApp(means)) = palette.meant_beside(event).cloned()
        {
            self.say(means, now);
            return true;
        }

        let asked_before = self.what_is_asked_for().map(str::to_owned);

        if self.is_showing_windows() {
            self.walk_the_windows(event, now);
            return true;
        }

        if self.menu_in_use().is_some() {
            self.types_in_a_menu(event, now);
            return true;
        }

        let picked = match &mut self.over {
            None => return false,

            Some(Over::Leaf(open)) => {
                let leaves = event.key == Key::Escape;
                let back = leaves.then(|| self.app.backs_out(open.name)).flatten();

                if let Some(back) = back {
                    self.say(back, now);
                } else if leaves {
                    self.leave_what_is_raised();
                }

                return leaves;
            }

            Some(Over::Palette(_)) if is_pasting(event) => {
                self.wish(Wish::Paste);
                return true;
            }

            Some(Over::Palette(palette)) if matches!(event.key, Key::Left | Key::Right) => {
                palette.field.typed_as_seen(event, &self.measure);
                self.mark_in_the_palette(event);
                return true;
            }

            Some(Over::Palette(palette)) => palette.typed(event),

            Some(Over::Menu(_)) => return true,

            Some(Over::Question(question)) => {
                let answer = question.typed(event);

                self.take_the_answer(answer, now);
                return true;
            }
        };

        self.mark_in_the_palette(event);
        self.tell_what_is_asked_for(asked_before.as_deref(), now);
        self.take(picked, now);
        true
    }

    fn mark_in_the_palette(&mut self, event: &KeyEvent) {
        if is_marking(event)
            && let Some(Over::Palette(palette)) = &self.over
        {
            let marked = palette.field.selected_text().map(str::to_owned);

            self.offer_as_primary(marked);
        }
    }

    fn is_a_shortcut(&mut self, event: &KeyEvent, now: Instant) -> bool {
        if self.panel.as_ref().is_some_and(Panel::is_typing) && self.is_a_book() {
            return false;
        }

        if self.dialog.is_some()
            || self.is_typing_in_a_field() && is_for_a_field(event)
            || self.is_writing() && is_for_an_editor(event)
        {
            return false;
        }

        if self.moves_out_by_a_key(event) {
            return true;
        }

        let mut commands = self.app.commands();

        let named = |event: &KeyEvent| {
            commands
                .iter()
                .position(|command| command.chord.is_some_and(|chord| chord.is_struck_by(event)))
        };
        let struck = named(event).or_else(|| named(&as_it_turns_to_another_tab(event)?));

        if let Some(place) = struck {
            self.say(commands.swap_remove(place).means, now);
            return true;
        }

        false
    }

    fn zooms_by_a_key(&mut self, event: &KeyEvent, now: Instant) -> bool {
        if event.modifiers.without_locks() & !Modifiers::SHIFT != Modifiers::CONTROL {
            return false;
        }

        let zoom = match (event.key, event.shifted) {
            (Key::Letter('+' | '='), _) | (Key::Keypad(Keypad::Add), _) | (_, Some('+')) => {
                Zoom::By(1)
            }

            (Key::Letter('-'), _) | (Key::Keypad(Keypad::Subtract), _) => Zoom::By(-1),
            (Key::Letter('0'), _) | (Key::Keypad(Keypad::Digit(0)), _) => Zoom::Usual,
            _ => return false,
        };
        let Some((_, zoomed)) = self.page.zooms.first().filter(|_| !self.is_covered()) else {
            return false;
        };

        let message = zoomed(zoom);

        self.say(message, now);
        true
    }

    pub(super) fn is_typing_in_a_field(&self) -> bool {
        let deed = self.focused.and_then(|who| self.deed(who));

        matches!(deed, Some(Deed::Type { .. } | Deed::Letters { .. }))
    }

    pub(super) fn is_typing_in_a_search(&self) -> bool {
        let Some(Deed::Type { key, .. }) = self.focused.and_then(|who| self.deed(who)) else {
            return false;
        };
        let mut is_a_search = false;

        self.view_in_use().each_field(&mut |shown| {
            if let ShownField::Plain(typing) = shown {
                is_a_search |=
                    typing.key == key && typing.takes_the_keys && typing.icon == Some(Icon::Search);
            }
        });
        is_a_search
    }

    pub fn turns_its_arrows(&self, held: Modifiers) -> bool {
        let held = held.without_locks();
        let is_plain = held.is_empty();

        if !(held & !(Modifiers::SHIFT | Modifiers::CONTROL)).is_empty() {
            return false;
        }

        match self.over {
            Some(Over::Menu(_) | Over::Question(_)) => return true,
            Some(Over::Leaf(_)) if self.has_a_menu_on_the_leaf() => return true,
            Some(Over::Palette(_)) => return false,
            None if self.dialog.is_none() && !self.page.easels.is_empty() => return false,
            Some(Over::Leaf(_)) | None => {}
        }

        if self.goes_on_from.is_some() && self.is_typing_in_a_search() {
            return true;
        }

        let is_on_a_pad = matches!(
            self.focused.and_then(|who| self.deed(who)),
            Some(Deed::Stroke { pad: Some(_), .. } | Deed::Steer { .. })
        );

        if self.striking.is_some()
            || self.is_typing_in_a_field()
            || self.is_writing()
            || self.who_types_into_cells().is_some()
            || is_on_a_pad
        {
            return false;
        }

        if self.is_a_book() && self.dialog.is_none() && self.is_typing_into_the_panel() {
            return is_plain;
        }

        self.typed_at.is_none() && self.risen_typed_at.is_none()
    }

    pub fn is_typing_a_secret(&self) -> bool {
        matches!(
            self.focused.and_then(|who| self.deed(who)),
            Some(Deed::Type {
                typed: Typed::Secret { .. },
                ..
            })
        )
    }

    fn type_letters(&mut self, event: &KeyEvent, now: Instant) -> bool {
        let Some(Deed::Letters {
            mut field,
            typed,
            written,
            entered,
        }) = self.focused.and_then(|who| self.deed(who))
        else {
            return false;
        };

        let held = event.modifiers.without_locks();

        if event.key == Key::Enter {
            if held != Modifiers::SHIFT {
                self.say(entered, now);
                return true;
            }

            field.break_the_line();
        } else if is_pasting(event) {
            self.wish(Wish::Paste);
            return true;
        } else if matches!(event.key, Key::Letter('c' | 'x')) && held == Modifiers::CONTROL {
            if let Some(selected) = field.selected_text().map(str::to_owned) {
                self.wish(Wish::Copy(selected));
            }

            if event.key == Key::Letter('x') {
                field.delete_selected();
            }
        } else if !typed(&mut field, event) {
            return false;
        } else if is_marking(event) {
            self.offer_as_primary(field.selected_text().map(str::to_owned));
        }

        let composing = String::new();

        self.say(written(Written { field, composing }), now);
        true
    }

    pub(super) fn type_in_a_field(&mut self, event: &KeyEvent, now: Instant) -> bool {
        if self.type_letters(event, now) {
            return true;
        }

        let Some((
            who,
            Deed::Type {
                key,
                size,
                is_bold,
                entered,
                ..
            },
        )) = self.focused.and_then(|who| Some((who, self.deed(who)?)))
        else {
            return false;
        };

        if let Some(Deed::Type {
            typed: Typed::Number { number, said },
            ..
        }) = self.deed(who)
        {
            let next = match steps_of(event) {
                Some(by) => Some(number.stepped(by).value),

                None if event.key == Key::Enter => {
                    let written = match self.fields.get(&key) {
                        Some(Field::Plain(field)) => number.read(&field.text),
                        _ => None,
                    };

                    self.spun.remove(&key);
                    self.is_stale = true;
                    written
                }

                None => None,
            };

            if let Some(next) = next
                && next.to_bits() != number.value.to_bits()
            {
                self.say(said(next), now);
            }

            if steps_of(event).is_some() || event.key == Key::Enter {
                return true;
            }
        }

        if event.key == Key::Enter {
            if let Some(entered) = entered.filter(|_| event.stroke == Stroke::Press) {
                self.say(entered, now);
            }

            return true;
        }

        let is_hidden = matches!(
            self.deed(who),
            Some(Deed::Type {
                typed: Typed::Secret {
                    is_hidden: true,
                    ..
                },
                ..
            })
        );
        let measure = self.measure_for_the_page().as_plain(size, is_bold);

        let Some(field) = self.fields.get_mut(&key) else {
            return false;
        };
        let is_with_control = event.modifiers.without_locks() == Modifiers::CONTROL;

        match (event.key, field) {
            (Key::Letter('c' | 'x'), Field::Secret(_)) if is_with_control => return true,

            (Key::Letter('c' | 'x'), Field::Plain(field)) if is_with_control => {
                let selected = field.selected_text().map(str::to_owned);

                if event.key == Key::Letter('x') {
                    field.delete_selected();
                }

                if let Some(selected) = selected {
                    self.wish(Wish::Copy(selected));
                }
            }

            (_, _) if is_pasting(event) => self.wish(Wish::Paste),

            (_, field) => {
                let is_taken = match field {
                    Field::Plain(field) => field.typed_as_seen(event, &measure),
                    Field::Secret(field) if !is_hidden => field.typed_as_seen(event, &measure),
                    Field::Secret(field) => field.typed(event),
                };

                if !is_taken {
                    return false;
                }
            }
        }

        if is_marking(event) {
            self.mark_as_primary(who);
        }

        self.tell_what_was_typed(who, now);
        true
    }

    pub(super) fn tell_what_was_typed(&mut self, who: u64, now: Instant) {
        let Some(Deed::Type { key, typed, .. }) = self.deed(who) else {
            return;
        };
        let Some(field) = self.fields.get(&key) else {
            return;
        };
        let mut is_same = false;

        self.view_in_use()
            .each_field(&mut |shown| match (shown, field) {
                (ShownField::Plain(typing), Field::Plain(written)) if typing.key == key => {
                    is_same = typing.text == written.text;
                }

                (ShownField::Secret(typing), Field::Secret(written)) if typing.key == key => {
                    is_same = &typing.text == written.text();
                }

                _ => {}
            });

        if is_same {
            return;
        }

        match (typed, field) {
            (Typed::Plain(typed), Field::Plain(written)) => {
                let text = written.text.clone();

                self.say(typed(text), now);
            }

            (Typed::Number { number, said }, Field::Plain(written)) => {
                if let Some(value) = typed_in_reach(number, &written.text)
                    && value.to_bits() != number.value.to_bits()
                {
                    self.spun.insert(key, (value, true));
                    self.say(said(value), now);
                }
            }

            (Typed::Secret { typed, .. }, Field::Secret(written)) => {
                let secret = written.text().clone();

                self.say(typed(secret), now);
            }

            _ => {}
        }
    }

    fn walk(&mut self, event: &KeyEvent, now: Instant) {
        const A_PAGE: isize = 10;

        let held = event.modifiers.without_locks();

        if self.steers(event.key, held, now)
            || self.widens_a_column(event.key, held, now)
            || self.moves_on_a_pad(event.key, held, now)
            || self.moves_an_edge(event.key, held, now)
            || self.walks_the_days(event.key, held, now)
            || self.steps_by_the_arrows(event.key, held, now)
        {
            return;
        }

        let by = match event.key {
            Key::Tab if held == Modifiers::SHIFT => -1,
            _ if !(held & !Modifiers::SHIFT).is_empty() => return,
            Key::Tab | Key::Down => 1,
            Key::Up => -1,
            Key::PageDown => A_PAGE,
            Key::PageUp => -A_PAGE,
            Key::Home => isize::MIN,
            Key::End => isize::MAX,

            Key::Escape if self.close_the_dialog(now) => return,

            Key::Escape => {
                self.focused = None;
                self.is_led_by_keys = false;
                self.left_the_keys(now);
                return;
            }

            Key::Enter
                if event.stroke == Stroke::Press
                    && held.is_empty()
                    && self.gives_the_main_answer(now) =>
            {
                return;
            }

            key => {
                self.use_the_focused(key, held, now);
                return;
            }
        };

        let is_an_arrow = matches!(event.key, Key::Up | Key::Down);

        self.focused = match by {
            isize::MIN => self.page.beside(None, 1),
            isize::MAX => self.page.beside(None, -1),
            by if is_an_arrow => self.page.up_or_down(self.focused, by),
            by => self.page.beside(self.focused, by),
        };
        self.goes_on_by_keys(now);
    }

    fn gives_the_main_answer(&mut self, now: Instant) -> bool {
        let is_asking = self.dialog.is_none() && self.app.place() == Place::Overlay;

        let Some(main) = self
            .page
            .main
            .filter(|_| is_asking && self.focused.is_none() && self.over.is_none())
        else {
            return false;
        };

        self.do_the_deed(main, now);
        true
    }

    fn moves_an_edge(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        const STEP: f32 = 16.0;
        const STEPS_AT_ONCE: f32 = 4.0;

        let Some(Deed::Widen(widening)) = self.focused.and_then(|who| self.deed(who)) else {
            return false;
        };

        if !(held & !Modifiers::SHIFT).is_empty() {
            return false;
        }

        let step = self.measure_for_the_page().of(STEP);
        let step = if held == Modifiers::SHIFT {
            step * STEPS_AT_ONCE
        } else {
            step
        };
        let (back, forth) = if widening.is_stacked {
            (Key::Up, Key::Down)
        } else {
            (Key::Left, Key::Right)
        };

        let wide = match key {
            Key::Enter => {
                self.is_led_by_keys = true;
                self.say((widening.resized)(None), now);
                return true;
            }

            Key::Home => widening.least,
            Key::End => widening.most,
            _ if key == back => widening.wide - step * widening.faces,
            _ if key == forth => widening.wide + step * widening.faces,
            _ => return false,
        };

        self.is_led_by_keys = true;
        self.set_the_edge(&widening, wide, now);
        true
    }

    fn widens_a_column(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        const STEP: f32 = 16.0;

        if held != Modifiers::SHIFT {
            return false;
        }

        let Some(widening) = self
            .focused
            .and_then(|who| self.page.of(who))
            .and_then(|target| target.widens.clone())
        else {
            return false;
        };
        let step = self.measure_for_the_page().of(STEP);

        match key {
            Key::Enter => self.say((widening.resized)(None), now),
            Key::Left => self.set_the_edge(&widening, widening.wide - step, now),
            Key::Right => self.set_the_edge(&widening, widening.wide + step, now),
            _ => return false,
        }

        self.is_led_by_keys = true;
        true
    }

    fn steers(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        let Some(Deed::Steer { said, is_holding }) = self.focused.and_then(|who| self.deed(who))
        else {
            return false;
        };
        let way = match key {
            Key::Left => Some(Towards::Left),
            Key::Right => Some(Towards::Right),
            Key::Up => Some(Towards::Up),
            Key::Down => Some(Towards::Down),
            _ => None,
        };

        let steer = match (key, way) {
            (_, Some(way)) if held.is_empty() => Steer::Moves(way),
            (_, Some(way)) if held == Modifiers::SHIFT => Steer::Sizes(way),
            (Key::Enter, _) if held.is_empty() => Steer::Takes,
            (Key::Escape, _) if held.is_empty() && is_holding => Steer::Back,
            _ => return false,
        };

        self.is_led_by_keys = true;
        self.say(said(steer), now);
        true
    }

    fn moves_on_a_pad(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        const STEP: f32 = 0.01;
        const STEPS_AT_ONCE: f32 = 10.0;

        let Some(Deed::Stroke {
            said,
            pad: Some(pad),
            ..
        }) = self.focused.and_then(|who| self.deed(who))
        else {
            return false;
        };

        if !(held & !Modifiers::SHIFT).is_empty() {
            return false;
        }

        let step = if held == Modifiers::SHIFT {
            STEP * STEPS_AT_ONCE
        } else {
            STEP
        };
        let (across, down) = pad.at;

        let (across, down) = match key {
            Key::Left => (across - step, down),
            Key::Right => (across + step, down),
            Key::Home => (0.0, down),
            Key::End => (1.0, down),
            Key::Up if !pad.is_a_line => (across, down - step),
            Key::Down if !pad.is_a_line => (across, down + step),
            Key::PageUp if !pad.is_a_line => (across, down - STEP * STEPS_AT_ONCE),
            Key::PageDown if !pad.is_a_line => (across, down + STEP * STEPS_AT_ONCE),
            _ => return false,
        };

        let (across, down) = (across.clamp(0.0, 1.0), down.clamp(0.0, 1.0));

        self.is_led_by_keys = true;

        if (across, down) != pad.at {
            self.say(said(crate::element::Stroke::Goes { across, down }), now);
            self.say(said(crate::element::Stroke::Ends), now);
        }

        true
    }

    fn walks_the_days(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        let Some(Deed::Days {
            days,
            chosen,
            today,
            picked,
            entered,
            ..
        }) = self.focused.and_then(|who| self.deed(who))
        else {
            return false;
        };

        if held == Modifiers::SHIFT && !matches!(key, Key::PageUp | Key::PageDown)
            || !(held & !Modifiers::SHIFT).is_empty()
        {
            return false;
        }

        let from = chosen.unwrap_or(today);
        let into_the_week = days
            .iter()
            .position(|day| *day == from)
            .map_or(0, |at| (at % A_WEEK) as i64);
        let months = if held == Modifiers::SHIFT { 12 } else { 1 };

        let to = match key {
            Key::Left => from.checked_add((-1).days()),
            Key::Right => from.checked_add(1.days()),
            Key::Up => from.checked_add((-(A_WEEK as i64)).days()),
            Key::Down => from.checked_add((A_WEEK as i64).days()),
            Key::Home => from.checked_add((-into_the_week).days()),
            Key::End => from.checked_add((A_WEEK as i64 - 1 - into_the_week).days()),
            Key::PageUp => from.checked_add((-months).months()),
            Key::PageDown => from.checked_add(months.months()),

            Key::Enter | Key::Letter(' ') => {
                self.is_led_by_keys = true;

                if let Some(entered) = entered {
                    self.say(entered, now);
                }

                return true;
            }

            _ => return false,
        };

        self.is_led_by_keys = true;

        if let Ok(to) = to {
            self.say(picked(to), now);
        }

        true
    }

    fn steps_by_the_arrows(&mut self, key: Key, held: Modifiers, now: Instant) -> bool {
        let notches = match key {
            Key::Up => -1,
            Key::Down => 1,
            _ => return false,
        };

        if !held.is_empty() {
            return false;
        }

        let means = match self.focused.and_then(|who| self.deed(who)) {
            Some(Deed::Spin { wheeled, .. }) => Some(wheeled(notches)),

            Some(Deed::Choose {
                means,
                chosen,
                parts,
            }) if are_stacked(&parts) => {
                let last = means.len().saturating_sub(1);
                let next = chosen.map_or(0, |chosen| {
                    chosen.saturating_add_signed(notches as isize).min(last)
                });

                (Some(next) != chosen)
                    .then(|| means.get(next).cloned())
                    .flatten()
            }

            _ => return false,
        };

        self.is_led_by_keys = true;

        if let Some(means) = means {
            self.say(means, now);
        }

        true
    }

    pub(super) fn goes_on_by_keys(&mut self, now: Instant) {
        self.is_led_by_keys = true;

        if let Some(who) = self.focused
            && self.has_a_leaf()
            && let Some(looked_at) = self.page.looked_at_of(who)
        {
            self.say(looked_at(true), now);
        }

        if let Some(who) = self.focused {
            let margin = self.measure_for_the_page().of(MARGIN);
            let scrolled = self.page.scrolled_to_show(who, margin);

            self.shift_to_show(who, margin);

            match self.page.region_of(who) {
                Some(region) => {
                    self.regions.insert(region.key.clone(), scrolled);
                }

                None => self.scrolled = scrolled,
            }
        }
    }

    fn use_the_focused(&mut self, key: Key, held: Modifiers, now: Instant) {
        let by = match key {
            Key::Left => -1,
            Key::Right => 1,
            _ => 0,
        };

        if by != 0 && held.is_empty() && self.goes_along_the_tabs(by, now) {
            return;
        }

        let turns_the_dialog = by != 0
            && self.dialog.is_some()
            && self.over.is_none()
            && !matches!(
                self.focused.and_then(|who| self.deed(who)),
                Some(Deed::Choose { .. } | Deed::Slide { .. })
            );
        let choice = turns_the_dialog.then(|| self.page.first_choice()).flatten();
        let asks_for_a_menu =
            key == Key::Menu || held == Modifiers::SHIFT && key == Key::Function(10);
        let Some(who) = choice.or(self.focused) else {
            if asks_for_a_menu && self.over.is_none() && self.dialog.is_none() {
                let body = self.room.body;

                self.opens_its_own_menu(
                    (body.x + body.width / 2.0, body.y + body.height / 3.0),
                    true,
                );
            }

            return;
        };

        let does_something =
            by != 0 || asks_for_a_menu || matches!(key, Key::Enter | Key::Letter(' '));

        if !does_something {
            return;
        }

        self.is_led_by_keys = true;

        match (self.deed(who), key) {
            (Some(Deed::Choose { means, chosen, .. }), _) if by != 0 => {
                let last = means.len().saturating_sub(1);
                let next = chosen.map_or(0, |chosen| chosen.saturating_add_signed(by).min(last));

                if Some(next) != chosen {
                    self.say(means[next].clone(), now);
                }
            }

            (Some(Deed::Slide { number, slid, .. }), _) if by != 0 => {
                let next = number.stepped(by as f64);

                if next.value != number.value {
                    self.say(slid(next.value), now);
                }
            }

            (Some(_), _) if asks_for_a_menu => self.open_a_menu_at(who, now),

            (
                Some(
                    Deed::Say(_)
                    | Deed::OpenTheMenu
                    | Deed::OpenATab
                    | Deed::Offer(_)
                    | Deed::Raise(_)
                    | Deed::Spin { .. }
                    | Deed::Strike(_)
                    | Deed::Zoom { .. }
                    | Deed::Look(_)
                    | Deed::Copy(_)
                    | Deed::LeaveTheAbout
                    | Deed::LeaveTheLeaf
                    | Deed::Answer(_)
                    | Deed::Card { .. },
                ),
                Key::Enter | Key::Letter(' '),
            ) => {
                self.do_the_deed(who, now);
            }

            (Some(_), _) if by != 0 => {
                if let Some(next) = self.page.across(who, by) {
                    self.focused = Some(next);
                    self.goes_on_by_keys(now);
                }
            }

            _ => {}
        }
    }

    pub(super) fn open_a_menu_at(&mut self, who: u64, now: Instant) {
        self.choose_what_the_menu_is_of(who, now);

        if let Some(tab) = self.tab_of(who) {
            self.open_the_menu_of_a_tab_by_keys(tab);
            return;
        }

        if let Some(rect) = self.page.of(who).map(|target| target.rect) {
            let at = self.under_the_start_of(rect);

            if who == who_of_the_new_tab() {
                self.offer_about_a_new_tab(at, true);
            } else {
                self.open_the_menu(who, at, true);
            }
        }
    }

    pub(super) fn open_the_menu_of_a_tab_by_keys(&mut self, tab: TabId) {
        let rect = self.chrome.as_ref().and_then(|chrome| chrome.tab_rect(tab));

        if let Some(rect) = rect {
            self.offer_about_a_tab(tab, self.under_the_start_of(rect), true);
        }
    }

    fn under_the_start_of(&self, rect: Rect) -> (f32, f32) {
        (
            rect.x + self.measure_for_the_page().of(MARGIN),
            rect.bottom(),
        )
    }

    pub fn paste(&mut self, text: &str, now: Instant) {
        self.settle(now);

        if !self.is_covered()
            && self.over.is_none()
            && self.is_writing()
            && let Some(who) = self.focused
        {
            self.composing.clear();
            self.is_stale = true;
            self.type_into_the_editor(who, Action::Paste(text.to_owned()), now);
            return;
        }

        if self.write_into_the_cells(text, true, now) {
            return;
        }

        self.take_in(text, true, now);
    }

    pub fn insert(&mut self, text: &str, now: Instant) {
        if self.who_types_into_cells().is_some() {
            self.composing.clear();
            self.is_stale = true;
            self.write_into_the_cells(text, false, now);
            return;
        }

        self.take_in(text, false, now);
    }

    fn take_in(&mut self, text: &str, is_pasted: bool, now: Instant) {
        self.settle(now);
        self.composing.clear();
        self.is_stale = true;

        if self.is_sought_in_a_menu(text) {
            return;
        }

        if let Some(Over::Palette(palette)) = &mut self.over {
            let before = palette.field.text.clone();

            if is_pasted {
                palette.paste(text);
            } else {
                palette.insert(text);
            }

            self.tell_what_is_asked_for(Some(&before), now);
            return;
        }

        if self.is_covered() {
            return;
        }

        if self.tell_the_app(Input::Text(text), now) {
            return;
        }

        if self.is_a_book() && self.dialog.is_none() && self.is_typing_into_the_panel() {
            let panel = self.panel.get_or_insert_default();

            if is_pasted {
                panel.paste_text(text);
            } else {
                panel.take_text(text);
            }

            return;
        }

        let Some(who) = self.focused else {
            return;
        };

        if let Some(Deed::Type { key, .. }) = self.deed(who)
            && let Some(field) = self.fields.get_mut(&key)
        {
            if is_pasted {
                field.paste(text);
            } else {
                field.insert(text);
            }

            self.tell_what_was_typed(who, now);
        }

        if let Some(Deed::Letters {
            mut field, written, ..
        }) = self.deed(who)
        {
            let composing = String::new();

            if is_pasted {
                field.paste(text);
            } else {
                field.insert(text);
            }

            self.say(written(Written { field, composing }), now);
        }

        self.type_into_the_editor(who, Action::Type(text.to_owned()), now);
    }

    pub fn compose(&mut self, text: String, now: Instant) {
        let deed = self.focused.and_then(|who| self.deed(who));

        if let Some(Deed::Letters { field, written, .. }) = deed {
            let composing = text.clone();

            self.say(written(Written { field, composing }), now);
        }

        self.composing = Secret::new(text);
        self.is_stale = true;
    }
}

fn are_stacked(parts: &[Rect]) -> bool {
    parts.len() > 1 && parts.is_sorted_by(|one, other| one.bottom() <= other.y)
}

fn as_it_turns_to_another_tab(event: &KeyEvent) -> Option<KeyEvent> {
    let held = event.modifiers.without_locks();

    let key = match event.key {
        Key::Tab if held == Modifiers::CONTROL => Key::PageDown,
        Key::Tab if held == Modifiers::CONTROL | Modifiers::SHIFT => Key::PageUp,
        _ => return None,
    };

    Some(KeyEvent {
        key,
        modifiers: Modifiers::CONTROL,
        ..event.clone()
    })
}

fn is_for_a_field(event: &KeyEvent) -> bool {
    let held = event.modifiers.without_locks();

    let key = match event.key {
        Key::Letter(letter) if !letter.is_ascii() => {
            event.on_a_latin_layout.map_or(event.key, Key::Letter)
        }

        key => key,
    };

    match key {
        Key::Escape | Key::Function(_) | Key::Tab => false,
        Key::Letter('a' | 'c' | 'v' | 'x' | 'y' | 'z')
        | Key::Left
        | Key::Right
        | Key::Home
        | Key::End
        | Key::Backspace
        | Key::Delete => (held & !(Modifiers::CONTROL | Modifiers::SHIFT)).is_empty(),
        _ => (held & !Modifiers::SHIFT).is_empty(),
    }
}

fn is_marking(event: &KeyEvent) -> bool {
    let held = event.modifiers.without_locks();

    match event.key {
        Key::Letter('a') => held == Modifiers::CONTROL,
        Key::Left | Key::Right | Key::Home | Key::End => held.has(Modifiers::SHIFT),
        _ => false,
    }
}

fn is_pasting(event: &KeyEvent) -> bool {
    let held = event.modifiers.without_locks();

    matches!(event.key, Key::Letter('v')) && held == Modifiers::CONTROL
        || matches!(event.key, Key::Insert) && held == Modifiers::SHIFT
}

fn steps_of(event: &KeyEvent) -> Option<f64> {
    const LEAP: f64 = 10.0;

    let by = match event.key {
        Key::Up => 1.0,
        Key::Down => -1.0,
        Key::PageUp => LEAP,
        Key::PageDown => -LEAP,
        _ => return None,
    };

    event.modifiers.without_locks().is_empty().then_some(by)
}

fn typed_in_reach(number: Number, written: &str) -> Option<f64> {
    let open = Number {
        least: f64::MIN,
        most: f64::MAX,
        ..number
    };
    let value = open.read(written)?;

    (value >= number.least).then(|| value.min(number.most))
}
