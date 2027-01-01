use std::{
    collections::{BTreeSet, HashMap, HashSet},
    process, slice,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::{Chord, Key as Pressed, KeyEvent, Modifiers, Picture};
use vde_dates::Dates;
use vde_load::{Error, Moment, Past, Process, State, Thread, Who};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, Alone, App, AskedAgain, Awaited, Command, Desk, Element, Heeded, Input, Resting,
    Stepping, Visited,
    config::{self, Settings},
    own_name,
    theme::Appearance,
    wayland::{OpenWindow, tell_of_the_open_windows},
    widgets::{Icon, Measure, Question, Rect},
};
use vde_words::{common, sized};
use vde_work::{Signal, TrafficTrouble};

use crate::{
    acting::{self, Deed, Ended, Victim},
    administrator,
    journal::Told,
    log::Log,
    naming::{Resource, called},
    roster::{Key, Pane, Seen, Task},
    services::{self, Anothers, Order, Service, Shown, Standing, Whose},
    threads::Watched,
    traffic::{self, Traffic},
    view,
    watch::{self, Nudge},
    words,
};

pub const SEARCH: &str = "search";
pub const SEARCH_THE_LOG: &str = "search-the-log";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Machine,
    Task(Key),
    Services,
    Log(Whose, String),
    Processes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    By,
    Named,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    #[default]
    Minute,
    FiveMinutes,
    Hour,
}

#[derive(Clone, Debug)]
pub enum Message {
    Icons(Option<Picture>, Option<Picture>),
    Seen(Box<Seen>),
    Windows(Vec<OpenWindow>),
    Services(Whose, Arc<[Service]>),
    ShowsTheServices(Shown),
    Goes(Page),
    Steps(Stepping),
    SortsBy(Resource),
    SortsByName,
    Grows(Option<Resource>),
    Lasts(Span),
    ShowsEachCore(bool),
    ShowsTheCard(usize),
    TurnsTheNetworkOfApps(bool),
    NetworkOfAppsTurned(bool, Result<(), TrafficTrouble>),
    LaysOpen(Who),
    ShowsTheThreads(Who),
    Threads(Who, Vec<Thread>),
    Searches(String),
    Shows(String),
    Closes(Key),
    AsksToEnd(Victim),
    Ends(Victim),
    Does(Who, Deed),
    DoesToAll(Key, Deed),
    Ended(Ended),
    Waits(Key),
    Orders(Whose, String, Order),
    OrdersAnothers(u32, String, Order),
    TurnedAnothers(u32, String, Order),
    NotTurned(Whose, String),
    NotTurnedInTime(Whose, String, u64),
    ShowsTheLog(Whose, String),
    Logged(u64, Told),
    SearchesTheLog(String),
    LaysOpenALine(u64),
    CopiesTheLog,
    Copies(String),
    NoServices(Whose, String),
    AskedAgain(AskedAgain),
    Failed(String),
    EndsWhatIsChosen,
    ClosesWhatIsChosen,
    BeginsToSearch,
}

#[derive(Default)]
pub struct Tasks {
    alone: Option<Alone>,
    pub seen: Seen,
    pub page: Page,
    visited: Visited<Page>,
    pub services: Arc<[Service]>,
    pub has_no_services: bool,
    pub system_services: Arc<[Service]>,
    pub has_no_system_services: bool,
    pub shown_services: Shown,
    stopped_of_others: BTreeSet<(u32, String)>,
    pub sort: Sort,
    pub resource: Resource,
    pub grown: Option<Resource>,
    pub span: Span,
    pub order: Vec<Key>,
    pub ranks: HashMap<Who, usize>,
    pub laid_open: Option<Who>,
    pub sought: String,
    pub pointed: Option<(f32, f32)>,
    pub dates: Dates,
    pub past: Past,
    pub pasts: HashMap<Key, Past>,
    pub cores: Vec<Past>,
    pub cards: Vec<Past>,
    pub card: usize,
    pub choices: config::Tasks,
    pub width: f32,
    pub height: f32,
    pub threads: Option<Watched>,
    pub opened_threads: Option<Who>,
    pub log: Option<Log>,
    pub traffic: Traffic,
    logs_opened: u64,
    is_put_away: bool,
    keeps: Option<Resting<config::Tasks>>,
    moved_at: Option<Instant>,
    windows: Vec<OpenWindow>,
    waits_for: HashSet<Key>,
    turning: HashMap<(Whose, String), Awaited>,
    sorted_at: Option<Instant>,
    asked_at: Option<Instant>,
    asked_the_system_at: Option<Instant>,
    is_over_the_list: bool,
    text_share: f32,
    nudges: Option<Sender<Nudge>>,
    dress: Dress,
    icons: (Option<Picture>, Option<Picture>),
}

impl Span {
    pub const ALL: [Self; 3] = [Self::Minute, Self::FiveMinutes, Self::Hour];

    pub const fn long(self) -> Duration {
        match self {
            Self::Minute => Duration::from_secs(60),
            Self::FiveMinutes => Duration::from_secs(300),
            Self::Hour => Duration::from_secs(3600),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Minute => words::one_minute(),
            Self::FiveMinutes => words::five_minutes(),
            Self::Hour => words::one_hour(),
        }
    }
}

impl Tasks {
    pub fn the_only(alone: Option<Alone>) -> Self {
        Self {
            alone,
            ..Self::default()
        }
    }

    pub const fn has_graphics(&self) -> bool {
        !self.seen.machine.graphics.is_empty()
    }

    fn chooses(&mut self, choices: config::Tasks) {
        self.choices = choices;

        if let Some(keeps) = &self.keeps {
            keeps.keep(choices);
        }
    }

    pub fn past_of(&self, key: &Key, resource: Resource) -> Vec<(Duration, Moment)> {
        let known_for = match resource {
            Resource::Network => self.traffic.known_for(self.seen.at).unwrap_or_default(),
            _ => Duration::MAX,
        };

        self.pasts
            .get(key)
            .map(|past| past.of_the_last(self.span.long().min(known_for), self.seen.at))
            .unwrap_or_default()
    }

    fn looks_at_the_network_of_apps(&self) -> bool {
        let is_sorted_by = self.sort == Sort::By && self.resource == Resource::Network;

        is_sorted_by
            || match &self.page {
                Page::Machine => self.grown == Some(Resource::Network),
                Page::Task(_) => true,
                Page::Processes => view::shows_the_network_in_the_table(self),
                Page::Services | Page::Log(..) => false,
            }
    }

    fn follows_the_network(&mut self) {
        let is_looked_at = self.looks_at_the_network_of_apps();
        let is_wanted = self.traffic.is_wanted(is_looked_at, self.is_put_away);

        if std::mem::replace(&mut self.traffic.is_asked, is_wanted) != is_wanted {
            self.nudge(Nudge::CountsTheNetwork(is_wanted));
        }
    }

    pub fn grown_by_the_text(&self, wide: f32) -> f32 {
        const GROWS_BY: f32 = 0.5;

        (wide * (1.0 + (self.text_share - 1.0).max(0.0) * GROWS_BY)).round()
    }

    pub fn in_front(&self) -> impl Iterator<Item = &Task> {
        self.listed().filter(|task| task.is_in_front())
    }

    pub fn in_the_background(&self) -> impl Iterator<Item = &Task> {
        self.listed().filter(|task| !task.is_in_front())
    }

    fn listed(&self) -> impl Iterator<Item = &Task> {
        self.order.iter().filter_map(|key| self.seen.task(key))
    }

    pub fn is_waited_for(&self, key: &Key) -> bool {
        self.waits_for.contains(key)
    }

    pub fn using_most(&self, resource: Resource, most: usize) -> Vec<&Task> {
        let mut using: Vec<&Task> = self
            .seen
            .tasks
            .iter()
            .filter(|task| !resource.told_if_any(resource.of(&task.numbers)).is_empty())
            .collect();

        using.sort_by(|one, other| {
            resource
                .of(&other.numbers)
                .total_cmp(&resource.of(&one.numbers))
        });
        using.truncate(most);
        using
    }

    pub fn is_of_another(&self, process: &Process) -> bool {
        process.person != self.seen.person
    }

    pub fn services_of(&self, whose: Whose) -> &[Service] {
        match whose {
            Whose::Yours => &self.services,
            Whose::TheSystems => &self.system_services,
        }
    }

    pub fn services_of_others(&self) -> Vec<Anothers> {
        services::of_others(
            self.seen.processes(),
            self.seen.person,
            &self.stopped_of_others,
        )
    }

    pub fn stopped(&self) -> usize {
        self.services
            .iter()
            .filter(|service| service.standing == Standing::HasFailed)
            .count()
    }

    fn sees(&mut self, seen: Seen, desk: &mut Desk<Message>) {
        let had_trouble = self.traffic.could_not_be_counted();

        self.traffic.is_seen(
            seen.at,
            seen.knows_the_network_of_apps(),
            seen.traffic_trouble.filter(|_| self.traffic.is_asked),
        );

        if self.traffic.could_not_be_counted() && !had_trouble {
            desk.say(words::network_of_apps_not_measured());
        }

        self.keeps_the_past(&seen);
        self.seen = seen;
        self.sorts_now_and_then();

        let is_gone = matches!(&self.page, Page::Task(key) if self.seen.task(key).is_none());

        if is_gone {
            self.goes(Page::Machine, desk);
        }

        let still_hung: HashSet<Key> = self
            .seen
            .tasks
            .iter()
            .filter(|task| task.is_hung())
            .map(|task| task.key.clone())
            .collect();

        self.waits_for.retain(|key| still_hung.contains(key));
        self.asks_for_the_services(desk);
        self.follows_the_network();
    }

    fn keeps_the_past(&mut self, seen: &Seen) {
        if !seen.is_measured || seen.at == self.seen.at {
            return;
        }

        self.past.gains(seen.at, seen.numbers());
        self.pasts.retain(|key, _| seen.task(key).is_some());

        let machine = &seen.machine;
        let cores = machine.cores.iter().map(|busy| Moment {
            processor: *busy,
            ..Moment::default()
        });
        let cards = machine.graphics.iter().map(|card| Moment {
            graphics: card.busy.unwrap_or_default(),
            ..Moment::default()
        });

        all_gain(&mut self.cores, seen.at, cores);
        all_gain(&mut self.cards, seen.at, cards);
        self.card = self.card.min(self.cards.len().saturating_sub(1));

        for task in &seen.tasks {
            self.pasts
                .entry(task.key.clone())
                .or_default()
                .gains(seen.at, task.numbers);
        }
    }

    fn sorts_now_and_then(&mut self) {
        const EVERY: Duration = Duration::from_secs(5);
        const STILL_FOR: Duration = Duration::from_secs(2);

        let there: HashSet<&Key> = self.seen.tasks.iter().map(|task| &task.key).collect();

        self.order.retain(|key| there.contains(key));

        let new: Vec<Key> = self
            .seen
            .tasks
            .iter()
            .map(|task| &task.key)
            .filter(|key| !self.order.contains(key))
            .cloned()
            .collect();

        self.order.extend(new);

        let is_due = self
            .sorted_at
            .is_none_or(|at| self.seen.at.saturating_duration_since(at) >= EVERY);

        let is_being_pointed_at = self.moved_at.is_some_and(|at| at.elapsed() < STILL_FOR);

        if is_due && !self.is_over_the_list && !is_being_pointed_at {
            self.sorts();
            self.sorted_at = self.seen.is_measured.then_some(self.seen.at);
        }
    }

    fn sorts(&mut self) {
        let resource = self.resource;
        let amount =
            |process: &Process| resource.of(&crate::roster::numbers_of(slice::from_ref(process)));
        let mut tasks: Vec<&Task> = self.seen.tasks.iter().collect();
        let mut processes: Vec<&Process> = self.seen.processes().collect();
        let named = |task: &Task| task.name.to_lowercase();

        match self.sort {
            Sort::Named => {
                tasks.sort_by_cached_key(|task| named(task));
                processes.sort_by_cached_key(|process| called(process).to_lowercase());
            }

            Sort::By => {
                tasks.sort_by_cached_key(|task| named(task));
                tasks.sort_by(|one, other| {
                    resource
                        .of(&other.numbers)
                        .total_cmp(&resource.of(&one.numbers))
                });
                processes.sort_by(|one, other| amount(other).total_cmp(&amount(one)));
            }
        }

        tasks.sort_by_key(|task| !task.is_hung());

        let order = tasks.into_iter().map(|task| task.key.clone()).collect();
        let ranks = processes
            .into_iter()
            .enumerate()
            .map(|(rank, process)| (process.who, rank))
            .collect();

        (self.order, self.ranks) = (order, ranks);
    }

    fn opens_the_log(&mut self, desk: &Desk<Message>) {
        self.log = match &self.page {
            Page::Log(whose, unit) => {
                self.logs_opened += 1;
                Some(Log::of(*whose, unit.clone(), self.logs_opened))
            }

            _ => None,
        };
        self.follows_the_log(desk);
    }

    fn follows_the_log(&mut self, desk: &Desk<Message>) {
        let Some(log) = &mut self.log else {
            return;
        };

        if self.is_put_away {
            log.rests();
        } else {
            log.follows(desk.post());
        }
    }

    fn watches_the_threads(&mut self, desk: &Desk<Message>) {
        let wanted = self
            .opened_threads
            .filter(|who| self.laid_open == Some(*who) && !self.is_put_away);

        if self.threads.as_ref().map(|watched| watched.who) != wanted {
            self.threads = wanted.map(|who| Watched::of(who, desk.post()));
        }
    }

    pub fn turning(&self, whose: Whose, unit: &str) -> Awaited {
        self.turning
            .get(&(whose, unit.to_owned()))
            .cloned()
            .unwrap_or_default()
    }

    fn name_of_a_service(&self, whose: Whose, unit: &str) -> String {
        let services = match whose {
            Whose::Yours => &self.services,
            Whose::TheSystems => &self.system_services,
        };

        services
            .iter()
            .find(|service| service.unit == unit)
            .map_or_else(|| unit.to_owned(), |service| service.name.clone())
    }

    fn begins_to_turn(&mut self, whose: Whose, unit: &str, order: Order) -> Option<u64> {
        let wanted = match order {
            Order::Start => true,
            Order::Stop => false,
            Order::Restart | Order::BeginWithTheSession(_) => return None,
        };

        let awaited = self.turning.entry((whose, unit.to_owned())).or_default();

        Some(awaited.begin(wanted, !wanted))
    }

    fn hears_what_was_turned(&mut self, whose: Whose, services: &[Service]) {
        self.turning.retain(|(of, unit), awaited| {
            if *of != whose {
                return true;
            }

            let is_running = services
                .iter()
                .any(|service| service.unit == *unit && service.standing == Standing::Runs);

            awaited.hear(is_running);
            awaited.is_working() || awaited.failed().is_some()
        });
    }

    fn asks_for_the_services(&mut self, desk: &Desk<Message>) {
        const WHILE_SHOWN: Duration = Duration::from_secs(3);
        const OTHERWISE: Duration = Duration::from_secs(30);

        let every = if self.page == Page::Services {
            WHILE_SHOWN
        } else {
            OTHERWISE
        };

        let is_worth_asking = self.page == Page::Services || !self.has_no_services;

        if is_worth_asking && self.asked_at.is_none_or(|at| at.elapsed() >= every) {
            self.asked_at = Some(Instant::now());
            services::are_asked_for(Whose::Yours, desk.post());
        }

        let are_the_systems_shown =
            self.page == Page::Services && self.shown_services == Shown::Of(Whose::TheSystems);

        if are_the_systems_shown
            && self
                .asked_the_system_at
                .is_none_or(|at| at.elapsed() >= WHILE_SHOWN)
        {
            self.asked_the_system_at = Some(Instant::now());
            services::are_asked_for(Whose::TheSystems, desk.post());
        }
    }

    fn goes(&mut self, page: Page, desk: &mut Desk<Message>) {
        if self.page != page {
            self.visited.leaves(self.page.clone());
            self.turns_to(page, desk);
        }
    }

    fn goes_by_the_mouse(&mut self, stepping: Stepping, desk: &mut Desk<Message>) {
        if stepping == Stepping::Back && self.laid_open.is_some() {
            self.laid_open = None;
            self.watches_the_threads(desk);
            return;
        }

        if stepping == Stepping::Back && self.grown.take().is_some() {
            return;
        }

        let is_there = |page: &Page| match page {
            Page::Task(key) => self.seen.task(key).is_some(),
            _ => true,
        };

        if let Some(page) = self.visited.steps(stepping, self.page.clone(), is_there) {
            self.turns_to(page, desk);
        }
    }

    fn turns_to(&mut self, page: Page, desk: &mut Desk<Message>) {
        self.page = page;
        self.laid_open = None;
        self.grown = None;
        desk.renew_the_commands();
        self.opens_the_log(desk);
        self.watches_the_threads(desk);
        self.follows_the_network();

        if self.page == Page::Services {
            self.asked_at = None;
            self.asked_the_system_at = None;
            self.asks_for_the_services(desk);
        }
    }

    fn stops_on_the_way(&self) -> Vec<Page> {
        [Page::Machine]
            .into_iter()
            .chain(
                self.in_front()
                    .chain(self.in_the_background())
                    .map(|task| Page::Task(task.key.clone())),
            )
            .chain([Page::Services, Page::Processes])
            .collect()
    }

    fn steps(&mut self, by: isize, desk: &mut Desk<Message>) -> Heeded {
        let stops = self.stops_on_the_way();
        let here = match &self.page {
            Page::Log(..) => &Page::Services,
            page => page,
        };

        let at = stops
            .iter()
            .position(|page| page == here)
            .unwrap_or_default();

        let next = at.saturating_add_signed(by).min(stops.len() - 1);

        self.goes(stops[next].clone(), desk);
        Heeded::Anew
    }

    fn hears_a_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let held = event.modifiers.without_locks();

        if held == Modifiers::CONTROL
            && let Pressed::Letter(number @ '1'..='5') = event.key
        {
            let at = number as usize - '1' as usize;

            self.goes(Page::Machine, desk);
            self.grown = Some(Resource::ALL[at]);
            self.follows_the_network();
            return Heeded::Anew;
        }

        if !held.is_empty() {
            return Heeded::Not;
        }

        match event.key {
            Pressed::Up => self.steps(-1, desk),
            Pressed::Down => self.steps(1, desk),
            Pressed::Escape => self.steps_back(desk),
            _ => Heeded::Not,
        }
    }

    fn steps_back(&mut self, desk: &mut Desk<Message>) -> Heeded {
        if let Some(log) = &mut self.log {
            if !log.sought.is_empty() {
                log.sought.clear();
            } else if log.chosen.is_some() {
                log.chosen = None;
            } else {
                self.goes(Page::Services, desk);
            }
        } else if !self.sought.is_empty() {
            self.sought.clear();
        } else if self.laid_open.is_some() {
            self.laid_open = None;
            self.watches_the_threads(desk);
        } else if self.grown.is_some() {
            self.grown = None;
        } else if self.page != Page::Machine {
            self.goes(Page::Machine, desk);
        } else {
            return Heeded::Not;
        }

        Heeded::Anew
    }

    fn victim_among_the_chosen(&self) -> Option<Victim> {
        if let Some(process) = self.laid_open.and_then(|who| self.seen.process(who)) {
            return Some(victim_of_a_process(process, self.seen.person));
        }

        let Page::Task(key) = &self.page else {
            return None;
        };

        self.seen
            .task(key)
            .filter(|task| task.can_be_ended())
            .map(|task| victim_of_a_task(task, self.seen.person))
    }

    fn closes(&self, key: &Key, desk: &Desk<Message>) {
        let Some(task) = self.seen.task(key) else {
            return;
        };

        if task.panes.is_empty() {
            for process in &task.processes {
                self.does(process.who, Deed::AsksToEnd, desk);
            }

            return;
        }

        for window in &self.windows {
            if task
                .panes
                .iter()
                .any(|pane| pane.identifier == window.identifier)
            {
                window.close();
            }
        }
    }

    fn does(&self, who: Who, deed: Deed, desk: &Desk<Message>) {
        let process = self.seen.process(who);
        let name = process.map(called).unwrap_or_default();

        if let Some(process) = process.filter(|process| self.is_of_another(process)) {
            let victim = || victim_of_a_process(process, self.seen.person);

            match deed {
                Deed::Pauses => {
                    administrator::signals(Signal::Pause, victim(), desk.post());
                    return;
                }

                Deed::GoesOn => {
                    administrator::signals(Signal::GoOn, victim(), desk.post());
                    return;
                }

                Deed::Gives(nice) => {
                    administrator::prioritises(nice, victim(), desk.post());
                    return;
                }

                Deed::AsksToEnd => {}
            }
        }

        match acting::does(who, deed) {
            Ok(()) | Err(Error::Gone { .. }) => {}

            Err(error) => {
                desk.post().send(Message::Failed(match error {
                    Error::NotAllowed { .. } => words::not_allowed(name),
                    error => error.to_string(),
                }));
            }
        }
    }

    fn nudge(&self, nudge: Nudge) {
        if let Some(nudges) = &self.nudges {
            let _ = nudges.send(nudge);
        }
    }

    fn hears_of_the_windows(&mut self, windows: Vec<OpenWindow>, desk: &Desk<Message>) {
        let own = process::id();
        let is_hidden = windows
            .iter()
            .any(|window| window.process == Some(own) && window.is_minimized);

        self.nudge(Nudge::Windows {
            panes: windows.iter().map(Pane::from).collect(),
            is_hidden,
        });
        self.windows = windows;
        self.is_put_away = is_hidden;
        self.follows_the_log(desk);
        self.watches_the_threads(desk);
        self.follows_the_network();
    }
}

impl App for Tasks {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        words::tasks().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::tasks(),
            sentence: words::tasks_about(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 960,
            height: 640,
        }
    }

    fn least_size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 480,
            height: 480,
        }
    }

    fn page(&self) -> String {
        format!("{:?}:{:?}", self.page, self.grown)
    }

    fn stays_at_the_end(&self, region: &str) -> bool {
        region.starts_with("log:")
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(alone) = self.alone.take() {
            let again = desk.post();

            alone.hears(move |asked| again.send(Message::AskedAgain(asked)));
        }

        self.traffic.is_allowed = vde_work::may_count_traffic();

        let post = desk.post();
        let (nudges, heard) = channel();

        self.nudges = Some(nudges);
        self.nudge(Nudge::Dressed(self.dress.clone()));
        watch::begins(desk.post(), heard);
        services::are_asked_for(Whose::Yours, desk.post());
        self.asked_at = Some(Instant::now());

        let windows = desk.post();

        self.keeps = (!cfg!(test)).then(|| {
            Resting::after(Duration::from_millis(100), |choices: Vec<config::Tasks>| {
                let Some(latest) = choices.last().copied() else {
                    return;
                };

                if let Err(error) = Settings::change(|settings| settings.tasks = latest) {
                    eprintln!("vde-tasks: the settings are not written: {error}");
                }
            })
        });

        let is_told =
            tell_of_the_open_windows(move |open| windows.send(Message::Windows(open.windows)));

        if let Err(error) = is_told {
            eprintln!("vde-tasks: the windows are not told: {error}");
        }

        thread::spawn(move || {
            const SMALL: u32 = 20;
            const LARGE: u32 = 96;

            let drawn = |side| vde_programs::icon_of(own_icons::TASKS, &Dress::default(), side);

            post.send(Message::Icons(drawn(SMALL), drawn(LARGE)))
        });
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.choices = settings.tasks;
        self.dates = Dates::of_the_person(settings.time.hours);
        self.dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: settings.folders(),
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };
        self.nudge(Nudge::Dressed(self.dress.clone()));
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed = (self.width, self.height) != (width, height);

        (self.width, self.height) = (width, height);
        has_changed
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Key(event) => self.hears_a_key(event, desk),

            Input::Pointed(at) => {
                let edge = measure.of(view::sidebar_wide(self));

                self.is_over_the_list = at.is_some_and(|(x, _)| x < edge);
                self.moved_at = at.map(|_| Instant::now());
                self.pointed = at.filter(|_| !self.is_over_the_list);

                if self.grown.is_some() {
                    Heeded::Anew
                } else {
                    Heeded::Not
                }
            }

            _ => Heeded::Not,
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        Some(Message::Steps(stepping))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let victim = self.victim_among_the_chosen();
        let can_be_closed = matches!(&self.page, Page::Task(Key::Program(_)));
        let closes = can_be_closed.then(|| {
            Command::new(Icon::Close, common::close(), Message::ClosesWhatIsChosen)
                .on(Chord::new(Modifiers::NONE, Pressed::Delete))
        });
        let ends = victim.map(|victim| {
            let sign = if victim.is_of_others {
                Icon::Lock
            } else {
                Icon::Prohibited
            };

            Command::new(sign, words::end(), Message::EndsWhatIsChosen)
                .on(Chord::new(Modifiers::SHIFT, Pressed::Delete))
        });

        let sought = if self.log.is_some() {
            words::search_the_log()
        } else {
            words::search_processes()
        };

        [Command::new(Icon::Search, sought, Message::BeginsToSearch)
            .on(Chord::new(Modifiers::CONTROL, Pressed::Letter('f')))]
        .into_iter()
        .chain(closes)
        .chain(ends)
        .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Icons(small, large) => self.icons = (small, large),
            Message::Seen(seen) => self.sees(*seen, desk),
            Message::Windows(windows) => self.hears_of_the_windows(windows, desk),

            Message::Services(Whose::Yours, services) => {
                self.hears_what_was_turned(Whose::Yours, &services);
                self.services = services;
                self.has_no_services = false;
            }

            Message::Services(Whose::TheSystems, services) => {
                self.hears_what_was_turned(Whose::TheSystems, &services);
                self.system_services = services;
                self.has_no_system_services = false;
            }

            Message::ShowsTheServices(shown) => {
                self.shown_services = shown;
                self.asked_the_system_at = None;
                self.asks_for_the_services(desk);
            }

            Message::AskedAgain(AskedAgain { token, .. }) => {
                desk.come_forward(token.unwrap_or_default());
            }

            Message::NoServices(whose, why) => {
                let has_none = match whose {
                    Whose::Yours => &mut self.has_no_services,
                    Whose::TheSystems => &mut self.has_no_system_services,
                };

                if !std::mem::replace(has_none, true) {
                    eprintln!("vde-tasks: the services could not be listed: {why}");
                }
            }

            Message::Goes(page) => self.goes(page, desk),
            Message::Steps(stepping) => self.goes_by_the_mouse(stepping, desk),

            Message::SortsBy(resource) => {
                (self.sort, self.resource) = (Sort::By, resource);
                self.sorts();
                self.follows_the_network();
            }

            Message::SortsByName => {
                self.sort = Sort::Named;
                self.sorts();
            }

            Message::Grows(resource) => {
                self.grown = resource;
                self.follows_the_network();
            }

            Message::Lasts(span) => self.span = span,

            Message::ShowsEachCore(shows_each_core) => {
                self.chooses(config::Tasks { shows_each_core });
            }

            Message::ShowsTheCard(card) => self.card = card,

            Message::TurnsTheNetworkOfApps(is_on) => {
                self.traffic.turning.begin(is_on, self.traffic.is_allowed);
                traffic::is_turned(is_on, desk.post());
            }

            Message::NetworkOfAppsTurned(is_on, Ok(())) => {
                self.traffic.is_turned(is_on);

                if !is_on && self.resource == Resource::Network {
                    self.resource = Resource::default();
                    self.sorts();
                }

                self.follows_the_network();
            }

            Message::NetworkOfAppsTurned(_, Err(trouble)) => {
                self.traffic.turning.end();

                if let Some(told) = traffic::told_of(trouble) {
                    desk.say(told());
                }
            }

            Message::LaysOpen(who) => {
                self.laid_open = Some(who).filter(|who| self.laid_open != Some(*who));
                self.opened_threads = None;
                self.watches_the_threads(desk);
                desk.renew_the_commands();
            }

            Message::ShowsTheThreads(who) => {
                self.opened_threads = Some(who).filter(|who| self.opened_threads != Some(*who));
                self.watches_the_threads(desk);
            }

            Message::Threads(who, threads) => {
                if let Some(watched) = self.threads.as_mut().filter(|watched| watched.who == who) {
                    watched.hears(threads);
                }
            }

            Message::Searches(sought) => self.sought = sought,

            Message::BeginsToSearch => {
                if self.log.is_some() {
                    desk.give_the_keys_to_a_field(SEARCH_THE_LOG);
                } else {
                    self.goes(Page::Processes, desk);
                    desk.give_the_keys_to_a_field(SEARCH);
                }
            }

            Message::Shows(identifier) => {
                if let Some(window) = self
                    .windows
                    .iter()
                    .find(|window| window.identifier == identifier)
                {
                    window.activate();
                }
            }

            Message::Closes(key) => self.closes(&key, desk),

            Message::DoesToAll(key, deed) => {
                for process in self
                    .seen
                    .task(&key)
                    .into_iter()
                    .flat_map(|task| &task.processes)
                {
                    self.does(process.who, deed, desk);
                }
            }

            Message::ClosesWhatIsChosen => {
                if let Page::Task(key) = &self.page {
                    self.closes(key, desk);
                }
            }

            Message::EndsWhatIsChosen => {
                if let Some(victim) = self.victim_among_the_chosen() {
                    asks_to_end(victim, desk);
                }
            }

            Message::AsksToEnd(victim) => asks_to_end(victim, desk),

            Message::Ends(victim) if victim.is_of_others => {
                administrator::ends(victim, desk.post());
            }

            Message::Ends(victim) => acting::ends(victim, desk.post()),
            Message::Does(who, deed) => self.does(who, deed, desk),

            Message::Ended(ended) => desk.say(match ended {
                Ended::Wholly { name, memory } => words::has_ended(name, sized(memory)),
                Ended::NotAllowed { name } => words::not_allowed(name),
                Ended::NotYet { name } => words::not_yet_ended(name),
            }),

            Message::Waits(key) => {
                self.waits_for.insert(key);
            }

            Message::Orders(Whose::Yours, unit, order) => {
                let attempt = self.begins_to_turn(Whose::Yours, &unit, order);

                services::is_ordered(unit, order, attempt, desk.post());
            }

            Message::NotTurned(whose, unit) => {
                self.turning.remove(&(whose, unit));
            }

            Message::NotTurnedInTime(whose, unit, attempt) => {
                let name = self.name_of_a_service(whose, &unit);
                let why = words::not_turned(&name);

                if let Some(awaited) = self.turning.get_mut(&(whose, unit))
                    && awaited.fail(attempt, why.clone())
                {
                    desk.say(why);
                }
            }

            Message::Orders(Whose::TheSystems, unit, order) => {
                let name = self.name_of_a_service(Whose::TheSystems, &unit);
                let attempt = self.begins_to_turn(Whose::TheSystems, &unit, order);

                administrator::turns(unit, name, order, attempt, desk.post());
            }

            Message::OrdersAnothers(person, unit, order) => {
                administrator::turns_anothers(person, unit, order, desk.post());
            }

            Message::TurnedAnothers(person, unit, Order::Stop) => {
                self.stopped_of_others.insert((person, unit));
            }

            Message::TurnedAnothers(..) => {}

            Message::ShowsTheLog(whose, unit) => self.goes(Page::Log(whose, unit), desk),

            Message::Logged(opening, told) => {
                if let Some(log) = self.log.as_mut().filter(|log| log.opening == opening) {
                    log.hears(told);
                }
            }

            Message::SearchesTheLog(sought) => {
                if let Some(log) = &mut self.log {
                    log.sought = sought;
                }
            }

            Message::LaysOpenALine(number) => {
                if let Some(log) = &mut self.log {
                    log.chosen = Some(number).filter(|number| log.chosen != Some(*number));
                }
            }

            Message::CopiesTheLog => {
                if let Some(log) = &self.log {
                    let shown: Vec<String> = log
                        .shown()
                        .into_iter()
                        .map(|(_, line)| line.text.clone())
                        .collect();

                    desk.copy(shown.join("\n"));
                    desk.say(words::is_copied());
                }
            }

            Message::Copies(text) => {
                desk.copy(text);
                desk.say(words::is_copied());
            }

            Message::Failed(why) => desk.say(why),
        }
    }
}

pub fn victim_of_a_task(task: &Task, person: u32) -> Victim {
    Victim {
        name: task.name.clone(),
        processes: task.processes.iter().map(|process| process.who).collect(),
        memory: task.numbers.memory as u64,
        is_of_others: task
            .processes
            .iter()
            .any(|process| process.person != person),
    }
}

pub fn victim_of_a_process(process: &Process, person: u32) -> Victim {
    Victim {
        name: called(process),
        processes: vec![process.who],
        memory: process.memory,
        is_of_others: process.person != person,
    }
}

pub fn is_paused(process: &Process) -> bool {
    process.state == State::IsPaused
}

fn all_gain(pasts: &mut Vec<Past>, at: Instant, moments: impl ExactSizeIterator<Item = Moment>) {
    pasts.resize_with(moments.len(), Past::default);

    for (past, moment) in pasts.iter_mut().zip(moments) {
        past.gains(at, moment);
    }
}

fn asks_to_end(victim: Victim, desk: &mut Desk<Message>) {
    let body = if victim.is_of_others {
        words::end_system_body()
    } else {
        words::end_body()
    };

    desk.ask(
        Question::new(
            words::end_title(victim.name.clone()),
            body.to_owned(),
            words::end(),
            Message::Ends(victim),
        )
        .destroys(Icon::Warning),
    );
}
