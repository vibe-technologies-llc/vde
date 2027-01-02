use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::{io::Errno, net::sockopt::socket_peercred};
use vde_config::Permitted;
use vde_input::Keys;
use vde_kin::{Kin, Names, Session, names_of};
use wayland_server::{Display, DisplayHandle};

use crate::{
    error::{Error, Result},
    shell::{Guest, Shell, Visitor},
    trouble::Trouble,
};

pub struct Wayland {
    pub shell: Shell,
    display: Display<Shell>,
    door: UnixListener,
    crowding: Trouble,
    session: Session,
}

impl Wayland {
    pub fn over(door: OwnedFd, keys: Keys, permitted: Permitted) -> Result<Self> {
        let door = UnixListener::from(door);
        let display = Display::new().map_err(|source| Error::NoDisplay { source })?;

        door.set_nonblocking(true)
            .map_err(|source| Error::Clients { source })?;

        Ok(Self {
            shell: Shell::new(display.handle(), keys, permitted)
                .map_err(|source| Error::Keymap { source })?,
            display,
            door,
            crowding: Trouble::default(),
            session: Session::of_this_process(),
        })
    }

    pub fn lets_in_again_at(&self, now: Duration) -> Option<Duration> {
        self.crowding.waits_until(now)
    }

    pub fn door(&self) -> BorrowedFd<'_> {
        self.door.as_fd()
    }

    pub fn clients(&self) -> BorrowedFd<'_> {
        self.display.as_fd()
    }

    pub fn let_in(&mut self, now: Duration) {
        let Self {
            shell,
            display,
            door,
            crowding,
            session,
        } = self;
        let mut handle = display.handle();

        let mut entered = let_in_through(&mut handle, door, |client| {
            shell.meets(who_is(session, client))
        });

        for gate in shell.gates() {
            entered = entered.and(let_in_through(&mut handle, gate.listener(), |_| {
                shell.meets(gate.visitor())
            }));
        }

        match entered {
            Ok(()) => {
                crowding.succeeded(now);
            }

            Err(error) => {
                if crowding.failed(now) {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "no more programs are let in for now, which is tried again"
                    );
                }
            }
        }
    }

    pub fn hear(&mut self) -> Result<()> {
        const SHARE_OF_A_TURN: Duration = Duration::from_millis(1);

        let until = Instant::now() + SHARE_OF_A_TURN;

        loop {
            let heard = self
                .display
                .dispatch_clients(&mut self.shell)
                .map_err(|source| Error::Clients { source })?;

            if heard == 0 || Instant::now() >= until {
                break;
            }
        }

        self.shell.answers_what_was_asked_of_colours();
        Ok(())
    }

    pub fn answer(&mut self) {
        if let Err(error) = self.display.flush_clients() {
            tracing::debug!(
                error = &error as &dyn std::error::Error,
                "a program was not answered"
            );
        }
    }
}

fn who_is(session: &mut Session, client: &UnixStream) -> Visitor {
    let kin = session.knows(client);
    let process = socket_peercred(client).ok().map(|peer| peer.pid);

    let stranger = (kin == Kin::Stranger).then_some(process).flatten();

    let Names { own, others } = stranger
        .map(|process| names_of(process.as_raw_pid().unsigned_abs()))
        .unwrap_or_default();

    Visitor {
        program: own,
        process,
        other_names: others,
        is_ours: kin != Kin::Stranger
            || stranger.is_some_and(|process| session.is_from_home(process)),
        ..Guest::from(kin).into()
    }
}

fn let_in_through(
    handle: &mut DisplayHandle,
    door: &UnixListener,
    mut who: impl FnMut(&UnixStream) -> Visitor,
) -> io::Result<()> {
    loop {
        let entered = door.accept().and_then(|(client, _)| {
            let visitor = who(&client);

            handle.insert_client(client, Arc::new(visitor))
        });

        match entered {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) if is_for_want_of_room(&error) => return Err(error),

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "a program was not let in"
                );
                return Ok(());
            }
        }
    }
}

fn is_for_want_of_room(error: &io::Error) -> bool {
    matches!(
        Errno::from_io_error(error),
        Some(Errno::MFILE | Errno::NFILE | Errno::NOMEM | Errno::NOBUFS)
    )
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        env, fs,
        io::{self, PipeWriter, Read, pipe},
        os::{
            fd::{AsFd, OwnedFd},
            unix::{
                fs::{MetadataExt, PermissionsExt},
                net::{UnixListener, UnixStream},
            },
        },
        path::{Path, PathBuf},
        process::{self, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use rustix::process::{Resource, Rlimit, getpid, getrlimit, setrlimit};
    use vde_config::{Offered, PROTOCOLS, Permitted, Powers, Strangers};
    use vde_input::Keys;
    use vde_kin::Session;
    use wayland_client::{
        Connection, Dispatch, EventQueue, QueueHandle,
        backend::WaylandError,
        delegate_noop,
        protocol::{
            wl_callback::{self, WlCallback},
            wl_compositor::WlCompositor,
            wl_registry::{self, WlRegistry},
            wl_surface::WlSurface,
        },
    };
    use wayland_protocols::wp::security_context::v1::client::{
        wp_security_context_manager_v1::WpSecurityContextManagerV1,
        wp_security_context_v1::WpSecurityContextV1,
    };

    use super::{Wayland, who_is};
    use crate::{rules::Rules, shell::Guest};

    const DOOR: &str = "VDE_TEST_DOOR";
    const ASKS: &str = "wayland::tests::a_program_that_says_what_it_is_offered";
    const PASSES_ITS_WORDS_ON: &str = r#""$0" "$@" & wait"#;
    const POWERS_SHOWN: [&str; 4] = [
        "ext_data_control_manager_v1",
        "ext_image_copy_capture_manager_v1",
        "ext_session_lock_manager_v1",
        "zwlr_layer_shell_v1",
    ];
    const HARMLESS_SHOWN: &str = "wp_viewporter";

    #[derive(Default)]
    struct Heard {
        offers: Vec<(u32, String)>,
        answers: usize,
    }

    impl Dispatch<WlRegistry, ()> for Heard {
        fn event(
            heard: &mut Self,
            _: &WlRegistry,
            event: wl_registry::Event,
            (): &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name, interface, ..
            } = event
            {
                heard.offers.push((name, interface));
            }
        }
    }

    impl Dispatch<WlCallback, ()> for Heard {
        fn event(
            heard: &mut Self,
            _: &WlCallback,
            event: wl_callback::Event,
            (): &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_callback::Event::Done { .. } = event {
                heard.answers += 1;
            }
        }
    }

    delegate_noop!(Heard: WpSecurityContextManagerV1);
    delegate_noop!(Heard: WpSecurityContextV1);
    delegate_noop!(Heard: WlCompositor);
    delegate_noop!(Heard: ignore WlSurface);

    struct Doors(PathBuf);

    impl Doors {
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    fn over(door: OwnedFd) -> Wayland {
        Wayland::over(door, Keys::of(Some("us"), "", &[]), every_power_allowed()).unwrap()
    }

    impl Drop for Doors {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Program {
        connection: Connection,
        queue: EventQueue<Heard>,
        registry: WlRegistry,
        heard: Heard,
    }

    impl Program {
        fn at(door: PathBuf, wayland: &mut Wayland) -> Self {
            let connection = Connection::from_socket(UnixStream::connect(door).unwrap()).unwrap();
            let queue = connection.new_event_queue();

            let registry = connection.display().get_registry(&queue.handle(), ());
            let mut program = Self {
                connection,
                queue,
                registry,
                heard: Heard::default(),
            };

            wayland.let_in(Duration::ZERO);
            program.talks_to(wayland);
            program
        }

        fn talks_to(&mut self, wayland: &mut Wayland) {
            self.connection.flush().unwrap();
            wayland.hear().unwrap();
            wayland.answer();

            if let Some(guard) = self.queue.prepare_read() {
                let _ = guard.read();
            }

            self.queue.dispatch_pending(&mut self.heard).unwrap();
        }

        fn is_offered(&self, name: &str) -> bool {
            self.heard.offers.iter().any(|(_, offered)| offered == name)
        }

        fn makes_a_sandbox(&mut self, at: &UnixListener, wayland: &mut Wayland) -> PipeWriter {
            let (ends, open) = pipe().unwrap();
            let handle = self.queue.handle();
            let name = self
                .heard
                .offers
                .iter()
                .find(|(_, offered)| offered == "wp_security_context_manager_v1")
                .unwrap()
                .0;

            let manager: WpSecurityContextManagerV1 = self.registry.bind(name, 1, &handle, ());
            let sandbox = manager.create_listener(at.as_fd(), ends.as_fd(), &handle, ());

            sandbox.set_sandbox_engine("a.sandbox".to_owned());
            sandbox.commit();
            self.talks_to(wayland);
            open
        }
    }

    impl Program {
        fn surface(&self) -> WlSurface {
            let name = self
                .heard
                .offers
                .iter()
                .find(|(_, offered)| offered == "wl_compositor")
                .unwrap()
                .0;

            self.registry
                .bind::<WlCompositor, _, _>(name, 4, &self.queue.handle(), ())
                .create_surface(&self.queue.handle(), ())
        }

        fn never_pauses_until(self, until: Instant, asks: fn(&WlSurface)) {
            let surface = self.surface();

            while Instant::now() < until {
                for _ in 0..256 {
                    asks(&surface);
                }

                while Instant::now() < until
                    && let Err(WaylandError::Io(error)) = self.connection.flush()
                    && error.kind() == io::ErrorKind::WouldBlock
                {
                    thread::sleep(Duration::from_micros(20));
                }
            }
        }
    }

    #[test]
    fn who_finds_no_room_at_the_door_waits_there_and_nobody_looks_all_the_time_meanwhile() {
        const NOW: Duration = Duration::from_secs(1);

        let doors = Doors(env::temp_dir().join(format!("vde-crowded-door-{}", process::id())));

        fs::create_dir_all(&doors.0).unwrap();

        let door = OwnedFd::from(UnixListener::bind(doors.at("door")).unwrap());
        let mut wayland = over(door);
        let waiting = UnixStream::connect(doors.at("door")).unwrap();

        let before = getrlimit(Resource::Nofile);

        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(0),
                ..before
            },
        )
        .unwrap();
        wayland.let_in(NOW);
        setrlimit(Resource::Nofile, before).unwrap();

        let again = wayland.lets_in_again_at(NOW).unwrap();

        assert!(again > NOW);
        assert_eq!(wayland.lets_in_again_at(again), None);

        wayland.let_in(again);

        assert_eq!(wayland.lets_in_again_at(again), None);
        assert!(wayland.door.accept().is_err());

        drop(waiting);
    }

    #[test]
    fn a_program_that_never_pauses_keeps_nobody_waiting() {
        const GREEDY_FOR: Duration = Duration::from_millis(1000);
        const TURNS_AT_LEAST: usize = 20;

        type Asks = fn(&WlSurface);

        let floods: [(&str, Asks); 2] = [
            ("damage", |surface| surface.damage(0, 0, 1, 1)),
            ("commit", WlSurface::commit),
        ];

        for (name, asks) in floods {
            let doors = Doors(env::temp_dir().join(format!("vde-greedy-{}", process::id())));

            fs::create_dir_all(&doors.0).unwrap();

            let door = OwnedFd::from(UnixListener::bind(doors.at("door")).unwrap());
            let mut wayland = over(door);

            let greedy = Program::at(doors.at("door"), &mut wayland);
            let mut quiet = Program::at(doors.at("door"), &mut wayland);

            let until = Instant::now() + GREEDY_FOR;
            let greed = thread::spawn(move || greedy.never_pauses_until(until, asks));

            thread::sleep(Duration::from_millis(20));

            let mut longest = Duration::ZERO;
            let mut turns = 0;

            while Instant::now() < until {
                let asked = Instant::now();
                let _answer = quiet.connection.display().sync(&quiet.queue.handle(), ());

                quiet.talks_to(&mut wayland);
                longest = longest.max(asked.elapsed());
                turns += 1;
            }

            greed.join().unwrap();
            println!("{name}: {turns} turns, the longest {longest:?}");

            assert!(turns > TURNS_AT_LEAST, "{name}: {turns}");
            assert_eq!(quiet.heard.answers, turns, "{name}");
        }
    }

    #[test]
    fn a_program_whose_process_is_not_told_is_a_stranger_and_not_the_persons_own() {
        let untold = UnixStream::from(OwnedFd::from(fs::File::open("/dev/null").unwrap()));
        let mut session = Session::led_by(Some(getpid()), None);

        let visitor = who_is(&mut session, &untold);

        assert_eq!(visitor.guest, Guest::Program);
        assert_eq!(visitor.program, None);
        assert!(!visitor.is_ours);
    }

    #[test]
    fn who_comes_out_of_a_sandbox_is_offered_nothing_that_looks_at_others() {
        const NOT_FOR_THEM: [&str; 11] = [
            "ext_data_control_manager_v1",
            "ext_foreign_toplevel_image_capture_source_manager_v1",
            "ext_foreign_toplevel_list_v1",
            "ext_image_copy_capture_manager_v1",
            "ext_output_image_capture_source_manager_v1",
            "ext_session_lock_manager_v1",
            "ext_workspace_manager_v1",
            "wp_security_context_manager_v1",
            "zwlr_layer_shell_v1",
            "zwlr_output_manager_v1",
            "zwlr_screencopy_manager_v1",
        ];

        let doors = Doors(env::temp_dir().join(format!("vde-doors-{}", process::id())));

        fs::create_dir_all(&doors.0).unwrap();

        let door = OwnedFd::from(UnixListener::bind(doors.at("door")).unwrap());
        let sandbox = UnixListener::bind(doors.at("sandbox")).unwrap();
        let mut wayland = over(door);

        let mut program = Program::at(doors.at("door"), &mut wayland);

        let open = program.makes_a_sandbox(&sandbox, &mut wayland);
        let inside = Program::at(doors.at("sandbox"), &mut wayland);

        for name in NOT_FOR_THEM {
            assert!(program.is_offered(name), "{name}");
            assert!(!inside.is_offered(name), "{name}");
        }

        assert!(inside.is_offered("xdg_wm_base"));
        assert!(!inside.is_offered("vde_shell_v1"));

        wayland.shell.shut_the_gates();

        assert_eq!(wayland.shell.gates().len(), 1);

        drop(open);
        wayland.shell.shut_the_gates();

        assert_eq!(wayland.shell.gates().len(), 0);
    }

    #[test]
    fn a_program_that_says_what_it_is_offered() {
        let Some(door) = env::var_os(DOOR) else {
            return;
        };
        let connection = Connection::from_socket(UnixStream::connect(door).unwrap()).unwrap();
        let mut queue = connection.new_event_queue();

        let _registry = connection.display().get_registry(&queue.handle(), ());
        let mut heard = Heard::default();

        queue.roundtrip(&mut heard).unwrap();

        for (_, interface) in heard.offers {
            println!("\noffered {interface}");
        }
    }

    fn offered_to_a_process(
        wayland: &mut Wayland,
        command: &mut Command,
        door: &Path,
    ) -> BTreeSet<String> {
        let mut child = command
            .args(["--exact", ASKS, "--nocapture"])
            .env(DOOR, door)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();

        for _ in 0..5000 {
            if child.try_wait().unwrap().is_some() {
                break;
            }

            wayland.let_in(Duration::ZERO);
            wayland.hear().unwrap();
            wayland.answer();
            thread::sleep(Duration::from_millis(2));
        }

        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut said)
            .unwrap();

        said.lines()
            .filter_map(|line| line.strip_prefix("offered "))
            .map(str::to_owned)
            .collect()
    }

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-{name}-{}", process::id()));
            let home = Self(folder);

            fs::create_dir_all(&home.0).unwrap();
            home.takes("/usr/bin/bash", "bash");
            home
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn takes(&self, program: impl AsRef<Path>, name: &str) -> PathBuf {
            let taken = self.at(name);

            fs::copy(program, &taken).unwrap();
            taken
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Comers {
        home: Home,
        tests: PathBuf,
        door: PathBuf,
        sandbox: PathBuf,
        wayland: Wayland,
        _maker: Program,
        _open: PipeWriter,
    }

    #[derive(Clone, Copy, Debug)]
    enum Comer {
        Part,
        Helper,
        Program,
        StartedByAPart,
        Sandboxed,
    }

    impl Comers {
        fn at(name: &str) -> Self {
            let home = Home::new(name);
            let tests = home.takes(env::current_exe().unwrap(), "vde-tests");
            let door = home.at("door");
            let sandbox = home.at("sandbox");
            let listener = OwnedFd::from(UnixListener::bind(&door).unwrap());
            let inside = UnixListener::bind(&sandbox).unwrap();
            let mut wayland = over(listener);

            let mut maker = Program::at(door.clone(), &mut wayland);

            let open = maker.makes_a_sandbox(&inside, &mut wayland);

            wayland.session = Session::led_by(Some(getpid()), Some(home.0.clone()));

            Self {
                home,
                tests,
                door,
                sandbox,
                wayland,
                _maker: maker,
                _open: open,
            }
        }

        fn offered_to(&mut self, comer: Comer) -> BTreeSet<String> {
            let through = |shell: &Path, program: &Path| {
                let mut command = Command::new(shell);

                command.arg("-c").arg(PASSES_ITS_WORDS_ON).arg(program);
                command
            };
            let foreign = Path::new("/usr/bin/bash");

            let (mut command, door) = match comer {
                Comer::Part => (Command::new(&self.tests), &self.door),
                Comer::Helper => (through(&self.home.at("bash"), &self.tests), &self.door),
                Comer::Program => (through(foreign, &self.tests), &self.door),
                Comer::StartedByAPart => (
                    through(&self.home.at("bash"), &env::current_exe().unwrap()),
                    &self.door,
                ),
                Comer::Sandboxed => (Command::new(&self.tests), &self.sandbox),
            };

            let offered = offered_to_a_process(&mut self.wayland, &mut command, door);

            assert!(offered.contains("wl_compositor"), "{comer:?}: {offered:?}");

            offered
        }

        fn assert_offered(&mut self, said: &str, harmless: [bool; 2], powers: bool) {
            let [to_programs, to_sandboxes] = harmless;

            let cases = [
                (Comer::Part, true, true),
                (Comer::Helper, true, true),
                (Comer::Program, to_programs, powers),
                (Comer::StartedByAPart, to_programs, powers),
                (Comer::Sandboxed, to_sandboxes, false),
            ];

            for (comer, gets_the_harmless, gets_the_powers) in cases {
                let offered = self.offered_to(comer);

                assert_eq!(
                    offered.contains(HARMLESS_SHOWN),
                    gets_the_harmless,
                    "{said}, to {comer:?}"
                );

                for power in POWERS_SHOWN {
                    assert_eq!(
                        offered.contains(power),
                        gets_the_powers,
                        "{said}, {power} to {comer:?}"
                    );
                }
            }
        }
    }

    fn every_power_allowed() -> Permitted {
        Permitted {
            powers: Powers {
                unknown: Strangers::Allowed,
                ..Powers::default()
            },
            ..Permitted::default()
        }
    }

    fn said_of_every_protocol(offered: Offered) -> BTreeMap<String, Offered> {
        PROTOCOLS
            .iter()
            .map(|protocol| (protocol.interface.to_owned(), offered))
            .collect()
    }

    #[test]
    fn parts_helpers_programs_and_sandboxes_are_each_offered_what_holds_for_them() {
        let mut comers = Comers::at("comers");

        comers.assert_offered("nothing said", [true, true], true);

        for (offered, harmless, powers) in [
            (Offered::Nobody, [false, false], false),
            (Offered::OutsideSandboxes, [true, false], true),
            (Offered::Everybody, [true, true], true),
        ] {
            comers.wayland.shell.offers(Permitted {
                person: said_of_every_protocol(offered),
                ..every_power_allowed()
            });
            comers.assert_offered(&format!("{offered:?}"), harmless, powers);
        }
    }

    #[test]
    fn an_administrators_file_that_cannot_be_believed_keeps_every_power_from_programs() {
        let mut comers = Comers::at("believed");

        let folder = comers.home.at("etc");
        let path = folder.join("protocols.toml");
        let mine = fs::metadata(&comers.home.0).unwrap().uid();
        let allows = "[protocols]\nwp_viewporter = \"outside-sandboxes\"\n";
        let mode_of = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        };

        fs::create_dir_all(&folder).unwrap();
        mode_of(&folder, 0o755);

        let settles = |comers: &mut Comers, owner| {
            let permitted = Rules::at(path.clone(), owner)
                .permit(&BTreeMap::new(), &every_power_allowed().powers);

            comers.wayland.shell.offers(permitted);
        };

        settles(&mut comers, mine);
        comers.assert_offered("no file", [true, true], true);

        fs::write(&path, allows).unwrap();
        mode_of(&path, 0o644);
        settles(&mut comers, mine);
        comers.assert_offered("a good file", [true, false], true);

        settles(&mut comers, mine + 1);
        comers.assert_offered("a file of another", [true, true], false);

        mode_of(&path, 0o666);
        settles(&mut comers, mine);
        comers.assert_offered("a file others may write", [true, true], false);

        mode_of(&path, 0o644);
        mode_of(&folder, 0o777);
        settles(&mut comers, mine);
        comers.assert_offered("a folder others may write", [true, true], false);

        mode_of(&folder, 0o755);
        fs::write(&path, "[protocols\n").unwrap();
        settles(&mut comers, mine);
        comers.assert_offered("a broken file", [true, true], false);
    }
}
