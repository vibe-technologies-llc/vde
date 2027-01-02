use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    process,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::{Chord, Key as Pressed, KeyEvent, Modifiers, Picture};
use vde_dates::Dates;
use vde_load::{Error, Moment, Past, Process, State, Thread, Wants, Who};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, Alone, App, AskedAgain, Awaited, Command, Desk, Dialog, Element, Heeded, Input, Pick,
    Resting, Stepping, TypedAhead, Visited,
    config::{self, Settings},
    own_name,
    soft_graph::{Curve, Kept},
    theme::Appearance,
    wayland::{OpenWindow, tell_of_the_open_windows},
    widgets::{Icon, Measure, Question, Rect},
};
use vde_words::{common, sized};
use vde_work::{Signal, TrafficTrouble};

use crate::{
    acting::{self, Deed, Ended, Victim},
    administrator,
    graph::{Graph, Stretch, curve_of, rounded_up},
    journal::Told,
    log::Log,
    menus,
    naming::{Resource, called},
    opening,
    people::{self, People},
    roster::{Key, Pane, Seen, Task, numbers_of},
    rows::{Listing, Order as Laid, Rows, Sort, Subject, whose},
    services::{self, Anothers, Order, Service, Shown, Standing, Whose},
    startup::{Asked, Starter, Startup},
    threads::Watched,
    traffic::{self, Traffic},
    view,
    watch::{self, Nudge},
    words,
};

pub const SEARCH: &str = "search";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Processes,
    Details,
    Machine(Resource),
    Startup,
    Users,
    Services,
    Log(Whose, String),
    Task(Key),
    One(Who),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    By(Whose, String),
    To(u32, String),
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
    StartupApps(Arc<[Starter]>),
    SignedIn(People),
    ShowsTheServices(Shown),
    ChoosesAService(Served),
    Goes(Page),
    GoesBack,
    Steps(Stepping),
    SortsBy(Sort),
    Picks(Pick),
    Unfolds(Subject),
    UnfoldsAll(bool),
    Lasts(Span),
    ShowsEachCore(bool),
    ShowsTheCard(usize),
    ShowsTheDrive(usize),
    ShowsTheLink(usize),
    TurnsTheNetworkOfApps(bool),
    NetworkOfAppsTurned(bool, Result<(), TrafficTrouble>),
    ShowsTheThreads(bool),
    Threads(Who, Vec<Thread>),
    Searches(String),
    Shows(String),
    Closes(Subject),
    AsksToEnd(Subject),
    Ends(Victim),
    Does(Subject, Deed),
    OffersThePriorities(Subject),
    ShowsTheFile(Subject),
    ShowsTheFolder(PathBuf),
    CopiesTheCommand(Subject),
    ShowsInDetails(Subject),
    ShowsTheProperties(Subject),
    Ended(Ended),
    Waits(Key),
    AsksWhatToRun,
    TypesWhatToRun(String),
    Runs,
    GivesUpRunning,
    AsksToLogOut(u32),
    LogsOut(u32),
    StartsAtLogin(String, bool),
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
    BeginsToSearch,
}

struct Unfolding {
    at: Instant,
    of: HashSet<Subject>,
}

#[derive(Default)]
pub struct Tasks {
    alone: Option<Alone>,
    pub seen: Rc<Seen>,
    pub page: Page,
    visited: Visited<Page>,
    pub rows: Rc<Rows>,
    pub chosen: Option<Subject>,
    turned: HashSet<Subject>,
    unfolding: Option<Unfolding>,
    typed_ahead: TypedAhead,
    pub services: Arc<[Service]>,
    pub has_no_services: bool,
    pub system_services: Arc<[Service]>,
    pub has_no_system_services: bool,
    pub shown_services: Shown,
    pub service: Option<Served>,
    stopped_of_others: BTreeSet<(u32, String)>,
    pub startup: Startup,
    pub people: People,
    pub runs: Option<String>,
    pub sort: Sort,
    pub is_reversed: bool,
    pub span: Span,
    order: Vec<Key>,
    ranks: HashMap<Who, usize>,
    pub sought: String,
    pub is_searching: bool,
    pub pointed: Option<(f32, f32)>,
    pub dates: Dates,
    pub past: Past,
    pub pasts: HashMap<Key, Past>,
    pub of_one: Past,
    pub cores: Vec<Past>,
    pub cards: Vec<Past>,
    pub drives: HashMap<Arc<str>, Past>,
    pub links: HashMap<Arc<str>, Past>,
    graphs: RefCell<HashMap<Graph, Kept>>,
    began_at: Option<Instant>,
    pub card: usize,
    pub drive: usize,
    pub link: usize,
    pub choices: config::Tasks,
    pub width: f32,
    pub height: f32,
    pub shows_the_threads: bool,
    pub threads: Option<Watched>,
    pub log: Option<Log>,
    pub traffic: Traffic,
    wanted: Option<Wants>,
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
    asked_who_is_there_at: Option<Instant>,
    text_share: f32,
    nudges: Option<Sender<Nudge>>,
    dress: Dress,
    icons: (Option<Picture>, Option<Picture>),
}

impl Page {
    pub const fn resource(&self) -> Option<Resource> {
        match self {
            Self::Machine(resource) => Some(*resource),
            _ => None,
        }
    }

    pub const fn listing(&self) -> Option<Listing> {
        match self {
            Self::Processes => Some(Listing::ByApp),
            Self::Users => Some(Listing::ByPerson),
            Self::Details => Some(Listing::EachProcess),
            Self::Task(_) => Some(Listing::OfATask),
            _ => None,
        }
    }

    const fn is_searched(&self) -> bool {
        matches!(
            self,
            Self::Processes | Self::Details | Self::Users | Self::Startup | Self::Services
        )
    }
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

    pub fn has_graphics(&self) -> bool {
        !self.seen.machine.graphics.is_empty()
    }

    fn chooses(&mut self, choices: config::Tasks) {
        self.choices = choices;

        if let Some(keeps) = &self.keeps {
            keeps.keep(choices);
        }
    }

    pub fn now(&self) -> f64 {
        self.began_at
            .map(|began| self.seen.at.saturating_duration_since(began))
            .unwrap_or_default()
            .as_secs_f64()
    }

    pub fn kept(&self, graph: Graph) -> Kept {
        self.graphs.borrow_mut().entry(graph).or_default().clone()
    }

    pub fn curve_of(
        &self,
        past: &Past,
        stretch: Stretch,
        amount: impl Fn(&Moment) -> f32,
    ) -> Curve {
        curve_of(
            &past.of_the_last(stretch.reaches(), self.seen.at),
            stretch,
            amount,
        )
    }

    pub fn most_of(&self, past: &Past, resource: Resource) -> f32 {
        const LOOKS_BACK: Duration = Duration::from_secs(300);

        match resource {
            Resource::Disk | Resource::Network => {
                let highest = past
                    .of_the_last(LOOKS_BACK.max(self.span.long()), self.seen.at)
                    .iter()
                    .map(|(_, moment)| resource.of(moment))
                    .fold(0.0, f32::max);

                self.most_told(highest, resource)
            }

            _ => self.most_told(0.0, resource),
        }
    }

    pub fn most_told(&self, highest: f32, resource: Resource) -> f32 {
        const LEAST: f32 = 1_000_000.0;
        const ROOM_ABOVE: f32 = 1.15;

        match resource {
            Resource::Processor | Resource::Graphics => 1.0,
            Resource::Memory => (self.seen.machine.memory.total as f32).max(1.0),

            Resource::Disk | Resource::Network => rounded_up((highest * ROOM_ABOVE).max(LEAST)),
        }
    }

    pub fn past_of(
        &self,
        key: &Key,
        resource: Resource,
        long: Duration,
    ) -> Vec<(Duration, Moment)> {
        let known_for = match resource {
            Resource::Network => self.traffic.known_for(self.seen.at).unwrap_or_default(),
            _ => Duration::MAX,
        };

        self.pasts
            .get(key)
            .map(|past| past.of_the_last(long.min(known_for), self.seen.at))
            .unwrap_or_default()
    }

    fn is_sorted_by(&self, resource: Resource) -> bool {
        self.sort == Sort::By(resource)
    }

    pub fn wants(&self) -> Wants {
        let columns = match self.page {
            Page::Processes | Page::Users => view::columns(self),
            _ => Vec::new(),
        };
        let shows = |resource| {
            self.page.resource() == Some(resource)
                || columns.contains(&resource)
                || self.is_sorted_by(resource)
        };
        let of_all = Wants {
            processes: true,
            memory: shows(Resource::Memory),
            disk: shows(Resource::Disk),
            graphics: shows(Resource::Graphics),
            chip: self.page.resource() == Some(Resource::Processor),
            room: self.page.resource() == Some(Resource::Disk),
        };

        match self.page {
            Page::Startup | Page::Log(..) => Wants::default(),
            Page::Processes | Page::Users | Page::Machine(_) => of_all,
            Page::Details | Page::Services => Wants {
                memory: true,
                ..of_all
            },

            Page::Task(_) | Page::One(_) => Wants {
                memory: true,
                disk: true,
                graphics: true,
                ..of_all
            },
        }
    }

    fn tells_what_it_wants(&mut self) {
        let wants = self.wants();

        if self.wanted.replace(wants) != Some(wants) {
            self.nudge(Nudge::Wants(wants));
        }

        self.follows_the_network();
    }

    fn looks_at_the_network_of_apps(&self) -> bool {
        match &self.page {
            Page::Machine(resource) => *resource == Resource::Network,
            Page::Task(_) | Page::One(_) => true,
            Page::Processes | Page::Users => view::columns(self).contains(&Resource::Network),
            Page::Details => self.is_sorted_by(Resource::Network),
            Page::Startup | Page::Services | Page::Log(..) => false,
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

    fn lays_the_rows_out(&mut self) {
        let Some(listing) = self.page.listing() else {
            self.rows = Rc::default();
            return;
        };
        let shown = match &self.page {
            Page::Task(key) => Some(key),
            _ => None,
        };

        self.rows = Rc::new(Rows::of(
            &self.seen,
            listing,
            shown,
            Laid {
                tasks: &self.order,
                ranks: &self.ranks,
                turned: &self.turned,
                sought: &self.sought,
            },
        ));
    }

    pub fn place_of_the_chosen(&self) -> Option<usize> {
        self.rows.place_of(self.chosen.as_ref()?)
    }

    pub fn acted_on(&self) -> Option<Subject> {
        let chosen = || {
            self.chosen
                .clone()
                .filter(|_| self.place_of_the_chosen().is_some())
        };

        match &self.page {
            Page::Task(key) => chosen().or_else(|| Some(Subject::Task(key.clone()))),
            Page::One(who) => Some(Subject::Process(*who)),
            _ => chosen(),
        }
    }

    pub fn task_of(&self, subject: &Subject) -> Option<&Task> {
        match subject {
            Subject::Task(key) | Subject::Pane(key, _) | Subject::Part(_, key) => {
                self.seen.task(key)
            }

            Subject::Process(who) => self
                .seen
                .tasks
                .iter()
                .find(|task| task.processes.iter().any(|process| process.who == *who)),

            Subject::Band(_) | Subject::Person(_) => None,
        }
    }

    pub fn processes_of(&self, subject: &Subject) -> Vec<&Process> {
        let all = self
            .task_of(subject)
            .into_iter()
            .flat_map(|task| &task.processes);

        match subject {
            Subject::Process(who) => all.filter(|process| process.who == *who).collect(),

            Subject::Part(person, _) => all.filter(|process| whose(process) == *person).collect(),

            _ => all.collect(),
        }
    }

    pub fn main_process_of(&self, subject: &Subject) -> Option<&Process> {
        let processes = self.processes_of(subject);
        let all: HashSet<u32> = processes.iter().map(|process| process.who.pid).collect();

        processes
            .iter()
            .find(|process| !all.contains(&process.parent))
            .or(processes.first())
            .copied()
    }

    pub fn victim_of(&self, subject: &Subject) -> Option<Victim> {
        let processes = self.processes_of(subject);
        let task = self.task_of(subject)?;

        let (name, can_be_ended) = match subject {
            Subject::Process(who) => (called(processes.first()?), who.pid > 1),

            _ => (
                task.name.clone(),
                task.can_be_ended() && !processes.is_empty(),
            ),
        };

        can_be_ended.then(|| Victim {
            name,
            memory: numbers_of(processes.iter().copied()).memory as u64,
            is_of_others: processes.iter().any(|process| self.is_of_another(process)),
            processes: processes.iter().map(|process| process.who).collect(),
        })
    }

    fn picks(&mut self, pick: Pick, desk: &mut Desk<Message>) {
        let stands_at = self.place_of_the_chosen();

        let at = match pick {
            Pick::Only(at)
            | Pick::Also(at)
            | Pick::UpTo(at)
            | Pick::AlsoUpTo(at)
            | Pick::Stand(at) => at,

            Pick::Open(at) | Pick::OpenElsewhere(at) => {
                if let Some(subject) = self.rows.subject(at) {
                    self.opens(subject, desk);
                }

                return;
            }

            Pick::Nothing => {
                self.chosen = None;
                return;
            }

            Pick::Letter(letter) => {
                let (rows, now) = (&self.rows, Instant::now());

                let place =
                    self.typed_ahead
                        .place_of((letter, now), stands_at, rows.all.len(), |at| rows.name(at));

                match place {
                    Some(place) => place,
                    None => return,
                }
            }

            Pick::Out => {
                self.steps_back(desk);
                return;
            }

            Pick::Within { .. } | Pick::All | Pick::Name(_) => return,
        };

        self.chosen = self.rows.subject(at);
        self.watches_the_threads(desk);
        desk.renew_the_commands();
    }

    fn opens(&mut self, subject: Subject, desk: &mut Desk<Message>) {
        match subject {
            Subject::Band(_) | Subject::Person(_) => self.unfolds(subject),
            Subject::Pane(_, identifier) => self.shows(&identifier),
            Subject::Task(key) | Subject::Part(_, key) => self.goes(Page::Task(key), desk),
            Subject::Process(who) => self.goes(Page::One(who), desk),
        }
    }

    fn unfolds(&mut self, subject: Subject) {
        let place = self.rows.place_of(&subject);
        let parent_of_the_chosen = self
            .place_of_the_chosen()
            .and_then(|at| self.rows.all[at].parent);

        if place.is_some() && place == parent_of_the_chosen {
            self.chosen = Some(subject.clone());
        }

        if !self.turned.remove(&subject) {
            self.turned.insert(subject.clone());
        }

        self.unfolding = Some(Unfolding {
            at: self.seen.at,
            of: HashSet::from([subject]),
        });
    }

    fn unfolds_all(&mut self, are_unfolded: bool) {
        self.turned.clear();

        if are_unfolded {
            let tasks = self
                .seen
                .tasks
                .iter()
                .map(|task| Subject::Task(task.key.clone()));
            let people = self
                .seen
                .processes()
                .map(|process| Subject::Person(whose(process)));

            self.turned = tasks.chain(people).collect();
            self.unfolding = Some(Unfolding {
                at: self.seen.at,
                of: self.turned.clone(),
            });
        }
    }

    fn shows(&self, identifier: &str) {
        if let Some(window) = self
            .windows
            .iter()
            .find(|window| window.identifier == identifier)
        {
            window.activate();
        }
    }

    pub fn rows_just_unfolded(&self) -> HashSet<usize> {
        let Some(unfolding) = &self.unfolding else {
            return HashSet::new();
        };
        let mut all = HashSet::new();

        for (at, row) in self.rows.all.iter().enumerate() {
            let is_one = row.parent.is_some_and(|parent| {
                all.contains(&parent)
                    || self
                        .rows
                        .subject(parent)
                        .is_some_and(|parent| unfolding.of.contains(&parent))
            });

            if is_one {
                all.insert(at);
            }
        }

        all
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

    fn sees(&mut self, mut seen: Seen, desk: &mut Desk<Message>) {
        self.began_at.get_or_insert(seen.at);
        self.rows = Rc::default();

        if !seen.wants.processes {
            let known = Rc::make_mut(&mut self.seen);

            seen.tasks = std::mem::take(&mut known.tasks);
        }

        let had_trouble = self.traffic.could_not_be_counted();

        self.traffic.is_seen(
            seen.at,
            seen.knows_the_network_of_apps() || (!seen.wants.processes && self.traffic.is_asked),
            seen.traffic_trouble.filter(|_| self.traffic.is_asked),
        );

        if self.traffic.could_not_be_counted() && !had_trouble {
            desk.say(words::network_of_apps_not_measured());
        }

        self.keeps_the_past(&seen);
        self.unfolding
            .take_if(|unfolding| unfolding.at != self.seen.at);
        self.seen = Rc::new(seen);
        self.sorts_now_and_then();

        if !self.is_there(&self.page) {
            self.goes(Page::Processes, desk);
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
        self.asks_who_is_there(desk);
    }

    fn is_there(&self, page: &Page) -> bool {
        match page {
            Page::Task(key) => self.seen.task(key).is_some(),
            Page::One(who) => self.seen.process(*who).is_some(),
            Page::Machine(Resource::Graphics) => self.has_graphics(),
            _ => true,
        }
    }

    fn asks_who_is_there(&mut self, desk: &Desk<Message>) {
        const EVERY: Duration = Duration::from_secs(10);

        let is_due = self
            .asked_who_is_there_at
            .is_none_or(|at| at.elapsed() >= EVERY);

        if self.page == Page::Users && is_due {
            self.asked_who_is_there_at = Some(Instant::now());
            people::are_asked_for(desk.post());
        }
    }

    fn keeps_the_past(&mut self, seen: &Seen) {
        if !seen.is_measured || seen.at == self.seen.at {
            return;
        }

        self.past.gains(seen.at, seen.numbers());

        let there: HashSet<&Key> = seen.tasks.iter().map(|task| &task.key).collect();

        self.pasts.retain(|key, _| there.contains(key));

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
        self.drive = self.drive.min(machine.drives.len().saturating_sub(1));
        self.link = self.link.min(machine.links.len().saturating_sub(1));

        each_gains(
            &mut self.drives,
            seen.at,
            machine.drives.iter().map(|drive| {
                let moment = Moment {
                    disk: drive.flow.whole() as f32,
                    written: drive.flow.outward as f32,
                    ..Moment::default()
                };

                (&drive.id, moment)
            }),
        );
        each_gains(
            &mut self.links,
            seen.at,
            machine.links.iter().map(|link| {
                let moment = Moment {
                    network: link.flow.whole() as f32,
                    sent: link.flow.outward as f32,
                    ..Moment::default()
                };

                (&link.id, moment)
            }),
        );

        if !seen.wants.processes {
            return;
        }

        if let Page::One(who) = self.page
            && let Some(process) = seen.process(who)
        {
            let numbers = seen.wants.known_of(numbers_of([process]));

            self.of_one.gains(seen.at, numbers);
        }

        for task in &seen.tasks {
            self.pasts
                .entry(task.key.clone())
                .or_default()
                .gains(seen.at, seen.wants.known_of(task.numbers));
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

        if is_due && !is_being_pointed_at {
            self.sorts();
            self.sorted_at = self.seen.is_measured.then_some(self.seen.at);
        }
    }

    fn sorts(&mut self) {
        let (sort, is_reversed) = (self.sort, self.is_reversed);
        let turned = |order: std::cmp::Ordering| if is_reversed { order.reverse() } else { order };

        let mut tasks: Vec<&Task> = self.seen.tasks.iter().collect();
        let mut processes: Vec<&Process> = self.seen.processes().collect();

        tasks.sort_by_cached_key(|task| task.name.to_lowercase());
        tasks.sort_by(|one, other| turned(sort.of_tasks(one, other)));
        tasks.sort_by_key(|task| !task.is_hung());
        processes.sort_by(|one, other| turned(sort.of_processes(one, other)));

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
        let wanted = match &self.page {
            Page::One(who) => Some(*who),

            Page::Task(_) if self.shows_the_threads => self
                .acted_on()
                .and_then(|subject| self.main_process_of(&subject))
                .map(|process| process.who),

            _ => None,
        }
        .filter(|_| !self.is_put_away);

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

    pub fn goes(&mut self, page: Page, desk: &mut Desk<Message>) {
        if self.page != page {
            self.visited.leaves(self.page.clone());
            self.turns_to(page, desk);
        }
    }

    fn steps_through_the_past(&mut self, stepping: Stepping, desk: &mut Desk<Message>) -> bool {
        let seen = Rc::clone(&self.seen);
        let has_graphics = self.has_graphics();

        let is_there = |page: &Page| match page {
            Page::Task(key) => seen.task(key).is_some(),
            Page::One(who) => seen.process(*who).is_some(),
            Page::Machine(Resource::Graphics) => has_graphics,
            _ => true,
        };
        let stepped = self.visited.steps(stepping, self.page.clone(), is_there);

        if let Some(page) = stepped {
            self.turns_to(page, desk);
            return true;
        }

        false
    }

    fn turns_to(&mut self, page: Page, desk: &mut Desk<Message>) {
        let is_still_searched = self.page.is_searched()
            && page.is_searched()
            && self.page.listing().is_some() == page.listing().is_some();

        if !is_still_searched {
            self.sought.clear();
            self.is_searching = false;
        }

        self.page = page;
        self.of_one = Past::default();
        self.shows_the_threads = false;
        self.graphs
            .borrow_mut()
            .retain(|graph, _| graph.is_everywhere());
        desk.renew_the_commands();
        self.opens_the_log(desk);
        self.sorts();

        match self.page {
            Page::Services => {
                self.asked_at = None;
                self.asked_the_system_at = None;
                self.asks_for_the_services(desk);
            }

            Page::Startup => {
                let dress = self.dress.clone();

                self.startup.asks(Asked::Look(dress), || desk.post());
            }

            Page::Users => {
                self.asked_who_is_there_at = None;
                self.asks_who_is_there(desk);
            }

            _ => {}
        }

        self.lays_the_rows_out();
        self.watches_the_threads(desk);
    }

    pub fn resources(&self) -> impl Iterator<Item = Resource> {
        Resource::ALL
            .into_iter()
            .filter(|resource| *resource != Resource::Graphics || self.has_graphics())
    }

    fn steps(&mut self, by: isize, desk: &mut Desk<Message>) -> Heeded {
        let stops: Vec<Page> = [Page::Processes, Page::Details]
            .into_iter()
            .chain(self.resources().map(Page::Machine))
            .chain([Page::Startup, Page::Users, Page::Services])
            .collect();
        let here = match &self.page {
            Page::Log(..) => &Page::Services,
            Page::Task(_) | Page::One(_) => &Page::Processes,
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
        match (event.modifiers.without_locks(), event.key) {
            (Modifiers::CONTROL, Pressed::Letter(number @ '1'..='5')) => {
                let at = number as usize - '1' as usize;
                let wanted = self.resources().nth(at);

                if let Some(resource) = wanted {
                    self.goes(Page::Machine(resource), desk);
                }

                Heeded::Anew
            }

            (Modifiers::CONTROL, Pressed::PageUp) => self.steps(-1, desk),
            (Modifiers::CONTROL, Pressed::PageDown) => self.steps(1, desk),
            (Modifiers::NONE, Pressed::Escape) => self.steps_back(desk),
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
        } else if matches!(self.page, Page::Task(_) | Page::One(_)) {
            self.goes_back(desk);
        } else if self.is_searching || !self.sought.is_empty() {
            self.sought.clear();
            self.is_searching = false;
        } else if self.chosen.is_some() {
            self.chosen = None;
            desk.renew_the_commands();
        } else {
            return Heeded::Not;
        }

        Heeded::Anew
    }

    pub const fn can_be_searched(&self) -> bool {
        self.log.is_some() || self.page.is_searched()
    }

    fn goes_back(&mut self, desk: &mut Desk<Message>) {
        if !self.steps_through_the_past(Stepping::Back, desk) {
            self.goes(Page::Processes, desk);
        }
    }

    fn closes(&self, subject: &Subject, desk: &Desk<Message>) {
        let Some(task) = self.task_of(subject) else {
            return;
        };

        if task.panes.is_empty() {
            self.does(subject, Deed::AsksToEnd, desk);
            return;
        }

        let is_closed = |identifier: &str| match subject {
            Subject::Pane(_, only) => only == identifier,
            _ => task.panes.iter().any(|pane| pane.identifier == identifier),
        };

        for window in &self.windows {
            if is_closed(&window.identifier) {
                window.close();
            }
        }
    }

    fn does(&self, subject: &Subject, deed: Deed, desk: &Desk<Message>) {
        let Some(victim) = self.victim_of(subject) else {
            return;
        };
        let mut refused = Vec::new();

        for process in self.processes_of(subject) {
            if self.is_of_another(process) && deed != Deed::AsksToEnd {
                refused.push(process.who);
                continue;
            }

            match acting::does(process.who, deed) {
                Ok(()) | Err(Error::Gone { .. }) => {}

                Err(Error::NotAllowed { .. }) if matches!(deed, Deed::Gives(_)) => {
                    refused.push(process.who);
                }

                Err(error) => {
                    desk.post().send(Message::Failed(match error {
                        Error::NotAllowed { .. } => words::not_allowed(victim.name.clone()),
                        error => error.to_string(),
                    }));
                }
            }
        }

        if refused.is_empty() {
            return;
        }

        let victim = Victim {
            processes: refused,
            ..victim
        };

        match deed {
            Deed::Pauses => administrator::signals(Signal::Pause, victim, desk.post()),
            Deed::GoesOn => administrator::signals(Signal::GoOn, victim, desk.post()),
            Deed::Gives(nice) => administrator::prioritises(nice, victim, desk.post()),
            Deed::AsksToEnd => {}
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
            width: 1000,
            height: 700,
        }
    }

    fn least_size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 480,
            height: 480,
        }
    }

    fn page(&self) -> String {
        format!("{:?}", self.page)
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
        self.wanted = None;
        self.tells_what_it_wants();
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

        if has_changed {
            self.tells_what_it_wants();
        }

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
            Input::Key(event) => {
                let heeded = self.hears_a_key(event, desk);

                if heeded == Heeded::Anew {
                    self.lays_the_rows_out();
                    self.tells_what_it_wants();
                }

                heeded
            }

            Input::Pointed(at) => {
                let edge = measure.of(view::sidebar_wide(self));
                let was_pointed = self.pointed.is_some();

                self.moved_at = at.map(|_| Instant::now());
                self.pointed =
                    at.filter(|(x, _)| matches!(self.page, Page::Machine(_)) && *x >= edge);

                if self.pointed.is_some() || was_pointed {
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

    fn dialog(&self) -> Option<Dialog<Message>> {
        view::dialog(self)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let sought = if self.log.is_some() {
            words::search_the_log()
        } else {
            words::search_processes()
        };
        let runs = Command::new(Icon::Plus, words::run_new_task(), Message::AsksWhatToRun)
            .on(Chord::new(Modifiers::CONTROL, Pressed::Letter('n')));
        let searches = Command::new(Icon::Search, sought, Message::BeginsToSearch)
            .on(Chord::new(Modifiers::CONTROL, Pressed::Letter('f')));

        [runs, searches]
            .into_iter()
            .chain(menus::commands(self))
            .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        self.takes(message, desk);
        self.lays_the_rows_out();
        self.tells_what_it_wants();
    }
}

impl Tasks {
    fn takes(&mut self, message: Message, desk: &mut Desk<Message>) {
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

            Message::StartupApps(all) => self.startup.all = Some(all),
            Message::SignedIn(people) => self.people = people,

            Message::ChoosesAService(service) => {
                self.service = Some(service);
                desk.renew_the_commands();
            }

            Message::ShowsTheServices(shown) => {
                self.shown_services = shown;
                self.service = None;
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
            Message::GoesBack => self.goes_back(desk),

            Message::Steps(stepping) => {
                self.steps_through_the_past(stepping, desk);
            }

            Message::SortsBy(sort) => {
                self.is_reversed = self.sort == sort && !self.is_reversed;
                self.sort = sort;
                self.sorts();
            }

            Message::Picks(pick) => self.picks(pick, desk),
            Message::Unfolds(subject) => self.unfolds(subject),
            Message::UnfoldsAll(are_unfolded) => self.unfolds_all(are_unfolded),

            Message::Lasts(span) => self.span = span,

            Message::ShowsEachCore(shows_each_core) => {
                self.chooses(config::Tasks { shows_each_core });
            }

            Message::ShowsTheCard(card) => self.card = card,
            Message::ShowsTheDrive(drive) => self.drive = drive,
            Message::ShowsTheLink(link) => self.link = link,

            Message::TurnsTheNetworkOfApps(is_on) => {
                self.traffic.turning.begin(is_on, self.traffic.is_allowed);
                traffic::is_turned(is_on, desk.post());
            }

            Message::NetworkOfAppsTurned(is_on, Ok(())) => {
                self.traffic.is_turned(is_on);

                if !is_on && self.is_sorted_by(Resource::Network) {
                    self.sort = Sort::default();
                    self.sorts();
                }
            }

            Message::NetworkOfAppsTurned(_, Err(trouble)) => {
                self.traffic.turning.end();

                if let Some(told) = traffic::told_of(trouble) {
                    desk.say(told());
                }
            }

            Message::ShowsTheThreads(are_shown) => {
                self.shows_the_threads = are_shown;
                self.watches_the_threads(desk);
            }

            Message::Threads(who, threads) => {
                if let Some(watched) = self.threads.as_mut().filter(|watched| watched.who == who) {
                    watched.hears(threads);
                }
            }

            Message::Searches(sought) => {
                if !self.page.is_searched() {
                    self.goes(Page::Processes, desk);
                }

                self.sought = sought;
            }

            Message::BeginsToSearch => {
                if !self.can_be_searched() {
                    self.goes(Page::Processes, desk);
                }

                self.is_searching = true;
                desk.give_the_keys_to_a_field(SEARCH);
            }

            Message::Shows(identifier) => self.shows(&identifier),
            Message::Closes(subject) => self.closes(&subject, desk),
            Message::ShowsTheFolder(path) => opening::shows(path),

            Message::AsksToEnd(subject) => {
                if let Some(victim) = self.victim_of(&subject) {
                    asks_to_end(victim, desk);
                }
            }

            Message::OffersThePriorities(subject) => {
                desk.offer_as_a_submenu(menus::priorities(self, &subject));
            }

            Message::ShowsTheFile(subject) => {
                if let Some(process) = self.main_process_of(&subject) {
                    opening::finds_the_file_of(process.who, called(process), desk.post());
                }
            }

            Message::CopiesTheCommand(subject) => {
                if let Some(process) = self.main_process_of(&subject) {
                    desk.copy(menus::command_of(process));
                    desk.say(words::is_copied());
                }
            }

            Message::ShowsInDetails(subject) => {
                let process = self.main_process_of(&subject).map(|process| process.who);

                self.chosen = process.map(Subject::Process);
                self.goes(Page::Details, desk);
            }

            Message::ShowsTheProperties(subject) => match subject {
                Subject::Pane(key, _) => self.goes(Page::Task(key), desk),
                subject => self.opens(subject, desk),
            },

            Message::AsksWhatToRun => self.runs = Some(String::new()),
            Message::TypesWhatToRun(typed) => self.runs = Some(typed),
            Message::GivesUpRunning => self.runs = None,

            Message::Runs => {
                if let Some(command) = self.runs.take() {
                    opening::runs(command, desk.post());
                }
            }

            Message::AsksToLogOut(person) => desk.ask(
                Question::new(
                    words::log_out_title(self.seen.called(person)),
                    words::log_out_body().to_owned(),
                    common::log_out(),
                    Message::LogsOut(person),
                )
                .destroys(Icon::Warning),
            ),

            Message::LogsOut(person) => people::logs_out(person, self.seen.person, desk.post()),

            Message::StartsAtLogin(id, is_on) => {
                let dress = self.dress.clone();

                self.startup.is_turned(&id, is_on);
                self.startup
                    .asks(Asked::Turn(id, is_on, dress), || desk.post());
            }

            Message::Ends(victim) if victim.is_of_others => {
                administrator::ends(victim, desk.post());
            }

            Message::Ends(victim) => acting::ends(victim, desk.post()),
            Message::Does(subject, deed) => self.does(&subject, deed, desk),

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

pub fn is_paused(process: &Process) -> bool {
    process.state == State::IsPaused
}

fn all_gain(pasts: &mut Vec<Past>, at: Instant, moments: impl ExactSizeIterator<Item = Moment>) {
    pasts.resize_with(moments.len(), Past::default);

    for (past, moment) in pasts.iter_mut().zip(moments) {
        past.gains(at, moment);
    }
}

fn each_gains<'a>(
    pasts: &mut HashMap<Arc<str>, Past>,
    at: Instant,
    moments: impl Iterator<Item = (&'a Arc<str>, Moment)>,
) {
    for (id, moment) in moments {
        pasts.entry(Arc::clone(id)).or_default().gains(at, moment);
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
