use std::{
    iter,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_core::{Pixels, Size};
use zbus::{
    Connection, MatchRule, Message, OwnedObjectPath, OwnedVariant, Proxy, Variant, block_on,
    connection::Builder,
    fdo, interface,
    message::{Header, Type},
    object_server::SignalEmitter,
};

use crate::{
    missed::Image,
    patience::Patience,
    said::{Said, taken},
    signals::Ears,
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_AT: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const WHOLE: i32 = 0;
const MOST_EMBLEMS: usize = 64;

type Pixmap = (i32, i32, Vec<u8>);
type Twig = (i32, Said, Vec<OwnedVariant>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emblem {
    pub key: String,
    pub id: String,
    pub name: String,
    pub called: String,
    pub says: String,
    pub is_hidden: bool,
    pub asks_to_be_seen: bool,
    pub icon: Option<String>,
    pub icons_at: Option<PathBuf>,
    pub image: Option<Image>,
    pub is_a_menu: bool,
    pub menu: Vec<MenuLine>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuLine {
    pub id: i32,
    pub text: String,
    pub is_on: Option<bool>,
    pub can_be_chosen: bool,
    pub is_a_parting: bool,
    pub below: Vec<Self>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfEmblems {
    All(Vec<Emblem>),
    HasOnlyAMenu(String),
}

#[derive(Clone, Debug)]
pub struct Emblems {
    asks: Sender<Ask>,
    all: Arc<Mutex<Vec<Emblem>>>,
}

#[derive(Debug)]
enum Ask {
    Press(String, Option<String>),
    Turn(String, i32),
    LookAtTheMenu(String),
    Choose(String, i32, Option<String>),
    Came(String),
    Went(String),
    Changed(String),
    MenuChanged(String),
    Shows(u64, Box<Emblem>),
    TurnedOutToBeAMenu(u64),
    NotFound(u64),
    WatchedAnew,
    Lost,
}

#[derive(Debug, PartialEq, Eq)]
enum Job {
    Read,
    ReadTheMenu,
    Press(Option<String>),
    Turn(i32),
    LookAtTheMenu,
    Choose(i32, Option<String>),
}

#[derive(Debug)]
struct Kept {
    emblem: Emblem,
    bus: String,
    path: OwnedObjectPath,
    menu_at: Option<OwnedObjectPath>,
}

#[derive(Debug)]
struct Held {
    serial: u64,
    key: String,
    bus: String,
    owner: String,
    jobs: Sender<Job>,
    emblem: Option<Emblem>,
}

#[derive(Clone, Default)]
struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let sender = header.sender().map(|sender| sender.as_str());
        let item = item_of(&service, sender.unwrap_or_default());
        let bus = item.split('/').next().unwrap_or_default();

        if owner_of(connection, bus).await.is_none() {
            return Err(fdo::Error::ServiceUnknown(
                "nobody is called so on the bus".to_owned(),
            ));
        }

        let is_known = {
            let mut items = self.items.lock();

            let is_known = items.contains(&item);

            if !is_known && items.len() >= MOST_EMBLEMS {
                return Err(fdo::Error::LimitsExceeded(
                    "the panel holds no more signs".to_owned(),
                ));
            }

            if !is_known {
                items.push(item.clone());
            }

            is_known
        };

        if !is_known {
            Self::status_notifier_item_registered(&emitter, &item).await?;
        }

        Ok(())
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Emblems {
    pub fn watched(told: impl Fn(OfEmblems) + Send + 'static) -> Self {
        Self::on(None, told)
    }

    fn on(address: Option<String>, told: impl Fn(OfEmblems) + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let emblems = Self {
            asks: asks.clone(),
            all: Arc::default(),
        };
        let all = Arc::clone(&emblems.all);

        thread::spawn(move || {
            keep_up(address.as_deref(), &asks, &asked, |of| {
                if let OfEmblems::All(emblems) = &of {
                    all.lock().clone_from(emblems);
                }

                told(of);
            });
        });
        emblems
    }

    pub fn all(&self) -> Vec<Emblem> {
        self.all.lock().clone()
    }

    pub fn press(&self, key: String, token: Option<String>) {
        let _ = self.asks.send(Ask::Press(key, token));
    }

    pub fn turn(&self, key: String, down: i32) {
        let _ = self.asks.send(Ask::Turn(key, down));
    }

    pub fn look_at_the_menu(&self, key: String) {
        let _ = self.asks.send(Ask::LookAtTheMenu(key));
    }

    pub fn choose(&self, key: String, line: i32, token: Option<String>) {
        let _ = self.asks.send(Ask::Choose(key, line, token));
    }
}

impl Kept {
    async fn does(&mut self, job: &Job, connection: &Connection) -> bool {
        const A_NOTCH: i32 = 120;

        match job {
            Job::Read => {
                let _ = self.read(connection).await;
            }

            Job::ReadTheMenu => self.read_the_menu(connection).await,

            Job::Press(token) => {
                self.lets_it_come_to_the_front(connection, token.as_deref())
                    .await;

                let activated = self.of_the_item(connection, "Activate", &(0, 0)).await;

                if activated.is_err_and(|error| knows_no_such_method(&error)) {
                    self.emblem.is_a_menu = true;
                    return true;
                }
            }

            Job::Turn(down) => {
                let _ = self
                    .of_the_item(connection, "Scroll", &(-down * A_NOTCH, "vertical"))
                    .await;
            }

            Job::LookAtTheMenu => {
                if self.menu_at.is_none() {
                    let _ = self.of_the_item(connection, "ContextMenu", &(0, 0)).await;
                }

                self.look_at_the_menu(connection).await;
            }

            Job::Choose(line, token) => self.choose(connection, *line, token.as_deref()).await,
        }

        false
    }

    async fn read(&mut self, connection: &Connection) -> zbus::Result<()> {
        let said: Said = connection
            .call_method(
                Some(self.bus.as_str()),
                &self.path,
                Some(PROPERTIES),
                "GetAll",
                &(ITEM,),
            )
            .await?
            .body()
            .deserialize()?;

        self.menu_at =
            taken::<OwnedObjectPath>(&said, "Menu").filter(|path| !is_nowhere(path.as_str()));

        let read = Emblem::of(&said);

        self.emblem = Emblem {
            key: std::mem::take(&mut self.emblem.key),
            menu: std::mem::take(&mut self.emblem.menu),
            is_a_menu: self.emblem.is_a_menu || read.is_a_menu,
            ..read
        };
        Ok(())
    }

    async fn look_at_the_menu(&mut self, connection: &Connection) {
        let Some(path) = &self.menu_at else {
            return;
        };
        let on_the_menu = Proxy::new(connection, self.bus.as_str(), path, MENU).await;

        if let Ok(menu) = on_the_menu {
            let _: zbus::Result<bool> = menu.call("AboutToShow", &(WHOLE,)).await;
        }

        self.read_the_menu(connection).await;
    }

    async fn read_the_menu(&mut self, connection: &Connection) {
        const ALL_BELOW: i32 = -1;

        let Some(path) = &self.menu_at else {
            self.emblem.menu.clear();
            return;
        };
        let nothing_left_out: [&str; 0] = [];

        let read = connection
            .call_method(
                Some(self.bus.as_str()),
                path,
                Some(MENU),
                "GetLayout",
                &(WHOLE, ALL_BELOW, nothing_left_out.as_slice()),
            )
            .await
            .and_then(|answer| answer.body().deserialize::<(u32, Twig)>());

        if let Ok((_, (_, _, below))) = read {
            self.emblem.menu = below.into_iter().filter_map(MenuLine::of).collect();
        }
    }

    async fn of_the_item(
        &self,
        connection: &Connection,
        method: &str,
        with: &(impl serde::Serialize + zbus::DynamicType + Sync),
    ) -> zbus::Result<Message> {
        connection
            .call_method(
                Some(self.bus.as_str()),
                &self.path,
                Some(ITEM),
                method,
                with,
            )
            .await
    }

    async fn lets_it_come_to_the_front(&self, connection: &Connection, token: Option<&str>) {
        if let Some(token) = token {
            let _ = self
                .of_the_item(connection, "ProvideXdgActivationToken", &(token,))
                .await;
        }
    }

    async fn choose(&self, connection: &Connection, line: i32, token: Option<&str>) {
        const NOTHING_ELSE: i32 = 0;
        const NOW: u32 = 0;

        let Some(path) = &self.menu_at else {
            return;
        };

        self.lets_it_come_to_the_front(connection, token).await;

        let _ = connection
            .call_method(
                Some(self.bus.as_str()),
                path,
                Some(MENU),
                "Event",
                &(line, "clicked", Variant::from(NOTHING_ELSE), NOW),
            )
            .await;
    }
}

impl Emblem {
    fn of(said: &Said) -> Self {
        let text = |key: &str| taken::<String>(said, key).filter(|text| !text.is_empty());
        let (told, below) = said
            .get("ToolTip")
            .and_then(|told| {
                Variant::from(told.clone())
                    .downcast::<(String, Vec<Pixmap>, String, String)>()
                    .ok()
            })
            .map(|(.., title, below)| (title.trim().to_owned(), below.trim().to_owned()))
            .unwrap_or_default();
        let told = Some(told).filter(|title| !title.is_empty());
        let status = text("Status").unwrap_or_default();
        let asks_to_be_seen = status == "NeedsAttention";
        let own = asks_to_be_seen.then_some("Attention");
        let icon = |kind: &str| text(&format!("{kind}IconName"));
        let image =
            |kind: &str| image_of(taken::<Vec<Pixmap>>(said, &format!("{kind}IconPixmap"))?);

        let id = text("Id").unwrap_or_default();
        let called = text("Title").unwrap_or_else(|| id.clone());
        let says = told
            .clone()
            .filter(|told| *told != called)
            .unwrap_or_else(|| without_marks(below.lines().next().unwrap_or_default()));

        Self {
            key: String::new(),
            name: told.unwrap_or_else(|| called.clone()),
            id,
            called,
            says,
            is_hidden: status == "Passive",
            asks_to_be_seen,
            icon: own.and_then(icon).or_else(|| icon("")),
            icons_at: text("IconThemePath").map(PathBuf::from),
            image: own.and_then(image).or_else(|| image("")),
            is_a_menu: taken(said, "ItemIsMenu").unwrap_or(false),
            menu: Vec::new(),
        }
    }
}

impl MenuLine {
    fn of(twig: OwnedVariant) -> Option<Self> {
        let (id, said, below) = Variant::from(twig).downcast::<Twig>().ok()?;
        let is_so = |key: &str| taken::<bool>(&said, key).unwrap_or(true);
        let kind: String = taken(&said, "type").unwrap_or_default();
        let is_marked = taken::<String>(&said, "toggle-type").is_some_and(|kind| !kind.is_empty());

        is_so("visible").then(|| Self {
            id,
            text: without_the_letter_to_press(&taken::<String>(&said, "label").unwrap_or_default()),
            is_on: is_marked.then(|| taken::<i32>(&said, "toggle-state") == Some(1)),
            can_be_chosen: is_so("enabled"),
            is_a_parting: kind == "separator",
            below: below.into_iter().filter_map(Self::of).collect(),
        })
    }
}

fn keep_up(
    address: Option<&str>,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: impl Fn(OfEmblems),
) {
    const LONGEST_ANSWER: Duration = Duration::from_secs(2);

    let mut patience = Patience::default();
    let mut serials = 0;

    loop {
        let watcher = Watcher::default();
        let builder = address.map_or_else(Builder::session, Builder::address);

        let reached = block_on(
            builder
                .method_timeout(LONGEST_ANSWER)
                .serve_at(WATCHER_AT, watcher.clone())
                .build(),
        );

        if let Ok(connection) = reached {
            let (hears, heard_on) = (asks.clone(), connection.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&heard_on, &hears));
                let _ = hears.send(Ask::Lost);
            });

            if !follow(&connection, &watcher, asks, asked, &mut serials, &told) {
                return;
            }
        }

        told(OfEmblems::All(Vec::new()));
        thread::sleep(patience.waits());
    }
}

fn follow(
    connection: &Connection,
    watcher: &Watcher,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    serials: &mut u64,
    told: &impl Fn(OfEmblems),
) -> bool {
    let mut all: Vec<Held> = Vec::new();
    let mut known: Vec<Emblem> = Vec::new();

    while let Ok(first) = asked.recv() {
        for ask in iter::once(first).chain(asked.try_iter()) {
            match ask {
                Ask::Lost => return true,

                Ask::WatchedAnew => {
                    let items = block_on(registered(connection));

                    all.retain(|held| items.contains(&held.key));

                    for item in items {
                        hold(connection, asks, &mut all, serials, item);
                    }
                }

                Ask::Came(key) => hold(connection, asks, &mut all, serials, key),

                Ask::Went(name) => {
                    all.retain(|held| held.owner != name && held.bus != name);
                    block_on(forget(connection, watcher, &name));
                }

                Ask::Changed(owner) => give_all_of(&all, &owner, || Job::Read),
                Ask::MenuChanged(owner) => give_all_of(&all, &owner, || Job::ReadTheMenu),
                Ask::Press(key, token) => give(&all, &key, Job::Press(token)),
                Ask::Turn(key, down) => give(&all, &key, Job::Turn(down)),
                Ask::LookAtTheMenu(key) => give(&all, &key, Job::LookAtTheMenu),
                Ask::Choose(key, line, token) => give(&all, &key, Job::Choose(line, token)),

                Ask::Shows(serial, emblem) => {
                    if let Some(held) = all.iter_mut().find(|held| held.serial == serial) {
                        held.emblem = Some(*emblem);
                    }
                }

                Ask::TurnedOutToBeAMenu(serial) => {
                    if let Some(held) = all.iter().find(|held| held.serial == serial) {
                        told(OfEmblems::HasOnlyAMenu(held.key.clone()));
                    }
                }

                Ask::NotFound(serial) => all.retain(|held| held.serial != serial),
            }
        }

        let now: Vec<Emblem> = all.iter().filter_map(|held| held.emblem.clone()).collect();

        if now != known {
            told(OfEmblems::All(now.clone()));
            known = now;
        }
    }

    false
}

async fn registered(connection: &Connection) -> Vec<String> {
    match Proxy::new(connection, WATCHER, WATCHER_AT, WATCHER).await {
        Ok(watcher) => watcher
            .get_property("RegisteredStatusNotifierItems")
            .await
            .unwrap_or_default(),

        Err(_) => Vec::new(),
    }
}

async fn owner_of(connection: &Connection, bus: &str) -> Option<String> {
    let names = fdo::DBusProxy::new(connection).await.ok()?;
    let owner = names.get_name_owner(bus.try_into().ok()?).await.ok()?;

    Some(owner.to_string())
}

fn hold(
    connection: &Connection,
    asks: &Sender<Ask>,
    all: &mut Vec<Held>,
    serials: &mut u64,
    key: String,
) {
    if all.len() >= MOST_EMBLEMS || all.iter().any(|held| held.key == key) {
        return;
    }

    let Some((bus, path)) = key.find('/').map(|at| key.split_at(at)) else {
        return;
    };
    let Ok(path) = OwnedObjectPath::try_from(path) else {
        return;
    };
    let Some(owner) = block_on(owner_of(connection, bus)) else {
        return;
    };
    let bus = bus.to_owned();

    let kept = Kept {
        emblem: Emblem {
            key: key.clone(),
            ..Emblem::default()
        },
        bus: bus.clone(),
        path,
        menu_at: None,
    };

    *serials += 1;

    let serial = *serials;
    let (jobs, given) = channel();
    let (connection, asks) = (connection.clone(), asks.clone());

    thread::spawn(move || serve(kept, &connection, serial, &given, &asks));
    all.push(Held {
        serial,
        key,
        bus,
        owner,
        jobs,
        emblem: None,
    });
}

fn serve(
    mut kept: Kept,
    connection: &Connection,
    serial: u64,
    given: &Receiver<Job>,
    asks: &Sender<Ask>,
) {
    if block_on(kept.read(connection)).is_err() {
        let _ = asks.send(Ask::NotFound(serial));

        return;
    }

    block_on(kept.look_at_the_menu(connection));

    let shows = |kept: &Kept| {
        asks.send(Ask::Shows(serial, Box::new(kept.emblem.clone())))
            .is_ok()
    };

    if !shows(&kept) {
        return;
    }

    while let Ok(first) = given.recv() {
        let waiting: Vec<Job> = iter::once(first).chain(given.try_iter()).collect();

        for (place, job) in waiting.iter().enumerate() {
            let is_asked_again =
                matches!(job, Job::Read | Job::ReadTheMenu) && waiting[place + 1..].contains(job);

            if !is_asked_again && block_on(kept.does(job, connection)) {
                let _ = asks.send(Ask::TurnedOutToBeAMenu(serial));
            }
        }

        if !shows(&kept) {
            return;
        }
    }
}

fn give(all: &[Held], key: &str, job: Job) {
    if let Some(held) = all.iter().find(|held| held.key == key) {
        let _ = held.jobs.send(job);
    }
}

fn give_all_of(all: &[Held], owner: &str, job: impl Fn() -> Job) {
    for held in all.iter().filter(|held| held.owner == owner) {
        let _ = held.jobs.send(job());
    }
}

async fn forget(connection: &Connection, watcher: &Watcher, name: &str) {
    let gone: Vec<String> = {
        let is_of_it = |item: &mut String| item.split('/').next() == Some(name);

        watcher.items.lock().extract_if(.., is_of_it).collect()
    };
    let Ok(emitter) = SignalEmitter::new(connection, WATCHER_AT) else {
        return;
    };

    for item in gone {
        let _ = Watcher::status_notifier_item_unregistered(&emitter, &item).await;
    }
}

async fn listen(connection: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let from = |interface: &'static str| {
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(interface)
            .build()
    };
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .build()?;

    let ears = Ears::open(
        connection,
        [from(WATCHER)?, from(ITEM)?, from(MENU)?, owned],
    )
    .await?;

    connection
        .request_name_with_flags(WATCHER, fdo::RequestNameFlags::empty())
        .await?;

    if asks.send(Ask::WatchedAnew).is_ok() {
        ears.hear(|heard| ask_of(heard).is_none_or(|ask| asks.send(ask).is_ok()))
            .await;
    }

    Ok(())
}

fn ask_of(heard: &Message) -> Option<Ask> {
    let header = heard.header();
    let sender = || Some(header.sender()?.to_string());

    match (header.interface()?.as_str(), header.member()?.as_str()) {
        (WATCHER, "StatusNotifierItemRegistered") => {
            Some(Ask::Came(heard.body().deserialize().ok()?))
        }

        (ITEM, _) => Some(Ask::Changed(sender()?)),
        (MENU, "LayoutUpdated" | "ItemsPropertiesUpdated") => Some(Ask::MenuChanged(sender()?)),

        (_, "NameOwnerChanged") => {
            let (name, _, new): (String, String, String) = heard.body().deserialize().ok()?;

            match (name.as_str(), new.is_empty()) {
                (WATCHER, _) => Some(Ask::WatchedAnew),
                (_, true) => Some(Ask::Went(name)),
                (_, false) => None,
            }
        }

        _ => None,
    }
}

fn knows_no_such_method(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::FDO(error) if matches!(**error, fdo::Error::UnknownMethod(_)))
}

fn item_of(service: &str, sender: &str) -> String {
    const USUAL: &str = "/StatusNotifierItem";

    if service.starts_with('/') {
        format!("{sender}{service}")
    } else if service.contains('/') {
        service.to_owned()
    } else {
        format!("{service}{USUAL}")
    }
}

fn is_nowhere(path: &str) -> bool {
    matches!(path, "/" | "/NO_DBUSMENU")
}

fn without_marks(text: &str) -> String {
    let mut is_within_a_mark = false;

    text.chars()
        .filter(|letter| match letter {
            '<' => {
                is_within_a_mark = true;
                false
            }

            '>' if is_within_a_mark => {
                is_within_a_mark = false;
                false
            }

            _ => !is_within_a_mark,
        })
        .collect()
}

fn without_the_letter_to_press(label: &str) -> String {
    let mut letters = label.chars();
    let mut text = String::new();

    while let Some(letter) = letters.next() {
        if letter == '_' {
            text.extend(letters.next());
        } else {
            text.push(letter);
        }
    }

    text
}

fn image_of(pixmaps: Vec<Pixmap>) -> Option<Image> {
    const LEAST: i32 = 48;

    let (width, height, bytes) = pixmaps
        .into_iter()
        .filter(|(width, height, bytes)| {
            let needed = i64::from(*width) * i64::from(*height) * 4;

            *width > 0 && *height > 0 && i64::try_from(bytes.len()) == Ok(needed)
        })
        .min_by_key(|(_, height, _)| (*height < LEAST, (*height - LEAST).abs()))?;
    let bytes = bytes
        .as_chunks()
        .0
        .iter()
        .flat_map(|&[alpha, red, green, blue]: &[u8; 4]| {
            let laid = |part: u8| (u16::from(part) * u16::from(alpha) / 255) as u8;

            [laid(blue), laid(green), laid(red), alpha]
        })
        .collect();

    Some(no_larger_than_an_icon(Pixels {
        size: Size { width, height },
        bytes,
    }))
}

fn no_larger_than_an_icon(pixels: Pixels) -> Image {
    const LARGEST_DRAWN: i32 = 48 * 3;

    let Size { width, height } = pixels.size;

    let longest = width.max(height);
    let made_small = |side: i32| {
        let side = i64::from(side) * i64::from(LARGEST_DRAWN) / i64::from(longest);

        (side as i32).max(1)
    };

    let pixels = if longest > LARGEST_DRAWN {
        let to = Size {
            width: made_small(width),
            height: made_small(height),
        };

        vde_core::scaled(&pixels, to)
    } else {
        pixels
    };

    Image {
        width: pixels.size.width,
        height: pixels.size.height,
        bytes: pixels.bytes,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        future,
        sync::mpsc::{Receiver, Sender, channel},
        thread,
        time::{Duration, Instant},
    };

    use zbus::{Connection, OwnedVariant, Variant, block_on, interface};

    use super::{
        Emblem, Emblems, MenuLine, OfEmblems, Said, Twig, WATCHER, WATCHER_AT, image_of, item_of,
        without_the_letter_to_press,
    };
    use crate::private_bus::Bus;

    const ITEM_AT: &str = "/StatusNotifierItem";
    const PATIENCE: Duration = Duration::from_secs(5);

    struct SlowToAnswer;

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl SlowToAnswer {
        async fn activate(&self, _x: i32, _y: i32) {
            future::pending::<()>().await;
        }

        #[zbus(property)]
        fn id(&self) -> String {
            "slow".to_owned()
        }
    }

    struct MenuOnly;

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl MenuOnly {
        #[zbus(property)]
        fn id(&self) -> String {
            "menu".to_owned()
        }
    }

    fn program(bus: &Bus, item: impl zbus::object_server::Interface) -> Connection {
        let connection = bus.joined();

        block_on(connection.object_server().at(ITEM_AT, item)).unwrap();
        register(&connection);
        connection
    }

    fn register(connection: &Connection) {
        let until = Instant::now() + PATIENCE;

        while block_on(connection.call_method(
            Some(WATCHER),
            WATCHER_AT,
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &ITEM_AT,
        ))
        .is_err()
        {
            assert!(Instant::now() < until, "nobody watches");

            thread::sleep(Duration::from_millis(10));
        }
    }

    fn watched(bus: &Bus) -> (Emblems, Receiver<OfEmblems>) {
        let (tells, told) = channel();
        let emblems = Emblems::on(Some(bus.address.clone()), move |of| {
            let _ = tells.send(of);
        });

        (emblems, told)
    }

    fn until_all(told: &Receiver<OfEmblems>, is_so: impl Fn(&[Emblem]) -> bool) -> Vec<Emblem> {
        loop {
            if let OfEmblems::All(all) = told.recv_timeout(PATIENCE).unwrap()
                && is_so(&all)
            {
                return all;
            }
        }
    }

    fn has_only_a_menu_within(told: &Receiver<OfEmblems>, patience: Duration) -> Option<String> {
        let until = Instant::now() + patience;

        loop {
            match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(OfEmblems::HasOnlyAMenu(key)) => return Some(key),
                Ok(OfEmblems::All(_)) => {}
                Err(_) => return None,
            }
        }
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_press_that_is_not_answered_in_time_does_not_make_a_program_one_with_only_a_menu() {
        let bus = Bus::new("emblems-slow");
        let (emblems, told) = watched(&bus);
        let _program = program(&bus, SlowToAnswer);
        let key = until_all(&told, |all| !all.is_empty()).remove(0).key;

        emblems.press(key, None);

        assert_eq!(has_only_a_menu_within(&told, PATIENCE), None);
        assert!(!emblems.all()[0].is_a_menu);
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_program_that_knows_no_press_has_only_a_menu() {
        let bus = Bus::new("emblems-menu");
        let (emblems, told) = watched(&bus);
        let _program = program(&bus, MenuOnly);
        let key = until_all(&told, |all| !all.is_empty()).remove(0).key;

        emblems.press(key.clone(), None);

        assert_eq!(has_only_a_menu_within(&told, PATIENCE), Some(key));

        until_all(&told, |all| all[0].is_a_menu);
    }

    fn said(said: Vec<(&str, Variant<'static>)>) -> Said {
        said.into_iter()
            .map(|(key, value)| (key.to_owned(), value.try_to_owned().unwrap()))
            .collect()
    }

    fn twig(id: i32, of: Vec<(&str, Variant<'static>)>, below: Vec<OwnedVariant>) -> OwnedVariant {
        let twig: Twig = (id, said(of), below);

        Variant::from(twig).try_to_owned().unwrap()
    }

    #[test]
    fn a_program_is_found_by_the_name_or_the_place_it_tells() {
        assert_eq!(item_of("/org/some/place", ":1.7"), ":1.7/org/some/place");
        assert_eq!(item_of(":1.9", ":1.7"), ":1.9/StatusNotifierItem");
        assert_eq!(
            item_of("org.kde.StatusNotifierItem-4-1", ":1.7"),
            "org.kde.StatusNotifierItem-4-1/StatusNotifierItem"
        );
    }

    #[test]
    fn an_emblem_shows_what_it_has_for_its_state() {
        let of = |status: &'static str| {
            Emblem::of(&said(vec![
                ("Id", "mail".into()),
                ("Title", "".into()),
                ("Status", status.into()),
                ("IconName", "mail-read".into()),
                ("AttentionIconName", "mail-unread".into()),
                (
                    "ToolTip",
                    (
                        "",
                        Vec::<(i32, i32, Vec<u8>)>::new(),
                        "Three new letters",
                        "",
                    )
                        .into(),
                ),
            ]))
        };

        assert_eq!(of("Active").icon.as_deref(), Some("mail-read"));
        assert_eq!(of("Active").name, "Three new letters");
        assert_eq!(of("NeedsAttention").icon.as_deref(), Some("mail-unread"));
        assert!(of("NeedsAttention").asks_to_be_seen);
        assert!(of("Passive").is_hidden);
        assert_eq!(Emblem::of(&HashMap::new()), Emblem::default());
    }

    #[test]
    fn an_emblem_says_how_its_program_is_beside_what_it_is_called() {
        let of = |title: &'static str, below: &'static str| {
            Emblem::of(&said(vec![
                ("Id", "sync".into()),
                ("Title", "Driftsync".into()),
                (
                    "ToolTip",
                    ("", Vec::<(i32, i32, Vec<u8>)>::new(), title, below).into(),
                ),
            ]))
        };
        let told = |emblem: Emblem| (emblem.called, emblem.says);

        assert_eq!(
            told(of("Up to date", "")),
            ("Driftsync".to_owned(), "Up to date".to_owned())
        );
        assert_eq!(
            told(of("Driftsync", "<b>3</b> files left\nmore")),
            ("Driftsync".to_owned(), "3 files left".to_owned())
        );
        assert_eq!(told(of("", "")).1, "");
    }

    #[test]
    fn a_menu_is_read_with_what_lies_below_its_lines() {
        let below = twig(4, vec![("label", "Italy".into())], Vec::new());
        let read = MenuLine::of(twig(
            2,
            vec![
                ("label", "_Exit nodes".into()),
                ("enabled", false.into()),
                ("toggle-type", "checkmark".into()),
                ("toggle-state", 1.into()),
            ],
            vec![
                below,
                twig(5, vec![("visible", false.into())], Vec::new()),
                twig(6, vec![("type", "separator".into())], Vec::new()),
            ],
        ))
        .unwrap();

        assert_eq!(read.text, "Exit nodes");
        assert_eq!(read.is_on, Some(true));
        assert!(!read.can_be_chosen);
        assert_eq!(
            read.below
                .iter()
                .map(|line| (line.id, line.text.as_str(), line.is_a_parting))
                .collect::<Vec<_>>(),
            [(4, "Italy", false), (6, "", true)]
        );
    }

    #[test]
    fn the_letter_to_press_is_no_part_of_a_label() {
        assert_eq!(without_the_letter_to_press("_Quit"), "Quit");
        assert_eq!(without_the_letter_to_press("a__b_"), "a_b");
    }

    #[test]
    fn the_picture_nearest_in_size_is_taken_and_its_colours_are_put_in_order() {
        let of = |side: i32, letter: u8| {
            (
                side,
                side,
                [128, letter, 0, 255].repeat((side * side) as usize),
            )
        };
        let image = image_of(vec![of(16, 1), of(64, 200), of(256, 3), (9, 9, Vec::new())]).unwrap();

        assert_eq!((image.width, image.height), (64, 64));
        assert_eq!(image.bytes[..4], [128, 0, 100, 128]);
        assert_eq!(image_of(vec![of(16, 1), of(22, 2)]).unwrap().width, 22);
        assert_eq!(image_of(Vec::new()), None);
    }

    struct Pressed(Sender<()>);

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl Pressed {
        fn activate(&self, _x: i32, _y: i32) {
            let _ = self.0.send(());
        }

        #[zbus(property)]
        fn id(&self) -> String {
            "quick".to_owned()
        }
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_program_that_hangs_holds_up_neither_the_icons_nor_the_presses_of_others() {
        const SOON: Duration = Duration::from_secs(1);

        let bus = Bus::new("emblems-hung");
        let (emblems, told) = watched(&bus);
        let _slow = program(&bus, SlowToAnswer);
        let slow = until_all(&told, |all| !all.is_empty()).remove(0).key;
        let hung = bus.joined();
        let (pressed, presses) = channel();

        emblems.press(slow, None);
        register(&hung);

        let started = Instant::now();
        let _quick = program(&bus, Pressed(pressed));
        let quick = until_all(&told, |all| all.iter().any(|emblem| emblem.id == "quick"))
            .into_iter()
            .find(|emblem| emblem.id == "quick")
            .unwrap();

        emblems.press(quick.key, None);

        assert_eq!(presses.recv_timeout(SOON), Ok(()));
        assert!(started.elapsed() < SOON);
    }

    #[test]
    fn a_picture_far_larger_than_an_icon_is_made_small_once() {
        let of = |width: i32, height: i32| {
            let bytes = [255, 200, 120, 40].repeat((width * height) as usize);

            image_of(vec![(width, height, bytes)]).unwrap()
        };

        let large = of(1024, 512);

        assert_eq!((large.width, large.height), (144, 72));
        assert_eq!(large.bytes.len(), 144 * 72 * 4);
        assert_eq!(large.bytes[..4], [40, 120, 200, 255]);
        assert_eq!((of(144, 144).width, of(4096, 8).height), (144, 1));
    }
}
