use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs::{self, File},
    io::ErrorKind,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
    time::Instant,
};

use parking_lot::Mutex;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Rgb, Secret, Size, Stroke};
use vde_paged::{Document, Goal, Needle, Numbered, Tint};
use vde_programs::{Dress, Mimes, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Element, GridSaid, Leaf, Neighbour, OwnAsked, OwnSettings, Parcel,
    Pick, PlaneMoved, Post, SettingsTab, TabAsked, TitleButton, Voiced,
    config::{PageColours, PageFit, PageLayout, Settings},
    sheet::Change,
    theme::Appearance,
    wayland::PointerButton,
    widgets::{Icon, Measure, Pane, Rect, Tab, TabId, TabSign, Tabs, mixed},
};
use vde_words::common;
use vde_work::Watch;

use crate::{
    error::Error,
    marking::Marking,
    opening::{self, PDF},
    paper::{Looks, Paper, State, Zoom},
    places::{self, Lately, Left, Places},
    view, words,
};

const A_LINE: f64 = 64.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Contents,
    Pages,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    changed: i64,
    length: u64,
    number: u64,
}

#[derive(Clone, Debug)]
pub struct Found {
    file: Arc<File>,
    stamp: Stamp,
    left: Option<Left>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Told(TabId, u64, Numbered),
    Found(TabId, Found),
    NotFound(TabId, String),
    Said(GridSaid),
    Moved(PlaneMoved),
    Open,
    ToOpen(Vec<PathBuf>),
    OpenLately(PathBuf),
    ShowLately,
    Lately(Vec<Lately>),
    Again,
    New,
    CloseTheTab,
    Turn(bool),
    Find,
    Seek(String),
    MatchCase(bool),
    WholeWords(bool),
    FindNext,
    FindPrevious,
    Dismiss,
    GoTo,
    PageTyped(String),
    GoThere,
    Back,
    PageBeside(i32),
    Closer(bool),
    Zoom(Zoom),
    ShowTheSide(bool),
    Side(Side),
    SideWide(Option<f32>),
    SeenThumbs,
    PickedPage(Pick),
    PickedChapter(Pick),
    Unfolds(usize),
    Layout(PageLayout),
    Colours(PageColours),
    Password(Secret),
    ShowThePassword,
    Unlock,
    Copy,
    CopyText(String),
    SelectAll,
    Follow(Goal),
    Drawn(Option<Picture>, Option<Picture>, Option<Picture>),
    About,
    Raise(&'static str),
    Changed(PathBuf),
    Failed(Arc<Error>),
    Own(OwnAsked),
}

type Ear = Arc<Mutex<Post<Message>>>;

#[derive(Debug)]
pub struct Sheet {
    pub paper: Paper,
    stamp: Option<Stamp>,
    ear: Option<Ear>,
    next: Option<(u64, Document)>,
    password: Secret,
}

#[derive(Debug)]
pub struct Moved {
    tab: Tab,
    sheet: Sheet,
}

pub struct Reader {
    pub tabs: Tabs,
    pub sheets: HashMap<TabId, Sheet>,
    pub own: OwnSettings,
    pub side: Side,
    pub typed_page: String,
    pub finding_number: u64,
    pub lately: Vec<Lately>,
    pub big_icon: Option<Picture>,
    pub shows_the_password: bool,
    pub is_narrow: bool,
    pub thumbs_seen: Rc<RefCell<Vec<u32>>>,
    pub lies_at: Rc<Cell<Rect>>,
    pub marking: Rc<RefCell<Marking>>,
    pub places_at: Option<PathBuf>,
    pub is_still: bool,
    offers_lately: bool,
    icon: Option<Picture>,
    sign: Option<Picture>,
    opening: Vec<PathBuf>,
    arriving: Option<Moved>,
    watch: Option<Watch>,
    post: Option<Post<Message>>,
}

impl Stamp {
    fn of(file: &File) -> Option<Self> {
        let known = file.metadata().ok()?;

        Some(Self {
            changed: known
                .mtime_nsec()
                .wrapping_add(known.mtime().wrapping_mul(1_000_000_000)),
            length: known.len(),
            number: known.ino(),
        })
    }
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(change.into())
    }
}

impl Reader {
    pub fn opening(paths: Vec<PathBuf>) -> Self {
        Self {
            tabs: Tabs::with(tab_called(words::start())),
            sheets: HashMap::new(),
            own: OwnSettings::new(),
            side: Side::default(),
            typed_page: String::new(),
            finding_number: 0,
            lately: Vec::new(),
            big_icon: None,
            shows_the_password: false,
            is_narrow: false,
            thumbs_seen: Rc::default(),
            lies_at: Rc::default(),
            marking: Rc::default(),
            places_at: Places::place(),
            is_still: false,
            offers_lately: false,
            icon: None,
            sign: None,
            opening: paths,
            arriving: None,
            watch: None,
            post: None,
        }
    }

    pub fn welcoming(parcel: Parcel) -> Self {
        let arriving = parcel.opened();

        if arriving.is_none() {
            eprintln!("vde-pdf: what arrived is not a tab of the PDF reader");
        }

        Self {
            arriving,
            ..Self::opening(Vec::new())
        }
    }

    pub fn focused(&self) -> TabId {
        self.tabs.focused().id
    }

    pub fn sheet(&self) -> Option<&Sheet> {
        self.sheets.get(&self.focused())
    }

    pub fn paper(&self) -> Option<&Paper> {
        self.sheet().map(|sheet| &sheet.paper)
    }

    pub fn paper_mut(&mut self) -> Option<&mut Paper> {
        let tab = self.focused();

        self.sheets.get_mut(&tab).map(|sheet| &mut sheet.paper)
    }

    pub fn is_at_the_start(&self) -> bool {
        self.sheets.is_empty() && self.tabs.open().len() == 1
    }

    pub fn asks_for_thumbs(&self) -> impl Fn(u32) + 'static {
        let (seen, post) = (Rc::clone(&self.thumbs_seen), self.post.clone());

        move |page| {
            let mut seen = seen.borrow_mut();

            if seen.is_empty()
                && let Some(post) = &post
            {
                post.send(Message::SeenThumbs);
            }

            if !seen.contains(&page) {
                seen.push(page);
            }
        }
    }

    fn is_reading(&self) -> bool {
        self.paper().is_some_and(Paper::is_ready) && !self.own.is_in_front()
    }

    pub fn dark_paper(&self) -> Option<Rgb> {
        match self.looks().tint {
            Tint::AsWritten => None,
            Tint::Dark {
                paper: [red, green, blue],
                ..
            } => Some(Rgb::new(red, green, blue)),
        }
    }

    pub fn are_pages_dark(&self) -> bool {
        match self.own.now().pdf.colours {
            PageColours::Original => false,
            PageColours::Dark => true,
            PageColours::LikeTheDesktop => self.own.now().appearance == Appearance::Dark,
        }
    }

    fn looks(&self) -> Looks {
        const PAPER_OVER_THE_GROUND: f32 = 0.06;
        const SOFTER_INK: f32 = 0.06;

        let settings = self.own.now();

        let tint = if self.are_pages_dark() {
            let theme = settings.theme_in(Appearance::Dark);
            let parts = |colour: Rgb| [colour.red, colour.green, colour.blue];

            Tint::Dark {
                paper: parts(mixed(
                    theme.background,
                    theme.foreground,
                    PAPER_OVER_THE_GROUND,
                )),
                ink: parts(mixed(theme.foreground, theme.background, SOFTER_INK)),
            }
        } else {
            Tint::AsWritten
        };

        Looks {
            layout: settings.pdf.layout,
            tint,
        }
    }

    fn usual_zoom(&self) -> Zoom {
        Zoom::Fit(self.own.now().pdf.fit)
    }

    pub fn open(&mut self, path: PathBuf, desk: &Desk<Message>) {
        self.own.step_back();

        let held = self
            .sheets
            .iter()
            .find(|(_, sheet)| sheet.paper.path == path)
            .map(|(tab, _)| *tab);

        if let Some(tab) = held {
            self.tabs.focus(tab);
            return;
        }

        let paper = Paper::of(path.clone(), self.usual_zoom(), self.looks());

        if self.sheet().is_some() {
            self.tabs.open_beside_the_focused(tab_called(&paper.name));
        }

        let tab = self.focused();

        self.sheets.insert(
            tab,
            Sheet {
                paper,
                stamp: None,
                ear: None,
                next: None,
                password: Secret::default(),
            },
        );
        self.looks_for(tab, path, desk);
        self.watches_what_is_open();
    }

    fn looks_for(&self, tab: TabId, path: PathBuf, desk: &Desk<Message>) {
        let post = desk.post();
        let places_at = self
            .places_at
            .clone()
            .filter(|_| self.own.now().pdf.goes_on_where_it_was);

        thread::spawn(move || {
            post.send(match found(&path, places_at.as_deref()) {
                Ok(found) => Message::Found(tab, found),
                Err(why) => Message::NotFound(tab, why),
            })
        });
    }

    fn is_found(&mut self, tab: TabId, found: &Found, desk: &Desk<Message>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };
        let is_known = sheet.stamp == Some(found.stamp);

        if sheet.paper.is_ready() && is_known {
            return;
        }

        let life = sheet.next.as_ref().map_or(sheet.paper.life, |next| next.0) + 1;
        let ear = Arc::clone(
            sheet
                .ear
                .get_or_insert_with(|| Arc::new(Mutex::new(desk.post()))),
        );
        let Ok(file) = found.file.try_clone() else {
            sheet.paper.state = State::NotThere(words::stopped_working().to_owned());
            return;
        };

        let document = Document::opened(file, hands(), move |said| {
            let post = ear.lock().clone();

            post.send(Message::Told(tab, life, said));
        });

        sheet.stamp = Some(found.stamp);

        if sheet.paper.is_ready() {
            sheet.next = Some((life, document));
            return;
        }

        sheet.paper.life = life;
        sheet.paper.state = State::Reading;
        sheet.paper.document = Some(document);

        if let Some(left) = &found.left {
            sheet.paper.goes_on_at(left);
        }
    }

    fn is_told(&mut self, tab: TabId, life: u64, said: Numbered, desk: &mut Desk<Message>) {
        let Some(sheet) = self.sheets.get_mut(&tab) else {
            return;
        };

        if let Some((next, _)) = &sheet.next
            && *next == life
        {
            match &said {
                Numbered::Opened(_) => {
                    let left = sheet.paper.left();

                    if let Some((life, document)) = sheet.next.take() {
                        sheet.paper.life = life;
                        sheet.paper.document = Some(document);
                        sheet.paper.forgets_what_was_drawn();
                        sheet.paper.chosen = None;
                    }

                    if let Some(left) = left {
                        sheet.paper.goes_on_at(&left);
                    }
                }

                Numbered::Locked => {
                    if let Some((_, document)) = &sheet.next {
                        document.unlock(sheet.password.reveal());
                    }

                    return;
                }

                Numbered::Unreadable(_) => {
                    sheet.next = None;
                    return;
                }

                _ => return,
            }
        }

        if sheet.paper.life != life {
            return;
        }

        let is_opened = matches!(said, Numbered::Opened(_));

        if let Some(copied) = sheet.paper.hears(said) {
            desk.copy(copied);
        }

        if is_opened {
            sheet.paper.seeks_again();
        }
    }

    fn watches_what_is_open(&self) {
        if let Some(watch) = &self.watch {
            let folders: Vec<PathBuf> = self
                .sheets
                .values()
                .filter_map(|sheet| sheet.paper.path.parent())
                .map(Path::to_path_buf)
                .collect();

            watch.look_at_soon(&folders);
        }
    }

    fn looks_again_in(&self, folder: &Path, desk: &Desk<Message>) {
        for (tab, sheet) in &self.sheets {
            if sheet.paper.path.parent() != Some(folder) {
                continue;
            }

            let (tab, path, known, post) =
                (*tab, sheet.paper.path.clone(), sheet.stamp, desk.post());

            thread::spawn(move || {
                if let Ok(found) = found(&path, None)
                    && Some(found.stamp) != known
                {
                    post.send(Message::Found(tab, found));
                }
            });
        }
    }

    fn keeps_the_places(&self, tabs: &[TabId]) {
        if let Some(keeps) = self.places_to_keep(tabs) {
            keeps();
        }
    }

    fn keeps_every_place_meanwhile(&self) {
        let all: Vec<TabId> = self.sheets.keys().copied().collect();

        if let Some(keeps) = self.places_to_keep(&all) {
            thread::spawn(keeps);
        }
    }

    fn places_to_keep(&self, tabs: &[TabId]) -> Option<impl FnOnce() + Send + 'static> {
        let place = self.places_at.clone()?;
        let left: Vec<(PathBuf, Left)> = tabs
            .iter()
            .filter_map(|tab| {
                let paper = &self.sheets.get(tab)?.paper;

                Some((paper.path.clone(), paper.left()?))
            })
            .collect();

        (!left.is_empty()).then_some(move || {
            if let Err(error) = places::keep(&place, &left) {
                eprintln!("vde-pdf: {error}");
            }
        })
    }

    fn close(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        self.keeps_the_places(&[tab]);

        let was_at_the_start = self.is_at_the_start();

        self.sheets.remove(&tab);

        if self.tabs.open().len() > 1 {
            self.tabs.close(tab);
        } else if was_at_the_start {
            desk.close();
        } else {
            self.recalls(desk);
        }

        self.watches_what_is_open();
    }

    fn recalls(&self, desk: &Desk<Message>) {
        if let Some(place) = self.places_at.clone() {
            let post = desk.post();

            thread::spawn(move || post.send(Message::Lately(places::lately(&place))));
        }
    }

    fn retitle(&mut self) {
        for tab in self
            .tabs
            .open()
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
        {
            let (name, is_reading) = self.sheets.get(&tab).map_or_else(
                || (words::start().to_owned(), false),
                |sheet| {
                    (
                        sheet.paper.name.clone(),
                        sheet.paper.state == State::Reading,
                    )
                },
            );

            if let Some(tab) = self.tabs.tab_mut(tab) {
                tab.works(is_reading);

                if tab.title() != name {
                    tab.rename(&name);
                }
            }
        }
    }

    fn changes(&mut self, change: Change, desk: &mut Desk<Message>) {
        self.own.update(OwnAsked::Change(change), desk);
        self.looks_as_chosen();
    }

    fn looks_as_chosen(&mut self) {
        let looks = self.looks();

        for sheet in self.sheets.values_mut() {
            sheet.paper.looks_like(looks);
        }
    }

    fn chooses_to_open(&self, desk: &Desk<Message>) {
        let post = desk.post();
        let folder = self
            .paper()
            .and_then(|paper| paper.path.parent())
            .map(Path::to_path_buf);

        thread::spawn(move || {
            post.send(match opening::chosen(folder, post.name_of_the_window()) {
                Ok(paths) => Message::ToOpen(paths),
                Err(error) => Message::Failed(Arc::new(error)),
            })
        });
    }

    fn follows(&mut self, goal: Goal, desk: &Desk<Message>) {
        match goal {
            Goal::Page { page, top } => {
                if let Some(paper) = self.paper_mut() {
                    paper.jumps_to(page, top);
                }
            }

            Goal::Address(address) => {
                let post = desk.post();

                thread::spawn(move || {
                    if let Err(error) = opening::visit(&address) {
                        post.send(Message::Failed(Arc::new(error)));
                    }
                });
            }
        }
    }

    fn is_said(&mut self, said: GridSaid, desk: &mut Desk<Message>) {
        let is_still = self.is_still;
        let mut follows = None;
        let mut brought = Vec::new();

        let Some(paper) = self.paper_mut().filter(|paper| paper.is_ready()) else {
            if let GridSaid::Brought(paths) = said {
                self.opens_all(paths, desk);
            }

            return;
        };

        match said {
            GridSaid::Key(event) => {
                keyed(paper, &event, is_still);
            }

            GridSaid::Wheeled {
                at, across, down, ..
            } => {
                let (across, down) = if at.held.has(Modifiers::SHIFT) {
                    (across + down, 0.0)
                } else {
                    (across, down)
                };

                paper.scrolls_by(across.into(), down.into());
            }

            GridSaid::Pressed {
                at,
                button: PointerButton::Left,
                times,
            } => {
                let goes_on = at.held.has(Modifiers::SHIFT);

                paper.pressed_link = paper.link_at(at.pixels).filter(|_| times == 1 && !goes_on);
                paper.is_pressed(at.pixels, times, goes_on);
            }

            GridSaid::Dragged {
                at,
                button: PointerButton::Left,
            } => paper.is_dragged_to(at.pixels),

            GridSaid::Pressed {
                at,
                button: PointerButton::Middle,
                ..
            } => paper.is_taken_at(at.pixels),

            GridSaid::Dragged {
                at,
                button: PointerButton::Middle,
            } => paper.is_pulled_to(at.pixels),

            GridSaid::Released {
                at,
                button: PointerButton::Left,
            } => {
                let link = paper.pressed_link.take();

                follows = link.filter(|link| {
                    !paper.has_chosen() && paper.link_at(at.pixels).as_ref() == Some(link)
                });

                if let Some(text) = paper.text_at_once() {
                    desk.copy_as_primary(text);
                }
            }

            GridSaid::Pointed(at) => {
                paper.is_pointed_at(at.map(|at| at.pixels));
            }

            GridSaid::Brought(paths) => brought = paths,
            _ => {}
        }

        if let Some(link) = follows {
            self.follows(link.goal, desk);
        }

        if !brought.is_empty() {
            self.opens_all(brought, desk);
        }
    }

    fn opens_all(&mut self, paths: Vec<PathBuf>, desk: &Desk<Message>) {
        for path in paths {
            self.open(path, desk);
        }
    }

    fn is_moved(&mut self, moved: PlaneMoved) {
        let Some(paper) = self.paper_mut() else {
            return;
        };

        match moved {
            PlaneMoved::Fits(fit) => paper.is_fitted(fit),
            PlaneMoved::Across(across) => paper.scrolls_across_to(across),
            PlaneMoved::Down(down) => paper.scrolls_down_to(down),
            PlaneMoved::Zoomed { at, notches } => paper.zooms_by(notches.into(), Some(at)),
        }
    }

    fn seeks(&mut self, change: impl FnOnce(&mut Needle)) {
        if let Some(paper) = self.paper_mut() {
            let mut needle = paper.finding.needle.clone();

            change(&mut needle);
            paper.seeks(needle);
        }
    }

    fn opens_the_finding(&mut self) {
        self.finding_number += 1;

        if let Some(paper) = self.paper_mut().filter(|paper| paper.is_ready()) {
            paper.finding.is_open = true;

            if !paper.finding.needle.text.is_empty() && paper.finding.count() == 0 {
                paper.seeks_again();
            }
        }
    }

    fn unlocks(&mut self) {
        let tab = self.focused();

        if let Some(sheet) = self.sheets.get_mut(&tab)
            && let State::Locked { is_tried, .. } = &mut sheet.paper.state
            && !sheet.paper.typed.is_empty()
        {
            *is_tried = true;
            sheet.password = sheet.paper.typed.clone();

            if let Some(document) = &sheet.paper.document {
                document.unlock(sheet.paper.typed.reveal());
            }
        }
    }

    fn goes_to_the_typed(&mut self, desk: &mut Desk<Message>) {
        let typed = self.typed_page.trim().parse::<u32>().ok();

        if let (Some(page), Some(paper)) = (typed.filter(|page| *page > 0), self.paper_mut()) {
            paper.jumps_to(page - 1, None);
            desk.leave_the_leaf();
        }
    }

    pub fn handle(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Told(tab, life, said) => self.is_told(tab, life, said, desk),
            Message::Found(tab, found) => self.is_found(tab, &found, desk),

            Message::NotFound(tab, why) => {
                if let Some(sheet) = self.sheets.get_mut(&tab) {
                    sheet.paper.state = State::NotThere(why);
                }
            }

            Message::Said(said) => self.is_said(said, desk),
            Message::Moved(moved) => self.is_moved(moved),
            Message::Open => self.chooses_to_open(desk),
            Message::ToOpen(paths) => self.opens_all(paths, desk),
            Message::OpenLately(path) => self.open(path, desk),

            Message::ShowLately => {
                self.offers_lately = true;
                self.recalls(desk);
            }

            Message::Lately(lately) => {
                self.lately = lately;

                if std::mem::take(&mut self.offers_lately) {
                    desk.offer_as_a_submenu(view::lately(&self.lately));
                }
            }

            Message::Again => {
                let tab = self.focused();

                if let Some(sheet) = self.sheets.get_mut(&tab) {
                    sheet.stamp = None;
                    sheet.paper.state = State::Reading;

                    let path = sheet.paper.path.clone();

                    self.looks_for(tab, path, desk);
                }
            }

            Message::New => {
                self.own.step_back();

                if self.sheet().is_some() {
                    self.tabs
                        .open_beside_the_focused(tab_called(words::start()));
                    self.recalls(desk);
                }
            }

            Message::CloseTheTab => {
                if self.own.is_in_front() {
                    self.own.leave();
                } else {
                    self.close(self.focused(), desk);
                }
            }

            Message::Turn(is_forward) => self.own.turn(
                &mut self.tabs,
                if is_forward {
                    Neighbour::Next
                } else {
                    Neighbour::Previous
                },
            ),

            Message::Find => self.opens_the_finding(),
            Message::Seek(text) => self.seeks(|needle| needle.text = text),
            Message::MatchCase(minds) => self.seeks(|needle| needle.minds_case = minds),
            Message::WholeWords(whole) => self.seeks(|needle| needle.is_a_whole_word = whole),

            Message::FindNext | Message::FindPrevious => {
                let is_forward = matches!(message, Message::FindNext);

                if let Some(paper) = self.paper_mut() {
                    if paper.finding.is_open {
                        paper.steps_through_the_hits(is_forward);
                    } else {
                        self.opens_the_finding();
                    }
                }
            }

            Message::Dismiss => {
                if let Some(paper) = self.paper_mut() {
                    if paper.finding.is_open {
                        paper.finding.is_open = false;
                    } else {
                        paper.chosen = None;
                    }
                }
            }

            Message::GoTo => desk.raise(view::GO_TO),
            Message::PageTyped(typed) => self.typed_page = typed,
            Message::GoThere => self.goes_to_the_typed(desk),

            Message::Back => {
                if let Some(paper) = self.paper_mut() {
                    paper.goes_back();
                }
            }

            Message::PageBeside(by) => {
                if let Some(paper) = self.paper_mut() {
                    let page = paper.page_beside(by);

                    paper.shows_the_page(page, None);
                }
            }

            Message::Closer(is_closer) => {
                if let Some(paper) = self.paper_mut() {
                    paper.steps_the_zoom(is_closer);
                }
            }

            Message::Zoom(zoom) => {
                if let Some(paper) = self.paper_mut() {
                    paper.zooms_to(zoom);
                }
            }

            Message::ShowTheSide(shows) => self.changes(
                Change::by(move |settings| settings.pdf.shows_the_side = shows),
                desk,
            ),
            Message::Side(side) => self.side = side,

            Message::SideWide(wide) => self.changes(
                Change::by(move |settings| {
                    settings.pdf.sidebar = wide.map(|wide| wide.round() as u32);
                }),
                desk,
            ),

            Message::SeenThumbs => {
                let pages = std::mem::take(&mut *self.thumbs_seen.borrow_mut());

                if let Some(paper) = self.paper_mut() {
                    paper.sees_the_thumbs(pages);
                }
            }

            Message::PickedPage(pick) => {
                if let (Some(page), Some(paper)) = (view::picked(&pick), self.paper_mut()) {
                    paper.is_led_by_the_side_to(page as u32, None);
                }
            }

            Message::PickedChapter(pick) => {
                if let (Some(row), Some(paper)) = (view::picked(&pick), self.paper_mut()) {
                    paper.jumps_to_a_chapter(row);
                }
            }

            Message::Unfolds(chapter) => {
                if let Some(contents) = self.paper_mut().and_then(|paper| paper.contents.as_mut()) {
                    contents.turns(chapter);
                }
            }

            Message::Layout(layout) => self.changes(
                Change::by(move |settings| settings.pdf.layout = layout),
                desk,
            ),

            Message::Colours(colours) => self.changes(
                Change::by(move |settings| settings.pdf.colours = colours),
                desk,
            ),

            Message::Password(typed) => {
                if let Some(paper) = self.paper_mut() {
                    paper.typed = typed;

                    if let State::Locked { was_wrong, .. } = &mut paper.state {
                        *was_wrong = false;
                    }
                }
            }

            Message::ShowThePassword => self.shows_the_password = !self.shows_the_password,
            Message::Unlock => self.unlocks(),

            Message::Copy => {
                if let Some(text) = self.paper_mut().and_then(Paper::copies) {
                    desk.copy(text);
                }
            }

            Message::CopyText(text) => desk.copy(text),

            Message::SelectAll => {
                if let Some(paper) = self.paper_mut() {
                    paper.chooses_all();
                }
            }

            Message::Follow(goal) => self.follows(goal, desk),

            Message::Drawn(icon, big_icon, sign) => {
                self.icon = icon;
                self.big_icon = big_icon;
                self.sign = sign;
            }

            Message::About => desk.show_the_about(),
            Message::Raise(leaf) => desk.raise(leaf),
            Message::Changed(folder) => self.looks_again_in(&folder, desk),
            Message::Failed(error) => desk.say(error.to_string()),

            Message::Own(asked) => {
                self.own.update(asked, desk);
                self.looks_as_chosen();
            }
        }
    }

    fn is_done(&mut self) {
        self.retitle();

        let in_front = self.focused();

        if let Some(sheet) = self.sheets.get_mut(&in_front) {
            sheet.paper.asks_for_what_it_needs();
        }
    }

    fn takes_in(&mut self, moved: Moved, place: usize, desk: &Desk<Message>) {
        let Moved { tab, mut sheet } = moved;
        let id = tab.id;
        let blank = self.is_at_the_start().then(|| self.focused());

        if let Some(ear) = &sheet.ear {
            *ear.lock() = desk.post();
        }

        sheet.paper.is_moved_elsewhere();
        sheet.paper.seeks_again();
        self.own.step_back();
        self.tabs.insert(tab, place);

        if let Some(blank) = blank {
            self.tabs.close(blank);
        }

        self.tabs.focus(id);
        self.sheets.insert(id, sheet);
        self.looks_as_chosen();
        self.watches_what_is_open();
        self.is_done();
    }
}

impl App for Reader {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        match self.paper().filter(|_| !self.own.is_in_front()) {
            Some(paper) => paper.name.clone(),
            None => words::pdf_reader().to_owned(),
        }
    }

    fn hides_the_tabs(&self) -> bool {
        self.is_at_the_start() && self.own.tab() == SettingsTab::Closed
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::pdf_reader(),
            sentence: words::about_sentence(),
            picture: self.big_icon.clone(),
        })
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        (!self.own.is_in_front()).then_some(Message::Own(OwnAsked::Open))
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        view::title_buttons(self)
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        const NARROW: f32 = 620.0;

        let was_narrow = std::mem::replace(&mut self.is_narrow, width < NARROW);

        was_narrow != self.is_narrow
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return "settings".to_owned();
        }

        format!("{:?}", self.focused())
    }

    fn size(&self) -> Size {
        Size {
            width: 980,
            height: 860,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 380,
            height: 300,
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        let (changed, drawn) = (desk.post(), desk.post());

        self.post = Some(desk.post());
        self.own.settled(&Settings::load().unwrap_or_default());
        self.watch = Watch::new(move |folder| changed.send(Message::Changed(folder)));

        for path in std::mem::take(&mut self.opening) {
            self.open(path, desk);
        }

        if let Some(moved) = self.arriving.take() {
            self.takes_in(moved, 0, desk);
        }

        thread::spawn(move || {
            let settings = Settings::load().unwrap_or_default();
            let dress = Dress {
                theme: settings.icons.theme.clone(),
                folders: None,
                is_on_dark: settings.appearance == Appearance::Dark,
                accent: Some(settings.accent_on_dark()),
            };
            let sign = Mimes::load()
                .icons_of(PDF)
                .iter()
                .find_map(|name| vde_programs::icon_of(name, &dress, SIDE));

            drawn.send(Message::Drawn(
                vde_programs::icon_of(own_icons::PDF, &dress, SIDE),
                vde_programs::icon_of(own_icons::PDF, &dress, BIG_SIDE),
                sign,
            ))
        });

        if self.is_at_the_start() {
            self.recalls(desk);
        }

        self.retitle();
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.own.settled(settings);
        self.is_still = settings.motion.is_reduced();
        self.looks_as_chosen();
        self.is_done();
    }

    fn view(&self) -> Element<Message> {
        view::of(self)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name).or_else(|| view::leaf(self, name))
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        leaf != view::LOOKS
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, _: &mut Desk<Message>) {
        self.own.leaf_turned();

        if name == view::GO_TO && is_open {
            self.typed_page.clear();
            self.finding_number += 1;
        }
    }

    fn catches_up_at(&self) -> Option<Instant> {
        self.paper()?.goes_on_at_last(Instant::now())
    }

    fn catches_up(&mut self) -> bool {
        let Some(paper) = self.paper_mut() else {
            return false;
        };
        let has_moved = paper.goes_on(Instant::now());

        paper.asks_for_what_it_needs();
        has_moved
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.handle(message, desk);
        self.is_done();
    }

    fn pasted(&mut self, files: vde_toolkit::wayland::Files, desk: &mut Desk<Message>) {
        self.update(Message::ToOpen(files.paths), desk);
    }

    fn keys_left(&mut self, _: &mut Desk<Message>) {
        self.keeps_every_place_meanwhile();
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.keeps_the_places(&self.sheets.keys().copied().collect::<Vec<_>>());
        desk.close();
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let both = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);
        let letter = Key::Letter;
        let new = Command::new;

        let mut commands = vec![
            new(Icon::Open, words::open_a_document(), Message::Open).on(control(letter('o'))),
            new(Icon::Close, words::close_the_tab(), Message::CloseTheTab).on(control(letter('w'))),
            new(Icon::Arrow, words::next_tab(), Message::Turn(true)).on(control(Key::PageDown)),
            new(Icon::Left, words::previous_tab(), Message::Turn(false)).on(control(Key::PageUp)),
        ];

        if self.is_reading() {
            let pdf = self.own.now().pdf;
            let shows = pdf.shows_the_side;
            let colours = if self.are_pages_dark() {
                PageColours::Original
            } else {
                PageColours::Dark
            };
            let turned = if pdf.layout == PageLayout::One {
                (words::two_pages(), PageLayout::Two)
            } else {
                (words::one_page(), PageLayout::One)
            };

            commands.extend([
                new(Icon::Search, words::find(), Message::Find).on(control(letter('f'))),
                new(Icon::Down, words::find_the_next(), Message::FindNext).on(control(letter('g'))),
                new(
                    Icon::Up,
                    words::find_the_one_before(),
                    Message::FindPrevious,
                )
                .on(both(letter('g'))),
                new(Icon::Bend, words::go_to_a_page(), Message::GoTo).on(control(letter('l'))),
                new(Icon::Back, words::back(), Message::Back)
                    .on(Chord::new(Modifiers::ALT, Key::Left)),
                new(Icon::Below, words::next_page(), Message::PageBeside(1)),
                new(Icon::Above, words::previous_page(), Message::PageBeside(-1)),
                new(Icon::Plus, words::zoom_in(), Message::Closer(true)).on(control(letter('+'))),
                new(Icon::Minus, words::zoom_out(), Message::Closer(false))
                    .on(control(letter('-'))),
                new(
                    Icon::Exchange,
                    words::fit_width(),
                    Message::Zoom(Zoom::Fit(PageFit::Width)),
                )
                .on(control(letter('2'))),
                new(
                    Icon::UpAndDown,
                    words::fit_page(),
                    Message::Zoom(Zoom::Fit(PageFit::Page)),
                )
                .on(control(letter('1'))),
                new(
                    Icon::Page,
                    words::actual_size(),
                    Message::Zoom(Zoom::Fit(PageFit::ActualSize)),
                )
                .on(control(letter('0'))),
                new(
                    Icon::List,
                    if shows {
                        words::hide_the_side()
                    } else {
                        words::show_the_side()
                    },
                    Message::ShowTheSide(!shows),
                )
                .on(Chord::new(Modifiers::NONE, Key::Function(9))),
                new(Icon::Halves, turned.0, Message::Layout(turned.1)),
                new(
                    Icon::Moon,
                    if colours == PageColours::Dark {
                        words::dark_pages()
                    } else {
                        words::original_page_colors()
                    },
                    Message::Colours(colours),
                )
                .on(control(letter('d'))),
                new(Icon::Copy, common::copy(), Message::Copy).on(control(letter('c'))),
                new(Icon::List, common::select_all(), Message::SelectAll).on(control(letter('a'))),
            ]);

            if self
                .paper()
                .is_some_and(|paper| paper.finding.is_open || paper.chosen.is_some())
            {
                commands.push(
                    new(Icon::Close, words::close_the_bar(), Message::Dismiss)
                        .on(Chord::new(Modifiers::NONE, Key::Escape)),
                );
            }
        }

        commands.extend(self.own.commands());
        commands
    }

    fn tabs(&self) -> Option<&Tabs> {
        Some(&self.tabs)
    }

    fn sign_of_tab(&self, tab: TabId) -> Option<TabSign> {
        self.sheets.get(&tab)?;
        self.sign.clone().map(TabSign::Picture)
    }

    fn can_give_away(&self, tab: TabId) -> bool {
        self.sheets.get(&tab).is_some_and(|sheet| {
            sheet.paper.is_ready() && sheet.paper.contents.is_some() && sheet.next.is_none()
        })
    }

    fn tab_leaves(&mut self, tab: TabId, _: &mut Desk<Message>) -> Option<Parcel> {
        if !self.can_give_away(tab) {
            return None;
        }

        let leaving = self.tabs.tab(tab)?.clone();
        let sheet = self.sheets.remove(&tab)?;

        if self.tabs.open().len() == 1 {
            self.tabs
                .open_beside_the_focused(tab_called(words::start()));
        }

        self.tabs.close(tab);
        self.watches_what_is_open();
        self.is_done();

        Some(Parcel::of(Moved {
            tab: leaving,
            sheet,
        }))
    }

    fn tab_arrives(&mut self, parcel: Parcel, place: usize, desk: &mut Desk<Message>) {
        match parcel.opened() {
            Some(moved) => self.takes_in(moved, place, desk),
            None => eprintln!("vde-pdf: what arrived is not a tab of the PDF reader"),
        }
    }

    fn glimpse_of(&self, tab: TabId) -> Vec<String> {
        const LINES: usize = 10;

        self.sheets
            .get(&tab)
            .map(|sheet| {
                sheet
                    .paper
                    .lines_in_sight()
                    .into_iter()
                    .map(|(_, line)| line)
                    .take(LINES)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Message>) {
        self.own.tab_asked(asked, desk);

        match asked {
            TabAsked::Open => self.handle(Message::New, desk),
            TabAsked::Close(tab) => self.close(tab, desk),
            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),

            TabAsked::Focus(tab) => {
                self.tabs.focus(tab);
            }

            TabAsked::OpenTheSettings | TabAsked::LeaveTheSettings => {}
        }

        self.is_done();
    }

    fn voiced(&self, _: Rect, _: &Measure) -> Vec<Voiced<Message>> {
        let Some(paper) = self.paper().filter(|_| self.is_reading()) else {
            return Vec::new();
        };
        let lies_at = self.lies_at.get();

        paper
            .lines_in_sight()
            .into_iter()
            .map(|([left, top, width, height], words)| Voiced::Words {
                rect: Rect::new(lies_at.x + left, lies_at.y + top, width, height),
                words,
            })
            .collect()
    }
}

fn hands() -> u8 {
    const MOST: usize = 4;

    thread::available_parallelism().map_or(2, |all| all.get().saturating_sub(1).clamp(1, MOST))
        as u8
}

fn found(path: &Path, places_at: Option<&Path>) -> Result<Found, String> {
    let file = File::open(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => words::file_gone().to_owned(),
        _ => error.to_string(),
    })?;
    let is_a_file = fs::metadata(path).is_ok_and(|known| known.is_file());

    let stamp = Stamp::of(&file)
        .filter(|_| is_a_file)
        .ok_or_else(|| words::damaged().to_owned())?;

    Ok(Found {
        file: Arc::new(file),
        stamp,
        left: places_at.and_then(|place| Places::load_from(place).of(path)),
    })
}

fn keyed(paper: &mut Paper, event: &KeyEvent, is_still: bool) {
    const KEPT_IN_SIGHT: f64 = 48.0;

    if event.stroke == Stroke::Release {
        return;
    }

    let held = event.modifiers.without_locks();
    let scale = paper.scale_of_the_screen();
    let (line, view) = (
        A_LINE * scale,
        (paper.height_of_a_view() - KEPT_IN_SIGHT * scale).max(A_LINE * scale),
    );
    let can_go_aside = paper.spans().0.most > 0.0;

    match event.key {
        Key::Down => paper.glides_by(line, is_still),
        Key::Up => paper.glides_by(-line, is_still),
        Key::PageDown => paper.glides_by(view, is_still),
        Key::PageUp => paper.glides_by(-view, is_still),
        Key::Letter(' ') if held == Modifiers::SHIFT => paper.glides_by(-view, is_still),
        Key::Letter(' ') => paper.glides_by(view, is_still),
        Key::Home => paper.glides_to(0.0, is_still),
        Key::End => paper.glides_to(paper.end(), is_still),
        Key::Left if can_go_aside => paper.scrolls_by(-line, 0.0),
        Key::Right if can_go_aside => paper.scrolls_by(line, 0.0),

        Key::Left | Key::Right if held == Modifiers::NONE => {
            let by = if event.key == Key::Right { 1 } else { -1 };
            let page = paper.page_beside(by);

            paper.shows_the_page(page, None);
        }

        _ => {}
    }
}

fn tab_called(title: &str) -> Tab {
    let mut tab = Tab::of(Pane::new(String::new()));

    tab.rename(title);
    tab
}
