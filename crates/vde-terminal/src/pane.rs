mod finding;
mod reaching;

use std::{
    fs,
    num::{NonZeroU16, NonZeroU32},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_pty::Program;
use vde_toolkit::{
    Element, GridAloud, GridAt, GridDown, GridFit, GridLine, GridSaid, Menus, Tone,
    config::{self, TerminalCursor, TerminalRightClick, state_file},
    wayland::PointerButton,
    widgets::{Landing, Lettered, PaneId, Word},
};
use vde_vt::{
    Button, By, CellSize, Colours, CommandSeen, CursorShape, GridSize, MouseAction, MouseEncoding,
    MouseEvent, MouseTracking, NamedPointer, Pasting, Point, Position, Row, ScreenAloud, Scroll,
    Settings, Terminal, pasted, reported, typed,
};

pub use self::reaching::{Offered, Output};
use crate::{
    asked::Start,
    blinking::Blinking,
    cells::{Dress, Screen, Showing},
    shell::{Before, Shell, Tell, is_here},
    things::{self, Thing},
    transfer::folder_in_a_title,
    view::{aside::shortened, drawn},
    words,
};

const LINES_A_STEP: f32 = 3.0;
const ROWS_COVERED: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manner {
    pub cursor: CursorShape,
    pub lines_kept: usize,
    pub cursor_blinks: bool,
    pub around: u32,
    pub right_click: TerminalRightClick,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    Paste,
    PastePrimary,
    CopyAsPrimary(String),
    Menu,
    Larger(i32),
    AskToPaste(String, Pasting),
    ConnectAgain,
    Close,
    Copy(String),
    Seek(things::Wanted),
    Open(Thing),
}

enum State {
    Awaits(Start),
    Runs(Arc<Shell>),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holding {
    Selecting,
    Told,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stands {
    pub covered_by: f32,
    pub steps_back: bool,
    pub landing: Option<Landing>,
}

pub struct Pane {
    pub id: PaneId,
    dress: Rc<Dress>,
    folder: Option<PathBuf>,
    has_moved_to_another_folder: bool,
    state: State,
    screen: Screen,
    fit: Option<GridFit>,
    last_fit: Option<GridFit>,
    is_touched: bool,
    has_the_keys: bool,
    is_written_in: bool,
    is_told_of_the_mouse: bool,
    follows_the_pointer: bool,
    has_a_selection: bool,
    holding: Option<Holding>,
    unscrolled: (f32, f32),
    told_at: Option<(Position, u32, u32)>,
    manner: Option<Manner>,
    blinking: Option<Blinking>,
    is_out: bool,
    pointer: Option<NamedPointer>,
    reaching: reaching::Reaching,
    written_before: Option<PathBuf>,
}

impl Manner {
    pub fn settings_for(&self, fit: GridFit) -> Settings {
        Settings {
            size: size_of(fit),
            cell: cell_of(fit),
            scrollback_lines: self.lines_kept,
            cursor: self.cursor,
            cursor_blinks: self.cursor_blinks,
        }
    }

    pub fn of(terminal: &config::Terminal) -> Self {
        Self {
            cursor: match terminal.cursor {
                TerminalCursor::Block => CursorShape::Block,
                TerminalCursor::Bar => CursorShape::Beam,
                TerminalCursor::Underline => CursorShape::Underline,
            },
            lines_kept: terminal.lines_kept() as usize,
            cursor_blinks: terminal.cursor_blinks,
            around: terminal.padded(),
            right_click: terminal.right_click,
        }
    }
}

impl Pane {
    pub fn starting(id: PaneId, start: Start, dress: &Dress) -> Self {
        Self::of(id, State::Awaits(start), dress)
    }

    pub const fn had(mut self, fit: Option<GridFit>) -> Self {
        self.last_fit = fit;
        self
    }

    pub fn fit(&self) -> Option<GridFit> {
        self.fit.or(self.last_fit)
    }

    pub fn restored(id: PaneId, start: Start, dress: &Dress, written: Option<PathBuf>) -> Self {
        let mut pane = Self::starting(id, start, dress);

        pane.written_before = written;
        pane
    }

    pub fn awaits(&self) -> Option<&Start> {
        match &self.state {
            State::Awaits(start) => Some(start),
            State::Runs(_) | State::Failed(_) => None,
        }
    }

    pub fn arriving(id: PaneId, shell: Arc<Shell>, dress: &Dress) -> Self {
        Self::of(id, State::Runs(shell), dress)
    }

    fn of(id: PaneId, state: State, dress: &Dress) -> Self {
        Self {
            id,
            dress: Rc::new(dress.clone()),
            folder: None,
            has_moved_to_another_folder: false,
            state,
            screen: Screen::new(dress),
            fit: None,
            last_fit: None,
            is_touched: true,
            has_the_keys: false,
            is_written_in: false,
            is_told_of_the_mouse: false,
            follows_the_pointer: false,
            has_a_selection: false,
            holding: None,
            unscrolled: (0.0, 0.0),
            told_at: None,
            manner: None,
            blinking: None,
            is_out: false,
            pointer: None,
            reaching: reaching::Reaching::default(),
            written_before: None,
        }
    }

    pub fn shell(&self) -> Option<&Arc<Shell>> {
        match &self.state {
            State::Runs(shell) => Some(shell),
            State::Awaits(_) | State::Failed(_) => None,
        }
    }

    pub fn lost(&self) -> Option<&str> {
        self.shell()?.lost()
    }

    pub fn connects_again(&mut self, dress: &Dress, terminal: &config::Terminal, tell: Tell) {
        let start = self
            .shell()
            .filter(|shell| shell.lost().is_some())
            .and_then(|shell| shell.reaches.clone());

        if let Some((start, fit)) = start.zip(self.fit) {
            let mut again = Self::starting(self.id, start, dress).had(self.last_fit);

            again.has_the_keys = self.has_the_keys;
            again.is_written_in = self.is_written_in;
            *self = again;
            self.fits(fit, dress, terminal, tell);
        }
    }

    pub fn failure(&self) -> Option<&str> {
        match &self.state {
            State::Failed(why) => Some(why),
            State::Awaits(_) | State::Runs(_) => None,
        }
    }

    pub const fn awaits_its_size(&self) -> bool {
        matches!(self.state, State::Awaits(_))
    }

    pub fn leaves(&mut self) -> Option<Arc<Shell>> {
        let shell = Arc::clone(self.shell()?);

        self.state = State::Failed(String::new());
        Some(shell)
    }

    pub fn is_typed_into(&mut self, has_the_keys: bool) {
        let was = std::mem::replace(&mut self.has_the_keys, has_the_keys);

        if was == has_the_keys {
            return;
        }

        self.is_touched = true;
        self.leaves_the_labels();

        if let Some(shell) = self.shell() {
            shell.tell_focus(has_the_keys);
        }
    }

    pub fn is_written_in(&mut self, is_written_in: bool) {
        self.is_touched |= self.is_written_in != is_written_in;
        self.is_written_in = is_written_in;
    }

    pub const fn is_touched(&mut self) {
        self.is_touched = true;
    }

    pub const fn points_as(&mut self, pointer: Option<NamedPointer>) {
        self.pointer = pointer;
    }

    pub fn catches_up(&mut self, dress: &Dress) -> bool {
        let now = Instant::now();
        let cursor = self.screen.view.cursor;
        let has_looked = self.looks(dress);

        if has_looked && self.screen.view.cursor != cursor || self.blinking.is_none() {
            self.blinking = Some(Blinking::since(now));
        }

        let is_out = self
            .blinking_cursor()
            .is_some_and(|blinking| blinking.is_out_at(now));
        let turns = is_out != std::mem::replace(&mut self.is_out, is_out);

        if turns || has_looked && is_out {
            self.screen
                .lights_the_cursor(!is_out, dress, self.is_written_in);
        }

        has_looked || turns
    }

    pub fn catches_up_at(&self, now: Instant) -> Option<Instant> {
        self.blinking_cursor()?.turns_at(now)
    }

    fn blinking_cursor(&self) -> Option<Blinking> {
        let blinks = self.is_written_in
            && self.lost().is_none()
            && self.manner.is_some_and(|manner| manner.cursor_blinks)
            && self.screen.view.cursor.is_some_and(|cursor| cursor.blinks);

        self.blinking.filter(|_| blinks)
    }

    fn looks(&mut self, dress: &Dress) -> bool {
        if !std::mem::take(&mut self.is_touched) {
            return false;
        }

        let Some(shell) = self.shell().cloned() else {
            return false;
        };

        self.forgets_what_moved(&shell.terminal());

        let pointed = self.link_shown().cloned();

        if !shell.look(&mut self.screen.view, pointed.as_ref()) {
            return false;
        }

        let terminal = shell.terminal();
        let mouse = terminal.modes().mouse;

        let hears_the_mouse = shell.lost().is_none();

        self.is_told_of_the_mouse = hears_the_mouse && mouse != MouseTracking::Off;
        self.follows_the_pointer = hears_the_mouse && mouse == MouseTracking::Motion;
        self.has_a_selection = terminal.has_selection();

        let folder = terminal
            .folder()
            .filter(|folder| is_here(&folder.host))
            .map(|folder| &folder.path);

        if folder != self.folder.as_ref() {
            self.folder = folder.cloned();
            self.has_moved_to_another_folder = true;
        }

        drop(terminal);
        self.screen.shows_what_was_seen(dress, self.is_written_in);
        true
    }

    pub fn fits(&mut self, fit: GridFit, dress: &Dress, terminal: &config::Terminal, tell: Tell) {
        let manner = Manner::of(terminal);
        let size = size_of(fit);
        let cell = cell_of(fit);

        self.fit = Some(fit);
        self.manner = Some(manner);
        self.is_touched = true;

        match &self.state {
            State::Runs(shell) => shell.resize(size, cell),
            State::Failed(_) => {}

            State::Awaits(start) => {
                let settings = manner.settings_for(fit);

                let before = Before {
                    written: self
                        .written_before
                        .take()
                        .map(written_in)
                        .unwrap_or_default(),
                    is_a_command: !start.command.is_empty(),
                    reaches: start.reaches.is_some().then(|| start.clone()),
                };

                self.state = started(
                    (before, start),
                    terminal.shell.as_deref(),
                    (settings, dress),
                    tell,
                );
            }
        }
    }

    pub fn is_dressed(&mut self, dress: &Dress, manner: Manner, was: Option<Manner>) {
        self.is_touched = true;
        self.manner = Some(manner);
        self.dress = Rc::new(dress.clone());

        let Some(shell) = self.shell() else {
            return;
        };

        shell.wear(dress.colours.clone());

        if was == Some(manner) {
            return;
        }

        let mut terminal = shell.terminal();

        let is_same_cursor =
            |was: Manner| (was.cursor, was.cursor_blinks) == (manner.cursor, manner.cursor_blinks);

        if !was.is_some_and(is_same_cursor) {
            terminal.use_cursor(manner.cursor, manner.cursor_blinks);
        }

        if was.is_none_or(|was| was.lines_kept != manner.lines_kept) {
            terminal.keep_lines(manner.lines_kept);
        }
    }

    pub fn hears(&mut self, said: GridSaid) -> Option<Wanted> {
        let shell = self.shell().cloned()?;

        if let GridSaid::Key(event) = &said {
            self.heeds_control(event);

            if self.is_labelled() {
                return self.types_a_label(event);
            }
        }

        if shell.lost().is_some() {
            match &said {
                GridSaid::Key(event) => return heard_after_the_end(event),

                GridSaid::Written(_)
                | GridSaid::Pasted(_)
                | GridSaid::Dropped(_)
                | GridSaid::Brought(_) => return None,

                _ => {}
            }
        }

        match said {
            GridSaid::Fits(_) | GridSaid::Entered | GridSaid::Crossed { .. } => None,

            GridSaid::Key(event) => {
                self.types(&shell, &event);
                None
            }

            GridSaid::Written(text) => {
                shell.write(text.as_bytes());
                self.shows_the_end(&shell);
                None
            }

            GridSaid::Pasted(text) | GridSaid::Dropped(text) => self.takes_in(&shell, text),

            GridSaid::Brought(paths) => {
                self.pastes(&paths_for_a_shell(&paths));
                None
            }

            GridSaid::Pressed { at, button, times } => self.pressed(&shell, at, button, times),

            GridSaid::Dragged { at, button } => {
                self.dragged(&shell, at, button);
                None
            }

            GridSaid::Released { at, button } => self.released(&shell, at, button),

            GridSaid::Pointed(at) => {
                let at = at.filter(|_| self.holding.is_none());

                if let Some(at) = at.filter(|_| self.follows_the_pointer) {
                    self.tells_of_a_move(&shell, at, None);
                }

                self.points(&shell, at)
            }

            GridSaid::Wheeled {
                at,
                across,
                down,
                is_smooth,
            } => self.wheeled(&shell, at, (across, down), is_smooth),

            GridSaid::ScrolledTo(from_the_top) => {
                let mut terminal = shell.terminal();

                let above = terminal.lines_kept() as f32 - from_the_top;
                let now = self.screen.view.lines_above;

                terminal.scroll_finely(above - now);
                self.is_touched = true;
                None
            }
        }
    }

    fn types(&mut self, shell: &Shell, event: &KeyEvent) {
        let bytes = shell
            .deletes_a_word_by(event)
            .map(<[u8]>::to_vec)
            .or_else(|| key_bytes(event, &shell.terminal()));
        let Some(bytes) = bytes else {
            return;
        };

        shell.write(&bytes);

        if event.stroke != Stroke::Release && !is_a_held_key(event.key) {
            self.shows_the_end(shell);
        }
    }

    fn shows_the_end(&mut self, shell: &Shell) {
        let mut terminal = shell.terminal();

        if terminal.is_scrolled_back() {
            terminal.show_the_end();
            self.is_touched = true;
        }

        if terminal.has_selection() {
            terminal.select_nothing();
            self.is_touched = true;
        }
    }

    fn takes_in(&mut self, shell: &Shell, text: String) -> Option<Wanted> {
        let pasting = Pasting::of(&text, shell.terminal().modes());

        if pasting.is_risky() {
            return Some(Wanted::AskToPaste(text, pasting));
        }

        self.pastes(&text);
        None
    }

    pub fn pastes(&mut self, text: &str) {
        let Some(shell) = self.shell().filter(|shell| shell.lost().is_none()).cloned() else {
            return;
        };
        let bytes = pasted(text, shell.terminal().modes());

        shell.write(&bytes);
        self.shows_the_end(&shell);
    }

    pub fn scroll(&mut self, by: Scroll) {
        const ROWS_THE_COMMAND_COVERS: usize = 2;

        let a_page = usize::from(self.screen.view.size.rows.get())
            .saturating_sub(1 + ROWS_THE_COMMAND_COVERS)
            .max(1);
        let by = match by {
            Scroll::PageUp if self.command_above().is_some() => Scroll::Up(a_page),
            Scroll::PageDown if self.command_above().is_some() => Scroll::Down(a_page),
            by => by,
        };

        if let Some(shell) = self.shell() {
            shell.terminal().scroll(by);
            self.is_touched = true;
        }
    }

    pub fn forgets_the_scrollback(&mut self) {
        if let Some(shell) = self.shell() {
            shell.terminal().forget_the_scrollback();
            self.is_touched = true;
        }
    }

    pub fn selects_all(&mut self) {
        if let Some(shell) = self.shell() {
            shell.terminal().select_all();
            self.is_touched = true;
        }
    }

    pub fn selected(&self) -> Option<String> {
        self.shell()?.terminal().selected_text()
    }

    fn right_click(&self) -> TerminalRightClick {
        self.manner
            .map(|manner| manner.right_click)
            .unwrap_or_default()
    }

    fn tells_programs(&self, held: Modifiers) -> bool {
        self.is_told_of_the_mouse && !held.has(Modifiers::SHIFT)
    }

    fn pressed(
        &mut self,
        shell: &Shell,
        at: GridAt,
        button: PointerButton,
        times: u8,
    ) -> Option<Wanted> {
        self.leaves_the_labels();

        if let Some(opened) = self.opened_by_a_press(&shell.terminal(), at, button) {
            return Some(opened);
        }

        if self.tells_programs(at.held) {
            self.holding = Some(Holding::Told);
            self.tells(shell, MouseAction::Press(told(button)), at);
            return None;
        }

        match button {
            PointerButton::Left => {
                let by = match times {
                    _ if at.held.has(Modifiers::ALT) => By::Block,
                    1 => By::Letter,
                    2 => By::Word,
                    _ => By::Line,
                };
                let mut terminal = shell.terminal();

                let point = point_in(&terminal, at);
                let goes_on =
                    at.held.has(Modifiers::SHIFT) && times == 1 && terminal.has_selection();

                if goes_on {
                    terminal.select_to(point);
                } else {
                    terminal.select(by, point);
                }

                self.holding = Some(Holding::Selecting);
                self.is_touched = true;
                None
            }

            PointerButton::Middle => Some(Wanted::PastePrimary),
            PointerButton::Right => match self.right_click() {
                TerminalRightClick::Menu => Some(Wanted::Menu),
                TerminalRightClick::Paste => Some(Wanted::Paste),

                TerminalRightClick::Extend => {
                    let mut terminal = shell.terminal();

                    let point = point_in(&terminal, at);

                    if terminal.has_selection() {
                        terminal.select_to(point);
                    } else {
                        terminal.select(By::Letter, point);
                    }

                    self.holding = Some(Holding::Selecting);
                    self.is_touched = true;
                    None
                }
            },
            PointerButton::Back | PointerButton::Forward => None,
        }
    }

    fn dragged(&mut self, shell: &Shell, at: GridAt, button: PointerButton) {
        match self.holding {
            Some(Holding::Told) => self.tells_of_a_move(shell, at, Some(told(button))),

            Some(Holding::Selecting) => {
                let mut terminal = shell.terminal();

                let rows = f32::from(terminal.size().rows.get());
                let past = if at.row < 0.0 {
                    at.row.floor()
                } else {
                    (at.row - rows).ceil().max(0.0)
                };
                let lines = past.abs() as usize;

                if past < 0.0 {
                    terminal.scroll(Scroll::Up(lines));
                } else if past > 0.0 {
                    terminal.scroll(Scroll::Down(lines));
                }

                let point = point_in(&terminal, at);

                terminal.select_to(point);
                self.is_touched = true;
            }

            None => {}
        }
    }

    fn released(&mut self, shell: &Shell, at: GridAt, button: PointerButton) -> Option<Wanted> {
        match self.holding.take()? {
            Holding::Told => {
                self.tells(shell, MouseAction::Release(told(button)), at);
                None
            }

            Holding::Selecting => {
                let mut terminal = shell.terminal();

                let text = terminal
                    .selected_text()
                    .filter(|_| terminal.has_selection());

                if text.is_none() {
                    terminal.select_nothing();
                }

                text.map(Wanted::CopyAsPrimary)
            }
        }
    }

    fn tells(&self, shell: &Shell, action: MouseAction, at: GridAt) {
        let terminal = shell.terminal();
        let (position, x, y) = cell_at(&terminal, at);

        let event = MouseEvent {
            action,
            at: position,
            x,
            y,
            modifiers: at.held,
        };
        let bytes = reported(&event, terminal.modes());

        drop(terminal);
        shell.write(&bytes.unwrap_or_default());
    }

    fn tells_of_a_move(&mut self, shell: &Shell, at: GridAt, button: Option<Button>) {
        if !self.tells_programs(at.held) && self.holding.is_none() {
            return;
        }

        let here = {
            let terminal = shell.terminal();
            let (position, x, y) = cell_at(&terminal, at);

            if terminal.modes().mouse_encoding == MouseEncoding::SgrPixels {
                (position, x, y)
            } else {
                (position, 0, 0)
            }
        };

        if self.told_at.replace(here) != Some(here) {
            self.tells(shell, MouseAction::Move(button), at);
        }
    }

    fn wheeled(
        &mut self,
        shell: &Shell,
        at: GridAt,
        (across, down): (f32, f32),
        is_smooth: bool,
    ) -> Option<Wanted> {
        let held = at.held.without_locks();

        if held == Modifiers::CONTROL && !self.is_told_of_the_mouse {
            let steps = whole(&mut self.unscrolled.1, down, LINES_A_STEP, is_smooth);

            return (steps != 0).then_some(Wanted::Larger(-steps));
        }

        if self.tells_programs(at.held) {
            let steps = [
                (
                    whole(&mut self.unscrolled.1, down, LINES_A_STEP, is_smooth),
                    [Button::WheelUp, Button::WheelDown],
                ),
                (
                    whole(&mut self.unscrolled.0, across, LINES_A_STEP, is_smooth),
                    [Button::WheelLeft, Button::WheelRight],
                ),
            ];

            for (steps, [back, on]) in steps {
                let button = if steps < 0 { back } else { on };

                for _ in 0..steps.unsigned_abs() {
                    self.tells(shell, MouseAction::Press(button), at);
                }
            }

            return None;
        }

        let mut terminal = shell.terminal();

        if !terminal.is_alternate() {
            if is_smooth {
                terminal.scroll_finely(-down);
            } else {
                terminal.scroll_finely(-down.signum() * down.abs().round().max(1.0));
            }

            self.is_touched = true;
            return None;
        }

        if !terminal.modes().alternate_scroll {
            return None;
        }

        let lines = whole(&mut self.unscrolled.1, down, 1.0, is_smooth);
        let key = if lines < 0 { Key::Up } else { Key::Down };
        let bytes = key_bytes(&KeyEvent::pressed(key, Modifiers::NONE), &terminal);

        drop(terminal);
        shell.write(
            &bytes
                .unwrap_or_default()
                .repeat(lines.unsigned_abs() as usize),
        );
        None
    }

    pub fn view<M: Clone + 'static>(
        &self,
        name: String,
        said: impl Fn(GridSaid) -> M + 'static,
        menu: Menus<M>,
        stands: Stands,
    ) -> Element<M> {
        const MORE_ACROSS: f32 = 1.75;
        const MORE_DOWN: f32 = 1.25;

        if let State::Failed(why) = &self.state {
            return Element::around(24.0, 24.0, Element::prose(why.clone(), Tone::Danger));
        }

        let usual = if self.is_told_of_the_mouse {
            NamedPointer::Default
        } else {
            NamedPointer::Text
        };

        let around =
            self.manner
                .map_or(config::Terminal::USUAL_PADDING, |manner| manner.around) as f32;
        let over = drawn::Said {
            landing: stands.landing,
            steps_back: stands.steps_back,
            covered_by: stands.covered_by,
            ..self.screen.said(&self.dress)
        };
        let down = if stands.covered_by > 0.0 {
            GridDown {
                by: stands.covered_by,
                free_rows: self.screen.free_rows(ROWS_COVERED),
            }
        } else {
            GridDown::default()
        };

        Element::Grid(Box::new(
            self.screen.grid(Showing {
                key: format!("{:?}", self.id),
                name,
                takes_the_keys: true,
                takes_the_pointer: self.is_told_of_the_mouse
                    || self.right_click() != TerminalRightClick::Menu,
                follows_the_pointer: true,
                glides: !self.is_told_of_the_mouse,
                around: (around * MORE_ACROSS, around * MORE_DOWN),
                down,
                beneath: Some(drawn::beneath(
                    self.screen.view.first_line,
                    &self.dress,
                    self.lines_under_its_menu(),
                )),
                over: Some(drawn::over(over)),
                pointer: self
                    .pointer_over_a_link()
                    .or(self.pointer)
                    .unwrap_or(usual)
                    .name(),
                said: Rc::new(said),
                menu: Some(menu),
                aloud: self.shell().map(|shell| {
                    let shell = Arc::clone(shell);

                    Rc::new(move || spoken(shell.terminal().aloud())) as Rc<dyn Fn() -> GridAloud>
                }),
            }),
        ))
    }

    pub fn takes_note_of_another_folder(&mut self) -> bool {
        std::mem::take(&mut self.has_moved_to_another_folder)
    }

    pub fn folder(&self) -> Option<&PathBuf> {
        self.folder.as_ref()
    }

    pub fn folder_there_or_here(&self, title: &str) -> Option<String> {
        if self.shell()?.away().is_some() {
            return folder_in_a_title(title).map(str::to_owned);
        }

        let home = std::env::var_os("HOME").map(PathBuf::from);

        self.folder
            .as_deref()
            .map(|folder| shortened(folder, home.as_deref()))
    }

    pub fn lettered(&self) -> &Lettered {
        &self.dress.lettered
    }

    pub fn in_coloured_words(&self, row: &Row) -> Vec<Word> {
        self.screen.in_coloured_words(row, &self.dress)
    }

    pub fn hears_the_mouse(&self) -> bool {
        self.is_told_of_the_mouse
    }

    pub const fn is_selecting(&self) -> bool {
        self.holding.is_some()
    }

    pub fn keeps_clear_of_the_find_row(&self, is_there: bool) {
        if let Some(shell) = self.shell() {
            let rows = if is_there { ROWS_COVERED } else { 0.0 };

            shell.terminal().is_covered_above_by(rows as u16);
        }
    }

    pub fn command_above(&self) -> Option<(&CommandSeen, u64)> {
        let view = &self.screen.view;

        Some((view.command.as_ref()?, view.first_line))
    }

    pub fn rows_shown(&self) -> f32 {
        f32::from(self.screen.view.size.rows.get())
    }

    #[cfg(test)]
    pub fn screen(&self) -> &Screen {
        &self.screen
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if let Some(shell) = self.shell() {
            shell.hang_up();
        }
    }
}

fn spoken(screen: ScreenAloud) -> GridAloud {
    GridAloud {
        caret: screen.caret.map(|caret| (caret.line, caret.letter)),
        lines: screen
            .lines
            .into_iter()
            .map(|line| GridLine {
                number: line.number,
                letters: line.letters,
                columns: line.columns,
            })
            .collect(),
    }
}

fn heard_after_the_end(event: &KeyEvent) -> Option<Wanted> {
    let held = event.modifiers.without_locks();

    if event.stroke != Stroke::Press {
        return None;
    }

    match event.key {
        Key::Enter if held.is_empty() => Some(Wanted::ConnectAgain),
        Key::Letter('d') if held == Modifiers::CONTROL => Some(Wanted::Close),
        _ => None,
    }
}

pub fn written_in(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

pub fn shell_for(
    (before, start): (Before, &Start),
    shell: Option<&str>,
    (settings, colours): (Settings, Colours),
    tell: Tell,
) -> vde_pty::Result<Arc<Shell>> {
    let (program, folder) = program_of(start, shell);

    Shell::start_after(
        before,
        &program,
        (folder.as_deref(), start.environment.as_deref()),
        settings,
        colours,
        tell,
    )
}

fn started(
    (before, start): (Before, &Start),
    shell: Option<&str>,
    (settings, dress): (Settings, &Dress),
    tell: Tell,
) -> State {
    match shell_for(
        (before, start),
        shell,
        (settings, dress.colours.clone()),
        tell,
    ) {
        Ok(shell) => State::Runs(shell),

        Err(error) => {
            let why = std::error::Error::source(&error)
                .map_or_else(|| error.to_string(), ToString::to_string);

            State::Failed(match start.command.first() {
                Some(command) => words::program_did_not_start(command.display().to_string(), why),
                None => words::shell_did_not_start(why),
            })
        }
    }
}

fn program_of(start: &Start, shell: Option<&str>) -> (Program, Option<PathBuf>) {
    let folder = start
        .folder
        .clone()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));

    if let [program, arguments @ ..] = &start.command[..] {
        let program = Program {
            path: PathBuf::from(program),
            args: arguments.to_vec(),
            environment: Vec::new(),
        };

        return (program, folder);
    }

    let environment = start.environment.as_deref();
    let usual = || {
        if cfg!(test) {
            Program::shell(PathBuf::from("/bin/cat"))
        } else {
            Program::shell_of_this_person(environment)
        }
    };
    let shell = shell
        .map(PathBuf::from)
        .filter(|shell| shell.is_file())
        .map_or_else(usual, Program::shell);

    let marked = state_file("terminal-shells").map(|scripts| {
        shell
            .clone()
            .marking_its_prompts(&scripts, environment)
            .unwrap_or_else(|error| {
                eprintln!("vde-terminal: the shell does not mark its prompts: {error}");
                shell.clone()
            })
    });

    (marked.unwrap_or(shell), folder)
}

fn size_of(fit: GridFit) -> GridSize {
    GridSize {
        columns: NonZeroU16::new(fit.columns).unwrap_or(NonZeroU16::MIN),
        rows: NonZeroU16::new(fit.rows).unwrap_or(NonZeroU16::MIN),
    }
}

fn cell_of(fit: GridFit) -> CellSize {
    let (width, height) = fit.cell;

    CellSize {
        width: NonZeroU32::new(width).unwrap_or(NonZeroU32::MIN),
        height: NonZeroU32::new(height).unwrap_or(NonZeroU32::MIN),
    }
}

fn key_bytes(event: &KeyEvent, terminal: &Terminal) -> Option<Vec<u8>> {
    typed(
        event,
        terminal.modes(),
        terminal.keyboard_flags(),
        terminal.other_keys(),
    )
    .filter(|bytes| !bytes.is_empty())
}

const fn is_a_held_key(key: Key) -> bool {
    matches!(key, Key::Held(_))
}

const fn told(button: PointerButton) -> Button {
    match button {
        PointerButton::Left => Button::Left,
        PointerButton::Middle => Button::Middle,
        PointerButton::Right => Button::Right,
        PointerButton::Back => Button::Back,
        PointerButton::Forward => Button::Forward,
    }
}

fn cell_at(terminal: &Terminal, at: GridAt) -> (Position, u32, u32) {
    let size = terminal.size();
    let whole = size.in_pixels(terminal.cell());
    let within = |at: f32, most: u16| at.clamp(0.0, f32::from(most - 1)) as u16;
    let pixels = |at: f32, most: u32| at.clamp(0.0, most.saturating_sub(1) as f32) as u32;

    (
        Position {
            row: within(at.row, size.rows.get()),
            column: within(at.column, size.columns.get()),
        },
        pixels(at.pixels.0, whole.width),
        pixels(at.pixels.1, whole.height),
    )
}

fn point_in(terminal: &Terminal, at: GridAt) -> Point {
    const HARDLY: f32 = 0.001;

    let size = terminal.size();
    let row = at.row.clamp(0.0, f32::from(size.rows.get()) - HARDLY);
    let column = at.column.clamp(0.0, f32::from(size.columns.get()) - HARDLY);
    let down = (row - terminal.part_of_a_line_above()).floor() as i64;

    Point {
        line: terminal.first_line_seen().saturating_add_signed(down),
        column: column as u16,
        is_past_the_middle: column.fract() > 0.5,
    }
}

fn whole(left: &mut f32, by: f32, a_step: f32, is_smooth: bool) -> i32 {
    if !is_smooth {
        *left = 0.0;

        if by == 0.0 {
            return 0;
        }

        return ((by / a_step).round().abs().max(1.0) * by.signum()) as i32;
    }

    *left += by;

    let steps = (*left / a_step).trunc();

    *left -= steps * a_step;
    steps as i32
}

fn paths_for_a_shell(paths: &[PathBuf]) -> String {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"/._-+,:@%".contains(byte);

    paths
        .iter()
        .map(|path| {
            let path = path.to_string_lossy();

            if path.as_bytes().iter().all(plain) {
                format!("{path} ")
            } else {
                format!("'{}' ", path.replace('\'', r"'\''"))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{paths_for_a_shell, whole};

    #[test]
    fn a_notch_of_the_wheel_is_at_least_one_step_and_a_finger_adds_up() {
        let mut left = 0.0;

        assert_eq!(whole(&mut left, 0.9, 3.0, false), 1);
        assert_eq!(whole(&mut left, -2.9, 3.0, false), -1);
        assert_eq!(whole(&mut left, 6.1, 3.0, false), 2);
        assert_eq!(whole(&mut left, 0.0, 3.0, false), 0);

        let steps: Vec<i32> = (0..6).map(|_| whole(&mut left, 1.0, 3.0, true)).collect();

        assert_eq!(steps, [0, 0, 1, 0, 0, 1]);
    }

    #[test]
    fn files_dropped_are_written_so_that_a_shell_takes_each_as_one() {
        let paths = ["/home/a.txt", "/home/it's here"].map(PathBuf::from);

        assert_eq!(
            paths_for_a_shell(&paths),
            r"/home/a.txt '/home/it'\''s here' "
        );
    }
}
