use std::{collections::HashMap, future::ready, sync::Arc};

use parking_lot::Mutex;
use vde_config::{Settings, Watch};
use vde_programs::Beginners;
use vde_work::Asked;
use zbus::{
    Connection, ObjectPath, ObjectServer, OwnedObjectPath, OwnedVariant, block_on,
    connection::Builder, fdo::RequestNameFlags, interface, message::Header,
};

use crate::{
    asker::is_the_portal,
    awake::{
        self, Inhibit, Keeper, POWER, POWER_AT, PowerManagement, SAVER, SAVER_AT, ScreenSaver,
    },
    background::{Background, Windows},
    clipboard::Clipboard,
    controlling::RemoteDesktop,
    error::{Error, Result},
    files::{self, How, Options, Results},
    hands::Tools,
    keys::{Given, GlobalShortcuts, Keys},
    leave,
    looks::{self, Changed, Looks},
    mice::Mice,
    notification::{self, Notification, Posted},
    pads::Pads,
    power::Power,
    reading::Reading,
    refusals::Refusals,
    seeing::Sight,
    sending::InputCapture,
    sharing::{ScreenCast, Sessions},
    shots::{self, Shot},
    shown::{FileManager, MANAGER, MANAGER_AT},
    wall,
    wanting::Wants,
    wishes::{self, Wishes},
};

const NAME: &str = "org.freedesktop.impl.portal.desktop.vde";
pub const PLACE: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";

struct Told {
    wishes: Arc<Mutex<Wishes>>,
}

struct FileChooser;

struct Screenshot;

struct Access;

struct AppChooser;

struct Wallpaper;

struct Request {
    asked: Asked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Answered {
    Chosen = 0,
    Cancelled = 1,
    Failed = 2,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(
        &self,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) {
        if !is_the_portal(bus, &header).await {
            return;
        }

        self.asked.stop();
    }
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Told {
    fn read_all(
        &self,
        namespaces: Vec<String>,
    ) -> HashMap<&'static str, HashMap<&'static str, OwnedVariant>> {
        self.wishes
            .lock()
            .iter()
            .filter(|(namespace, _)| wishes::is_asked_for(namespace, &namespaces))
            .map(|(namespace, wishes)| {
                let wishes = wishes
                    .iter()
                    .filter_map(|(key, wish)| {
                        Some((*key, OwnedVariant::try_from(wish.variant()).ok()?))
                    })
                    .collect();

                (*namespace, wishes)
            })
            .collect()
    }

    fn read(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedVariant> {
        self.wishes
            .lock()
            .get(namespace)
            .and_then(|wishes| wishes.get(key))
            .and_then(|wish| OwnedVariant::try_from(wish.variant()).ok())
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("{namespace} has no {key}")))
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        chosen(server, handle, How::Open, title, parent_window, options).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        chosen(server, handle, How::Save, title, parent_window, options).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        chosen(
            server,
            handle,
            How::SaveSeveral,
            title,
            parent_window,
            options,
        )
        .await
    }
}

#[interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl Screenshot {
    #[allow(clippy::too_many_arguments)]
    async fn screenshot(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        taken(server, handle, Shot::wanted(&options)).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn pick_color(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        _options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> (u32, Results) {
        if !is_the_portal(bus, &header).await {
            return (Answered::Failed as u32, Results::new());
        }

        taken(server, handle, Shot::Colour).await
    }

    #[zbus(property)]
    fn available_targets(&self) -> u32 {
        shots::TARGETS
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        3
    }
}

#[interface(name = "org.freedesktop.impl.portal.Access")]
impl Access {
    #[allow(clippy::too_many_arguments)]
    async fn access_dialog(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        subtitle: String,
        body: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        let asked = leave::to_do(title, subtitle, body, &options);
        let done = done_in_turn(server, handle, move |closed| asked.put(closed));

        answered(done.await.map(|granted| granted.map(leave::told)))
    }
}

#[interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl AppChooser {
    async fn choose_application(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        choices: Vec<String>,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        let last = files::said(&options, "last_choice");
        let done = done_in_turn(server, handle, move |closed| {
            leave::program_for_it(choices, last, closed)
        });

        answered(done.await)
    }

    fn update_choices(&self, _handle: OwnedObjectPath, _choices: Vec<String>) {}

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

#[interface(name = "org.freedesktop.impl.portal.Wallpaper")]
impl Wallpaper {
    #[zbus(name = "SetWallpaperURI")]
    #[allow(clippy::too_many_arguments)]
    async fn set_wallpaper_uri(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        uri: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] bus: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> u32 {
        if !is_the_portal(bus, &header).await {
            return Answered::Failed as u32;
        }

        let is_for_the_lock =
            files::said::<String>(&options, "set-on").is_some_and(|place| place == "lockscreen");

        if is_for_the_lock {
            return Answered::Failed as u32;
        }

        let done = async {
            let picture = smol::unblock(move || wall::picture_at(&uri)).await?;
            let shown = picture.clone();
            let is_allowed = wall::is_allowed_already(&options);

            wall::kept_once_wanted(
                server,
                handle,
                move |closed| Ok(is_allowed || wall::is_wanted(&app_id, &shown, closed)?),
                move || wall::hung(&picture),
            )
            .await
        };

        answered(done.await.map(|is_hung| is_hung.then(Results::new))).0
    }
}

pub fn answered(
    done: std::result::Result<Option<Results>, impl std::error::Error>,
) -> (u32, Results) {
    match done {
        Ok(Some(results)) => (Answered::Chosen as u32, results),
        Ok(None) => (Answered::Cancelled as u32, Results::new()),

        Err(error) => {
            eprintln!("vde-portal: nobody could be asked: {error}");
            (Answered::Failed as u32, Results::new())
        }
    }
}

pub async fn done_in_turn<T: Send + 'static>(
    server: &ObjectServer,
    handle: OwnedObjectPath,
    work: impl FnOnce(&Asked) -> T + Send + 'static,
) -> T {
    static TURN: smol::lock::Mutex<()> = smol::lock::Mutex::new(());

    done_after(TURN.lock(), server, handle, work).await
}

async fn done_unless_closed<T: Send + 'static>(
    server: &ObjectServer,
    handle: OwnedObjectPath,
    work: impl FnOnce(&Asked) -> T + Send + 'static,
) -> T {
    done_after(ready(()), server, handle, work).await
}

async fn done_after<T: Send + 'static>(
    turn: impl IntoFuture,
    server: &ObjectServer,
    handle: OwnedObjectPath,
    work: impl FnOnce(&Asked) -> T + Send + 'static,
) -> T {
    let asked = Asked::default();
    let handle: ObjectPath<'_> = handle.into();

    let _ = server
        .at(
            &handle,
            Request {
                asked: asked.clone(),
            },
        )
        .await;

    let turn = turn.await;
    let done = smol::unblock(move || work(&asked)).await;

    drop(turn);

    let _ = server.remove::<Request, _>(&handle).await;

    done
}

async fn taken(server: &ObjectServer, handle: OwnedObjectPath, shot: Shot) -> (u32, Results) {
    let done = done_in_turn(server, handle, move |asked| {
        let desk = vde_wayland::what_is_seen_with_panels().unwrap_or_default();

        shot.taken(&desk, asked)
    })
    .await;

    match done {
        Ok(Some(said)) => shot.told(&said).map_or_else(
            || (Answered::Cancelled as u32, Results::new()),
            |told| (Answered::Chosen as u32, told),
        ),
        Ok(None) => (Answered::Failed as u32, Results::new()),

        Err(error) => {
            eprintln!("vde-portal: no picture could be taken: {error}");
            (Answered::Failed as u32, Results::new())
        }
    }
}

async fn chosen(
    server: &ObjectServer,
    handle: OwnedObjectPath,
    how: How,
    title: String,
    parent: String,
    options: Options,
) -> (u32, Results) {
    let choosing = files::wanted(how, &title, &parent, &options);
    let (choosing, done) = done_unless_closed(server, handle, move |asked| {
        let done = choosing.put(asked);

        (choosing, done)
    })
    .await;

    answered(done.map(|chosen| chosen.map(|chosen| files::told(&chosen, &choosing, &options))))
}

fn served<'a>(
    builder: Builder<'a>,
    wishes: &Arc<Mutex<Wishes>>,
    keys: &Arc<Keys>,
    posted: &Arc<Posted>,
    background: Background,
) -> Builder<'a> {
    let told = Told {
        wishes: Arc::clone(wishes),
    };
    let sessions = Arc::<Sessions>::default();

    builder
        .serve_at(PLACE, told)
        .serve_at(PLACE, FileChooser)
        .serve_at(PLACE, Screenshot)
        .serve_at(PLACE, Access)
        .serve_at(PLACE, AppChooser)
        .serve_at(PLACE, Wallpaper)
        .serve_at(PLACE, ScreenCast(Arc::clone(&sessions)))
        .serve_at(PLACE, RemoteDesktop(Arc::clone(&sessions)))
        .serve_at(PLACE, InputCapture(Arc::clone(&sessions)))
        .serve_at(PLACE, Clipboard(sessions))
        .serve_at(PLACE, GlobalShortcuts(Arc::clone(keys)))
        .serve_at(PLACE, Notification(Arc::clone(posted)))
        .serve_at(PLACE, background)
}

pub fn offered(
    bus: Builder<'_>,
    keys: &Arc<Keys>,
    windows: &Windows,
) -> Result<(Connection, Arc<Mutex<Wishes>>)> {
    let settings = Settings::load().unwrap_or_default();
    let wishes = Arc::new(Mutex::new(wishes::of(&settings)));
    let posted = Posted::raising_windows();
    let background = Background::of(Beginners::of_the_person(), Arc::clone(windows));

    let not_offered = |source| Error::NotOffered {
        source: Box::new(source),
    };

    let bus =
        block_on(served(bus, &wishes, keys, &posted, background).build()).map_err(not_offered)?;

    block_on(bus.request_name_with_flags(NAME, RequestNameFlags::empty())).map_err(not_offered)?;

    notification::listens(&bus, &posted)?;
    Ok((bus, wishes))
}

pub async fn shows_files(bus: &Connection) -> Result<()> {
    bus.object_server()
        .at(MANAGER_AT, FileManager)
        .await
        .map_err(|source| Error::NotOffered {
            source: Box::new(source),
        })?;
    answers_to(bus, MANAGER).await;
    Ok(())
}

async fn answers_to(bus: &Connection, name: &'static str) {
    let taken = bus.request_name_with_flags(name, RequestNameFlags::DO_NOT_QUEUE);

    if let Err(error) = taken.await {
        eprintln!("vde-portal: {name} is answered by another: {error}");
    }
}

pub async fn keeps_awake(bus: &Connection) -> Result<Arc<Keeper>> {
    let keeper = Arc::<Keeper>::default();
    let server = bus.object_server();
    let not_offered = |source| Error::NotOffered {
        source: Box::new(source),
    };

    for place in SAVER_AT {
        server
            .at(place, ScreenSaver(Arc::clone(&keeper)))
            .await
            .map_err(not_offered)?;
    }

    server
        .at(POWER_AT, PowerManagement(Arc::clone(&keeper)))
        .await
        .map_err(not_offered)?;
    server
        .at(PLACE, Inhibit(Arc::clone(&keeper)))
        .await
        .map_err(not_offered)?;
    awake::tells_of_the_lock(bus, &keeper);
    Arc::clone(&keeper).works();

    for name in [SAVER, POWER] {
        answers_to(bus, name).await;
    }

    Ok(keeper)
}

pub fn dresses_others(looks: &mut Option<Looks>, settings: &Settings) -> Vec<Changed> {
    let followed = looks
        .as_mut()
        .map_or_else(|| Ok(Vec::new()), |looks| looks.follow(settings));

    followed.unwrap_or_else(|error| {
        eprintln!("vde-portal: programs of others keep the colours they have: {error}");
        Vec::new()
    })
}

pub fn tells_of_changes(
    bus: &Connection,
    wishes: &Mutex<Wishes>,
    keys: &Keys,
    mut looks: Option<Looks>,
    power: &Power,
    (sight, refusals, wants, reading, mice, pads): (
        &Sight,
        &Refusals,
        &Wants,
        &Arc<Reading>,
        &Mice,
        &Pads,
    ),
) -> Result<()> {
    let watch = Watch::new().map_err(|source| Error::NotWatched { source })?;
    let initial = Settings::load().unwrap_or_default();
    let mut bound = Given::from(&initial);
    let mut rest = initial.rest;
    let tools = Tools::default();

    loop {
        let settings = Settings::load();

        if let Ok(settings) = &settings {
            settings.speak();

            let given = Given::from(settings);

            keys.changed(&bound, &given, bus);
            bound = given;
            sight.settled(&settings.captures);
            refusals.settled(&settings.powers);
            reading.settled(settings.ease.reads_the_screen);
            mice.settled(&settings.mice);
            tools.settled(&settings.ease);
            settles_who_may_control_and_take_the_input(bus, settings);
            wants.settled(&settings.powers);
            pads.settled(&settings.gamepads, &settings.macros);

            if settings.rest != rest {
                rest = settings.rest.clone();
                power.settled(rest.clone());
            }
        }

        let changed = settings
            .as_ref()
            .map(|settings| dresses_others(&mut looks, settings))
            .unwrap_or_default();
        let after =
            settings.map_or_else(|_| wishes.lock().clone(), |settings| wishes::of(&settings));
        let before = std::mem::replace(&mut *wishes.lock(), after.clone());

        for (namespace, key, wish) in wishes::changed(&before, &after) {
            let _ = block_on(bus.emit_signal(
                None::<&str>,
                PLACE,
                SETTINGS,
                "SettingChanged",
                &(namespace, key, wish.variant()),
            ));
        }

        block_on(looks::tell_kde(bus, &changed));

        watch
            .wait()
            .map_err(|source| Error::NotWatched { source })?;
    }
}

fn settles_who_may_control_and_take_the_input(bus: &Connection, settings: &Settings) {
    let served = block_on(bus.object_server().interface::<_, InputCapture>(PLACE));

    if let Ok(served) = served {
        let sessions = block_on(async { Arc::clone(&served.get().await.0) });

        sessions.settled_who_may_take_the_input(&settings.input_capture, bus);
        sessions.settled_who_may_control(&settings.remote_control, bus);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        os::unix::net::UnixStream,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_config::Settings;
    use zbus::{
        Connection, Guid, ObjectPath, OwnedVariant, Variant, block_on, connection::Builder,
        object_server::Interface,
    };

    use super::{
        Background, Inhibit, Keys, NAME, PLACE, Posted, Request, SETTINGS, Windows, offered, served,
    };
    use crate::{reading::tests::Daemon, strangers, wishes};

    fn reached() -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();
            let wishes = Arc::new(Mutex::new(wishes::of(&Settings::default())));

            let served = served(
                builder,
                &wishes,
                &Arc::default(),
                &Posted::new(|_| {}),
                Background::of(None, Windows::default()),
            );

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_second_desktop_answers_programs_only_once_the_first_is_gone() {
        let daemon = Daemon::started("second");
        let opened = || {
            let bus = Builder::address(daemon.address.as_str());

            offered(bus, &Arc::<Keys>::default(), &Windows::default())
                .unwrap()
                .0
        };
        let asks = daemon.joined();
        let answers = || {
            let owner = asks.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &NAME,
            );

            block_on(owner)
                .ok()
                .and_then(|owner| owner.body().deserialize::<String>().ok())
        };
        let name_of = |bus: &Connection| bus.unique_name().map(ToString::to_string);

        let first = opened();
        let second = opened();

        assert_eq!(answers(), name_of(&first));

        block_on(first.close()).unwrap();

        let until = Instant::now() + Duration::from_secs(10);

        while answers() != name_of(&second) {
            assert!(Instant::now() < until, "nobody answers");

            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn only_the_portal_hangs_a_wallpaper_as_it_asked_already() {
        let (client, _server) = reached();
        let handle = ObjectPath::try_from("/request/one").unwrap();
        let said = (
            handle,
            "org.example.Mail",
            "",
            "file:///nowhere.png",
            HashMap::<&str, Variant<'_>>::new(),
        );

        let answer = strangers::asked_by(
            &client,
            ":1.66",
            (
                PLACE,
                "org.freedesktop.impl.portal.Wallpaper",
                "SetWallpaperURI",
            ),
            &said,
        );

        assert_eq!(answer.body().deserialize::<u32>().unwrap(), 2);
    }

    #[test]
    fn only_the_portal_closes_a_request() {
        const HANDLE: &str = "/org/freedesktop/portal/desktop/request/1_1/ask";
        const CLOSE: (&str, &str, &str) = (HANDLE, "org.freedesktop.impl.portal.Request", "Close");

        let (client, server) = reached();
        let asked = vde_work::Asked::default();

        block_on(server.object_server().at(
            HANDLE,
            Request {
                asked: asked.clone(),
            },
        ))
        .unwrap();

        strangers::asked_by(&client, ":1.66", CLOSE, &());

        assert!(!asked.is_stopped());

        block_on(client.call_method(None::<&str>, CLOSE.0, Some(CLOSE.1), CLOSE.2, &())).unwrap();

        assert!(asked.is_stopped());
    }

    #[test]
    fn a_program_reads_that_the_desktop_is_dark() {
        let (client, _server) = reached();
        let read = |key: &str| {
            block_on(client.call_method(
                None::<&str>,
                PLACE,
                Some(SETTINGS),
                "Read",
                &(wishes::APPEARANCE, key),
            ))
        };
        let scheme: OwnedVariant = read("color-scheme").unwrap().body().deserialize().unwrap();

        assert_eq!(u32::try_from(scheme).unwrap(), 1);
        assert!(read("nothing").is_err());

        let all: HashMap<String, HashMap<String, OwnedVariant>> = block_on(client.call_method(
            None::<&str>,
            PLACE,
            Some(SETTINGS),
            "ReadAll",
            &(vec!["org.gnome.*"],),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

        assert_eq!(all.len(), 2);
        assert!(all[wishes::OF_WINDOWS].contains_key("button-layout"));
        assert!(all[wishes::INTERFACE].contains_key("font-name"));
    }

    #[test]
    fn every_portal_said_to_be_here_is_served_and_named_in_the_configuration() {
        const PORTAL: &str = include_str!("../../../packaging/vde.portal");
        const PREFERRED: &str = include_str!("../../../packaging/vde-portals.conf");

        let (client, _server) = reached();
        let seen: String = block_on(client.call_method(
            None::<&str>,
            PLACE,
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
        let listed: Vec<&str> = PORTAL
            .lines()
            .find_map(|line| line.strip_prefix("Interfaces="))
            .unwrap()
            .split(';')
            .collect();
        let apart = <Inhibit as Interface>::name();

        for interface in &listed {
            let is_served = seen.contains(&format!("<interface name=\"{interface}\">"));

            assert!(is_served || *interface == apart.as_str(), "{interface}");
        }

        for portal in ["Background", "Notification"] {
            let interface = format!("org.freedesktop.impl.portal.{portal}");

            assert!(listed.contains(&interface.as_str()), "{interface}");
            assert!(
                PREFERRED.contains(&format!("{interface}=vde\n")),
                "{interface}"
            );
        }
    }
}
