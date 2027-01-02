use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Keypad, Modifiers};
use vde_document::{Action, Dropped, Rope, Row, Rows, Selection};
use vde_wayland::PointerButton;
use vde_widgets::{Walk, named};

use super::{Face, Holding, Over};
use crate::{
    app::{App, Place},
    desk::Wish,
    editor::{Board, Viewport},
    element::Editor,
    page::Deed,
};

const AGAIN_WITHIN: u32 = 400;
const AGAIN_AS_NEAR_AS: f32 = 6.0;
const DRAGS_EVERY: Duration = Duration::from_millis(30);
const MOST_AS_PRIMARY: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Letters,
    Words,
    Lines,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Clicked {
    at: u32,
    x: f32,
    y: f32,
    times: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CarriedText {
    pub from: String,
    pub range: Range<usize>,
}

struct Writing<M> {
    editor: Editor<M>,
    board: Board,
}

#[derive(Clone, Copy)]
enum AsSeen {
    To(usize, bool),
    By(Key),
}

impl Unit {
    fn around(self, text: &Rope, at: usize) -> Range<usize> {
        match self {
            Self::Letters => at..at,
            Self::Words => text.word_at(at),
            Self::Lines => text.line_at(at),
        }
    }
}

impl<A: App> Face<A> {
    fn editor_in_view(&self, key: &str) -> Option<Editor<A::Message>> {
        let mut found = None;

        self.view_in_use().each_editor(&mut |editor| {
            if editor.key == key {
                found = Some(editor.clone());
            }
        });
        found
    }

    fn written(&self, who: u64) -> Option<Writing<A::Message>> {
        let Some(Deed::Edit { key, board }) = self.deed(who) else {
            return None;
        };

        Some(Writing {
            editor: self.editor_in_view(&key)?,
            board,
        })
    }

    pub(super) fn is_writing(&self) -> bool {
        let deed = self.focused.and_then(|who| self.deed(who));

        matches!(deed, Some(Deed::Edit { .. }))
    }

    pub(super) fn keeps_the_keys_where_they_are(&self) -> bool {
        let mut has_an_editor_that_keeps_them = false;

        self.view_in_use().each_editor(&mut |editor| {
            has_an_editor_that_keeps_them |= editor.takes_the_keys;
        });
        self.view_in_use().each_grid(&mut |grid| {
            has_an_editor_that_keeps_them |= grid.takes_the_keys;
        });

        let is_a_lock = self.app.place() == Place::Lock;

        has_an_editor_that_keeps_them
            && (self.is_writing() || self.who_types_into_cells().is_some())
            || (has_an_editor_that_keeps_them || is_a_lock) && self.is_typing_in_a_field()
    }

    fn viewport(&mut self, editor: &Editor<A::Message>) -> &mut Viewport {
        self.editors.entry(editor.key.clone()).or_default()
    }

    fn act(&mut self, editor: &Editor<A::Message>, action: Action, now: Instant) {
        self.say((editor.done)(action), now);
    }

    fn select(
        &mut self,
        editor: &Editor<A::Message>,
        (anchor, head): (usize, usize),
        follows: bool,
        now: Instant,
    ) {
        let selection = Selection { anchor, head };

        self.act(editor, Action::Select { selection, follows }, now);
    }

    pub(super) fn follow_the_cursor(&mut self) -> bool {
        let mut there = Vec::new();

        self.view_in_use().each_editor(&mut |editor| {
            let who = named(("editor", &editor.key));

            if let Some(Deed::Edit { board, .. }) = self.page.of(who).map(|target| &target.deed) {
                there.push((editor.key.clone(), editor.shown.clone(), board.clone()));
            }
        });

        let mut has_moved = false;

        for (key, shown, board) in there {
            let view = self.editors.entry(key).or_default();
            let is_followed = view.followed != Some(shown.followed);
            let is_covered_anew = view.kept_from != board.covered;
            let mut board = board;

            if is_followed || board.covered.is_none() {
                has_moved |= view.pushed > 0.0;
                board = board.pushed_down(-view.pushed);
                view.pushed = 0.0;
            }

            has_moved |= view.settle(&board, &shown.text);

            if is_followed {
                view.followed = Some(shown.followed);
                has_moved |= view.reveal(&board, &shown.text, shown.selection.head);
            }

            if is_followed || is_covered_anew {
                view.kept_from = board.covered;
                has_moved |= view.keep_uncovered(&board, &shown.text, shown.selection.range());
            }
        }

        has_moved
    }

    fn copy_the_selection(&mut self, editor: &Editor<A::Message>) -> bool {
        let is_any = !editor.shown.selection.is_empty();

        if is_any {
            self.wish(Wish::Copy(editor.shown.selected()));
        }

        is_any
    }

    pub(super) fn type_in_an_editor(&mut self, event: &KeyEvent, now: Instant) -> bool {
        let Some(who) = self.focused else {
            return false;
        };
        let Some(Writing { editor, board }) = self.written(who) else {
            return false;
        };

        let moves_on = editor.tall.is_some() && event.key == Key::Tab;

        if !is_for_an_editor(event) || moves_on {
            return false;
        }

        let held = event.modifiers.without_locks();
        let is_with_control = held.has(Modifiers::CONTROL);
        let is_with_shift = held.has(Modifiers::SHIFT);

        if held == Modifiers::ALT {
            let is_up = event.key == Key::Up;

            self.viewport(&editor).forgets_its_way();
            self.act(&editor, Action::MoveLines { is_up }, now);
            return true;
        }

        if event.key == Key::Menu || held == Modifiers::SHIFT && event.key == Key::Function(10) {
            self.open_a_menu_at_the_cursor(who, &editor, &board);
            return true;
        }

        if is_a_way(event.key) {
            self.walk_the_text(&editor, &board, event, now);
            return true;
        }

        self.viewport(&editor).forgets_its_way();

        match event.key {
            Key::Insert if is_with_control => {
                self.copy_the_selection(&editor);
            }

            Key::Insert if is_with_shift => self.wish(Wish::Paste),

            Key::Delete if is_with_shift && !is_with_control => {
                if self.copy_the_selection(&editor) {
                    self.act(&editor, Action::Cut, now);
                }
            }

            Key::Letter(letter) if is_with_control => {
                let letter = event
                    .on_a_latin_layout
                    .filter(|_| !letter.is_ascii())
                    .unwrap_or(letter)
                    .to_ascii_lowercase();

                match letter {
                    'a' => self.act(&editor, Action::SelectAll, now),

                    'c' => {
                        self.copy_the_selection(&editor);
                    }

                    'x' => {
                        if self.copy_the_selection(&editor) {
                            self.act(&editor, Action::Cut, now);
                        }
                    }

                    'v' => self.wish(Wish::Paste),
                    'z' if is_with_shift => self.act(&editor, Action::Redo, now),
                    'z' => self.act(&editor, Action::Undo, now),
                    'y' => self.act(&editor, Action::Redo, now),
                    'd' => self.act(&editor, Action::Double, now),
                    '/' => self.act(&editor, Action::Comment, now),
                    _ => return false,
                }
            }

            Key::Keypad(Keypad::Divide) if is_with_control => {
                self.act(&editor, Action::Comment, now);
            }

            Key::Enter => self.act(&editor, Action::Newline, now),
            Key::Tab if is_with_shift => self.act(&editor, Action::Outdent, now),
            Key::Tab => self.act(&editor, Action::Indent, now),

            Key::Backspace => {
                let by_word = is_with_control;

                self.act(&editor, Action::Erase { by_word }, now);
            }

            Key::Delete => {
                let by_word = is_with_control;

                self.act(&editor, Action::Delete { by_word }, now);
            }

            _ => {
                let typed: String = event
                    .text
                    .chars()
                    .filter(|letter| !letter.is_control())
                    .collect();

                if typed.is_empty() || is_with_control {
                    return false;
                }

                self.act(&editor, Action::Type(typed), now);
            }
        }

        true
    }

    fn walk_the_text(
        &mut self,
        editor: &Editor<A::Message>,
        board: &Board,
        event: &KeyEvent,
        now: Instant,
    ) {
        let way = event.key;
        let held = event.modifiers.without_locks();
        let is_with_control = held.has(Modifiers::CONTROL);
        let keeps_the_other_end = held.has(Modifiers::SHIFT);

        let text = &editor.shown.text;
        let selection = editor.shown.selection;
        let chosen = selection.range();
        let head = selection.head;
        let rows = board.rows(text);
        let view = *self.viewport(editor);

        let row = rows.of(head);
        let leans_ahead = view.leans_ahead == Some(head);
        let collapses = !keeps_the_other_end && !chosen.is_empty() && !is_with_control;
        let page = board.rows_in_sight().saturating_sub(1).max(1);

        let as_seen = walked_as_seen(board, &rows, row, selection, leans_ahead, event);
        let way = match as_seen {
            Some(AsSeen::By(key)) => key,
            _ => way,
        };
        let mut goal = None;

        let (target, leans_ahead) = match way {
            _ if let Some(AsSeen::To(place, leans_ahead)) = as_seen => (place, leans_ahead),
            Key::Left if collapses => (chosen.start, false),
            Key::Right if collapses => (chosen.end, false),
            Key::Left if is_with_control => (text.previous_word(head), false),
            Key::Right if is_with_control => (text.next_word(head), false),
            Key::Left => (text.previous_letter(head), false),
            Key::Right => (text.next_letter(head), false),
            Key::Home if is_with_control => (0, true),
            Key::End if is_with_control => (text.len(), false),

            Key::Home => {
                let indented = text.start_of_the_text_in(row.line).min(row.end);

                if rows.is_the_first_of_its_line(row) && head != indented {
                    (indented, true)
                } else {
                    (row.start, true)
                }
            }

            Key::End => (rows.end_of(row), false),

            _ => {
                let x = view
                    .goal
                    .unwrap_or_else(|| board.x_of(&rows, row, head, leans_ahead));
                let count = match way {
                    Key::PageUp | Key::PageDown => page,
                    _ => 1,
                };
                let is_up = matches!(way, Key::Up | Key::PageUp);
                let mut reached = row;
                let mut walked = 0;

                for _ in 0..count {
                    let next = if is_up {
                        rows.before(reached)
                    } else {
                        rows.after(reached)
                    };
                    let Some(next) = next else {
                        break;
                    };

                    reached = next;
                    walked += 1;
                }

                goal = Some(x);

                if matches!(way, Key::PageUp | Key::PageDown) {
                    let by = walked as f32 * board.row;

                    self.viewport(editor)
                        .scroll_down(board, text, if is_up { -by } else { by });
                }

                if walked > 0 {
                    board.place_in(&rows, reached, x)
                } else if is_up {
                    (0, true)
                } else {
                    (text.len(), false)
                }
            }
        };

        let view = self.viewport(editor);

        view.goal = goal;
        view.leans_ahead = leans_ahead.then_some(target);

        let anchor = if keeps_the_other_end {
            selection.anchor
        } else {
            target
        };

        self.select(editor, (anchor, target), true, now);
    }

    fn open_a_menu_at_the_cursor(&mut self, who: u64, editor: &Editor<A::Message>, board: &Board) {
        let view = self.viewport(editor);
        let caret = board.caret_of(view, &editor.shown.text, editor.shown.selection.head);
        let at = caret.map_or((board.text.x, board.text.y), |caret| {
            (caret.x, caret.bottom())
        });

        self.open_the_menu(who, at, true);
    }

    pub(super) fn type_into_the_editor(&mut self, who: u64, action: Action, now: Instant) -> bool {
        let Some(Writing { editor, .. }) = self.written(who) else {
            return false;
        };

        self.viewport(&editor).forgets_its_way();
        self.act(&editor, action, now);
        true
    }

    pub(super) fn clicked_again(&mut self, at: u32, (x, y): (f32, f32)) -> u8 {
        let near = AGAIN_AS_NEAR_AS * self.measure.scale;
        let times = self
            .clicked
            .filter(|last| {
                at.wrapping_sub(last.at) < AGAIN_WITHIN && (last.x - x).hypot(last.y - y) < near
            })
            .map_or(1, |last| last.times % 3 + 1);

        self.clicked = Some(Clicked { at, x, y, times });
        times
    }

    pub(super) fn press_an_editor(
        &mut self,
        who: u64,
        button: PointerButton,
        (x, y): (f32, f32),
        at: u32,
        now: Instant,
    ) {
        let Some(Writing { editor, board }) = self.written(who) else {
            return;
        };

        self.focused = Some(who);

        let text = editor.shown.text.clone();
        let measure = self.measure.clone();
        let view = *self.viewport(&editor);

        let down = board.bar_down(&view, &text, &measure);
        let across = board.bar_across(&view, &text, &measure);

        if button == PointerButton::Left
            && let Some(bar) = down.filter(|bar| bar.track.holds(x, y))
        {
            let grab = if bar.thumb.holds(bar.thumb.x, y) {
                y - bar.thumb.y
            } else {
                bar.thumb.height / 2.0
            };

            self.holding = Some(Holding::Down { who, grab });
            self.drag_a_bar(who);
            return;
        }

        if button == PointerButton::Left
            && let Some(bar) = across.filter(|bar| bar.track.holds(x, y))
        {
            let grab = if bar.thumb.holds(x, bar.thumb.y) {
                x - bar.thumb.x
            } else {
                bar.thumb.width / 2.0
            };

            self.holding = Some(Holding::Across { who, grab });
            self.drag_a_bar(who);
            return;
        }

        if button == PointerButton::Left
            && let Some(noted) = &editor.margin.noted
            && let Some(line) = board.noted_at(&view, &text, &editor.margin.notes, (x, y))
        {
            self.say(noted(line), now);
            return;
        }

        let (place, leans_ahead) = board.caret_at(&view, &text, (x, y));

        let kept = self.viewport(&editor);

        kept.goal = None;
        kept.leans_ahead = leans_ahead.then_some(place);

        let is_of_the_numbers = x < board.area.x + board.gutter;

        match button {
            PointerButton::Left => {
                let times = self.clicked_again(at, (x, y));
                let unit = match times {
                    _ if is_of_the_numbers => Unit::Lines,
                    1 => Unit::Letters,
                    2 => Unit::Words,
                    _ => Unit::Lines,
                };
                let around = unit.around(&text, place);
                let extends = self.keys_held.has(Modifiers::SHIFT);
                let chosen = editor.shown.selection.range();

                let is_picked_up = times == 1
                    && !extends
                    && !is_of_the_numbers
                    && chosen.contains(&place)
                    && chosen.len() <= MOST_AS_PRIMARY;

                if is_picked_up {
                    self.holding = Some(Holding::Chosen {
                        who,
                        from: (x, y),
                        place,
                    });
                    return;
                }

                let from = if extends {
                    let anchor = editor.shown.selection.anchor;

                    anchor..anchor
                } else {
                    around.clone()
                };

                self.holding = Some(Holding::Text {
                    who,
                    from: (from.start, from.end),
                    unit,
                });

                if extends {
                    self.select(&editor, (from.start, place), false, now);
                } else {
                    self.select(&editor, (around.start, around.end), false, now);
                }
            }

            PointerButton::Middle => {
                self.select(&editor, (place, place), false, now);
                self.wish(Wish::PastePrimary);
            }

            PointerButton::Right => {
                if !editor.shown.selection.range().contains(&place) {
                    self.select(&editor, (place, place), false, now);
                    self.settle(now);
                }

                self.open_the_menu(who, (x, y), false);
            }

            _ => {}
        }
    }

    pub(super) fn let_go_of_what_was_chosen(&mut self, who: u64, place: usize, now: Instant) {
        if let Some(Writing { editor, .. }) = self.written(who) {
            self.select(&editor, (place, place), false, now);
        }
    }

    pub(super) fn carry_the_text(&mut self, who: u64, from: (f32, f32), at: (f32, f32)) {
        let Some(Writing { editor, .. }) = self.written(who) else {
            return;
        };

        if self.is_far_enough_to_carry(from, at) {
            self.holding = None;
            self.carried_text = Some(CarriedText {
                from: editor.key.clone(),
                range: editor.shown.selection.range(),
            });
            self.wish(Wish::CarryText(editor.shown.selected()));
        }
    }

    pub(super) fn mark_where_it_lands(&mut self) {
        let landing = self.hung.and_then(|who| self.landing_in(who));
        let in_a_field = self
            .hung
            .and_then(|who| Some((who, self.landing_in_a_field(who)?.1)));
        let mut is_elsewhere = self.lands_in_a_field != in_a_field;

        self.lands_in_a_field = in_a_field;

        for (key, view) in &mut self.editors {
            let at = landing
                .as_ref()
                .filter(|(landing, _)| landing == key)
                .map(|(_, at)| *at);

            is_elsewhere |= view.landing != at;
            view.landing = at;
        }

        self.is_stale |= is_elsewhere;
    }

    pub fn forget_what_it_carried(&mut self) {
        self.carried_text = None;
    }

    pub fn moves_what_hangs(&self) -> bool {
        let landing = self.hung.and_then(|who| {
            self.landing_in(who)
                .or_else(|| self.landing_in_a_field(who))
        });

        !self.keys_held.has(Modifiers::CONTROL)
            && self
                .carried_text
                .as_ref()
                .zip(landing)
                .is_some_and(|(carried, (over, _))| carried.from == over)
    }

    fn landing_in(&self, who: u64) -> Option<(String, usize)> {
        if self.is_brought_files {
            return None;
        }

        let Writing { editor, board } = self.written(who)?;
        let view = self.editors.get(&editor.key)?;

        let at = board.place_at(view, &editor.shown.text, self.pointed?);

        Some((editor.key, at))
    }

    pub(super) fn pull_of_the_editor(&self, who: u64) -> f32 {
        let (Some(Writing { editor, board }), Some((_, y))) = (self.written(who), self.pointed)
        else {
            return 0.0;
        };
        let Some(view) = self.editors.get(&editor.key) else {
            return 0.0;
        };

        let (can_go_up, can_go_down) = board.can_scroll(view, &editor.shown.text);

        self.pull_near_the_edge(board.area, y, (can_go_up, can_go_down))
    }

    pub(super) fn scroll_the_editor_below(&mut self, who: u64, by: f32) -> bool {
        let Some(Writing { editor, board }) = self.written(who) else {
            return false;
        };

        self.viewport(&editor)
            .scroll_down(&board, &editor.shown.text, by);
        self.is_stale = true;
        true
    }

    pub(super) fn drop_into_an_editor(&mut self, who: u64, text: &str, now: Instant) {
        let (Some(Writing { editor, board }), Some(pointed)) = (self.written(who), self.pointed)
        else {
            return;
        };
        let view = *self.viewport(&editor);
        let shown = &editor.shown;

        let at = board.place_at(&view, &shown.text, pointed);

        let carried = self.carried_text.take().filter(|carried| {
            carried.from == editor.key
                && carried.range == shown.selection.range()
                && shown.selected() == text
        });

        self.focused = Some(who);

        if let Some(CarriedText { range, .. }) = carried {
            let is_a_copy = self.keys_held.has(Modifiers::CONTROL);

            self.act(
                &editor,
                Action::Drop(Dropped {
                    from: range,
                    at,
                    is_a_copy,
                }),
                now,
            );
        } else {
            self.select(&editor, (at, at), false, now);
            self.settle(now);
            self.paste(text, now);
        }
    }

    fn overshoot(&self, board: &Board) -> (f32, f32) {
        let Some((x, y)) = self.pointed else {
            return (0.0, 0.0);
        };
        let past = |at: f32, from: f32, to: f32| (at - from).min(0.0) + (at - to).max(0.0);

        let across = if board.columns.is_none() {
            past(x, board.text.x, board.text.right())
        } else {
            0.0
        };

        (across, past(y, board.text.y, board.area.bottom()))
    }

    pub(super) fn drag_the_selection(&mut self, now: Instant) {
        let Some(Holding::Text { who, from, unit }) = self.holding else {
            return;
        };
        let (Some(Writing { editor, board }), Some((x, y))) = (self.written(who), self.pointed)
        else {
            return;
        };

        if self.overshoot(&board) == (0.0, 0.0) {
            self.drags_at = None;
        } else if self.drags_at.is_none() {
            self.drags_at = Some(now);
        }

        let text = &editor.shown.text;
        let view = *self.viewport(&editor);
        let within = (
            x.clamp(board.text.x, board.text.right()),
            y.clamp(board.text.y, board.area.bottom() - 1.0),
        );

        let (place, leans_ahead) = board.caret_at(&view, text, within);
        let around = unit.around(text, place);
        let (start, end) = from;

        let chosen = if place < start {
            (end, around.start)
        } else {
            (start, around.end.max(end))
        };
        let selection = editor.shown.selection;

        if chosen != (selection.anchor, selection.head) {
            self.viewport(&editor).leans_ahead = leans_ahead.then_some(place);
            self.select(&editor, chosen, false, now);
        }
    }

    pub(super) fn drag_on(&mut self, now: Instant) {
        const MOST_ROWS: f32 = 6.0;
        const SHARE: f32 = 0.5;

        if self.drags_at.is_none_or(|due| due > now) {
            return;
        }

        self.drags_at = None;

        if self.drag_on_over_the_cells(now) {
            return;
        }

        let Some(Holding::Text { who, .. }) = self.holding else {
            return;
        };
        let Some(Writing { editor, board }) = self.written(who) else {
            return;
        };
        let (across, down) = self.overshoot(&board);

        if (across, down) == (0.0, 0.0) {
            return;
        }

        let most = MOST_ROWS * board.row;
        let by = |past: f32| (past * SHARE).clamp(-most, most);
        let text = &editor.shown.text;
        let view = self.viewport(&editor);

        view.scroll_down(&board, text, by(down));
        view.scroll_across(&board, text, by(across));
        self.is_stale = true;
        self.drag_the_selection(now);
        self.drags_at = Some(now + DRAGS_EVERY);
    }

    pub(super) fn drag_a_bar(&mut self, who: u64) {
        let holding = self.holding;
        let (Some(Writing { editor, board }), Some((x, y))) = (self.written(who), self.pointed)
        else {
            return;
        };
        let measure = self.measure.clone();
        let text = &editor.shown.text;
        let view = self.viewport(&editor);

        match holding {
            Some(Holding::Down { grab, .. }) => {
                if let Some(bar) = board.bar_down(view, text, &measure) {
                    let room = (bar.track.height - bar.thumb.height).max(1.0);

                    view.drag_down(&board, text, (y - grab - bar.track.y) / room);
                }
            }

            Some(Holding::Across { grab, .. }) => {
                if let Some(bar) = board.bar_across(view, text, &measure) {
                    let room = (bar.track.width - bar.thumb.width).max(1.0);

                    view.drag_across(&board, text, (x - grab - bar.track.x) / room);
                }
            }

            _ => {}
        }

        self.is_stale = true;
    }

    pub(super) fn let_go_of_the_text(&mut self, who: u64) {
        self.drags_at = None;

        if let Some(Writing { editor, .. }) = self.written(who) {
            let chosen = editor.shown.selection.range();

            if !chosen.is_empty() && chosen.len() <= MOST_AS_PRIMARY {
                self.wish(Wish::CopyPrimary(editor.shown.selected()));
            }
        }
    }

    pub(super) fn editor_at(&self, (x, y): (f32, f32)) -> Option<u64> {
        let target = self.page.at(x, y)?;

        matches!(target.deed, Deed::Edit { .. }).then_some(target.who)
    }

    pub(super) fn scroll_the_editor(
        &mut self,
        at: (f32, f32),
        (across, down): (f32, f32),
        now: Instant,
    ) -> bool {
        if !matches!(self.over, None | Some(Over::Leaf(_))) {
            return false;
        }

        let Some(Writing { editor, board }) = self.editor_at(at).and_then(|who| self.written(who))
        else {
            return false;
        };

        if let Some(zoomed) = editor
            .zoomed
            .as_ref()
            .filter(|_| self.keys_held.has(Modifiers::CONTROL))
        {
            self.wheel(zoomed, down, now);
            return true;
        }

        let (across, down) = if self.keys_held.has(Modifiers::SHIFT) {
            (across + down, 0.0)
        } else {
            (across, down)
        };
        let text = &editor.shown.text;
        let view = self.viewport(&editor);

        view.scroll_down(&board, text, down);
        view.scroll_across(&board, text, across);
        true
    }

    pub fn scroll_across(&mut self, by: f32, now: Instant) {
        let Some(at) = self.pointed else {
            return;
        };

        if self.scroll_the_editor(at, (by, 0.0), now) {
            self.is_stale = true;
        } else if by == 0.0 || !self.scroll_the_cells((by, 0.0), true, now) {
            self.scroll_what_goes_sideways(at, by);
        }
    }

    pub(super) fn is_over_the_text_of_an_editor(&self, (x, y): (f32, f32)) -> bool {
        let Some(Writing { editor, board }) =
            self.editor_at((x, y)).and_then(|who| self.written(who))
        else {
            return false;
        };
        let view = self.editors.get(&editor.key).copied().unwrap_or_default();
        let text = &editor.shown.text;

        let is_on_a_bar = [
            board.bar_down(&view, text, &self.measure),
            board.bar_across(&view, text, &self.measure),
        ]
        .into_iter()
        .flatten()
        .any(|bar| bar.track.holds(x, y));

        let is_on_a_note = editor.margin.noted.is_some()
            && board
                .noted_at(&view, text, &editor.margin.notes, (x, y))
                .is_some();

        !is_on_a_bar && !is_on_a_note && x >= board.area.x + board.gutter
    }

    pub(super) fn is_on_a_bar_of_an_editor(&self, at: (f32, f32)) -> bool {
        let Some(Writing { editor, board }) = self.editor_at(at).and_then(|who| self.written(who))
        else {
            return false;
        };
        let view = self.editors.get(&editor.key).copied().unwrap_or_default();
        let text = &editor.shown.text;

        [
            board.bar_down(&view, text, &self.measure),
            board.bar_across(&view, text, &self.measure),
        ]
        .into_iter()
        .flatten()
        .any(|bar| bar.track.holds(at.0, at.1))
    }
}

fn walked_as_seen(
    board: &Board,
    rows: &Rows<'_>,
    row: Row,
    selection: Selection,
    leans_ahead: bool,
    event: &KeyEvent,
) -> Option<AsSeen> {
    if !matches!(event.key, Key::Left | Key::Right) {
        return None;
    }

    let set = board.set(rows.text, row, (selection.head, ""))?;

    if !set.has_leftward_letters() {
        return None;
    }

    let chosen = selection.range();
    let is_within_the_row = chosen.start >= set.row.start && chosen.end <= set.row.end;
    let collapses = !chosen.is_empty() && event.modifiers.without_locks().is_empty();

    if collapses && !is_within_the_row {
        return None;
    }

    let selected = collapses.then(|| set.shown_at(chosen.start)..set.shown_to(chosen.end));
    let caret = set.caret(selection.head, leans_ahead);

    let walk = caret.walks(&set.text, || Arc::clone(&set.spans), selected, event)?;

    Some(match walk {
        Walk::By(key) => AsSeen::By(key),

        Walk::To(next) if collapses || next != caret => {
            let (place, leans_ahead) = set.place_from(next);

            AsSeen::To(place, leans_ahead)
        }

        Walk::To(_) => {
            let is_onward = (event.key == Key::Right) != set.columns.is_leftward;
            let beyond = if is_onward && set.row.end < row.end {
                Some((set.row.end, true))
            } else if !is_onward && set.row.start > row.start {
                Some((rows.text.previous_letter(set.row.start), false))
            } else if is_onward {
                rows.after(row).map(|next| (next.start, true))
            } else {
                rows.before(row)
                    .map(|previous| (rows.end_of(previous), false))
            };
            let (place, leans_ahead) = beyond.unwrap_or((selection.head, leans_ahead));

            AsSeen::To(place, leans_ahead)
        }
    })
}

fn is_a_way(key: Key) -> bool {
    matches!(
        key,
        Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
    )
}

pub(super) fn is_for_an_editor(event: &KeyEvent) -> bool {
    let held = event.modifiers.without_locks();

    if held == Modifiers::ALT {
        return matches!(event.key, Key::Up | Key::Down);
    }

    if !(held & !(Modifiers::CONTROL | Modifiers::SHIFT)).is_empty() {
        return false;
    }

    let is_with_control = held.has(Modifiers::CONTROL);

    match event.key {
        Key::Escape => false,
        Key::Function(10) => held == Modifiers::SHIFT,
        Key::Function(_) => false,
        Key::PageUp | Key::PageDown => !is_with_control,
        Key::Tab => !is_with_control,

        Key::Letter(letter) if is_with_control => {
            let letter = event
                .on_a_latin_layout
                .filter(|_| !letter.is_ascii())
                .unwrap_or(letter)
                .to_ascii_lowercase();

            matches!(letter, 'a' | 'c' | 'd' | 'v' | 'x' | 'y' | 'z' | '/')
        }

        Key::Keypad(Keypad::Divide) => true,
        Key::Enter | Key::Backspace | Key::Delete | Key::Insert | Key::Menu => true,
        key if is_a_way(key) => true,
        _ => !is_with_control,
    }
}

#[cfg(test)]
mod margins;
#[cfg(test)]
mod scripts;

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_config::Settings;
    use vde_core::{Chord, Key, KeyEvent, Modifiers};
    use vde_document::{Action, Document, Ending, Rope, Selection};
    use vde_syntax::{Colouring, Language};
    use vde_theme::CodeColours;
    use vde_wayland::{Arrived, Pointed, PointerButton, Source, States};
    use vde_widgets::{Icon, Measure, Rect, Shape};

    use super::Face;
    use crate::{
        app::{App, Command},
        desk::{Desk, Wish},
        editor::Board,
        element::Element,
        extent::Extent,
        page::Deed,
    };

    struct Writer {
        document: Document,
        wraps: bool,
        commands: Vec<&'static str>,
        zoomed: i32,
        colouring: Option<Colouring>,
    }

    #[derive(Clone)]
    enum Message {
        Edit(Action),
        Command(&'static str),
        Zoom(i32),
    }

    impl App for Writer {
        type Message = Message;

        fn title(&self) -> String {
            "Writer".to_owned()
        }

        fn view(&self) -> Element<Message> {
            let mut editor = match Element::editor("text", self.document.snapshot(), Message::Edit)
            {
                Element::Editor(editor) => editor,
                _ => unreachable!(),
            };

            editor.wraps = self.wraps;
            editor.colouring = self.colouring.clone();
            editor.zoomed = Some(std::rc::Rc::new(Message::Zoom));
            Element::stacked(vec![Element::Editor(editor)])
        }

        fn update(&mut self, message: Message, _: &mut Desk<Message>) {
            match message {
                Message::Edit(action) => self.document.apply(action),
                Message::Command(name) => self.commands.push(name),
                Message::Zoom(by) => self.zoomed += by,
            }
        }

        fn commands(&self) -> Vec<Command<Message>> {
            [("Undo", 'z'), ("Find", 'f'), ("Select", 'a')]
                .into_iter()
                .map(|(name, letter)| {
                    Command::new(Icon::Check, name, Message::Command(name))
                        .on(Chord::new(Modifiers::CONTROL, Key::Letter(letter)))
                })
                .collect()
        }
    }

    fn face(text: &str, wraps: bool) -> Face<Writer> {
        let app = Writer {
            document: Document::of(Rope::from(text), Ending::Lf),
            wraps,
            commands: Vec::new(),
            zoomed: 0,
            colouring: None,
        };
        let mut face = Face::new(
            app,
            &Settings::default(),
            Desk::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        face.is_still = true;
        face.settle(Instant::now());
        face
    }

    fn board(face: &mut Face<Writer>) -> Board {
        face.settle(Instant::now());

        face.page
            .targets
            .iter()
            .find_map(|target| match &target.deed {
                Deed::Edit { board, .. } => Some(board.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn held(face: &Face<Writer>) -> String {
        let text = face.app.document.text();

        text.slice(0..text.len())
    }

    fn chosen(face: &Face<Writer>) -> Selection {
        face.app.document.selection()
    }

    fn press(face: &mut Face<Writer>, key: Key, held: Modifiers) {
        let text = match key {
            Key::Letter(letter) if (held & !Modifiers::SHIFT).is_empty() => letter.to_string(),
            _ => String::new(),
        };
        let event = KeyEvent {
            text,
            ..KeyEvent::pressed(key, held)
        };

        face.typed(&event, Instant::now());
        face.settle(Instant::now());
    }

    fn write(face: &mut Face<Writer>, text: &str) {
        for letter in text.chars() {
            press(face, Key::Letter(letter), Modifiers::NONE);
        }
    }

    fn cell(face: &mut Face<Writer>, row: usize, column: usize) -> (f32, f32) {
        let board = board(face);

        (
            board.text.x + column as f32 * board.cell,
            board.text.y + (row as f32 + 0.5) * board.row,
        )
    }

    fn point(face: &mut Face<Writer>, (x, y): (f32, f32)) {
        let margins = face.extent.margins();
        let moved = Pointed::Moved {
            x: f64::from(x) + f64::from(margins.left),
            y: f64::from(y) + f64::from(margins.top),
        };

        face.point(moved, Instant::now());
    }

    fn click(face: &mut Face<Writer>, at: (f32, f32), button: PointerButton, time: u32) {
        point(face, at);
        face.point(Pointed::Pressed { button, at: time }, Instant::now());
        face.point(Pointed::Released { button }, Instant::now());
        face.settle(Instant::now());
    }

    fn written_on_screen(face: &Face<Writer>) -> Vec<String> {
        face.shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Specimen { words, .. } => Some(words),
                _ => None,
            })
            .flatten()
            .map(|word| word.text.clone())
            .collect()
    }

    #[test]
    fn what_is_typed_goes_into_the_text_and_its_keys_are_not_taken_for_shortcuts() {
        let mut face = face("", true);

        write(&mut face, "one two");
        press(&mut face, Key::Enter, Modifiers::NONE);
        press(&mut face, Key::Tab, Modifiers::NONE);
        write(&mut face, "x");

        assert_eq!(held(&face), "one two\n\tx");
        assert_eq!(written_on_screen(&face), ["one two", "x"]);

        press(&mut face, Key::Letter('z'), Modifiers::CONTROL);

        assert_eq!(held(&face), "one two\n\t");

        press(
            &mut face,
            Key::Letter('z'),
            Modifiers::CONTROL | Modifiers::SHIFT,
        );

        assert_eq!(held(&face), "one two\n\tx");

        press(&mut face, Key::Backspace, Modifiers::CONTROL);
        press(&mut face, Key::Letter('a'), Modifiers::CONTROL);
        press(&mut face, Key::Letter('f'), Modifiers::CONTROL);

        assert_eq!(face.app.commands, ["Find"]);
        assert_eq!(chosen(&face).range(), 0..face.app.document.text().len());
    }

    #[test]
    fn the_cursor_walks_by_letters_words_rows_and_to_both_ends() {
        let mut face = face("  one two\nab\nthree four", true);
        let at = |face: &Face<Writer>| chosen(face).head;

        press(&mut face, Key::End, Modifiers::NONE);

        assert_eq!(at(&face), 9);

        press(&mut face, Key::Down, Modifiers::NONE);

        assert_eq!(at(&face), 12);

        press(&mut face, Key::Down, Modifiers::NONE);

        assert_eq!(at(&face), 22);

        press(&mut face, Key::Home, Modifiers::NONE);
        press(&mut face, Key::Right, Modifiers::CONTROL);

        assert_eq!(at(&face), 18);

        press(&mut face, Key::Home, Modifiers::CONTROL);
        press(&mut face, Key::End, Modifiers::SHIFT);

        assert_eq!(chosen(&face), Selection { anchor: 0, head: 9 });

        press(&mut face, Key::Left, Modifiers::NONE);

        assert_eq!(chosen(&face), Selection::at(0));

        press(&mut face, Key::Home, Modifiers::NONE);

        assert_eq!(at(&face), 2);

        press(&mut face, Key::Home, Modifiers::NONE);

        assert_eq!(at(&face), 0);
    }

    #[test]
    fn a_click_puts_the_cursor_two_take_a_word_and_three_the_line() {
        let mut face = face("alpha beta\ngamma delta\n", true);

        let place = cell(&mut face, 1, 8);

        click(&mut face, place, PointerButton::Left, 100);

        assert_eq!(chosen(&face), Selection::at(19));

        click(&mut face, place, PointerButton::Left, 200);

        assert_eq!(chosen(&face).range(), 17..22);
        assert!(
            face.wishes()
                .contains(&Wish::CopyPrimary("delta".to_owned()))
        );

        click(&mut face, place, PointerButton::Left, 300);

        assert_eq!(chosen(&face).range(), 11..23);

        click(&mut face, place, PointerButton::Left, 2000);

        assert_eq!(chosen(&face), Selection::at(19));

        let other = cell(&mut face, 0, 2);

        face.wishes();
        click(&mut face, other, PointerButton::Middle, 3000);

        assert_eq!(chosen(&face), Selection::at(2));
        assert_eq!(face.wishes(), [Wish::PastePrimary]);
    }

    fn drop_at(face: &mut Face<Writer>, (x, y): (f32, f32), text: &str) {
        let margins = face.extent.margins();
        let (x, y) = (x + margins.left as f32, y + margins.top as f32);

        let at = Some((f64::from(x), f64::from(y)));

        face.is_brought_files(false);

        assert!(face.hangs(at, Instant::now()));
        assert!(face.editors["text"].landing.is_some());

        face.hangs(None, Instant::now());

        assert_eq!(face.editors["text"].landing, None);

        face.dropped(
            Arrived {
                from: Source::Dropped {
                    x: x as i32,
                    y: y as i32,
                },
                text: text.to_owned(),
                files: Vec::new(),
                are_cut: false,
            },
            Instant::now(),
        );
        face.settle(Instant::now());
    }

    fn pick_up(face: &mut Face<Writer>, from: (f32, f32)) -> Vec<Wish> {
        point(face, from);
        face.point(
            Pointed::Pressed {
                button: PointerButton::Left,
                at: 9000,
            },
            Instant::now(),
        );
        face.settle(Instant::now());
        face.wishes();
        point(face, (from.0 + 30.0, from.1));
        face.wishes()
    }

    fn choose(face: &mut Face<Writer>, anchor: usize, head: usize) {
        face.say(
            Message::Edit(Action::Select {
                selection: Selection { anchor, head },
                follows: false,
            }),
            Instant::now(),
        );
        face.settle(Instant::now());
    }

    #[test]
    fn what_is_chosen_is_carried_and_dropped_where_the_pointer_is() {
        let mut face = face("one two\nthree", false);

        let (inside, below) = (cell(&mut face, 0, 5), cell(&mut face, 1, 5));

        choose(&mut face, 4, 7);

        assert_eq!(
            pick_up(&mut face, inside),
            [Wish::CarryText("two".to_owned())]
        );

        drop_at(&mut face, below, "two");

        assert_eq!(held(&face), "one \nthreetwo");
        assert_eq!(
            chosen(&face),
            Selection {
                anchor: 10,
                head: 13
            }
        );

        drop_at(&mut face, inside, "from elsewhere");

        assert_eq!(held(&face), "one from elsewhere\nthreetwo");
    }

    #[test]
    fn what_is_carried_with_control_is_copied_and_what_is_let_go_at_once_is_chosen_no_more() {
        let mut face = face("one two\nthree", false);

        let (inside, below) = (cell(&mut face, 0, 5), cell(&mut face, 1, 5));

        choose(&mut face, 4, 7);
        click(&mut face, inside, PointerButton::Left, 100);

        assert_eq!(chosen(&face), Selection::at(5));

        choose(&mut face, 4, 7);
        pick_up(&mut face, inside);
        face.holds(Modifiers::CONTROL);
        drop_at(&mut face, below, "two");

        assert_eq!(held(&face), "one two\nthreetwo");
    }

    #[test]
    fn dragging_selects_and_dragging_past_the_edge_scrolls_on_by_itself() {
        let lines: String = (0..500).map(|line| format!("line {line}\n")).collect();
        let mut face = face(&lines, true);

        let from = cell(&mut face, 0, 0);
        let to = cell(&mut face, 2, 4);
        let now = Instant::now();

        point(&mut face, from);
        face.point(
            Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            },
            now,
        );
        point(&mut face, to);

        assert_eq!(chosen(&face).range(), 0..18);
        assert_eq!(face.until(now), None);

        let below = face.extent.window().height + 40.0;

        point(&mut face, (to.0, below));

        let before = chosen(&face).head;

        for step in 0..20 {
            let later = now + Duration::from_millis(40 * step);

            assert!(face.until(later).is_some());

            face.go_on(later);
            face.settle(later);
        }

        assert!(chosen(&face).head > before + 100, "{:?}", chosen(&face));
        assert_eq!(chosen(&face).anchor, 0);

        face.point(
            Pointed::Released {
                button: PointerButton::Left,
            },
            Instant::now(),
        );

        assert_eq!(face.until(Instant::now()), None);
    }

    #[test]
    fn lines_are_commented_doubled_and_moved_by_their_keys() {
        let mut face = face("one\ntwo", true);

        face.app
            .document
            .follows_the_manners_of(Language::Rust.manners());
        face.say(Message::Command("manners"), Instant::now());
        press(&mut face, Key::Letter('/'), Modifiers::CONTROL);

        assert_eq!(held(&face), "// one\ntwo");

        press(
            &mut face,
            Key::Letter('/'),
            Modifiers::CONTROL | Modifiers::SHIFT,
        );

        assert_eq!(held(&face), "one\ntwo");

        press(&mut face, Key::Letter('d'), Modifiers::CONTROL);

        assert_eq!(held(&face), "one\none\ntwo");

        press(&mut face, Key::Down, Modifiers::ALT);

        assert_eq!(held(&face), "one\ntwo\none");

        press(&mut face, Key::Up, Modifiers::ALT);
        press(&mut face, Key::Up, Modifiers::ALT);

        assert_eq!(held(&face), "one\none\ntwo");
        assert_eq!(chosen(&face), Selection::at(0));
    }

    #[test]
    fn what_has_a_language_is_written_in_its_colours_and_the_brackets_at_the_cursor_are_marked() {
        let mut face = face("fn f(a: u8) {}\n// (\nx", false);
        let coloured = |face: &Face<Writer>, sought: &str| {
            face.shapes
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Specimen { words, .. } => Some(words),
                    _ => None,
                })
                .flatten()
                .find(|word| word.text == sought)
                .map(|word| word.colour)
        };

        face.settle(Instant::now());

        assert_eq!(coloured(&face, "fn f(a: u8) {}"), Some(face.wear.text));

        face.app.colouring = Some(Colouring::new(Language::Rust, |_| {}));
        face.say(Message::Command("coloured"), Instant::now());
        face.settle(Instant::now());

        let colours = CodeColours::of(&face.wear);

        assert_eq!(coloured(&face, "fn"), Some(colours.keyword));
        assert_eq!(coloured(&face, "u8"), Some(colours.kind));
        assert_eq!(coloured(&face, "// ("), Some(colours.comment));
        assert_eq!(coloured(&face, "x"), Some(face.wear.text));

        let mut shapes_at = |at| {
            face.say(
                Message::Edit(Action::Select {
                    selection: Selection::at(at),
                    follows: false,
                }),
                Instant::now(),
            );
            face.settle(Instant::now());
            face.shapes.len()
        };

        let plain = shapes_at(1);

        assert_eq!(shapes_at(4), plain + 4);
        assert_eq!(shapes_at(19), plain);
    }

    #[test]
    fn what_is_cut_copied_and_pasted_goes_through_the_clipboard() {
        let mut face = face("one two", true);

        press(&mut face, Key::Right, Modifiers::CONTROL | Modifiers::SHIFT);
        press(&mut face, Key::Letter('x'), Modifiers::CONTROL);
        press(&mut face, Key::Letter('v'), Modifiers::CONTROL);

        assert_eq!(held(&face), " two");
        assert_eq!(face.wishes(), [Wish::Copy("one".to_owned()), Wish::Paste]);

        face.paste("1\r\n2", Instant::now());

        assert_eq!(held(&face), "1\n2 two");

        face.insert("é", Instant::now());

        assert_eq!(held(&face), "1\n2é two");

        face.say(Message::Edit(Action::Undo), Instant::now());
        face.say(Message::Edit(Action::Undo), Instant::now());

        assert_eq!(held(&face), " two");
    }

    #[test]
    fn only_what_is_in_sight_is_written_and_the_cursor_is_brought_into_it() {
        let lines: String = (0..100_000).map(|line| format!("line {line}\n")).collect();
        let mut face = face(&lines, true);

        let shown = written_on_screen(&face);

        assert!(shown.len() < 80);
        assert_eq!(shown[0], "line 0");

        face.say(
            Message::Edit(Action::Select {
                selection: Selection::at(face.app.document.text().line_start(50_000)),
                follows: true,
            }),
            Instant::now(),
        );
        face.settle(Instant::now());

        assert!(written_on_screen(&face).contains(&"line 50000".to_owned()));

        press(&mut face, Key::End, Modifiers::CONTROL);

        assert!(written_on_screen(&face).contains(&"line 99999".to_owned()));
    }

    #[test]
    fn the_wheel_scrolls_and_with_control_it_zooms_and_a_long_line_goes_sideways() {
        let text = format!("{}\n{}", "x".repeat(4000), "line\n".repeat(200));
        let mut face = face(&text, false);

        let middle = cell(&mut face, 3, 3);
        let first = |face: &mut Face<Writer>| {
            face.settle(Instant::now());
            written_on_screen(face)[0].clone()
        };

        point(&mut face, middle);
        face.scroll(100.0, true, Instant::now());

        assert_eq!(first(&mut face), "line");

        face.scroll(-100.0, true, Instant::now());
        face.holds(Modifiers::SHIFT);
        face.scroll(80.0, true, Instant::now());
        face.settle(Instant::now());

        assert_eq!(face.editors["text"].across, 80.0);

        face.holds(Modifiers::CONTROL);
        face.scroll(-1000.0, false, Instant::now());

        assert!(face.app.zoomed < 0);
        assert_eq!(face.editors["text"].top, 0);
    }

    #[test]
    fn what_an_input_method_composes_is_shown_where_it_will_go() {
        let mut face = face("ab", true);

        let extent = Extent {
            states: States {
                is_active: true,
                ..States::default()
            },
            ..face.extent
        };

        face.fits(extent, None);
        press(&mut face, Key::Right, Modifiers::NONE);
        face.compose("ni".to_owned(), Instant::now());
        face.settle(Instant::now());

        assert_eq!(written_on_screen(&face), ["a", "ni", "b"]);

        let typed_at = face.typed_at.unwrap();
        let board = board(&mut face);

        assert_eq!(typed_at.x, board.text.x + board.cell);

        face.insert("你", Instant::now());
        face.settle(Instant::now());

        assert_eq!(held(&face), "a你b");
    }

    #[test]
    fn a_field_of_several_lines_is_as_tall_as_asked_and_tab_leaves_it() {
        struct Form(Document);

        impl App for Form {
            type Message = Action;

            fn title(&self) -> String {
                "Form".to_owned()
            }

            fn view(&self) -> Element<Action> {
                Element::column(vec![
                    Element::lines("notes", self.0.snapshot(), 90.0, |action| action),
                    Element::button("Send", Action::Undo),
                ])
            }

            fn update(&mut self, action: Action, _: &mut Desk<Action>) {
                self.0.apply(action);
            }
        }

        let mut face = Face::new(
            Form(Document::default()),
            &Settings::default(),
            Desk::default(),
            Measure::like(1.0, 8.0, 17.0),
        );
        let now = Instant::now();

        face.settle(now);

        assert_eq!(face.page.targets[0].rect.height, 90.0);
        assert_eq!(face.focused, None);

        face.typed(&KeyEvent::pressed(Key::Tab, Modifiers::NONE), now);
        face.settle(now);
        face.insert("a", now);
        face.typed(&KeyEvent::pressed(Key::Enter, Modifiers::NONE), now);

        assert_eq!(face.app.0.text().slice(0..2), "a\n");

        face.typed(&KeyEvent::pressed(Key::Tab, Modifiers::NONE), now);
        face.settle(now);

        assert_eq!(face.focused, Some(face.page.targets[1].who));
        assert_eq!(face.app.0.text().len(), 2);
    }

    #[test]
    fn a_button_pressed_beside_an_editor_leaves_the_keys_where_they_were() {
        struct Barred(Document);

        impl App for Barred {
            type Message = Action;

            fn title(&self) -> String {
                "Barred".to_owned()
            }

            fn view(&self) -> Element<Action> {
                Element::stacked(vec![
                    Element::row(vec![Element::button("All", Action::SelectAll)]),
                    Element::editor("text", self.0.snapshot(), |action| action),
                ])
            }

            fn update(&mut self, action: Action, _: &mut Desk<Action>) {
                self.0.apply(action);
            }
        }

        let mut face = Face::new(
            Barred(Document::default()),
            &Settings::default(),
            Desk::default(),
            Measure::like(1.0, 8.0, 17.0),
        );
        let now = Instant::now();
        let margins = face.extent.margins();

        face.settle(now);
        face.insert("ab", now);
        face.settle(now);

        let button = face.page.targets[0].rect;

        face.point(
            Pointed::Moved {
                x: f64::from(button.x + 4.0) + f64::from(margins.left),
                y: f64::from(button.y + 4.0) + f64::from(margins.top),
            },
            now,
        );
        face.point(
            Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            },
            now,
        );
        face.point(
            Pointed::Released {
                button: PointerButton::Left,
            },
            now,
        );
        face.settle(now);

        assert_eq!(face.app.0.selection().range(), 0..2);

        face.insert("c", now);

        assert_eq!(face.app.0.text().len(), 1);
    }

    #[test]
    fn an_editor_takes_up_the_whole_window_below_its_bar() {
        let mut face = face("", true);

        let body: Rect = face.room.body;

        assert_eq!(board(&mut face).area, body);
    }
}
