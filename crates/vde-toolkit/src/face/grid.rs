use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use vde_core::{KeyEvent, Modifiers};
use vde_wayland::PointerButton;
use vde_widgets::named;

use super::{Face, Holding};
use crate::{
    app::App,
    element::Turned,
    grid::{GridAt, GridSaid, LaidGrid},
    page::Deed,
    plane::{LaidPlane, PlaneMoved},
};

const DRAGS_EVERY: Duration = Duration::from_millis(30);
const FIRST_STEP: Duration = Duration::from_millis(8);

struct Held<M> {
    takes_the_keys: bool,
    takes_the_pointer: bool,
    follows_the_pointer: bool,
    glides: bool,
    pointer: &'static str,
    said: Turned<M, GridSaid>,
    moved: Option<Turned<M, PlaneMoved>>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Zooming {
    who: u64,
    left: f32,
    last: Instant,
}

impl<A: App> Face<A> {
    fn grid_of(&self, who: u64) -> Option<Held<A::Message>> {
        let mut found = None;

        self.view_in_use().each_grid(&mut |grid| {
            if named(("grid", grid.key)) == who {
                found = Some(Held {
                    takes_the_keys: grid.takes_the_keys,
                    takes_the_pointer: grid.takes_the_pointer,
                    follows_the_pointer: grid.follows_the_pointer,
                    glides: grid.glides,
                    pointer: grid.pointer,
                    said: Rc::clone(grid.said),
                    moved: grid.moved.cloned(),
                });
            }
        });
        found
    }

    fn laid(&self, who: u64) -> Option<&LaidGrid> {
        self.page.grids.iter().find(|grid| grid.who == who)
    }

    fn laid_plane(&self, who: u64) -> Option<&LaidPlane> {
        self.page.planes.iter().find(|plane| plane.who == who)
    }

    fn spot_in_the_cells(&self, who: u64) -> Option<GridAt> {
        let (at, held) = (self.pointed?, self.keys_held);

        match self.laid(who) {
            Some(laid) => Some(laid.at(at, held)),
            None => Some(self.laid_plane(who)?.at(at, held)),
        }
    }

    fn tell_the_plane(&mut self, who: u64, moved: PlaneMoved, now: Instant) -> bool {
        let Some(said) = self.grid_of(who).and_then(|grid| grid.moved) else {
            return false;
        };

        self.say(said(moved), now);
        true
    }

    fn tell_the_cells(&mut self, who: u64, said: GridSaid, now: Instant) -> bool {
        let Some(grid) = self.grid_of(who) else {
            return false;
        };

        self.say((grid.said)(said), now);
        true
    }

    pub(super) fn who_types_into_cells(&self) -> Option<u64> {
        let who = self.focused?;
        let is_covered = self.is_covered() || self.over.is_some() || self.striking.is_some();

        (!is_covered
            && matches!(self.deed(who), Some(Deed::Cells))
            && self.grid_of(who).is_some_and(|grid| grid.takes_the_keys))
        .then_some(who)
    }

    pub(super) fn type_into_the_cells(&mut self, event: &KeyEvent, now: Instant) -> bool {
        self.who_types_into_cells()
            .is_some_and(|who| self.tell_the_cells(who, GridSaid::Key(event.clone()), now))
    }

    pub(super) fn write_into_the_cells(
        &mut self,
        text: &str,
        is_pasted: bool,
        now: Instant,
    ) -> bool {
        let Some(who) = self.who_types_into_cells() else {
            return false;
        };
        let text = text.to_owned();

        let said = if is_pasted {
            GridSaid::Pasted(text)
        } else {
            GridSaid::Written(text)
        };

        self.tell_the_cells(who, said, now)
    }

    pub(super) fn press_the_cells(
        &mut self,
        who: u64,
        button: PointerButton,
        at: u32,
        now: Instant,
    ) {
        let (Some(grid), Some(spot), Some(point)) =
            (self.grid_of(who), self.spot_in_the_cells(who), self.pointed)
        else {
            return;
        };

        self.focused = Some(who);

        if button == PointerButton::Right && !grid.takes_the_pointer {
            self.tell_the_cells(who, GridSaid::Entered, now);
            self.open_the_menu(who, point, false);
            return;
        }

        let times = self.clicked_again(at, point);

        self.holding = Some(Holding::Cells { who, button });
        self.tell_the_cells(
            who,
            GridSaid::Pressed {
                at: spot,
                button,
                times,
            },
            now,
        );
    }

    pub(super) fn drag_over_the_cells(&mut self, now: Instant) {
        let Some(Holding::Cells { who, button }) = self.holding else {
            return;
        };
        let (Some(at), Some(point)) = (self.spot_in_the_cells(who), self.pointed) else {
            return;
        };

        let is_past = self.laid(who).is_some_and(|laid| laid.is_past(point))
            || self.laid_plane(who).is_some_and(|laid| laid.is_past(point));

        if !is_past {
            self.drags_at = None;
        } else if self.drags_at.is_none() {
            self.drags_at = Some(now + DRAGS_EVERY);
        }

        self.tell_the_cells(who, GridSaid::Dragged { at, button }, now);
    }

    pub(super) fn drag_on_over_the_cells(&mut self, now: Instant) -> bool {
        if !matches!(self.holding, Some(Holding::Cells { .. })) {
            return false;
        }

        self.drags_at = None;
        self.drag_over_the_cells(now);
        true
    }

    pub(super) fn let_go_of_the_cells(&mut self, now: Instant) {
        let Some(Holding::Cells { who, button }) = self.holding.take() else {
            return;
        };

        self.drags_at = None;

        if let Some(at) = self.spot_in_the_cells(who) {
            self.tell_the_cells(who, GridSaid::Released { at, button }, now);
        }
    }

    pub(super) fn is_holding_the_cells_by(&self, other: PointerButton) -> bool {
        matches!(self.holding, Some(Holding::Cells { button, .. }) if button == other)
    }

    pub(super) fn enter_the_cells(&mut self, who: u64, now: Instant) {
        if matches!(self.deed(who), Some(Deed::Cells)) {
            self.tell_the_cells(who, GridSaid::Entered, now);
        }
    }

    pub(super) fn cross_the_cells(&mut self, now: Instant) {
        let (Some((x, y)), Some(who)) = (self.pointed, self.cells_below()) else {
            return;
        };
        let Some(rect) = self.page.of(who).map(|target| target.rect) else {
            return;
        };

        let crossed = GridSaid::Crossed {
            across: (x - rect.x) / rect.width.max(1.0),
            down: (y - rect.y) / rect.height.max(1.0),
        };

        self.tell_the_cells(who, crossed, now);
    }

    fn cells_below(&self) -> Option<u64> {
        let (x, y) = self.pointed.filter(|_| !self.is_covered())?;

        let target = self.page.at(x, y)?;

        matches!(target.deed, Deed::Cells).then_some(target.who)
    }

    pub(super) fn scroll_the_cells(
        &mut self,
        (across, down): (f32, f32),
        is_smooth: bool,
        now: Instant,
    ) -> bool {
        if self.over.is_some() {
            return false;
        }

        let Some(who) = self.cells_below() else {
            return false;
        };
        let Some(at) = self.spot_in_the_cells(who) else {
            return false;
        };
        let (wide, tall) = self.laid(who).map_or((1.0, 1.0), |laid| laid.cell);

        let said = GridSaid::Wheeled {
            at,
            across: across / wide,
            down: down / tall,
            is_smooth,
        };

        self.tell_the_cells(who, said, now)
    }

    pub(super) fn is_over_cells(&self) -> bool {
        self.over.is_none() && self.cells_below().is_some()
    }

    pub(super) fn glides_over_the_cells(&self) -> bool {
        self.cells_below()
            .and_then(|who| self.grid_of(who))
            .is_some_and(|grid| grid.glides)
    }

    pub(super) fn tell_the_cells_of_the_pointer(&mut self, now: Instant) {
        let below = self.cells_below().filter(|_| self.over.is_none());
        let before = self.pointed_cells;

        self.pointed_cells = below;

        if let Some(left) = before.filter(|_| before != below) {
            self.tell_the_cells(left, GridSaid::Pointed(None), now);
        }

        let Some(who) = below else {
            return;
        };

        if self
            .grid_of(who)
            .is_some_and(|grid| grid.follows_the_pointer)
            && let Some(at) = self.spot_in_the_cells(who)
        {
            self.tell_the_cells(who, GridSaid::Pointed(Some(at)), now);
        }
    }

    pub(super) fn pointer_over_the_cells(&self, who: u64) -> Option<&'static str> {
        let (x, y) = self.pointed?;

        let is_on_the_bar = self.page.bar_at(x, y).is_some();

        self.grid_of(who)
            .filter(|_| !is_on_the_bar)
            .map(|grid| grid.pointer)
    }

    pub(super) fn scroll_the_cells_by_the_bar(
        &mut self,
        place: usize,
        scrolled: f32,
        now: Instant,
    ) -> bool {
        for laid in self.page.planes.clone() {
            if laid.down == Some(place) {
                return self.tell_the_plane(laid.who, PlaneMoved::Down(scrolled.into()), now);
            }

            if laid.across == Some(place) {
                return self.tell_the_plane(laid.who, PlaneMoved::Across(scrolled.into()), now);
            }
        }

        let laid = self
            .page
            .grids
            .iter()
            .find(|grid| grid.region == Some(place));
        let Some((who, tall)) = laid.map(|laid| (laid.who, laid.cell.1)) else {
            return false;
        };

        self.tell_the_cells(who, GridSaid::ScrolledTo(scrolled / tall), now)
    }

    pub(super) fn tell_the_grids_how_they_fit(&mut self, now: Instant) {
        if self.awaits_its_size {
            return;
        }

        let fits: Vec<_> = self
            .page
            .grids
            .iter()
            .map(|laid| (laid.who, laid.fit()))
            .filter(|(who, fit)| self.fits_told.get(who) != Some(fit))
            .collect();

        for (who, fit) in fits {
            self.fits_told.insert(who, fit);
            self.tell_the_cells(who, GridSaid::Fits(fit), now);
        }

        let planes: Vec<_> = self
            .page
            .planes
            .iter()
            .map(|laid| (laid.who, laid.fit()))
            .filter(|(who, fit)| self.planes_told.get(who) != Some(fit))
            .collect();

        for (who, fit) in planes {
            self.planes_told.insert(who, fit);
            self.tell_the_plane(who, PlaneMoved::Fits(fit), now);
        }

        if self.planes_told.len() > self.page.planes.len() {
            let page = &self.page;

            self.planes_told
                .retain(|who, _| page.planes.iter().any(|laid| laid.who == *who));
        }

        if self.fits_told.len() > self.page.grids.len() {
            let page = &self.page;

            self.fits_told
                .retain(|who, _| page.grids.iter().any(|laid| laid.who == *who));
        }
    }

    pub(super) fn zooms_a_plane(&mut self, down: f64, is_smooth: bool, now: Instant) -> bool {
        const LINES_OF_A_NOTCH: f64 = 3.0;

        if !self.keys_held.has(Modifiers::CONTROL) || self.over.is_some() {
            return false;
        }

        let Some(who) = self
            .cells_below()
            .filter(|who| self.laid_plane(*who).is_some())
        else {
            return false;
        };
        let notches = (-down / LINES_OF_A_NOTCH) as f32;

        self.rests();

        if is_smooth || !self.can_zoom_evenly() {
            self.zoom_the_plane(who, notches, now);
            return true;
        }

        let left = self
            .zooming
            .take()
            .filter(|zooming| zooming.who == who && zooming.left * notches > 0.0)
            .map_or(0.0, |zooming| zooming.left);

        self.zooming = Some(Zooming {
            who,
            left: left + notches,
            last: now.checked_sub(FIRST_STEP).unwrap_or(now),
        });
        self.zoom_on(now);
        true
    }

    fn can_zoom_evenly(&self) -> bool {
        !self.is_still && !self.settled.glides_in.is_zero()
    }

    fn zoom_the_plane(&mut self, who: u64, notches: f32, now: Instant) {
        if let Some(at) = self.spot_in_the_cells(who).map(|at| at.pixels) {
            self.tell_the_plane(who, PlaneMoved::Zoomed { at, notches }, now);
        }
    }

    pub(super) fn zoom_on(&mut self, now: Instant) {
        const LEAST: f32 = 0.02;

        let Some(Zooming { who, left, last }) = self.zooming.take() else {
            return;
        };
        let gone = now.saturating_duration_since(last).as_secs_f32();
        let share = 1.0 - (-gone / self.settled.glides_in.as_secs_f32().max(f32::EPSILON)).exp();

        let step = if left.abs() * (1.0 - share) < LEAST {
            left
        } else {
            left * share
        };

        self.zoom_the_plane(who, step, now);

        if step != left {
            self.zooming = Some(Zooming {
                who,
                left: left - step,
                last: now,
            });
        }
    }

    pub(super) fn drop_into_the_cells(&mut self, who: u64, said: GridSaid, now: Instant) {
        self.focused = Some(who);
        self.tell_the_cells(who, said, now);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        rc::Rc,
        sync::Arc,
        time::{Duration, Instant},
    };

    use vde_aloud::{Role, Unit, slice};
    use vde_config::Settings;
    use vde_core::{Chord, Key, KeyEvent, Modifiers, Rgb, Stroke};
    use vde_render::{CellCursor, CellPlace, CellRow, Cells};
    use vde_wayland::{Pointed, PointerButton};
    use vde_widgets::{Entry, Icon, Lettered, Measure, POINTS_OF_A_CELL, Shape};

    use crate::{
        app::{App, Command},
        desk::Desk,
        element::Element,
        face::Face,
        grid::{Grid, GridAloud, GridAt, GridDown, GridFit, GridLine, GridSaid, GridScroll},
    };

    struct Screen {
        place: CellPlace,
        cells: Rc<Cells>,
        down: GridDown,
        kept: f32,
        takes_the_pointer: bool,
        follows_the_pointer: bool,
        glides: bool,
        said: Vec<GridSaid>,
        searched: usize,
    }

    #[derive(Clone)]
    enum Message {
        Said(GridSaid),
        Search,
    }

    impl App for Screen {
        type Message = Message;

        fn title(&self) -> String {
            "Screen".to_owned()
        }

        fn view(&self) -> Element<Message> {
            Element::Grid(Box::new(Grid {
                key: "screen".to_owned(),
                name: "Screen".to_owned(),
                place: self.place.clone(),
                cells: self.cells.clone(),
                ground: Rgb::new(0, 0, 0),
                around: (4.0, 4.0),
                down: self.down,
                tall: None,
                scroll: GridScroll {
                    above: 0.0,
                    kept: self.kept,
                },
                takes_the_keys: true,
                takes_the_pointer: self.takes_the_pointer,
                follows_the_pointer: self.follows_the_pointer,
                glides: self.glides,
                pointer: "text",
                said: Rc::new(Message::Said),
                menu: Some(Rc::new(|| {
                    vec![vec![Entry {
                        means: Message::Search,
                        icon: Icon::Search,
                        text: "Search".to_owned(),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    }]]
                })),
                beneath: None,
                over: None,
                aloud: Some(Rc::new(spoken)),
            }))
        }

        fn update(&mut self, message: Message, _: &mut Desk<Message>) {
            match message {
                Message::Said(said) => self.said.push(said),
                Message::Search => self.searched += 1,
            }
        }

        fn commands(&self) -> Vec<Command<Message>> {
            vec![
                Command::new(Icon::Search, "Search", Message::Search).on(Chord::new(
                    Modifiers::CONTROL | Modifiers::SHIFT,
                    Key::Letter('f'),
                )),
            ]
        }
    }

    fn spoken() -> GridAloud {
        let line = |number, text: &[(&str, u16)]| GridLine {
            number,
            letters: text
                .iter()
                .map(|(letter, _)| (*letter).to_owned())
                .collect(),
            columns: text.iter().map(|(_, column)| *column).collect(),
        };

        GridAloud {
            lines: vec![
                line(40, &[("l", 0), ("s", 1)]),
                line(41, &[("水", 0), ("x", 2)]),
                line(42, &[]),
            ],
            caret: Some((1, 2)),
        }
    }

    fn cells() -> Cells {
        Cells {
            rows: (0..10).map(|_| Arc::new(CellRow::default())).collect(),
            columns: 40,
            lettered: Lettered {
                family: Arc::from(""),
                points: POINTS_OF_A_CELL,
                weight: 400,
                bold_weight: 700,
                bold: None,
                features: Arc::default(),
                letter_spacing: 0.0,
                line_spacing: 0.0,
                joins: false,
            },
            shift: 0.0,
            cursor: Some(CellCursor {
                row: 2,
                columns: 3..4,
                shape: vde_render::CellCursorShape::Block,
                colour: Rgb::new(255, 255, 255),
                letter: Rgb::new(0, 0, 0),
            }),
            pictures: Vec::new(),
        }
    }

    fn face_of(change: impl FnOnce(&mut Screen)) -> Face<Screen> {
        let mut screen = Screen {
            place: CellPlace::new(),
            cells: Rc::new(cells()),
            down: GridDown::default(),
            kept: 0.0,
            takes_the_pointer: false,
            follows_the_pointer: false,
            glides: true,
            said: Vec::new(),
            searched: 0,
        };

        change(&mut screen);

        let mut face = Face::new(
            screen,
            &Settings::default(),
            Desk::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        face.is_still = true;
        face.settle(Instant::now());
        face
    }

    fn heard(face: &mut Face<Screen>) -> Vec<GridSaid> {
        face.settle(Instant::now());
        std::mem::take(&mut face.app.said)
    }

    fn point(face: &mut Face<Screen>, pointed: Pointed) {
        face.point(pointed, Instant::now());
        face.settle(Instant::now());
    }

    fn point_at(face: &mut Face<Screen>, (column, row): (f32, f32)) {
        let laid = &face.page.grids[0];
        let (x, y) = (
            laid.area.x + column * laid.cell.0,
            laid.area.y + row * laid.cell.1,
        );
        let margins = face.extent.margins();

        point(
            face,
            Pointed::Moved {
                x: f64::from(x) + f64::from(margins.left),
                y: f64::from(y) + f64::from(margins.top),
            },
        );
    }

    fn press(face: &mut Face<Screen>, button: PointerButton, at: u32) {
        point(face, Pointed::Pressed { button, at });
    }

    fn release(face: &mut Face<Screen>, button: PointerButton) {
        point(face, Pointed::Released { button });
    }

    fn cell_of(at: GridAt) -> (f32, f32) {
        (
            (at.column * 10.0).round() / 10.0,
            (at.row * 10.0).round() / 10.0,
        )
    }

    #[test]
    fn the_letters_of_a_grid_are_handed_on_to_be_drawn_and_follow_what_the_app_shows() {
        let mut face = face_of(|_| {});

        assert_eq!(face.cells, face.page.cells());
        assert_eq!(face.cells.len(), 1);

        face.is_seen();
        face.app.cells = Rc::new(Cells {
            cursor: None,
            ..cells()
        });
        face.take_back(Instant::now());
        face.settle(Instant::now());

        assert!(face.has_news());
        assert_eq!(face.cells[0].cells.cursor, None);
    }

    #[test]
    fn what_is_written_in_a_grid_is_told_to_a_screen_reader_with_the_place_of_each_letter() {
        let mut face = face_of(|_| {});

        let window = face.heard(true).window;

        assert!(
            window
                .found(&|node| node.role == Role::Terminal)
                .is_none_or(|node| node.written.is_none())
        );

        face.is_told_of_the_screen_reader(true);
        face.settle(Instant::now());

        let window = face.heard(true).window;
        let node = window.found(&|node| node.role == Role::Terminal).unwrap();
        let written = node.written.as_ref().unwrap();
        let cell = face.page.grids[0].cell;
        let text = |range| slice(&*written.pages, range);

        assert_eq!(text(0..written.pages.len()), "ls\n水x\n");
        assert_eq!(text(0..written.caret), "ls\n水x");
        assert_eq!(
            [0, 2, 3, 6, 8].map(|at| text(written.unit_around(at, Unit::Line))),
            ["ls\n", "ls\n", "水x\n", "水x\n", ""]
        );

        let at = written.extents_of(6..7).unwrap();

        assert_eq!((at.x, at.y), (4 + 2 * cell.0 as i32, 4 + cell.1 as i32));
        assert_eq!(
            written.place_at(4.0 + cell.0 * 1.5, 4.0 + cell.1 * 1.5),
            Some(3)
        );
        assert!(face.shows_cells());
    }

    #[test]
    fn a_grid_says_nothing_of_its_size_before_its_window_has_one() {
        let mut face = face_of(|_| {});
        let says_how_it_fits = |face: &mut Face<Screen>| {
            face.is_stale = true;

            heard(face)
                .iter()
                .any(|said| matches!(said, GridSaid::Fits(_)))
        };

        heard(&mut face);
        face.fits_told.clear();
        face.awaits_its_size = true;

        assert!(!says_how_it_fits(&mut face));

        face.awaits_its_size = false;

        assert!(says_how_it_fits(&mut face));
    }

    #[test]
    fn a_grid_says_once_how_many_letters_fit_and_again_when_the_window_changes() {
        let mut face = face_of(|_| {});
        let fits = |said: Vec<GridSaid>| -> Vec<GridFit> {
            said.into_iter()
                .filter_map(|said| match said {
                    GridSaid::Fits(fit) => Some(fit),
                    _ => None,
                })
                .collect()
        };

        let first = fits(heard(&mut face));

        assert_eq!(first.len(), 1);

        let laid = &face.page.grids[0];

        assert_eq!(
            f32::from(first[0].columns),
            (laid.area.width / laid.cell.0).floor()
        );
        assert_eq!(
            f32::from(first[0].rows),
            (laid.area.height / laid.cell.1).floor()
        );

        face.is_stale = true;

        assert_eq!(fits(heard(&mut face)), []);

        face.app.cells = Rc::new(Cells {
            lettered: Lettered {
                points: 2.0 * POINTS_OF_A_CELL,
                ..cells().lettered
            },
            ..cells()
        });
        face.take_back(Instant::now());

        let second = fits(heard(&mut face));

        assert_eq!(second.len(), 1);
        assert!(second[0].columns < first[0].columns);
    }

    #[test]
    fn the_cells_of_a_grid_are_handed_on_to_be_drawn() {
        let mut face = face_of(|_| {});

        face.settle(Instant::now());

        assert_eq!(face.cells.len(), 1);
        assert!(Rc::ptr_eq(&face.cells[0].cells, &face.app.cells));
    }

    #[test]
    fn keys_reach_the_grid_with_their_release_but_shortcuts_of_the_app_do_not() {
        let mut face = face_of(|_| {});
        let typed = KeyEvent {
            text: "a".to_owned(),
            ..KeyEvent::pressed(Key::Letter('a'), Modifiers::NONE)
        };
        let let_go = KeyEvent {
            stroke: Stroke::Release,
            ..typed.clone()
        };
        let tab = KeyEvent::pressed(Key::Tab, Modifiers::NONE);
        let escape = KeyEvent::pressed(Key::Escape, Modifiers::NONE);
        let search = KeyEvent::pressed(Key::Letter('f'), Modifiers::CONTROL | Modifiers::SHIFT);

        heard(&mut face);

        for event in [&typed, &let_go, &tab, &escape, &search] {
            face.typed(event, Instant::now());
        }

        assert_eq!(
            heard(&mut face),
            [typed, let_go, tab, escape].map(GridSaid::Key)
        );
        assert_eq!(face.app.searched, 1);
    }

    #[test]
    fn what_is_pasted_and_what_an_input_method_writes_are_told_apart() {
        let mut face = face_of(|_| {});

        heard(&mut face);
        face.paste("one\ntwo", Instant::now());
        face.insert("水", Instant::now());

        assert_eq!(
            heard(&mut face),
            [
                GridSaid::Pasted("one\ntwo".to_owned()),
                GridSaid::Written("水".to_owned())
            ]
        );
    }

    #[test]
    fn a_press_a_drag_and_a_release_say_where_they_are_in_letters() {
        let mut face = face_of(|_| {});

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        press(&mut face, PointerButton::Left, 100);
        point_at(&mut face, (8.0, 2.5));
        release(&mut face, PointerButton::Left);
        press(&mut face, PointerButton::Middle, 5000);
        release(&mut face, PointerButton::Middle);

        let said: Vec<_> = heard(&mut face)
            .into_iter()
            .map(|said| match said {
                GridSaid::Pressed { at, button, times } => ("pressed", cell_of(at), button, times),
                GridSaid::Dragged { at, button } => ("dragged", cell_of(at), button, 0),
                GridSaid::Released { at, button } => ("released", cell_of(at), button, 0),
                other => panic!("{other:?}"),
            })
            .collect();

        assert_eq!(
            said,
            [
                ("pressed", (4.5, 1.5), PointerButton::Left, 1),
                ("dragged", (8.0, 2.5), PointerButton::Left, 0),
                ("released", (8.0, 2.5), PointerButton::Left, 0),
                ("pressed", (8.0, 2.5), PointerButton::Middle, 1),
                ("released", (8.0, 2.5), PointerButton::Middle, 0),
            ]
        );
    }

    #[test]
    fn a_drag_past_the_edge_goes_on_while_the_pointer_rests_there() {
        let mut face = face_of(|_| {});

        point_at(&mut face, (4.5, 1.5));
        press(&mut face, PointerButton::Left, 100);
        point_at(&mut face, (4.5, -1.0));
        heard(&mut face);

        for passed in 1..=3 {
            face.go_on(Instant::now() + passed * super::DRAGS_EVERY * 2);
        }

        let said = heard(&mut face);

        assert!(said.len() >= 2, "{said:?}");
        assert!(
            said.iter()
                .all(|said| matches!(said, GridSaid::Dragged { at, .. } if at.row < 0.0))
        );

        point_at(&mut face, (4.5, 1.0));
        release(&mut face, PointerButton::Left);
        heard(&mut face);
        face.go_on(Instant::now() + super::DRAGS_EVERY * 9);

        assert_eq!(heard(&mut face), []);
    }

    #[test]
    fn the_right_button_opens_the_menu_unless_the_program_wants_the_pointer() {
        let mut face = face_of(|_| {});

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        press(&mut face, PointerButton::Right, 100);

        assert!(face.over.is_some());
        assert_eq!(heard(&mut face), [GridSaid::Entered]);

        let mut face = face_of(|screen| screen.takes_the_pointer = true);

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        press(&mut face, PointerButton::Right, 100);

        assert!(face.over.is_none());
        assert!(matches!(
            heard(&mut face)[..],
            [GridSaid::Pressed {
                button: PointerButton::Right,
                ..
            }]
        ));
    }

    #[test]
    fn the_wheel_is_told_in_lines_and_the_bar_in_lines_from_the_top() {
        let mut face = face_of(|screen| screen.kept = 200.0);

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        point(
            &mut face,
            Pointed::Scrolled {
                across: 0.0,
                down: 1.0,
                is_smooth: false,
            },
        );

        let said = heard(&mut face);

        assert!(
            matches!(said[..], [GridSaid::Wheeled { down, across: 0.0, .. }] if down > 0.5),
            "{said:?}"
        );

        let track = face.page.regions[0].bar.unwrap().lane;
        let margins = face.extent.margins();

        point(
            &mut face,
            Pointed::Moved {
                x: f64::from(track.x + track.width / 2.0) + f64::from(margins.left),
                y: f64::from(track.y + 1.0) + f64::from(margins.top),
            },
        );
        heard(&mut face);
        press(&mut face, PointerButton::Left, 100);

        assert_eq!(heard(&mut face), [GridSaid::ScrolledTo(0.0)]);
    }

    fn wheeled(said: &[GridSaid]) -> Vec<(f32, bool)> {
        said.iter()
            .filter_map(|said| match said {
                GridSaid::Wheeled {
                    down, is_smooth, ..
                } => Some((*down, *is_smooth)),
                _ => None,
            })
            .collect()
    }

    fn goes_on_for(face: &mut Face<Screen>, from: Instant, frames: u32) -> Vec<(f32, bool)> {
        const FRAME: Duration = Duration::from_millis(8);

        for passed in 1..=frames {
            face.go_on(from + passed * FRAME);
            face.settle(from + passed * FRAME);
        }

        wheeled(&std::mem::take(&mut face.app.said))
    }

    const A_NOTCH: Pointed = Pointed::Scrolled {
        across: 0.0,
        down: 1.0,
        is_smooth: false,
    };

    #[test]
    fn a_notch_of_the_wheel_glides_as_far_as_it_would_have_gone_at_once() {
        let mut at_once = face_of(|screen| screen.kept = 200.0);

        point_at(&mut at_once, (4.5, 1.5));
        heard(&mut at_once);
        point(&mut at_once, A_NOTCH);

        let whole = wheeled(&heard(&mut at_once))[0].0;
        let mut face = face_of(|screen| screen.kept = 200.0);

        face.is_still = false;
        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        point(&mut face, A_NOTCH);

        let steps = goes_on_for(&mut face, Instant::now(), 90);
        let went: f32 = steps.iter().map(|(down, _)| down).sum();

        assert!(steps.len() > 4, "{steps:?}");
        assert!(steps.iter().all(|(_, is_smooth)| *is_smooth));
        assert!((went - whole).abs() < 0.01, "{went} of {whole}");
        assert_eq!(goes_on_for(&mut face, Instant::now(), 9), []);
    }

    #[test]
    fn a_notch_over_a_program_that_counts_them_is_told_once() {
        let mut face = face_of(|screen| {
            screen.kept = 200.0;
            screen.glides = false;
        });

        face.is_still = false;
        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        point(&mut face, A_NOTCH);

        let steps = goes_on_for(&mut face, Instant::now(), 90);

        assert!(matches!(steps[..], [(_, false)]), "{steps:?}");
    }

    fn flicked(glides: bool) -> Vec<(f32, bool)> {
        const BETWEEN: Duration = Duration::from_millis(8);
        const MOVES: u32 = 10;

        let mut face = face_of(|screen| {
            screen.kept = 200.0;
            screen.glides = glides;
        });
        let began = Instant::now();

        face.is_still = false;
        point_at(&mut face, (4.5, 1.5));

        for step in 0..MOVES {
            let moved = Pointed::Scrolled {
                across: 0.0,
                down: 1.0,
                is_smooth: true,
            };

            face.point(moved, began + step * BETWEEN);
        }

        heard(&mut face);
        face.point(Pointed::Lifted, began + MOVES * BETWEEN);
        goes_on_for(&mut face, began + MOVES * BETWEEN, 400)
    }

    #[test]
    fn a_flick_of_the_touchpad_runs_out_but_not_over_a_program_that_counts_steps() {
        let steps = flicked(true);

        assert!(steps.len() > 20, "{steps:?}");
        assert!(steps[0].0 > steps[steps.len() - 1].0);
        assert!(steps.len() < 399);
        assert_eq!(flicked(false), []);
    }

    #[test]
    fn a_finger_on_the_screen_moves_the_lines_with_it() {
        let mut face = face_of(|screen| screen.kept = 200.0);

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        face.scroll(-34.0, true, Instant::now());

        let steps = wheeled(&heard(&mut face));
        let tall = face.page.grids[0].cell.1;

        assert_eq!(steps, [(-34.0 / tall, true)]);
    }

    #[test]
    fn the_pointer_is_followed_only_where_a_program_asked_for_it() {
        let mut face = face_of(|_| {});

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        point_at(&mut face, (5.5, 1.5));

        assert_eq!(heard(&mut face), []);

        let mut face = face_of(|screen| screen.follows_the_pointer = true);

        point_at(&mut face, (4.5, 1.5));
        heard(&mut face);
        point_at(&mut face, (5.5, 1.5));
        point(&mut face, Pointed::Left);

        assert!(matches!(
            heard(&mut face)[..],
            [GridSaid::Pointed(Some(_)), GridSaid::Pointed(None)]
        ));
    }

    #[test]
    fn what_is_composed_stands_at_the_cursor_until_it_is_written() {
        let mut face = face_of(|_| {});
        let composed = |face: &Face<Screen>| {
            face.shapes.iter().any(
                |shape| matches!(shape, Shape::Specimen { words, .. } if words[0].text == "みず"),
            )
        };

        face.compose("みず".to_owned(), Instant::now());
        face.settle(Instant::now());

        assert!(composed(&face));

        face.insert("水", Instant::now());
        face.settle(Instant::now());

        assert!(!composed(&face));
    }

    #[test]
    fn a_grid_gives_way_to_what_covers_it_only_as_far_as_its_last_rows_are_free() {
        let fits = |down| {
            let mut face = face_of(|screen| screen.down = down);

            let row = face.page.grids[0].cell.1;
            let y = face.page.grids[0].area.y;
            let fit = heard(&mut face)
                .into_iter()
                .find(|said| matches!(said, GridSaid::Fits(_)));

            (y, row, fit)
        };
        let by = |by, free_rows| fits(GridDown { by, free_rows });
        let (usual, row, fit) = by(0.0, 0.0);

        assert_eq!(by(44.0, 9.0), (usual + 44.0, row, fit.clone()));
        assert_eq!(by(44.0, 1.0), (usual + row, row, fit.clone()));
        assert_eq!(by(44.0, 0.0), (usual, row, fit));
    }
}
