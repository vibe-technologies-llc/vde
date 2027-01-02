mod answering;
mod carrying;
mod finding;
mod keeping;
mod moving;
mod panes;
mod reaching;
#[cfg(test)]
mod tests;
mod there;
mod watching;

use std::{collections::HashMap, env, ffi::OsString, sync::Arc, thread, time::Instant};

use vde_core::{Chord, Key, Modifiers, Picture, Size};
use vde_programs::{Dress as IconDress, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Element, GridSaid, Leaf, Neighbour, OwnAsked, OwnSettings, Parcel,
    Post, SettingsTab, TabAsked, TitleButton,
    config::{self, Settings, TerminalTabs},
    sheet::Change,
    theme::{Appearance, Wear},
    widgets::{
        Closed, Entry, Icon, Lettered, POINTS_OF_A_CELL, Pane as Place, PaneId, Question, Tab,
        TabId, TabSign, Tabs, keys_in_words,
    },
};
use vde_vt::{Clipboard, Event, Scroll};
use vde_words::common;

pub use self::{
    carrying::Carry,
    finding::{Find, Finding},
    keeping::AGAIN,
    moving::Moved,
    panes::Paning,
    reaching::Reach,
    there::{Computer, There},
    watching::{Watch, lasted},
};
use self::{keeping::Keeping, panes::Pulled};
use crate::{
    asked::Start,
    asking::{Lodging, Rooms},
    cells::Dress,
    early::{Early, LastFit},
    errand::{Awaited, Told},
    keybinds::{self, Keying, Struck},
    outside::Outside,
    pane::{Manner, Pane, Wanted},
    paned,
    schemes::colours_for,
    shell::{News, Tell},
    things::Seeker,
    view, words,
};

const ZOOM_STEP: u32 = 10;

#[derive(Clone, Debug)]
pub enum Message {
    Grid(PaneId, GridSaid),
    News(PaneId, News),
    Drawn(Option<Picture>, Option<Picture>),
    Own(OwnAsked),
    Keys(Keying),
    Tab(TabAsked),
    SideIsAsWideAs(Option<f32>),
    ShowAllSchemes(bool),
    NewTab,
    NewWindow,
    FillTheScreen,
    There(There),
    ThereOf(Computer, There),
    CloseTheTab,
    CloseForSure(TabId),
    LeaveForSure,
    NextTab,
    PreviousTab,
    Copy,
    Paste,
    PastePrimary,
    PasteForSure(PaneId, String),
    SelectAll,
    ClearTheScrollback,
    Scroll(Scroll),
    Panes(Paning),
    Zoom(i32),
    UsualZoom,
    About,
    Find(Find),
    Reach(Reach),
    Carry(Carry),
    Asked(Told),
}

pub struct Terminals {
    pub own: OwnSettings,
    pub shows_keys: bool,
    pub shows_all_schemes: bool,
    pub tabs: Tabs,
    pub panes: HashMap<PaneId, Pane>,
    pub finding: Finding,
    seeker: Option<Seeker>,
    watch: Watch,
    rooms: Option<Arc<Rooms>>,
    room: Option<Lodging>,
    asked_for: HashMap<PaneId, Awaited>,
    dress: Dress,
    manner: Manner,
    post: Option<Post<Message>>,
    arriving: Option<Moved>,
    pulled: Option<Pulled>,
    bar: Option<PaneId>,
    clocked: Option<u64>,
    keeping: Option<Keeping>,
    early: Vec<(PaneId, Early)>,
    last_fit: LastFit,
    has_the_keys: bool,
    pub(crate) path: OsString,
    icon: Option<Picture>,
    big_icon: Option<Picture>,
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

impl Terminals {
    pub fn starting(start: Start) -> Self {
        let settings = Settings::default();
        let dress = dress_of(&settings);
        let tab = Tab::of(Place::new(title_of(&start)));

        let pane = Pane::starting(tab.focused(), start, &dress);

        Self {
            own: OwnSettings::new(),
            shows_keys: false,
            shows_all_schemes: false,
            panes: HashMap::from([(pane.id, pane)]),
            tabs: Tabs::with(tab),
            finding: Finding::default(),
            seeker: None,
            watch: Watch::default(),
            rooms: None,
            room: None,
            asked_for: HashMap::new(),
            dress,
            manner: Manner::of(&settings.terminal),
            post: None,
            arriving: None,
            pulled: None,
            bar: None,
            clocked: None,
            keeping: None,
            early: Vec::new(),
            last_fit: LastFit::default(),
            has_the_keys: false,
            path: env::var_os("PATH").unwrap_or_default(),
            icon: None,
            big_icon: None,
        }
    }

    pub fn telling(self, outside: impl Outside + 'static) -> Self {
        Self {
            watch: Watch::told_to(outside),
            ..self
        }
    }

    pub fn remembering_its_size(self) -> Self {
        Self {
            last_fit: LastFit::kept(),
            ..self
        }
    }

    pub fn with(mut self, early: Option<Early>) -> Self {
        let id = self.tabs.focused().focused();

        if let Some(early) = early {
            let pane = Pane::arriving(id, Arc::clone(&early.shell), &self.dress);

            self.panes.insert(id, pane);
            self.early.push((id, early));
        }

        self
    }

    fn hears_who_came_early(&mut self) {
        for (id, Early { shell, news }) in std::mem::take(&mut self.early) {
            shell.tells(self.tell_of(id));

            let has_ended = shell.has_ended();
            let Some(post) = &self.post else {
                continue;
            };

            for news in news.try_iter().filter(|news| *news != News::Ended) {
                post.send(Message::News(id, news));
            }

            post.send(Message::News(id, News::Touched));

            if has_ended {
                post.send(Message::News(id, News::Ended));
            }
        }
    }

    pub fn focused(&self) -> Option<&Pane> {
        self.panes.get(&self.tabs.focused().focused())
    }

    fn focused_mut(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(&self.tabs.focused().focused())
    }

    fn tell_of(&self, pane: PaneId) -> Tell {
        let post = self.post.clone();

        Arc::new(move |news| {
            if let Some(post) = &post {
                post.send(Message::News(pane, news));
            }
        })
    }

    pub(crate) fn opens_a_tab(&mut self, start: Start) {
        let tab = Tab::of(Place::new(title_of(&start)));
        let pane = Pane::starting(tab.focused(), start, &self.dress);

        self.own.step_back();
        self.panes.insert(pane.id, pane);
        self.tabs.open_beside_the_focused(tab);
        self.turned_to_another();
    }

    fn like_the_focused(&self) -> Start {
        Start {
            folder: self
                .focused()
                .and_then(Pane::shell)
                .and_then(|shell| shell.folder()),
            ..Start::default()
        }
    }

    fn turned_to_another(&mut self) {
        self.tells_the_focus();
        self.searches_where_one_is();
        self.is_rearranged();

        if let Some(pane) = self.focused_mut() {
            pane.is_touched();
        }

        self.looks_at_what_is_shown();
    }

    fn tells_the_focus(&mut self) {
        let tab = self.tabs.focused();
        let focused = tab.focused();
        let has_the_keys = self.has_the_keys && !self.own.is_in_front();
        let is_sought_in = self.finding.has_the_keys;

        for (id, pane) in &mut self.panes {
            let is_focused = *id == focused;
            let is_written_in = if tab.is_typing_in_all() {
                tab.panes().iter().any(|place| place.id == *id)
            } else {
                is_focused
            };

            pane.is_typed_into(has_the_keys && is_focused);
            pane.is_written_in(has_the_keys && is_written_in && !is_sought_in);
        }
    }

    pub fn size_of_text(&self) -> f32 {
        self.own.now().text_of("vde-terminal").size as f32
    }

    fn asks_before_closing(&self) -> bool {
        self.own.now().terminal.asks_before_closing
    }

    fn running_in(&self, tab: &Tab) -> Vec<String> {
        tab.panes()
            .iter()
            .filter_map(|place| self.panes.get(&place.id)?.shell()?.running())
            .collect()
    }

    fn closes(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        let running = self
            .tabs
            .tab(tab)
            .map(|tab| self.running_in(tab))
            .unwrap_or_default();

        if running.is_empty() || !self.asks_before_closing() {
            self.closes_for_sure(tab, desk);
            return;
        }

        desk.ask(
            Question::new(
                words::close_the_tab_asked().to_owned(),
                still_running(&running),
                words::close_tab(),
                Message::CloseForSure(tab),
            )
            .or(words::cancel())
            .destroys(Icon::Terminal),
        );
    }

    fn closes_for_sure(&mut self, tab: TabId, desk: &mut Desk<Message>) {
        let gone: Vec<PaneId> = self
            .tabs
            .tab(tab)
            .map(|tab| tab.panes().iter().map(|place| place.id).collect())
            .unwrap_or_default();

        self.panes.retain(|id, _| !gone.contains(id));

        match self.tabs.close(tab) {
            Closed::OneOfSeveral => self.turned_to_another(),

            Closed::TheLast => {
                self.is_done_with();
                desk.close();
            }

            Closed::NotOpen => {}
        }
    }

    fn closes_what_ended(&mut self, pane: PaneId, desk: &mut Desk<Message>) {
        let Some(tab) = self.tabs.tab_of(pane) else {
            return;
        };
        let has_others = self
            .tabs
            .tab_mut(tab)
            .is_some_and(|tab| panes::takes_out(tab, pane));

        if has_others {
            self.panes.remove(&pane);
            self.turned_to_another();
        } else {
            self.closes_for_sure(tab, desk);
        }
    }

    fn heard(&mut self, pane: PaneId, news: News, desk: &mut Desk<Message>) {
        match news {
            News::Touched => {
                self.searches_what_is_new(pane);
                self.follows_what_is_carried(pane);

                if let Some(pane) = self.panes.get_mut(&pane) {
                    pane.is_touched();
                }
            }

            News::Away => self.names_anew(pane),
            News::Ended => self.has_lost_its_program(pane, desk),
            News::Answered(answered) => self.is_answered(pane, answered, desk),
            News::Said(event) => self.heard_from_a_program(pane, event, desk),
        }
    }

    fn heard_from_a_program(&mut self, pane: PaneId, event: Event, desk: &mut Desk<Message>) {
        match event {
            Event::Titled(title) => self.shows_the_title(pane, Some(&title)),

            Event::Copied { to, text } => {
                if self.may_copy(pane, &text) {
                    match to {
                        Clipboard::Clipboard => desk.copy(text),
                        Clipboard::Primary => desk.copy_as_primary(text),
                    }
                }
            }

            Event::Pointed(pointer) => {
                if let Some(pane) = self.panes.get_mut(&pane) {
                    pane.points_as(pointer);
                }
            }

            Event::Rang => self.rings(pane),
            Event::Notified(said) => self.is_notified(pane, said),
            Event::NotificationClosed { id } => self.takes_a_notification_back(pane, &id),
            Event::Progressed(progress) => self.is_as_far_as(pane, progress),
            Event::StatusChanged(status) => self.has_a_status(pane, status.as_ref()),

            Event::CommandEnded { line, took, code } => {
                self.has_ended_a_command(pane, line, took, code);
            }
        }
    }

    fn may_copy(&self, pane: PaneId, text: &str) -> bool {
        const LONGEST: usize = 1 << 20;

        self.own.now().terminal.lets_programs_copy
            && self.tabs.focused().focused() == pane
            && text.len() <= LONGEST
    }

    fn do_what_is_wanted(&mut self, pane: PaneId, wanted: Wanted, desk: &mut Desk<Message>) {
        match wanted {
            Wanted::Paste => desk.paste(),
            Wanted::PastePrimary => desk.paste_the_primary(),

            Wanted::CopyAsPrimary(text) => {
                if self.own.now().terminal.copies_on_select {
                    desk.copy(text.clone());
                }

                desk.copy_as_primary(text);
            }

            Wanted::Larger(steps) => self.zooms(steps, desk),
            Wanted::Copy(text) => desk.copy(text),
            Wanted::Seek(wanted) => self.seeks(pane, wanted, desk),
            Wanted::Open(thing) => self.opens_a_thing(thing, desk),
            Wanted::ConnectAgain => self.connects_again(pane),
            Wanted::Close => self.closes_what_ended(pane, desk),

            Wanted::Menu => {
                if let Some(pane) = self.panes.get(&pane) {
                    desk.offer(paned::menu_of(self, pane)());
                }
            }

            Wanted::AskToPaste(text, pasting) => {
                let about = if pasting.runs_at_once {
                    words::lines_run_at_once()
                } else {
                    words::has_hidden_letters()
                };
                let lines: Vec<String> = text.lines().map(vde_vt::laid_bare).collect();

                desk.ask(
                    Question::new(
                        words::paste_lines_asked(pasting.lines),
                        about.to_owned(),
                        common::paste(),
                        Message::PasteForSure(pane, text),
                    )
                    .or(words::cancel())
                    .showing(lines.into_iter()),
                );
            }
        }
    }

    fn zooms(&mut self, steps: i32, desk: &mut Desk<Message>) {
        self.changes(
            move |terminal| {
                terminal.zoom = terminal
                    .zoomed()
                    .saturating_add_signed(steps.saturating_mul(ZOOM_STEP as i32))
                    .clamp(config::Terminal::SMALLEST, config::Terminal::LARGEST);
            },
            desk,
        );
    }

    fn changes(
        &mut self,
        change: impl Fn(&mut config::Terminal) + Send + Sync + 'static,
        desk: &mut Desk<Message>,
    ) {
        let change = Change::by(move |settings| change(&mut settings.terminal));

        self.own.update(change.into(), desk);
        self.is_dressed_anew();
    }

    fn is_dressed_anew(&mut self) {
        self.keeps_or_not();

        let settings = self.own.now();
        let (dress, manner) = (dress_of(settings), Manner::of(&settings.terminal));

        if dress == self.dress && manner == self.manner {
            return;
        }

        let was = self.manner;

        self.dress = dress;
        self.manner = manner;

        for pane in self.panes.values_mut() {
            pane.is_dressed(&self.dress, manner, Some(was));
        }
    }

    fn handle(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Grid(id, GridSaid::Fits(fit)) => {
                let tell = self.tell_of(id);

                if !self.is_split() {
                    self.last_fit.is_now(fit);
                }

                let mut connects = false;

                if let Some(pane) = self.panes.get_mut(&id) {
                    connects = pane.awaits().is_some_and(|start| start.reaches.is_some());
                    pane.fits(fit, &self.dress, &self.own.now().terminal, tell);
                }

                if connects {
                    self.names_anew(id);
                }

                self.searches_what_is_new(id);
                self.tells_who_asked_for(id);
            }

            Message::Grid(pane, GridSaid::Brought(files))
                if self.reached_by_ssh(pane).is_some() =>
            {
                self.turns_to_the_pane(pane);
                self.asks_to_send(pane, files, desk);
            }

            Message::Grid(pane, said) => {
                let wanted = self.said_in(pane, said);

                if let Some(wanted) = wanted {
                    self.do_what_is_wanted(pane, wanted, desk);
                }
            }

            Message::News(pane, news) => self.heard(pane, news, desk),

            Message::Drawn(icon, big_icon) => {
                self.icon = icon;
                self.big_icon = big_icon;
            }

            Message::Own(asked) => {
                if matches!(asked, OwnAsked::Leave) {
                    self.shows_keys = false;
                }

                self.own.update(asked, desk);
                self.is_dressed_anew();
                self.tells_the_focus();
            }

            Message::Keys(keying) => self.does_with_keys(keying, desk),
            Message::Tab(asked) => self.tab_asked(asked, desk),
            Message::ShowAllSchemes(shows_all) => self.shows_all_schemes = shows_all,

            Message::SideIsAsWideAs(wide) => {
                let wide = wide.map(|wide| wide.round() as u32);

                self.changes(move |terminal| terminal.sidebar = wide, desk);
            }

            Message::NewTab => self.opens_a_tab(self.like_the_focused()),

            Message::NewWindow => {
                let said = self.like_the_focused().said();

                if let Some(door) = desk.door() {
                    door.opens(said, None);
                }
            }

            Message::FillTheScreen => desk.fill_the_screen(!desk.is_full_screen()),

            Message::There(there) => self.goes_there(there, desk),
            Message::ThereOf(computer, there) => self.goes_to(computer, there, desk),

            Message::CloseTheTab => {
                if self.own.is_in_front() {
                    self.shows_keys = false;
                    self.own.leave();
                    self.turned_to_another();
                } else if self.is_split() {
                    self.does_with_panes(Paning::Close(self.tabs.focused().focused()), desk);
                } else {
                    self.closes(self.tabs.focused().id, desk);
                }
            }

            Message::CloseForSure(tab) => self.closes_for_sure(tab, desk),

            Message::LeaveForSure => {
                self.is_left_for_later();
                self.panes.clear();
                desk.close();
            }

            Message::NextTab => self.turns(Neighbour::Next),
            Message::PreviousTab => self.turns(Neighbour::Previous),

            Message::Copy => {
                if let Some(text) = self.focused().and_then(Pane::selected) {
                    desk.copy(text);
                }
            }

            Message::Paste => desk.paste(),
            Message::PastePrimary => desk.paste_the_primary(),

            Message::PasteForSure(pane, text) => self.pastes_for_sure(pane, &text),

            Message::SelectAll => self.with_the_focused(Pane::selects_all),
            Message::ClearTheScrollback => self.with_the_focused(Pane::forgets_the_scrollback),
            Message::Scroll(by) => self.with_the_focused(|pane| pane.scroll(by)),
            Message::Panes(paning) => self.does_with_panes(paning, desk),

            Message::Zoom(steps) => self.zooms(steps, desk),

            Message::UsualZoom => {
                self.changes(|terminal| terminal.zoom = config::Terminal::USUAL, desk);
            }

            Message::About => desk.show_the_about(),
            Message::Find(find) => self.finds(find),
            Message::Reach(reach) => self.reaches(reach, desk),
            Message::Carry(carry) => self.carries(carry, desk),
            Message::Asked(told) => self.is_asked(told, desk),
        }
    }

    fn does_with_keys(&mut self, keying: Keying, desk: &mut Desk<Message>) {
        match keying {
            Keying::Open => self.shows_keys = true,
            Keying::Close => self.shows_keys = false,

            Keying::Strike(name, chord) => match keybinds::struck(name, chord, self.own.now()) {
                Struck::Needed => desk.say(words::keys_why_needed()),
                Struck::Shell => desk.say(words::keys_why_shell()),

                Struck::Desktop(chord) => {
                    desk.say(words::keys_taken_by_desktop(keys_in_words(
                        &chord.to_string(),
                    )));
                }

                Struck::Taken(question) => desk.ask(*question),
                Struck::Free => self.own.update(keybinds::bind(name, chord).into(), desk),
            },

            Keying::Bind(name, chord) => {
                self.own.update(keybinds::bind(name, chord).into(), desk);
            }

            Keying::Reset(name) => self.own.update(keybinds::reset(name).into(), desk),
            Keying::ResetAll => self.own.update(keybinds::reset_all().into(), desk),
        }
    }

    pub fn has_tabs_at_the_side(&self) -> bool {
        self.own.now().terminal.tabs == TerminalTabs::Side
    }

    pub fn icon_of(&self, tab: &Tab) -> Icon {
        let is_elsewhere = self
            .panes
            .get(&tab.focused())
            .and_then(Pane::shell)
            .is_some_and(|shell| shell.leads_to_another());

        if is_elsewhere {
            Icon::Globe
        } else {
            Icon::Terminal
        }
    }

    fn with_the_focused(&mut self, done: impl FnOnce(&mut Pane)) {
        if let Some(pane) = self.focused_mut() {
            done(pane);
        }
    }

    fn turns(&mut self, neighbour: Neighbour) {
        self.own.turn(&mut self.tabs, neighbour);
        self.turned_to_another();
    }
}

impl App for Terminals {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        if self.own.is_in_front() {
            words::terminal().to_owned()
        } else {
            self.tabs.focused().title().to_owned()
        }
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::terminal(),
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
        if self.own.is_in_front() {
            return Vec::new();
        }

        let there = self.reached_by_ssh(self.tabs.focused().focused());

        let keys = self.own.now().terminal.keys.clone();

        vec![
            view::finds(keybinds::chord_for("search", &keys)),
            view::more(keys, there),
        ]
    }

    fn page(&self) -> String {
        if self.own.is_in_front() {
            return if self.shows_keys {
                "settings-keys".to_owned()
            } else {
                "settings".to_owned()
            };
        }

        format!("{:?}", self.tabs.focused().id)
    }

    fn size(&self) -> Size {
        Size {
            width: 880,
            height: 560,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 320,
            height: 160,
        }
    }

    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        const SIDE: u32 = 32;
        const BIG_SIDE: u32 = 96;

        let drawn = desk.post();

        self.post = Some(desk.post());
        self.moves_in(desk);
        self.hears_who_came_early();
        thread::spawn(move || {
            let settings = Settings::load().unwrap_or_default();
            let dress = IconDress {
                theme: settings.icons.theme.clone(),
                folders: None,
                is_on_dark: settings.appearance == Appearance::Dark,
                accent: Some(settings.accent_on_dark()),
            };

            drawn.send(Message::Drawn(
                vde_programs::icon_of(own_icons::TERMINAL, &dress, SIDE),
                vde_programs::icon_of(own_icons::TERMINAL, &dress, BIG_SIDE),
            ))
        });

        if let Some(moved) = self.arriving.take() {
            self.takes_in(moved, 0);
        }

        self.opens_the_other_windows(desk);
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.own.settled(settings);
        self.is_dressed_anew();
    }

    fn catches_up(&mut self) -> bool {
        if self.own.is_in_front() && !self.has_tabs_at_the_side() {
            return false;
        }

        let tab = self.tabs.focused();
        let shown = tab.panes().iter().map(|place| place.id);

        let shown = shown.filter(|pane| tab.is_shown(*pane));
        let mut has_changed = false;

        let mut moved = Vec::new();

        for id in shown {
            if let Some(pane) = self.panes.get_mut(&id) {
                has_changed |= pane.catches_up(&self.dress);

                if pane.takes_note_of_another_folder() {
                    moved.push(id);
                }
            }
        }

        for id in moved {
            self.names_anew(id);
        }

        let clocked = self.seconds_shown();

        has_changed | (std::mem::replace(&mut self.clocked, clocked) != clocked)
    }

    fn catches_up_at(&self) -> Option<Instant> {
        let now = Instant::now();
        let blinks = self
            .focused()
            .filter(|_| !self.own.is_in_front())
            .and_then(|pane| pane.catches_up_at(now));

        [blinks, self.clocked_next_at(now)]
            .into_iter()
            .flatten()
            .min()
    }

    fn view(&self) -> Element<Message> {
        view::of(self)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        self.own.leaf(name)
    }

    fn is_a_list(&self, _: &str) -> bool {
        true
    }

    fn leaf_turned(&mut self, _: &'static str, _: bool, _: &mut Desk<Message>) {
        self.own.leaf_turned();
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        let has_written = matches!(message, Message::News(_, News::Touched));
        let is_said_in_a_grid = matches!(
            &message,
            Message::Grid(_, said) if !matches!(said, GridSaid::Fits(_))
        );

        self.handle(message, desk);

        if has_written {
            self.has_written();
        } else if !is_said_in_a_grid {
            self.is_rearranged();
        }
    }

    fn strokes_past_its_edges(&self) -> bool {
        true
    }

    fn pointer(&self) -> &'static str {
        "grab"
    }

    fn keys_came(&mut self, _: &mut Desk<Message>) {
        self.has_the_keys = true;

        if let Some(room) = &self.room {
            room.is_used();
        }

        self.turned_to_another();
    }

    fn keys_left(&mut self, _: &mut Desk<Message>) {
        self.has_the_keys = false;
        self.turned_to_another();
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        let running: Vec<String> = self
            .tabs
            .open()
            .iter()
            .flat_map(|tab| self.running_in(tab))
            .collect();

        if running.is_empty() || !self.asks_before_closing() {
            self.handle(Message::LeaveForSure, desk);
            return;
        }

        desk.ask(
            Question::new(
                words::close_the_window_asked().to_owned(),
                still_running(&running),
                words::close_window(),
                Message::LeaveForSure,
            )
            .or(words::cancel())
            .destroys(Icon::Terminal),
        );
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let both = |key| Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key);
        let shift = |key| Chord::new(Modifiers::SHIFT, key);
        let letter = Key::Letter;
        let new = Command::new;

        let closes = if self.is_split() {
            words::close_pane()
        } else {
            words::close_tab()
        };

        let mut all = vec![
            new(Icon::Plus, words::new_tab(), Message::NewTab).on(both(letter('t'))),
            new(Icon::Window, words::new_window(), Message::NewWindow).on(both(letter('n'))),
            new(Icon::Close, closes, Message::CloseTheTab).on(both(letter('w'))),
            new(Icon::Fill, words::full_screen(), Message::FillTheScreen)
                .on(Chord::new(Modifiers::NONE, Key::Function(11))),
            new(Icon::Arrow, words::next_tab(), Message::NextTab).on(control(Key::PageDown)),
            new(Icon::Left, words::previous_tab(), Message::PreviousTab).on(control(Key::PageUp)),
            new(Icon::Copy, common::copy(), Message::Copy).on(both(letter('c'))),
            new(Icon::Paste, common::paste(), Message::Paste).on(both(letter('v'))),
            new(Icon::Paste, words::paste_selection(), Message::PastePrimary)
                .on(shift(Key::Insert)),
            new(Icon::List, common::select_all(), Message::SelectAll).on(both(letter('a'))),
            new(
                Icon::Broom,
                words::clear_scrollback(),
                Message::ClearTheScrollback,
            )
            .on(both(letter('k'))),
            new(
                Icon::Up,
                words::scroll_up(),
                Message::Scroll(Scroll::PageUp),
            )
            .on(shift(Key::PageUp)),
            new(
                Icon::Down,
                words::scroll_down(),
                Message::Scroll(Scroll::PageDown),
            )
            .on(shift(Key::PageDown)),
            new(
                Icon::Up,
                words::scroll_to_the_top(),
                Message::Scroll(Scroll::ToTheTop),
            )
            .on(shift(Key::Home)),
            new(
                Icon::Down,
                words::scroll_to_the_bottom(),
                Message::Scroll(Scroll::ToTheBottom),
            )
            .on(shift(Key::End)),
            new(Icon::Plus, words::larger_text(), Message::Zoom(1)).on(control(letter('+'))),
            new(Icon::Minus, words::smaller_text(), Message::Zoom(-1)).on(control(letter('-'))),
            new(Icon::Font, words::text_of_usual_size(), Message::UsualZoom)
                .on(control(letter('0'))),
        ];

        if let Some(name) = self.reached_by_ssh(self.tabs.focused().focused()) {
            all.extend(
                view::there(&name)
                    .into_iter()
                    .map(|(icon, text, there)| Command::new(icon, text, Message::There(there))),
            );
            all.push(new(
                Icon::Upload,
                words::send_files(),
                Message::Carry(Carry::ChooseFiles),
            ));
        }

        if self.own.is_in_front() {
            if self.shows_keys {
                all.push(
                    new(Icon::Back, words::back(), Message::Keys(Keying::Close))
                        .on(Chord::new(Modifiers::NONE, Key::Escape)),
                );
            } else {
                all.extend(self.own.commands());
            }
        }

        let all = all
            .into_iter()
            .chain(self.commands_to_find())
            .chain(self.commands_to_reach())
            .chain(paned::commands(self))
            .collect();

        keybinds::as_chosen(all, &self.own.now().terminal.keys)
    }

    fn tabs(&self) -> Option<&Tabs> {
        Some(&self.tabs)
    }

    fn has_its_tabs_at_the_side(&self) -> bool {
        self.has_tabs_at_the_side()
    }

    fn title_over_the_side(&self) -> String {
        if self.own.is_in_front() {
            common::settings().to_owned()
        } else {
            self.tabs.focused().name().what.clone()
        }
    }

    fn sign_of_tab(&self, tab: TabId) -> Option<TabSign> {
        let icon = self
            .tabs
            .tab(tab)
            .map_or(Icon::Terminal, |tab| self.icon_of(tab));

        Some(TabSign::Icon(icon))
    }

    fn menu_of_tab(&self, tab: TabId) -> Vec<Vec<Entry<Message>>> {
        view::menu_of_tab(self.computer_of(tab))
    }

    fn menu_of_new_tab(&self) -> Vec<Vec<Entry<Message>>> {
        view::menu_of_new_tab(self.computers(), &self.own.now().terminal.keys)
    }

    fn can_give_away(&self, tab: TabId) -> bool {
        self.may_move(tab)
    }

    fn tab_leaves(&mut self, tab: TabId, _: &mut Desk<Message>) -> Option<Parcel> {
        self.gives_away(tab).map(Parcel::of)
    }

    fn tab_arrives(&mut self, parcel: Parcel, place: usize, _: &mut Desk<Message>) {
        match parcel.opened() {
            Some(moved) => self.takes_in(moved, place),
            None => eprintln!("vde-terminal: what arrived is not a tab of a terminal"),
        }
    }

    fn tab_asked(&mut self, asked: TabAsked, desk: &mut Desk<Message>) {
        self.own.tab_asked(asked, desk);

        if !self.own.is_in_front() {
            self.shows_keys = false;
        }

        match asked {
            TabAsked::Open => self.handle(Message::NewTab, desk),
            TabAsked::Close(tab) => self.closes(tab, desk),
            TabAsked::Move(tab, place) => self.tabs.move_to(tab, place),

            TabAsked::Focus(tab) => {
                if self.tabs.focus(tab) {
                    self.turned_to_another();
                }
            }

            TabAsked::OpenTheSettings => self.tells_the_focus(),
            TabAsked::LeaveTheSettings => self.turned_to_another(),
        }

        self.is_rearranged();
    }
}

fn title_of(start: &Start) -> String {
    if let Some(transfer) = &start.transfer {
        return transfer.title();
    }

    start.command.first().map_or_else(
        || words::terminal().to_owned(),
        |program| {
            let program = program.to_string_lossy();

            program.rsplit('/').next().unwrap_or_default().to_owned()
        },
    )
}

fn still_running(running: &[String]) -> String {
    match running {
        [one] => words::still_running(one),
        several => words::several_still_running(several.len()),
    }
}

fn dress_of(settings: &Settings) -> Dress {
    const WHOLE: f32 = 100.0;
    const BOLDER_BY: u32 = 300;

    let text = settings.text_of("vde-terminal");
    let zoom = settings.terminal.zoomed() as f32 / WHOLE;
    let weight = settings.terminal.weighed();

    Dress {
        colours: colours_for(settings),
        wear: Wear::of(settings.theme()),
        lettered: Lettered {
            family: Arc::from(text.fixed_font.unwrap_or_default()),
            points: POINTS_OF_A_CELL * zoom,
            weight: weight as u16,
            bold_weight: (weight + BOLDER_BY).min(config::Terminal::HEAVIEST) as u16,
            bold: None,
            features: Arc::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            joins: settings.terminal.ligatures,
        },
    }
}
