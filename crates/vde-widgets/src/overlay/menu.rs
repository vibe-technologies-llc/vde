use std::hash::Hash;

use vde_core::{Key, KeyEvent, Modifiers, Picture, Stroke};

use super::{Entry, Picked};
use crate::{
    Entrance, Icon, Ink, Measure, Rect, Row, Size, Sketch, keycaps::keys_in_short, named,
    overlay::behind_the_chosen,
};

const ROW: f32 = 30.0;
const PICTURE: f32 = 18.0;
const AFTER_THE_PICTURE: f32 = 8.0;
const PARTING: f32 = 9.0;
const AROUND: f32 = 5.0;
const ASIDE: f32 = 9.0;
const ICON: f32 = 15.0;
const AFTER_THE_ICON: f32 = 10.0;
const BEFORE_THE_CHORD: f32 = 28.0;
const TURN: f32 = 10.0;
const NARROWEST: f32 = 190.0;
const WIDEST: f32 = 420.0;
const FROM_THE_EDGE: f32 = 4.0;
const OVER_ITS_PARENT: f32 = 4.0;
const MOVES_AFTER: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line<T> {
    Item(Entry<T>),
    Told(String),
    Parting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu<T> {
    lines: Vec<Line<T>>,
    at: (f32, f32),
    chosen: Option<usize>,
    scrolled: f32,
    is_let_go_of: bool,
    came_at: Option<(f32, f32)>,
    tallest: f32,
    list: Option<List>,
}

#[derive(Clone, Debug, PartialEq)]
struct List {
    ticked: Option<usize>,
    pictures: Vec<Option<Picture>>,
    wide: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Laid {
    card: Rect,
    list: Rect,
    most: f32,
}

impl<T> Line<T> {
    fn item(&self) -> Option<&Entry<T>> {
        match self {
            Self::Item(item) => Some(item),
            Self::Told(_) | Self::Parting => None,
        }
    }

    fn of(entry: Entry<T>) -> Self {
        if entry.text.is_empty() {
            Self::Told(entry.about)
        } else {
            Self::Item(entry)
        }
    }

    fn height(&self, row: f32, measure: &Measure) -> f32 {
        match self {
            Self::Item(_) | Self::Told(_) => measure.of(row).max(measure.plain.height),
            Self::Parting => measure.of(PARTING),
        }
    }
}

impl<T: Clone> Menu<T> {
    pub fn of(groups: Vec<Vec<Entry<T>>>, at: (f32, f32)) -> Option<Self> {
        let mut lines = Vec::new();

        for group in groups.into_iter().filter(|group| !group.is_empty()) {
            if !lines.is_empty() {
                lines.push(Line::Parting);
            }

            lines.extend(group.into_iter().map(Line::of));
        }

        (!lines.is_empty()).then_some(Self {
            lines,
            at,
            chosen: None,
            scrolled: 0.0,
            is_let_go_of: false,
            came_at: None,
            tallest: f32::INFINITY,
            list: None,
        })
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().filter_map(|line| match line {
            Line::Item(entry) => Some(entry.text.as_str()),
            Line::Told(_) | Line::Parting => None,
        })
    }

    pub fn as_a_list(
        self,
        ticked: Option<usize>,
        pictures: Vec<Option<Picture>>,
        wide: f32,
    ) -> Self {
        Self {
            chosen: ticked,
            list: Some(List {
                ticked,
                pictures,
                wide,
            }),
            ..self
        }
    }

    pub fn of_a_few_rows_around(self, place: usize, measure: &Measure) -> Self {
        const ROWS: f32 = 12.5;

        let row = measure.of(ROW);
        let tallest = row * ROWS;
        let whole = self.top_of(self.lines.len(), measure);

        let scrolled = self.top_of(place, measure) + (row - tallest) / 2.0;

        Self {
            tallest,
            scrolled: scrolled.clamp(0.0, (whole - tallest).max(0.0)),
            ..self
        }
    }

    pub fn led_by_keys(self) -> Self {
        Self {
            chosen: self.chosen.or(Some(0)),
            is_let_go_of: true,
            ..self
        }
    }

    pub const fn chosen_place(&self) -> Option<usize> {
        self.chosen
    }

    pub fn leads_on(&self, place: usize) -> bool {
        self.entry_at(place).is_some_and(Entry::leads_on)
    }

    pub fn means_at(&self, place: usize) -> Option<&T> {
        self.entry_at(place).map(|entry| &entry.means)
    }

    pub fn marks(&mut self, place: Option<usize>) -> bool {
        let is_another = self.chosen != place;

        self.chosen = place;
        is_another
    }

    fn entry_at(&self, place: usize) -> Option<&Entry<T>> {
        self.lines.get(place)?.item()
    }

    pub fn row_at(&self, place: usize, window: Rect, measure: &Measure) -> Option<Rect> {
        self.entry_at(place)?;

        let laid = self.laid_out(window, measure);
        let row = Rect {
            y: laid.list.y + self.top_of(place, measure) - self.scrolled.min(laid.most),
            height: self.lines[place].height(ROW, measure),
            ..laid.list
        };

        Some(Rect {
            y: row.y.min(laid.list.bottom() - row.height).max(laid.list.y),
            ..row
        })
    }

    pub fn hangs_beside(row: Rect, card: Rect, measure: &Measure) -> Rect {
        let over = measure.of(OVER_ITS_PARENT);

        Rect {
            x: card.x + over,
            y: row.y - measure.of(AROUND),
            width: (card.width - 2.0 * over).max(1.0),
            height: row.height,
        }
    }

    pub fn card_beside(&self, beside: Rect, window: Rect, measure: &Measure) -> Rect {
        let edge = measure.of(FROM_THE_EDGE);
        let card = self.card(window, measure);

        let (first, last) = (window.x + edge, window.right() - edge - card.width);
        let (after, before) = (beside.right(), beside.x - card.width);

        let x = if after <= last || before < first {
            after
        } else {
            before
        };

        Rect {
            x: x.min(last).max(first).round(),
            y: beside
                .y
                .min(window.bottom() - edge - card.height)
                .max(window.y + edge)
                .round(),
            ..card
        }
    }

    pub(crate) fn picked(&self) -> Option<&Entry<T>> {
        self.lines.get(self.chosen?)?.item()
    }

    fn take(&self) -> Picked<T> {
        self.picked()
            .map_or(Picked::Nothing, |item| Picked::Taken(item.means.clone()))
    }

    pub fn rows(&self, window: Rect, measure: &Measure) -> Vec<Row> {
        let laid = self.laid_out(window, measure);
        let entries = self
            .lines
            .iter()
            .filter(|line| line.item().is_some())
            .count();
        let mut top = laid.list.y - self.scrolled.min(laid.most);
        let mut rows = Vec::with_capacity(entries);

        for (place, line) in self.lines.iter().enumerate() {
            let height = line.height(ROW, measure);
            let rect = Rect {
                y: top,
                height,
                ..laid.list
            };

            top += height;

            if let Some(item) = line.item() {
                rows.push(Row {
                    place,
                    of: entries,
                    rect,
                    name: item.text.clone(),
                    about: item.about.clone(),
                    keys: item.key().cloned().unwrap_or_default(),
                    is_chosen: self.chosen == Some(place),
                    is_ticked: self.list.as_ref().map(|list| list.ticked == Some(place)),
                });
            }
        }

        rows
    }

    pub fn take_the_line(&mut self, place: usize) -> Picked<T> {
        if self.lines.get(place).and_then(Line::item).is_none() {
            return Picked::Nothing;
        }

        self.chosen = Some(place);
        self.take()
    }

    pub fn typed(&mut self, event: &KeyEvent, window: Rect, measure: &Measure) -> Picked<T> {
        let event = &*event.on_the_main_keys();

        if event.stroke == Stroke::Release {
            return Picked::Nothing;
        }

        let count = self.lines.len();
        let last = count - 1;
        let is_plain = (event.modifiers.without_locks() & !Modifiers::SHIFT).is_empty();
        let is_back =
            event.key == Key::Up || event.key == Key::Tab && event.modifiers.has(Modifiers::SHIFT);

        match event.key {
            Key::Menu if event.stroke == Stroke::Repeat => return Picked::Nothing,
            Key::Escape | Key::Left | Key::Menu => return Picked::Left,
            Key::Enter | Key::Letter(' ') => return self.take(),
            _ if is_back => self.go_from(self.chosen.unwrap_or(0) + last, last),
            Key::Down | Key::Tab => self.go_from(self.chosen.map_or(0, |chosen| chosen + 1), 1),
            Key::Home | Key::PageUp => self.go_from(0, 1),
            Key::End | Key::PageDown => self.go_from(last, last),

            Key::Letter(letter) if is_plain => {
                let after = self.chosen.map_or(0, |chosen| chosen + 1);

                let found = (0..count).map(|step| (after + step) % count).find(|place| {
                    self.lines[*place]
                        .item()
                        .and_then(|item| item.text.chars().next())
                        .is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
                });

                self.chosen = found.or(self.chosen);
            }

            _ => return Picked::Nothing,
        }

        self.show_the_chosen(window, measure);
        Picked::Moved
    }

    fn go_from(&mut self, start: usize, step: usize) {
        let count = self.lines.len();

        self.chosen = (0..count)
            .map(|steps| (start + steps * step) % count)
            .find(|place| self.lines[*place].item().is_some());
    }

    fn show_the_chosen(&mut self, window: Rect, measure: &Measure) {
        let laid = self.laid_out(window, measure);

        let Some(chosen) = self.chosen else {
            return;
        };
        let top = self.top_of(chosen, measure);

        let bottom = top + self.lines[chosen].height(ROW, measure);

        self.scrolled = self
            .scrolled
            .clamp((bottom - laid.list.height).max(0.0), top)
            .min(laid.most);
    }

    fn top_of(&self, place: usize, measure: &Measure) -> f32 {
        self.lines[..place]
            .iter()
            .map(|line| line.height(ROW, measure))
            .sum()
    }

    pub fn scroll(&mut self, by: f32, (x, y): (f32, f32), window: Rect, measure: &Measure) {
        let most = self.laid_out(window, measure).most;

        self.scrolled = (self.scrolled + by).clamp(0.0, most);
        self.point(x, y, window, measure);
    }

    fn place_at(&self, x: f32, y: f32, window: Rect, measure: &Measure) -> Option<usize> {
        let laid = self.laid_out(window, measure);

        if !laid.list.holds(x, y) {
            return None;
        }

        let mut top = laid.list.y - self.scrolled.min(laid.most);

        self.lines.iter().position(|line| {
            let height = line.height(ROW, measure);
            let is_here = (top..top + height).contains(&y);

            top += height;
            is_here && line.item().is_some()
        })
    }

    pub fn point(&mut self, x: f32, y: f32, window: Rect, measure: &Measure) -> bool {
        let chosen = self.place_at(x, y, window, measure);

        if chosen.is_some() {
            let far_from = |(from_x, from_y): (f32, f32)| {
                (x - from_x).hypot(y - from_y) > measure.of(MOVES_AFTER)
            };
            let came_at = *self.came_at.get_or_insert((x, y));

            self.is_let_go_of |= far_from(self.at) && far_from(came_at);
        }

        let has_moved = chosen != self.chosen;

        self.chosen = chosen;
        has_moved
    }

    pub fn card(&self, window: Rect, measure: &Measure) -> Rect {
        self.laid_out(window, measure).card
    }

    pub fn window_for(card: Rect, measure: &Measure) -> Rect {
        card.inset(-measure.of(FROM_THE_EDGE))
    }

    pub fn holds(&self, x: f32, y: f32, window: Rect, measure: &Measure) -> bool {
        self.laid_out(window, measure).card.holds(x, y)
    }

    pub fn pressed(&mut self, x: f32, y: f32, window: Rect, measure: &Measure) -> Picked<T> {
        if !self.holds(x, y, window, measure) {
            return Picked::Left;
        }

        self.chosen = self.place_at(x, y, window, measure);
        self.is_let_go_of = true;
        Picked::Nothing
    }

    pub fn released(&mut self, x: f32, y: f32, window: Rect, measure: &Measure) -> Picked<T> {
        let was_moved_to = self.is_let_go_of;

        self.is_let_go_of = true;

        if !was_moved_to || self.place_at(x, y, window, measure).is_none() {
            return Picked::Nothing;
        }

        self.chosen = self.place_at(x, y, window, measure);
        self.take()
    }

    fn has_icons(&self) -> bool {
        self.list.is_some()
            || self
                .lines
                .iter()
                .filter_map(Line::item)
                .any(|item| !matches!(item.icon, Icon::Blank | Icon::Right))
    }

    fn beside_the_icons(&self) -> f32 {
        if self.has_icons() {
            ICON + AFTER_THE_ICON
        } else {
            0.0
        }
    }

    fn laid_out(&self, window: Rect, measure: &Measure) -> Laid {
        let around = measure.of(AROUND);
        let edge = measure.of(FROM_THE_EDGE);
        let chord_of = |item: &Entry<T>| {
            item.key().map_or(0.0, |chord| {
                let turn = if item.leads_on() {
                    measure.of(TURN + ASIDE)
                } else {
                    0.0
                };

                measure.width_in(Size::Small, &keys_in_short(chord))
                    + measure.of(BEFORE_THE_CHORD)
                    + turn
            })
        };

        let widest = self
            .lines
            .iter()
            .map(|line| match line {
                Line::Item(item) if self.list.is_some() => measure.width_of(&item.text),
                Line::Item(item) => measure.width_of(&item.text) + chord_of(item),
                Line::Told(text) => measure.width_of(text),
                Line::Parting => 0.0,
            })
            .fold(0.0, f32::max);
        let beside_the_text = match &self.list {
            Some(list) => {
                let picture = if list.pictures.iter().any(Option::is_some) {
                    PICTURE + AFTER_THE_PICTURE
                } else {
                    0.0
                };

                2.0 * ASIDE + ICON + AFTER_THE_ICON + picture
            }

            None => 2.0 * ASIDE + self.beside_the_icons(),
        };
        let narrowest = self
            .list
            .as_ref()
            .map_or_else(|| measure.of(NARROWEST), |list| list.wide);

        let width = (widest + measure.of(beside_the_text) + 2.0 * around)
            .clamp(narrowest, measure.of(WIDEST).max(narrowest))
            .min(window.width - 2.0 * edge)
            .ceil();

        let whole = self.top_of(self.lines.len(), measure);
        let height = (whole.min(self.tallest) + 2.0 * around)
            .min(window.height - 2.0 * edge)
            .max(1.0);

        let (x, y) = self.at;
        let left = match &self.list {
            Some(list) => x + list.wide - width,
            None if x + width + edge <= window.right() => x,
            None => x - width,
        };
        let top = if y + height + edge <= window.bottom() {
            y
        } else {
            y - height
        };
        let within = |at: f32, start: f32, end: f32| at.min(end).max(start).round();

        let card = Rect::new(
            within(left, window.x + edge, window.right() - edge - width),
            within(top, window.y + edge, window.bottom() - edge - height),
            width,
            height,
        );
        let list = card.inset(around);

        Laid {
            card,
            list,
            most: (whole - list.height).max(0.0),
        }
    }

    pub fn draw(&self, window: Rect, on: &mut Sketch<'_>) {
        self.draw_as(0, (Entrance::Menu, (0.0, -6.0)), window, on);
    }

    pub fn draw_beneath(
        &self,
        level: usize,
        is_before_its_parent: bool,
        window: Rect,
        on: &mut Sketch<'_>,
    ) {
        const COMES_FROM: f32 = 6.0;

        let across = if is_before_its_parent {
            COMES_FROM
        } else {
            -COMES_FROM
        };
        let who = Entrance::Of(named(("menu beneath", level)));

        self.draw_as(level, (who, (across, 0.0)), window, on);
    }

    fn draw_as(
        &self,
        level: usize,
        (who, from): (Entrance, (f32, f32)),
        window: Rect,
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let laid = self.laid_out(window, on.measure);
        let scrolled = self.scrolled.min(laid.most).round();

        let radius = if self.list.is_some() { 12.0 } else { 9.0 };

        on.enter(who, from);
        on.card(laid.card, wear.raised, on.of(radius));

        let outer = on.clip_within(laid.list);
        let mut top = laid.list.y - scrolled;

        for (place, line) in self.lines.iter().enumerate() {
            let height = line.height(ROW, on.measure);
            let row = Rect {
                y: top,
                height,
                ..laid.list
            };

            top += height;

            match line {
                Line::Item(item) => {
                    let is_chosen = self.chosen == Some(place);

                    match &self.list {
                        Some(list) => item.draw_in_a_list(list, place, row, is_chosen, on),

                        None => {
                            item.draw_at((level, place), row, (is_chosen, self.has_icons()), on)
                        }
                    }
                }

                Line::Told(text) => {
                    let aside = on.of(ASIDE);
                    let left = row.x + aside + on.of(self.beside_the_icons());

                    let within = Rect {
                        x: left,
                        width: (row.right() - aside - left).max(0.0),
                        ..row
                    };

                    on.left(within, text, Ink::of(wear.faint, wear.raised));
                }

                Line::Parting => {
                    let line = row.centered(row.width - on.of(2.0 * ASIDE), on.thin());

                    on.fill(line, wear.line, 0.0);
                }
            }
        }

        on.clip_to(outer);
        on.scrolled(
            &format!("menu {level}"),
            laid.list,
            (scrolled, laid.most),
            true,
        );
        on.entered();
    }
}

impl<T> Entry<T> {
    pub const LEADS_ON: &str = "›";

    fn leads_on(&self) -> bool {
        self.icon == Icon::Right || self.chords.iter().any(|chord| chord == Self::LEADS_ON)
    }

    fn key(&self) -> Option<&String> {
        self.chords.first().filter(|chord| *chord != Self::LEADS_ON)
    }

    fn draw_in_a_list(
        &self,
        list: &List,
        place: usize,
        row: Rect,
        is_chosen: bool,
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let behind = if is_chosen {
            behind_the_chosen(&wear)
        } else {
            wear.raised
        };
        let aside = on.of(ASIDE);
        let tick = Rect::new(row.x + aside, row.y, on.of(ICON), row.height);
        let mut left = tick.right() + on.of(AFTER_THE_ICON);

        on.glow(("menu", place), row, behind, on.of(6.0), is_chosen);

        if list.ticked == Some(place) {
            on.icon_within(tick, ICON, Icon::Check, wear.faint, behind);
        }

        if let Some(Some(picture)) = list.pictures.get(place) {
            let side = on.of(PICTURE);
            let within = Rect {
                x: left,
                width: side,
                ..row
            };

            on.picture_amid(within, side, picture);
            left += side + on.of(AFTER_THE_PICTURE);
        }

        let within = Rect {
            x: left,
            width: (row.right() - aside - left).max(0.0),
            ..row
        };

        on.left(within, &self.text, Ink::of(wear.text, behind));
    }

    pub fn draw_in_a_menu(
        &self,
        place: impl Hash,
        row: Rect,
        is_chosen: bool,
        on: &mut Sketch<'_>,
    ) {
        self.draw_at(place, row, (is_chosen, true), on);
    }

    fn draw_at(
        &self,
        place: impl Hash,
        row: Rect,
        (is_chosen, is_beside_icons): (bool, bool),
        on: &mut Sketch<'_>,
    ) {
        let wear = *on.wear;
        let behind = if is_chosen {
            behind_the_chosen(&wear)
        } else {
            wear.raised
        };
        let aside = on.of(ASIDE);
        let icon = Rect::new(row.x + aside, row.y, on.of(ICON), row.height);
        let left = if is_beside_icons {
            icon.right() + on.of(AFTER_THE_ICON)
        } else {
            icon.x
        };

        let within = Rect {
            x: left,
            width: (row.right() - aside - left).max(0.0),
            ..row
        };

        on.glow(("menu", place), row, behind, on.of(6.0), is_chosen);

        let warns = match self.icon {
            Icon::Prohibited => Some(wear.danger),
            Icon::Pause => Some(wear.warning),
            _ => None,
        };
        let ink = if is_chosen { wear.text } else { wear.faint };

        let ink = warns.unwrap_or(ink);

        if self.icon != Icon::Right {
            on.icon_within(icon, ICON, self.icon, ink, behind);
        }

        let turned = if self.leads_on() {
            let side = on.of(TURN);
            let turn = Rect {
                x: within.right() - side,
                width: side,
                ..within
            };

            on.icon_within(turn, TURN, Icon::Right, ink, behind);
            side + on.of(ASIDE)
        } else {
            0.0
        };
        let before_the_turn = Rect {
            width: (within.width - turned).max(0.0),
            ..within
        };

        let taken = self.key().map_or(0.0, |chord| {
            on.right(
                before_the_turn,
                &keys_in_short(chord),
                Ink::of(wear.faint, behind).small(),
            ) + on.of(ASIDE)
        });

        on.left(
            Rect {
                width: (within.width - turned - taken).max(0.0),
                ..within
            },
            &self.text,
            Ink::of(warns.unwrap_or(wear.text), behind),
        );
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Key, KeyEvent, Keypad, Modifiers, Stroke};
    use vde_theme::{Appearance, Theme};

    use super::{Entry, Menu, Picked, keys_in_short};
    use crate::{
        Icon, Rect, Shape, Sketch, Wear,
        overlay::tests::{WINDOW, measure},
    };

    fn item(text: &'static str) -> Entry<&'static str> {
        Entry {
            means: text,
            icon: Icon::Copy,
            text: text.to_owned(),
            about: String::new(),
            chords: vec!["ctrl+shift+c".to_owned()],
            marked: None,
        }
    }

    fn menu(at: (f32, f32)) -> Menu<&'static str> {
        Menu::of(
            vec![
                vec![item("Copy"), item("Paste")],
                Vec::new(),
                vec![item("Close")],
            ],
            at,
        )
        .unwrap()
    }

    fn typed(menu: &mut Menu<&'static str>, key: Key) -> Picked<&'static str> {
        let event = KeyEvent::pressed(key, Modifiers::NONE);

        menu.typed(&event, WINDOW, &measure())
    }

    fn middle_of(menu: &Menu<&'static str>, place: usize, window: Rect) -> (f32, f32) {
        let measure = measure();
        let laid = menu.laid_out(window, &measure);
        let half = menu.lines[place].height(super::ROW, &measure) / 2.0;

        (
            laid.list.x + 20.0,
            laid.list.y + menu.top_of(place, &measure) + half - menu.scrolled,
        )
    }

    #[test]
    fn the_number_block_walks_a_menu_as_the_arrows_do() {
        let (mut block, mut arrows) = (menu((0.0, 0.0)), menu((0.0, 0.0)));

        for (of_the_block, ordinary) in [
            (Keypad::Down, Key::Down),
            (Keypad::Down, Key::Down),
            (Keypad::End, Key::End),
            (Keypad::Up, Key::Up),
            (Keypad::Enter, Key::Enter),
        ] {
            let picked = typed(&mut block, Key::Keypad(of_the_block));

            assert_eq!(picked, typed(&mut arrows, ordinary));
        }
    }

    #[test]
    fn a_list_begins_at_what_is_ticked_and_is_as_wide_as_what_it_hangs_from() {
        let narrow = menu((100.0, 40.0)).as_a_list(Some(1), Vec::new(), 196.0);
        let wide = menu((100.0, 40.0)).as_a_list(None, Vec::new(), 300.0);
        let card = narrow.laid_out(WINDOW, &measure()).card;

        assert_eq!(narrow.picked().unwrap().text, "Paste");
        assert_eq!(narrow.clone().led_by_keys().picked().unwrap().text, "Paste");
        assert_eq!((card.x, card.width), (100.0, 196.0));
        assert_eq!(wide.laid_out(WINDOW, &measure()).card.width, 300.0);
        assert_eq!(wide.picked(), None);
    }

    #[test]
    fn a_menu_without_icons_leaves_no_room_for_them() {
        let bare = |icon| {
            let all = ["Library", "Friends"].map(|text| Entry { icon, ..item(text) });

            Menu::of(vec![all.into()], (10.0, 10.0)).unwrap()
        };

        assert_eq!(bare(Icon::Blank).beside_the_icons(), 0.0);
        assert_eq!(bare(Icon::Right).beside_the_icons(), 0.0);
        assert!(bare(Icon::Copy).beside_the_icons() > 0.0);
    }

    #[test]
    fn a_menu_stays_within_the_window_wherever_it_is_opened() {
        for window in [WINDOW, Rect::new(0.0, 0.0, 320.0, 80.0)] {
            for at in [(0.0, 0.0), (999.0, 599.0), (500.0, 300.0), (319.0, 79.0)] {
                let Rect {
                    x,
                    y,
                    width,
                    height,
                } = menu(at).laid_out(window, &measure()).card;

                assert!(x >= 0.0 && y >= 0.0, "{at:?}");
                assert!(x + width <= window.width, "{at:?}");
                assert!(y + height <= window.height, "{at:?}");
            }
        }
    }

    #[test]
    fn an_entry_that_only_tells_something_is_never_chosen() {
        let told = Entry {
            about: "Joined".to_owned(),
            ..item("")
        };
        let mut menu = Menu::of(vec![vec![told, item("Leave")]], (10.0, 10.0)).unwrap();

        let (x, y) = middle_of(&menu, 0, WINDOW);

        assert_eq!(typed(&mut menu, Key::Down), Picked::Moved);
        assert_eq!(menu.picked().unwrap().text, "Leave");
        assert_eq!(menu.pressed(x, y, WINDOW, &measure()), Picked::Nothing);
        assert_eq!(menu.released(x, y, WINDOW, &measure()), Picked::Nothing);
    }

    #[test]
    fn keys_go_round_past_what_parts_the_groups_and_letters_find_an_item() {
        let mut menu = menu((10.0, 10.0));

        assert_eq!(typed(&mut menu, Key::Enter), Picked::Nothing);

        for wanted in ["Copy", "Paste", "Close", "Copy"] {
            assert_eq!(typed(&mut menu, Key::Down), Picked::Moved);
            assert_eq!(menu.picked().unwrap().text, wanted);
        }

        for wanted in ["Close", "Paste"] {
            typed(&mut menu, Key::Up);

            assert_eq!(menu.picked().unwrap().text, wanted);
        }

        for wanted in ["Close", "Copy", "Close"] {
            typed(&mut menu, Key::Letter('c'));

            assert_eq!(menu.picked().unwrap().text, wanted);
        }

        let held = KeyEvent {
            stroke: Stroke::Repeat,
            ..KeyEvent::pressed(Key::Menu, Modifiers::NONE)
        };

        assert_eq!(typed(&mut menu, Key::Enter), Picked::Taken("Close"));
        assert_eq!(menu.typed(&held, WINDOW, &measure()), Picked::Nothing);
        assert_eq!(typed(&mut menu, Key::Menu), Picked::Left);
        assert_eq!(typed(&mut menu, Key::Escape), Picked::Left);
    }

    #[test]
    fn the_press_that_opened_it_takes_nothing_unless_it_was_dragged_to_an_item() {
        let measure = measure();
        let mut clicked = menu((100.0, 100.0));

        assert_eq!(
            clicked.released(102.0, 108.0, WINDOW, &measure),
            Picked::Nothing
        );

        let (x, y) = middle_of(&clicked, 1, WINDOW);

        assert_eq!(clicked.pressed(x, y, WINDOW, &measure), Picked::Nothing);
        assert_eq!(
            clicked.released(x, y, WINDOW, &measure),
            Picked::Taken("Paste")
        );
        assert_eq!(clicked.pressed(900.0, 5.0, WINDOW, &measure), Picked::Left);

        let mut dragged = menu((100.0, 100.0));

        let (first_x, first_y) = middle_of(&dragged, 0, WINDOW);
        let (x, y) = middle_of(&dragged, 3, WINDOW);

        dragged.point(first_x, first_y, WINDOW, &measure);

        assert!(dragged.point(x, y, WINDOW, &measure));
        assert_eq!(
            dragged.released(x, y, WINDOW, &measure),
            Picked::Taken("Close")
        );
    }

    #[test]
    fn a_menu_that_came_to_lie_under_a_still_pointer_is_not_chosen_from_as_it_lets_go() {
        let measure = measure();
        let mut menu = menu((100.0, 100.0));

        let (x, y) = middle_of(&menu, 3, WINDOW);

        menu.point(x, y, WINDOW, &measure);
        menu.point(x + 1.0, y, WINDOW, &measure);

        assert_eq!(menu.released(x, y, WINDOW, &measure), Picked::Nothing);

        menu.pressed(x, y, WINDOW, &measure);

        assert_eq!(
            menu.released(x, y, WINDOW, &measure),
            Picked::Taken("Close")
        );
    }

    #[test]
    fn a_menu_of_a_few_rows_opens_around_the_one_it_is_told_and_goes_no_further_than_its_ends() {
        let measure = measure();
        let entries = || (0..40).map(|_| item("Copy")).collect();

        let opened = |place| {
            Menu::of(vec![entries()], (100.0, 0.0))
                .unwrap()
                .of_a_few_rows_around(place, &measure)
        };
        let is_seen = |menu: &Menu<&'static str>, place: usize| {
            let laid = menu.laid_out(WINDOW, &measure);
            let row = menu.rows(WINDOW, &measure)[place].rect;

            row.y >= laid.list.y - 0.5 && row.bottom() <= laid.list.bottom() + 0.5
        };

        for place in [0, 1, 20, 38, 39] {
            assert!(is_seen(&opened(place), place), "{place}");
        }

        assert!(!is_seen(&opened(20), 0) && !is_seen(&opened(20), 39));
        assert!(opened(0).scrolled == 0.0);
    }

    #[test]
    fn a_menu_longer_than_the_window_is_scrolled_to_what_is_chosen() {
        let window = Rect::new(0.0, 0.0, 320.0, 80.0);
        let measure = measure();
        let mut menu = menu((10.0, 10.0));

        menu.typed(
            &KeyEvent::pressed(Key::End, Modifiers::NONE),
            window,
            &measure,
        );

        let (x, y) = middle_of(&menu, 3, window);

        assert!(menu.scrolled > 0.0);
        assert_eq!(menu.place_at(x, y, window, &measure), Some(3));
    }

    #[test]
    fn a_submenu_has_its_first_row_level_with_the_row_it_hangs_from() {
        let measure = measure();
        let parent = menu((100.0, 100.0));

        let card = parent.card(WINDOW, &measure);
        let row = parent.row_at(1, WINDOW, &measure).unwrap();

        let beneath = menu((0.0, 0.0));
        let beside = Menu::<&str>::hangs_beside(row, card, &measure);

        let placed = beneath.card_beside(beside, WINDOW, &measure);
        let first = beneath
            .row_at(0, Menu::<&str>::window_for(placed, &measure), &measure)
            .unwrap();

        assert_eq!(first.y, row.y);
        assert!(placed.x < card.right() && placed.x > card.right() - 10.0);
    }

    #[test]
    fn a_submenu_without_room_goes_to_the_other_side_and_up() {
        let measure = measure();
        let parent = menu((WINDOW.right() - 1.0, WINDOW.bottom() - 1.0));

        let card = parent.card(WINDOW, &measure);
        let row = parent.row_at(3, WINDOW, &measure).unwrap();

        let beside = Menu::<&str>::hangs_beside(row, card, &measure);
        let placed = menu((0.0, 0.0)).card_beside(beside, WINDOW, &measure);

        assert!(placed.right() > card.x && placed.right() < card.x + 10.0);
        assert!(placed.y < row.y && placed.bottom() <= WINDOW.bottom());
    }

    #[test]
    fn everything_in_it_is_drawn_with_its_chord_beside_it() {
        let wear = Wear::of(Theme::of(Appearance::Dark));
        let measure = measure();

        let mut sketch = Sketch::new(&wear, &measure);

        menu((10.0, 10.0)).draw(WINDOW, &mut sketch);

        let written: Vec<&str> = sketch
            .shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();

        for text in ["Copy", "Paste", "Close"] {
            assert!(written.contains(&text), "{written:?}");
        }

        assert_eq!(keys_in_short("ctrl+page-up"), "Ctrl+PgUp");
        assert!(written.contains(&"Ctrl+Shift+C"));
    }

    #[test]
    fn nothing_to_do_is_no_menu() {
        assert!(Menu::<()>::of(vec![Vec::new()], (0.0, 0.0)).is_none());
    }
}
