use std::{
    collections::BTreeMap,
    env, fs,
    io::ErrorKind,
    mem,
    path::{Component, Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use zbus::{
    Connection, MatchRule, Message, OwnedObjectPath, block_on,
    connection::Builder,
    fdo::DBusProxy,
    message::{Flags, Type},
};

use crate::{
    patience::Patience,
    said::{Said, taken},
    signals::Ears,
};

const FIRST_PART: &str = "org.mpris.MediaPlayer2.";
const AT: &str = "/org/mpris/MediaPlayer2";
const ITSELF: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const USUAL_RATE: u32 = 1000;
const MOST_PLAYERS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    PlayOrPause,
    Stop,
    Next,
    Previous,
    Pause,
    GoOn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub length: Duration,
    stood_at: Duration,
    since: Instant,
    thousandths: u32,
    track: Option<OwnedObjectPath>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    pub player: String,
    pub program: String,
    pub icon: Option<String>,
    pub title: String,
    pub by: String,
    pub cover: Option<String>,
    pub is_playing: bool,
    pub has_a_next: bool,
    pub has_a_previous: bool,
    pub timeline: Option<Timeline>,
}

#[derive(Clone, Debug)]
pub struct Players {
    asks: Sender<Ask>,
}

#[derive(Debug)]
enum Ask {
    Do(Play, Option<String>),
    Seek(String, Duration),
    Changed,
    Answered(String, Answer),
    Lost,
}

#[derive(Debug)]
enum Answer {
    Told(Option<Box<Playing>>),
    Nothing,
}

#[derive(Debug, Default)]
struct Roster(BTreeMap<String, Sought>);

#[derive(Debug, Default)]
struct Sought {
    playing: Option<Playing>,
    is_awaited: bool,
    is_outdated: bool,
    patience: Patience,
    left_until: Option<Instant>,
}

impl Players {
    pub fn watched(told: impl Fn(Vec<Playing>) -> bool + Send + 'static) -> Self {
        Self::on(None, told)
    }

    fn on(address: Option<String>, told: impl Fn(Vec<Playing>) -> bool + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let players = Self { asks: asks.clone() };

        thread::spawn(move || keep_up(address.as_deref(), &asks, &asked, &told));
        players
    }

    pub fn play(&self, play: Play) {
        let _ = self.asks.send(Ask::Do(play, None));
    }

    pub fn play_on(&self, player: String, play: Play) {
        let _ = self.asks.send(Ask::Do(play, Some(player)));
    }

    pub fn seek(&self, player: String, to: Duration) {
        let _ = self.asks.send(Ask::Seek(player, to));
    }

    pub fn look(&self) {
        let _ = self.asks.send(Ask::Changed);
    }
}

impl Timeline {
    pub fn of(length: Duration, stood_at: Duration, since: Instant, track: Option<&str>) -> Self {
        Self {
            length,
            stood_at: stood_at.min(length),
            since,
            thousandths: USUAL_RATE,
            track: track.and_then(|track| OwnedObjectPath::try_from(track).ok()),
        }
    }

    pub const fn since(&self) -> Instant {
        self.since
    }

    pub const fn can_be_dragged(&self) -> bool {
        self.track.is_some()
    }

    pub fn at(&self, now: Instant, is_playing: bool) -> Duration {
        if !is_playing {
            return self.stood_at;
        }

        let gone = now.saturating_duration_since(self.since);
        let played = gone.saturating_mul(self.thousandths) / USUAL_RATE;

        self.stood_at.saturating_add(played).min(self.length)
    }

    pub fn moved_to(&self, to: Duration, now: Instant) -> Self {
        Self {
            stood_at: to.min(self.length),
            since: now,
            ..self.clone()
        }
    }

    fn read(said: &Said, about: &Said, now: Instant) -> Option<Self> {
        const LONGEST: Duration = Duration::from_secs(100 * 60 * 60);
        const FASTEST: f64 = 16.0;

        let micros = |said: &Said, key: &str| {
            taken::<i64>(said, key)
                .and_then(|micros| u64::try_from(micros).ok())
                .or_else(|| taken::<u64>(said, key))
                .map(Duration::from_micros)
        };
        let length = micros(about, "mpris:length")
            .filter(|length| !length.is_zero() && *length <= LONGEST)?;
        let rate = taken::<f64>(said, "Rate")
            .filter(|rate| rate.is_finite() && *rate > 0.0)
            .unwrap_or(1.0)
            .min(FASTEST);
        let can_seek =
            taken(said, "CanSeek").unwrap_or(false) && taken(said, "CanControl").unwrap_or(true);
        let track = taken::<OwnedObjectPath>(about, "mpris:trackid")
            .or_else(|| {
                let written: String = taken(about, "mpris:trackid")?;

                OwnedObjectPath::try_from(written).ok()
            })
            .filter(|track| can_seek && track.as_str() != NO_TRACK);

        Some(Self {
            length,
            stood_at: micros(said, "Position").unwrap_or_default().min(length),
            since: now,
            thousandths: (rate * f64::from(USUAL_RATE)).round() as u32,
            track,
        })
    }
}

impl Play {
    const fn method(self) -> &'static str {
        match self {
            Self::PlayOrPause => "PlayPause",
            Self::Stop => "Stop",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Pause => "Pause",
            Self::GoOn => "Play",
        }
    }
}

impl Roster {
    fn who_is_asked(&mut self, mut names: Vec<String>, now: Instant) -> Vec<String> {
        self.0.retain(|name, _| names.contains(name));

        for sought in self.0.values_mut() {
            sought.left_until = sought.left_until.filter(|until| *until > now);
        }

        names.retain(|name| {
            self.0
                .get(name)
                .is_none_or(|sought| sought.left_until.is_none())
        });
        names.sort_by_key(|name| {
            let sought = self.0.get(name);

            (
                !sought.is_some_and(|sought| sought.is_awaited),
                !sought.is_some_and(|sought| sought.playing.is_some()),
            )
        });

        for name in names.iter().skip(MOST_PLAYERS) {
            if let Some(sought) = self.0.get_mut(name) {
                sought.playing = None;
            }
        }

        names.truncate(MOST_PLAYERS);
        names.retain(|name| {
            let sought = self.0.entry(name.clone()).or_default();

            sought.is_outdated = sought.is_awaited;

            !mem::replace(&mut sought.is_awaited, true)
        });
        names
    }

    fn is_to_be_asked_again(&mut self, player: &str, answer: Answer, now: Instant) -> bool {
        let Some(sought) = self.0.get_mut(player) else {
            return false;
        };
        let is_outdated = mem::take(&mut sought.is_outdated);

        sought.is_awaited = false;

        match answer {
            Answer::Told(playing) => {
                sought.playing = playing.map(|playing| *playing);
                sought.patience = Patience::default();
                sought.is_awaited = is_outdated;
                is_outdated
            }

            Answer::Nothing => {
                sought.playing = None;
                sought.left_until = Some(now + sought.patience.waits());
                false
            }
        }
    }

    fn next_due(&self) -> Option<Instant> {
        self.0.values().filter_map(|sought| sought.left_until).min()
    }

    fn all(&self) -> Vec<Playing> {
        let mut all: Vec<Playing> = self
            .0
            .values()
            .filter_map(|sought| sought.playing.clone())
            .collect();

        all.sort_by_key(|playing| !playing.is_playing);
        all
    }
}

impl Playing {
    fn of(player: &str, itself: &Said, said: &Said) -> Option<Self> {
        let about: Said = taken(said, "Metadata").unwrap_or_default();
        let status: String = taken(said, "PlaybackStatus")?;
        let text = |said: &Said, key: &str| {
            taken::<String>(said, key)
                .filter(|text| !text.trim().is_empty())
                .map(shortened)
        };
        let by: Vec<String> = taken(&about, "xesam:artist").unwrap_or_default();
        let program = text(itself, "Identity")
            .unwrap_or_else(|| player.trim_start_matches(FIRST_PART).to_owned());

        (status != "Stopped").then(|| Self {
            player: player.to_owned(),
            icon: text(itself, "DesktopEntry"),
            title: text(&about, "xesam:title").unwrap_or_else(|| program.clone()),
            program,
            by: shortened(by.join(", ")),
            cover: taken::<String>(&about, "mpris:artUrl")
                .and_then(|cover| Some(plain(cover.strip_prefix("file://")?))),
            is_playing: status == "Playing",
            has_a_next: taken(said, "CanGoNext").unwrap_or(false),
            has_a_previous: taken(said, "CanGoPrevious").unwrap_or(false),
            timeline: Timeline::read(said, &about, Instant::now()),
        })
    }
}

fn keep_up(
    address: Option<&str>,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: &impl Fn(Vec<Playing>) -> bool,
) {
    const LONGEST_ANSWER: Duration = Duration::from_secs(2);

    let mut patience = Patience::default();

    loop {
        let builder = address.map_or_else(Builder::session, Builder::address);
        let reached = block_on(builder.method_timeout(LONGEST_ANSWER).build());

        if let Ok(connection) = reached {
            let (hears, heard_on) = (asks.clone(), connection.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&heard_on, &hears));
                let _ = hears.send(Ask::Lost);
            });

            if !follow(&connection, asks, asked, told) {
                return;
            }
        }

        if !told(Vec::new()) {
            return;
        }

        thread::sleep(patience.waits());
    }
}

fn follow(
    connection: &Connection,
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: &impl Fn(Vec<Playing>) -> bool,
) -> bool {
    const AT_REST: Duration = Duration::from_millis(50);

    let mut roster = Roster::default();
    let mut known = Vec::new();
    let mut looks_at = Some(Instant::now());

    loop {
        let first = match looks_at.into_iter().chain(roster.next_due()).min() {
            Some(due) => asked.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => asked.recv().map_err(RecvTimeoutError::from),
        };
        let first = match first {
            Ok(first) => Some(first),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return false,
        };

        let mut heard = first
            .into_iter()
            .chain(asked.try_iter())
            .collect::<Vec<_>>()
            .into_iter();

        while let Some(ask) = heard.next() {
            match ask {
                Ask::Lost => return true,

                Ask::Changed => {
                    looks_at.get_or_insert_with(|| Instant::now() + AT_REST);
                }

                Ask::Answered(player, answer) => {
                    if roster.is_to_be_asked_again(&player, answer, Instant::now()) {
                        ask_aside(connection, asks, player);
                    }
                }

                Ask::Seek(player, to) => {
                    let track = known
                        .iter()
                        .find(|playing: &&Playing| playing.player == player)
                        .and_then(|playing| playing.timeline.as_ref()?.track.as_ref());

                    let is_overtaken = heard
                        .as_slice()
                        .iter()
                        .any(|later| matches!(later, Ask::Seek(of, _) if *of == player));

                    if let Some(track) = track.filter(|_| !is_overtaken) {
                        let _ = block_on(set_position(connection, &player, track, to));
                    }
                }

                Ask::Do(play, player) => {
                    let player =
                        player.or_else(|| known.first().map(|playing| playing.player.clone()));

                    if let Some(player) = player {
                        let _ = block_on(tell(connection, &player, play.method(), &()));
                    }
                }
            }
        }

        let now = Instant::now();
        let is_due = looks_at
            .into_iter()
            .chain(roster.next_due())
            .any(|due| due <= now);

        if is_due {
            looks_at = None;

            let names = block_on(players_on(connection)).unwrap_or_default();

            for player in roster.who_is_asked(names, now) {
                ask_aside(connection, asks, player);
            }
        }

        let all = roster.all();

        if all != known && !told(all.clone()) {
            return false;
        }

        known = all;
    }
}

fn ask_aside(connection: &Connection, asks: &Sender<Ask>, player: String) {
    let (connection, asks) = (connection.clone(), asks.clone());

    thread::spawn(move || {
        let answer = block_on(answer_of(&connection, &player));

        let _ = asks.send(Ask::Answered(player, answer));
    });
}

async fn tell(
    connection: &Connection,
    player: &str,
    method: &str,
    with: &(impl serde::Serialize + zbus::DynamicType),
) -> zbus::Result<()> {
    let call = Message::method_call(AT, method)
        .destination(player)
        .interface(PLAYER)
        .with_flags(Flags::NO_REPLY_EXPECTED)
        .build(with)?;

    connection.send(&call).await
}

async fn set_position(
    connection: &Connection,
    player: &str,
    track: &OwnedObjectPath,
    to: Duration,
) -> zbus::Result<()> {
    let micros = i64::try_from(to.as_micros()).unwrap_or(i64::MAX);

    tell(connection, player, "SetPosition", &(track, micros)).await
}

async fn players_on(connection: &Connection) -> zbus::Result<Vec<String>> {
    let names = DBusProxy::new(connection).await?.list_names().await?;

    Ok(names
        .into_iter()
        .map(|name| name.as_str().to_owned())
        .filter(|name| name.starts_with(FIRST_PART) && !name.ends_with(".playerctld"))
        .collect())
}

async fn answer_of(connection: &Connection, player: &str) -> Answer {
    let said = match said_of(connection, player, PLAYER).await {
        Ok(said) => said,

        Err(zbus::Error::InputOutput(error)) if error.kind() == ErrorKind::TimedOut => {
            return Answer::Nothing;
        }

        Err(_) => return Answer::Told(None),
    };
    let itself = said_of(connection, player, ITSELF)
        .await
        .unwrap_or_default();

    let mut playing = Playing::of(player, &itself, &said);

    if let Some(playing) = &mut playing {
        playing.cover = playing.cover.take().filter(|cover| may_be_shown(cover));
    }

    Answer::Told(playing.map(Box::new))
}

async fn said_of(connection: &Connection, player: &str, of: &str) -> zbus::Result<Said> {
    connection
        .call_method(Some(player), AT, Some(PROPERTIES), "GetAll", &(of,))
        .await?
        .body()
        .deserialize()
}

async fn listen(connection: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(PROPERTIES)
        .path(OwnedObjectPath::try_from(AT)?)
        .build()?;
    let owned = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg0ns(ITSELF)
        .build()?;

    let sought = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(PLAYER)
        .member("Seeked")
        .path(OwnedObjectPath::try_from(AT)?)
        .build()?;

    let ears = Ears::open(connection, [changed, owned, sought]).await?;

    if asks.send(Ask::Changed).is_ok() {
        ears.hear(|_| asks.send(Ask::Changed).is_ok()).await;
    }

    Ok(())
}

fn shortened(text: String) -> String {
    const LONGEST: usize = 300;

    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

fn may_be_shown(cover: &str) -> bool {
    let places = ["HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR", "TMPDIR"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .chain(["/tmp", "/var/tmp", "/dev/shm", "/usr/share"].map(PathBuf::from))
        .filter(|place| place.is_absolute() && place.parent().is_some());

    lies_in(Path::new(cover), places)
}

fn lies_in(cover: &Path, places: impl IntoIterator<Item = PathBuf>) -> bool {
    const LARGEST: u64 = 16 << 20;

    let goes_up = cover.components().any(|part| part == Component::ParentDir);

    if !cover.is_absolute() || goes_up {
        return false;
    }

    let Ok(real) = fs::canonicalize(cover) else {
        return false;
    };
    let is_small = fs::metadata(&real).is_ok_and(|told| told.is_file() && told.len() <= LARGEST);

    is_small
        && places
            .into_iter()
            .filter_map(|place| fs::canonicalize(place).ok())
            .any(|place| real.starts_with(place))
}

fn plain(url: &str) -> String {
    let mut bytes = Vec::with_capacity(url.len());
    let mut rest = url.bytes();

    while let Some(byte) = rest.next() {
        let told = (byte == b'%')
            .then(|| url.get(url.len() - rest.len()..url.len() - rest.len() + 2))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());

        if let Some(told) = told {
            bytes.push(told);
            rest.next();
            rest.next();
        } else {
            bytes.push(byte);
        }
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env, fs,
        os::unix::net::UnixStream,
        path::PathBuf,
        process, slice,
        sync::mpsc::{Receiver, Sender, channel},
        thread,
        time::{Duration, Instant},
    };

    use zbus::{
        Connection, Guid, OwnedObjectPath, Variant, block_on, connection::Builder, interface,
    };

    use super::{
        AT, Answer, Play, Players, Playing, Roster, Said, Timeline, lies_in, plain, set_position,
        shortened,
    };
    use crate::private_bus::Bus;

    struct Music(Sender<()>);

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Music {
        fn play_pause(&self) {
            let _ = self.0.send(());
        }

        #[zbus(property)]
        fn playback_status(&self) -> String {
            "Playing".to_owned()
        }
    }

    fn music(bus: &Bus, name: &str) -> (Connection, Receiver<()>) {
        let (pressed, presses) = channel();
        let connection = bus.joined();

        block_on(connection.object_server().at(AT, Music(pressed))).unwrap();
        block_on(connection.request_name(name)).unwrap();

        (connection, presses)
    }

    fn hung(bus: &Bus, name: &str) -> Connection {
        let connection = bus.joined();

        block_on(connection.request_name(name)).unwrap();

        connection
    }

    fn watched(bus: &Bus) -> (Players, Receiver<Vec<Playing>>) {
        let (tells, told) = channel();
        let players = Players::on(Some(bus.address.clone()), move |all| {
            tells.send(all).is_ok()
        });

        (players, told)
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_player_that_hangs_holds_up_neither_what_is_shown_nor_a_press() {
        const SOON: Duration = Duration::from_secs(1);

        let bus = Bus::new("playing-hung");
        let _hung = hung(&bus, "org.mpris.MediaPlayer2.hung");
        let (_music, presses) = music(&bus, "org.mpris.MediaPlayer2.music");

        let (players, told) = watched(&bus);
        let shown = told.recv_timeout(SOON).unwrap();

        assert_eq!(shown.len(), 1);

        players.look();
        thread::sleep(SOON / 4);
        players.play(Play::PlayOrPause);

        assert_eq!(presses.recv_timeout(SOON), Ok(()));
    }

    fn named(numbers: impl Iterator<Item = usize>) -> Vec<String> {
        numbers
            .map(|number| format!("org.mpris.MediaPlayer2.n{number:02}"))
            .collect()
    }

    #[test]
    fn no_more_players_are_asked_at_once_than_are_shown() {
        let mut roster = Roster::default();
        let now = Instant::now();

        assert_eq!(roster.who_is_asked(named(0..20), now), named(0..8));
        assert_eq!(roster.who_is_asked(named(0..20), now), Vec::<String>::new());
    }

    #[test]
    fn a_player_that_did_not_answer_is_left_for_ever_longer() {
        let mut roster = Roster::default();
        let [hung] = named(0..1).try_into().unwrap();
        let mut now = Instant::now();

        for wait in [1, 2, 4].map(Duration::from_secs) {
            assert_eq!(
                roster.who_is_asked(vec![hung.clone()], now),
                slice::from_ref(&hung)
            );
            assert!(!roster.is_to_be_asked_again(&hung, Answer::Nothing, now));
            assert_eq!(roster.next_due(), Some(now + wait));
            assert!(
                roster
                    .who_is_asked(vec![hung.clone()], now + wait / 2)
                    .is_empty()
            );

            now += wait;
        }
    }

    #[test]
    fn what_changes_while_a_player_is_asked_is_asked_for_once_more() {
        let mut roster = Roster::default();
        let [player] = named(0..1).try_into().unwrap();
        let now = Instant::now();

        roster.who_is_asked(vec![player.clone()], now);
        roster.who_is_asked(vec![player.clone()], now);

        assert!(roster.is_to_be_asked_again(&player, Answer::Told(None), now));
        assert!(!roster.is_to_be_asked_again(&player, Answer::Told(None), now));
    }

    struct Player(Sender<(String, i64)>);

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Player {
        fn set_position(&self, track: OwnedObjectPath, position: i64) {
            let _ = self.0.send((track.as_str().to_owned(), position));
        }
    }

    #[test]
    fn a_dragged_position_is_told_to_the_player_with_the_track_it_was_dragged_on() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (done, heard) = channel();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(AT, Player(done));

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();
        let track = OwnedObjectPath::try_from("/track/1").unwrap();

        block_on(set_position(
            &client,
            "org.mpris.MediaPlayer2.music",
            &track,
            Duration::from_secs(90),
        ))
        .unwrap();

        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)),
            Ok(("/track/1".to_owned(), 90_000_000))
        );
    }

    fn said(said: Vec<(&str, Variant<'static>)>) -> Said {
        said.into_iter()
            .map(|(key, value)| (key.to_owned(), value.try_to_owned().unwrap()))
            .collect()
    }

    #[test]
    fn what_plays_is_told_with_who_plays_it() {
        let about: HashMap<String, Variant<'static>> = HashMap::from([
            ("xesam:title".to_owned(), "Volare".into()),
            (
                "xesam:artist".to_owned(),
                vec!["One".to_owned(), "Two".to_owned()].into(),
            ),
            ("mpris:artUrl".to_owned(), "file:///tmp/a%20b.png".into()),
        ]);
        let player = |status: &'static str| {
            said(vec![
                ("PlaybackStatus", status.into()),
                ("CanGoNext", true.into()),
                ("Metadata", about.clone().into()),
            ])
        };
        let itself = said(vec![("Identity", "Music".into())]);

        let playing =
            Playing::of("org.mpris.MediaPlayer2.music", &itself, &player("Playing")).unwrap();

        assert_eq!(playing.program, "Music");
        assert_eq!(playing.title, "Volare");
        assert_eq!(playing.by, "One, Two");
        assert_eq!(playing.cover.as_deref(), Some("/tmp/a b.png"));
        assert!(playing.is_playing && playing.has_a_next && !playing.has_a_previous);

        assert!(
            !Playing::of("a", &itself, &player("Paused"))
                .unwrap()
                .is_playing
        );
        assert_eq!(Playing::of("a", &itself, &player("Stopped")), None);
    }

    #[test]
    fn what_is_played_moves_on_while_it_plays_and_never_past_its_end() {
        let since = Instant::now();
        let timeline = Timeline::of(
            Duration::from_secs(247),
            Duration::from_secs(102),
            since,
            None,
        );
        let later = since + Duration::from_secs(10);
        let much_later = since + Duration::from_secs(1000);

        assert_eq!(timeline.at(later, true), Duration::from_secs(112));
        assert_eq!(timeline.at(later, false), Duration::from_secs(102));
        assert_eq!(timeline.at(much_later, true), Duration::from_secs(247));
        assert_eq!(
            timeline
                .moved_to(Duration::from_secs(9999), later)
                .at(later, false),
            Duration::from_secs(247)
        );
    }

    #[test]
    fn only_a_track_that_has_a_name_and_may_be_sought_is_dragged() {
        let about = |track: &'static str, length: i64| -> Said {
            said(vec![
                ("mpris:trackid", track.into()),
                ("mpris:length", length.into()),
            ])
        };
        let player = |can_seek: bool| {
            said(vec![
                ("CanSeek", can_seek.into()),
                ("Position", 5_000_000_i64.into()),
            ])
        };
        let read =
            |about: &Said, can_seek| Timeline::read(&player(can_seek), about, Instant::now());

        let sought = read(&about("/track/1", 60_000_000), true).unwrap();

        assert!(sought.can_be_dragged());
        assert_eq!(sought.length, Duration::from_secs(60));
        assert!(
            !read(&about("/track/1", 60_000_000), false)
                .unwrap()
                .can_be_dragged()
        );
        assert!(
            !read(&about(super::NO_TRACK, 60_000_000), true)
                .unwrap()
                .can_be_dragged()
        );
        assert_eq!(read(&about("/track/1", -4), true), None);
        assert_eq!(read(&about("/track/1", i64::MAX), true), None);
    }

    #[test]
    fn a_cover_is_shown_only_from_places_where_covers_lie_and_no_larger_than_one_may_be() {
        let folder = env::temp_dir().join(format!("vde-covers-{}", process::id()));
        let allowed = folder.join("cache");
        let forbidden = folder.join("elsewhere");

        fs::create_dir_all(&allowed).unwrap();
        fs::create_dir_all(&forbidden).unwrap();
        fs::write(allowed.join("cover"), "picture").unwrap();
        fs::write(forbidden.join("cover"), "picture").unwrap();
        fs::File::create(allowed.join("huge"))
            .unwrap()
            .set_len(64 << 20)
            .unwrap();
        std::os::unix::fs::symlink(forbidden.join("cover"), allowed.join("link")).unwrap();

        let shown = |path: PathBuf| lies_in(&path, [allowed.clone()]);

        assert!(shown(allowed.join("cover")));
        assert!(!shown(forbidden.join("cover")));
        assert!(!shown(allowed.join("link")));
        assert!(!shown(allowed.join("../elsewhere/cover")));
        assert!(!shown(allowed.join("huge")));
        assert!(!shown(allowed.clone()));
        assert!(!shown(PathBuf::from("cover")));

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_a_player_calls_something_is_never_longer_than_a_line_or_two() {
        assert_eq!(shortened("é".repeat(10_000)).chars().count(), 300);
        assert_eq!(shortened("short".to_owned()), "short");
    }

    #[test]
    fn a_place_is_read_out_of_what_is_written_for_the_web() {
        assert_eq!(plain("/a%20b%C3%A9"), "/a bé");
        assert_eq!(plain("/100%"), "/100%");
        assert_eq!(plain("/5%zz"), "/5%zz");
    }
}
