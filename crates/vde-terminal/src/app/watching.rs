use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use vde_status::Heeded;
use vde_toolkit::{
    Desk,
    widgets::{Mark, PaneId, Tab, Working},
};
use vde_vt::{Doing, Need, Notification, Occasion, Progress, Status, Urgency};

use super::{Message, Terminals};
use crate::{
    outside::{Nobody, Notice, Outside},
    shell::{Answered, News},
    words,
};

const LONG: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default)]
struct Watched {
    progress: Progress,
    doing: Option<Doing>,
    share: Option<u8>,
    since: Option<Instant>,
    noticed: Option<Instant>,
    unnamed: u8,
    is_told_of: bool,
}

pub struct Watch {
    panes: HashMap<PaneId, Watched>,
    outside: Box<dyn Outside>,
}

impl Default for Watch {
    fn default() -> Self {
        Self::told_to(Nobody)
    }
}

impl Watch {
    pub fn told_to(outside: impl Outside + 'static) -> Self {
        Self {
            panes: HashMap::new(),
            outside: Box::new(outside),
        }
    }
}

impl Watched {
    fn working(&self) -> Working {
        match self.doing {
            Some(Doing::Working) => self.share.map_or(Working::Going, Working::Somewhat),
            Some(Doing::Blocked) => Working::Waiting,
            Some(Doing::Failed) => Working::Failed,
            Some(Doing::Done | Doing::Nothing) => Working::Not,

            None => match self.progress {
                Progress::None => Working::Not,
                Progress::Percent(percent) => Working::Somewhat(percent),
                Progress::Failed(_) => Working::Failed,
                Progress::Going => Working::Going,
                Progress::Paused(percent) => Working::Paused(percent),
            },
        }
    }
}

impl Terminals {
    pub(super) fn looks_at_what_is_shown(&mut self) {
        let panes = &self.panes;

        self.watch.panes.retain(|pane, _| panes.contains_key(pane));

        if self.has_the_keys && !self.own.is_in_front() {
            let (tab, pane) = (self.tabs.focused().id, self.tabs.focused().focused());

            self.tabs.focus(tab);
            self.takes_the_notice_back(pane);
        }

        self.shows_the_work_outside();
    }

    fn is_used(&self, pane: PaneId) -> bool {
        self.is_looked_at(pane) && self.tabs.focused().focused() == pane
    }

    fn is_looked_at(&self, pane: PaneId) -> bool {
        self.has_the_keys && self.is_in_sight(pane)
    }

    pub(super) fn is_in_sight(&self, pane: PaneId) -> bool {
        !self.own.is_in_front() && self.tabs.focused().is_shown(pane)
    }

    fn title_of(&self, pane: PaneId) -> String {
        self.tabs
            .pane(pane)
            .map_or_else(String::new, |place| place.title.clone())
    }

    pub(super) fn marks(&mut self, pane: PaneId, mark: Mark) {
        if self.is_used(pane) {
            return;
        }

        if let Some(place) = self.tabs.pane_mut(pane)
            && matches!(place.mark, None | Some(Mark::Called))
        {
            place.mark = Some(mark);
        }
    }

    pub(super) fn rings(&mut self, pane: PaneId) {
        if self.own.now().terminal.rings {
            self.marks(pane, Mark::Called);
        }
    }

    pub(super) fn is_notified(&mut self, pane: PaneId, said: Notification) {
        const KEPT_WITHOUT_A_NAME: u8 = 8;

        let is_wanted = match said.occasion {
            Occasion::Always => true,
            Occasion::WhenUnfocused => !self.is_used(pane),
            Occasion::WhenUnseen => !self.is_in_sight(pane),
        };

        if !is_wanted {
            return;
        }

        let watched = self.watch.panes.entry(pane).or_default();

        watched.noticed = Some(Instant::now());

        let key = said.id.as_deref().map_or_else(
            || {
                watched.unnamed = (watched.unnamed + 1) % KEPT_WITHOUT_A_NAME;
                format!("{pane:?} unnamed {}", watched.unnamed)
            },
            |id| key_of(pane, id),
        );
        let id = said.id.as_deref().unwrap_or("0");
        let when_pressed = said
            .is_reported_when_pressed
            .then(|| format!("\x1b]99;i={id};\x1b\\"));
        let when_closed = said
            .is_reported_when_closed
            .then(|| format!("\x1b]99;i={id}:p=close;\x1b\\"));
        let title = if said.title.is_empty() {
            self.title_of(pane)
        } else {
            said.title
        };

        self.tells(
            pane,
            (key, title, said.body),
            said.urgency == Urgency::Critical,
            (when_pressed, when_closed),
        );
        self.marks(pane, Mark::Called);
    }

    pub(super) fn takes_a_notification_back(&self, pane: PaneId, id: &str) {
        self.watch.outside.closes(key_of(pane, id));
    }

    fn tells(
        &self,
        pane: PaneId,
        (key, title, body): (String, String, String),
        is_urgent: bool,
        (when_pressed, when_closed): (Option<String>, Option<String>),
    ) {
        let Some(shell) = self.panes.get(&pane).and_then(|pane| pane.shell()) else {
            return;
        };
        let shell = Arc::downgrade(shell);

        self.watch.outside.shows(Notice {
            key,
            title,
            body,
            is_urgent,
            heeds: Box::new(move |heeded| {
                if let Some(shell) = shell.upgrade() {
                    shell.tell(News::Answered(Answered {
                        heeded,
                        when_pressed,
                        when_closed,
                    }));
                }
            }),
        });
    }

    pub(super) fn is_answered(
        &mut self,
        pane: PaneId,
        answered: Answered,
        desk: &mut Desk<Message>,
    ) {
        let mut reply = String::new();

        if let Heeded::Pressed { token } = answered.heeded {
            self.shows_the_pane(pane);
            reply.push_str(&answered.when_pressed.unwrap_or_default());

            if let Some(token) = token {
                desk.come_forward(token);
            }
        }

        reply.push_str(&answered.when_closed.unwrap_or_default());

        if let Some(shell) = self.panes.get(&pane).and_then(|pane| pane.shell()) {
            shell.write(reply.as_bytes());
        }
    }

    pub(super) fn shows_the_pane(&mut self, pane: PaneId) {
        let Some(tab) = self.tabs.tab_of(pane) else {
            return;
        };

        self.own.step_back();
        self.tabs.focus(tab);
        self.tabs.focused_mut().focus(pane);
        self.turned_to_another();
    }

    pub fn works_since(&self, tab: &Tab) -> Option<Instant> {
        tab.panes()
            .iter()
            .filter_map(|place| self.watch.panes.get(&place.id)?.since)
            .min()
    }

    pub(super) fn seconds_shown(&self) -> Option<u64> {
        let tabs = self
            .has_tabs_at_the_side()
            .then(|| self.tabs.open().iter())
            .into_iter()
            .flatten();

        tabs.filter_map(|tab| self.works_since(tab))
            .map(|since| since.elapsed().as_secs())
            .reduce(|all, one| all.wrapping_mul(31).wrapping_add(one))
    }

    pub(super) fn clocked_next_at(&self, now: Instant) -> Option<Instant> {
        const SECOND: Duration = Duration::from_secs(1);

        if !self.has_tabs_at_the_side() {
            return None;
        }

        self.tabs
            .open()
            .iter()
            .filter_map(|tab| self.works_since(tab))
            .map(|since| {
                let shown = now.saturating_duration_since(since).as_secs();

                since + SECOND * u32::try_from(shown + 1).unwrap_or(u32::MAX)
            })
            .min()
    }

    pub(super) fn is_as_far_as(&mut self, pane: PaneId, progress: Progress) {
        let now = Instant::now();
        let watched = self.watch.panes.entry(pane).or_default();

        watched.since = match progress {
            Progress::None | Progress::Failed(_) => None,
            _ => watched.since.or(Some(now)),
        };

        watched.progress = progress;
        self.shows_the_work(pane);
    }

    pub(super) fn has_a_status(&mut self, pane: PaneId, status: Option<&Status>) {
        const SAID_ALREADY: Duration = Duration::from_secs(3);

        let now = Instant::now();
        let (is_looked_at, is_used) = (self.is_looked_at(pane), self.is_used(pane));
        let watched = self.watch.panes.entry(pane).or_default();
        let before = *watched;
        let doing = status.map(|status| status.doing);

        watched.doing = doing;
        watched.share = status.and_then(|status| status.progress);
        watched.since = match doing {
            Some(Doing::Working | Doing::Blocked) => before.since.or(Some(now)),
            _ => None,
        };
        self.shows_the_work(pane);

        if doing == before.doing {
            return;
        }

        let mark = match doing {
            Some(Doing::Blocked) => Some(Mark::Waits),
            Some(Doing::Done) => Some(Mark::Done),
            Some(Doing::Failed) => Some(Mark::Failed),
            _ => None,
        };

        if let Some(place) = self.tabs.pane_mut(pane) {
            place.mark = mark.filter(|mark| !is_used || *mark == Mark::Waits);
        }

        if before.doing == Some(Doing::Blocked) {
            self.takes_the_notice_back(pane);
        }

        let was_just_noticed = before
            .noticed
            .is_some_and(|noticed| now - noticed < SAID_ALREADY);
        let has_lasted = before.since.is_some_and(|since| now - since >= LONG);

        let is_worth_a_notice = match doing {
            Some(Doing::Blocked) => true,
            Some(Doing::Done | Doing::Failed) => has_lasted,
            _ => false,
        };

        if let Some(status) = status
            && is_worth_a_notice
            && !was_just_noticed
            && !is_looked_at
        {
            self.tells_of_a_status(pane, status);
        }
    }

    fn tells_of_a_status(&mut self, pane: PaneId, status: &Status) {
        let app = status.app.clone().unwrap_or_else(|| self.title_of(pane));
        let title = match (status.doing, status.needs) {
            (Doing::Blocked, Some(Need::Permission)) => words::asks_for_permission(app),
            (Doing::Blocked, Some(Need::Answer)) => words::has_a_question(app),
            (Doing::Blocked, Some(Need::Login)) => words::needs_a_sign_in(app),
            (Doing::Blocked, None) => words::is_waiting_for_you(app),
            (Doing::Failed, _) => words::has_failed(app),
            _ => words::is_done(app),
        };
        let body = status.message.as_ref().or(status.title.as_ref());

        self.tells_what_goes_on(pane, title, body.cloned().unwrap_or_default());
    }

    pub(super) fn has_ended_a_command(
        &mut self,
        pane: PaneId,
        line: Option<String>,
        took: Duration,
        code: Option<i32>,
    ) {
        let is_still_at_it = self
            .watch
            .panes
            .get(&pane)
            .is_some_and(|watched| watched.working() != Working::Not);

        if is_still_at_it && let Some(shell) = self.panes.get(&pane).and_then(|pane| pane.shell()) {
            shell.ends_what_was_under_way();
        }

        if took < LONG {
            return;
        }

        let has_failed = code.is_some_and(|code| code != 0);
        let (title, mark) = if has_failed {
            (words::command_failed(), Mark::Failed)
        } else {
            (words::command_finished(), Mark::Done)
        };

        self.marks(pane, mark);

        if self.is_looked_at(pane) {
            return;
        }

        let line = line.unwrap_or_else(|| self.title_of(pane));

        self.tells_what_goes_on(
            pane,
            title.to_owned(),
            format!("{line}\n{}", words::it_took(lasted(took))),
        );
    }

    fn tells_what_goes_on(&mut self, pane: PaneId, title: String, body: String) {
        self.watch.panes.entry(pane).or_default().is_told_of = true;
        self.tells(
            pane,
            (key_of_what_goes_on(pane), title, body),
            false,
            (None, None),
        );
    }

    fn takes_the_notice_back(&mut self, pane: PaneId) {
        if let Some(watched) = self.watch.panes.get_mut(&pane)
            && std::mem::take(&mut watched.is_told_of)
        {
            self.watch.outside.closes(key_of_what_goes_on(pane));
        }
    }

    fn shows_the_work(&mut self, pane: PaneId) {
        if let Some(watched) = self.watch.panes.get(&pane)
            && let Some(place) = self.tabs.pane_mut(pane)
        {
            place.working = watched.working();
        }

        self.shows_the_work_outside();
    }

    fn shows_the_work_outside(&mut self) {
        let focused = self.tabs.pane(self.tabs.focused().focused());
        let others = self.tabs.open().iter().flat_map(Tab::panes);

        let percent = focused
            .into_iter()
            .chain(others)
            .find_map(|place| match place.working {
                Working::Somewhat(percent) | Working::Paused(percent) => Some(percent),
                _ => None,
            });

        self.watch.outside.is_at(percent);
    }
}

fn key_of(pane: PaneId, id: &str) -> String {
    format!("{pane:?} named {id}")
}

fn key_of_what_goes_on(pane: PaneId) -> String {
    format!("{pane:?} goes on")
}

pub fn lasted(took: Duration) -> String {
    let seconds = took.as_secs();

    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => words::seconds(seconds),
        (0, minutes, seconds) => words::minutes(minutes, seconds),
        (hours, minutes, _) => words::hours(hours, minutes),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use vde_toolkit::{
        App, Desk, Offscreen, Wish,
        config::Settings,
        sheet::Change,
        widgets::{Measure, PaneId, Side, State, TabId},
    };
    use vde_vt::{Event, Notification, Occasion, Progress};

    use super::{Heeded, LONG, Notice, Outside, Watch, lasted};
    use crate::{
        app::{Message, Paning, Terminals},
        asked::Start,
        shell::{Answered, News},
    };

    #[derive(Debug, PartialEq, Eq)]
    enum Told {
        Shown(String, String),
        Closed,
        At(Option<u8>),
    }

    #[derive(Clone, Default)]
    struct Recorded(Rc<RefCell<Vec<Told>>>);

    impl Recorded {
        fn all(&self) -> Vec<Told> {
            self.0.take()
        }
    }

    impl Outside for Recorded {
        fn shows(&self, notice: Notice) {
            self.0
                .borrow_mut()
                .push(Told::Shown(notice.title, notice.body));
        }

        fn closes(&self, _: String) {
            self.0.borrow_mut().push(Told::Closed);
        }

        fn is_at(&mut self, percent: Option<u8>) {
            self.0.borrow_mut().push(Told::At(percent));
        }
    }

    fn two_tabs() -> (Offscreen<Terminals>, Recorded, (TabId, PaneId)) {
        let start = || Start {
            command: ["/bin/sh", "-c", "read word"].map(Into::into).to_vec(),
            ..Start::default()
        };
        let mut window = Offscreen::of(
            Terminals::starting(start()),
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
        );

        let first = window.app().tabs.focused();
        let first = (first.id, first.focused());
        let told = Recorded::default();

        window.app_mut().watch = Watch::told_to(told.clone());
        window.app_mut().keys_came(&mut Desk::default());
        window.app_mut().opens_a_tab(start());
        told.all();
        (window, told, first)
    }

    fn said(window: &mut Offscreen<Terminals>, pane: PaneId, event: Event) {
        window.says(Message::News(pane, News::Said(event)));
    }

    fn state_of(window: &Offscreen<Terminals>, tab: TabId) -> State {
        window.app().tabs.tab(tab).unwrap().state()
    }

    fn ended(took: Duration, code: i32) -> Event {
        Event::CommandEnded {
            line: Some("make".to_owned()),
            took,
            code: Some(code),
        }
    }

    #[test]
    fn a_bell_is_a_mark_on_the_tab_until_it_is_looked_at() {
        let (mut window, told, (tab, pane)) = two_tabs();
        let shown = window.app().tabs.focused();
        let shown = (shown.id, shown.focused());

        said(&mut window, pane, Event::Rang);
        said(&mut window, shown.1, Event::Rang);

        assert_eq!(state_of(&window, tab), State::Called);
        assert_eq!(state_of(&window, shown.0), State::Idle);
        assert_eq!(told.all(), []);

        window.says(Message::NextTab);

        assert_eq!(state_of(&window, tab), State::Idle);
    }

    #[test]
    fn a_bell_that_is_turned_off_marks_nothing() {
        let (mut window, told, (tab, pane)) = two_tabs();

        window.says(Change::by(|settings| settings.terminal.rings = false).into());
        said(&mut window, pane, Event::Rang);

        assert_eq!(state_of(&window, tab), State::Idle);
        assert_eq!(told.all(), []);
    }

    #[test]
    fn the_end_of_a_long_command_is_told_only_while_its_tab_is_not_seen() {
        let (mut window, told, (tab, pane)) = two_tabs();
        let shown = window.app().tabs.focused().focused();

        said(&mut window, shown, ended(LONG, 0));
        said(&mut window, pane, ended(LONG - Duration::from_secs(1), 0));

        assert_eq!(told.all(), []);

        said(&mut window, pane, ended(Duration::from_secs(125), 2));

        assert_eq!(
            told.all(),
            [Told::Shown(
                "Command failed".to_owned(),
                "make\nTook 2 min 5 s".to_owned()
            )]
        );
        assert_eq!(state_of(&window, tab), State::Failed);

        window.says(Message::NextTab);

        assert_eq!(told.all(), [Told::Closed, Told::At(None)]);
    }

    #[test]
    fn a_pane_that_is_not_used_keeps_its_mark_on_the_tab_until_it_is() {
        let (mut window, told, _) = two_tabs();
        let tab = window.app().tabs.focused();
        let (tab, first) = (tab.id, tab.focused());

        window.says(Message::Panes(Paning::Split(Side::Right)));
        told.all();

        assert_ne!(window.app().tabs.focused().focused(), first);

        said(&mut window, first, ended(LONG, 0));

        assert_eq!(state_of(&window, tab), State::Done);
        assert_eq!(told.all(), []);

        window.says(Message::NextTab);
        window.says(Message::PreviousTab);

        assert_eq!(state_of(&window, tab), State::Done);

        window.says(Message::Panes(Paning::TurnTo(Side::Left)));

        assert_eq!(window.app().tabs.focused().focused(), first);
        assert_eq!(state_of(&window, tab), State::Idle);
    }

    #[test]
    fn progress_is_shown_in_the_tab_and_outside_and_goes_with_its_tab() {
        let (mut window, told, (tab, pane)) = two_tabs();

        said(&mut window, pane, Event::Progressed(Progress::Percent(40)));

        assert_eq!(state_of(&window, tab), State::Running(40));
        assert_eq!(told.all(), [Told::At(Some(40))]);

        window.says(Message::CloseForSure(tab));

        assert_eq!(told.all(), [Told::At(None)]);
    }

    #[test]
    fn a_notification_is_shown_when_it_is_wanted_and_a_press_leads_to_its_tab() {
        let (mut window, told, (tab, pane)) = two_tabs();
        let shown = window.app().tabs.focused().focused();
        let notified = |occasion| {
            Event::Notified(Notification {
                body: "Tests passed".to_owned(),
                occasion,
                ..Notification::default()
            })
        };
        let showing = || Told::Shown("sh".to_owned(), "Tests passed".to_owned());

        said(&mut window, shown, notified(Occasion::WhenUnfocused));
        said(&mut window, shown, notified(Occasion::WhenUnseen));

        assert_eq!(told.all(), []);

        said(&mut window, shown, notified(Occasion::Always));
        said(&mut window, pane, notified(Occasion::WhenUnseen));

        assert_eq!(told.all(), [showing(), showing()]);

        window.wishes();
        window.says(Message::News(
            pane,
            News::Answered(Answered {
                heeded: Heeded::Pressed {
                    token: Some("token".to_owned()),
                },
                when_pressed: None,
                when_closed: None,
            }),
        ));

        assert_eq!(window.app().tabs.focused().id, tab);
        assert!(
            window
                .wishes()
                .contains(&Wish::ComeForward("token".to_owned()))
        );
    }

    #[test]
    fn a_time_is_told_as_people_write_it() {
        let told =
            [12, 125, 3 * 3600 + 40 * 60].map(|seconds| lasted(Duration::from_secs(seconds)));

        assert_eq!(told, ["12 s", "2 min 5 s", "3 h 40 min"]);
    }
}
