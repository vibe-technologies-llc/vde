use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    sync::Arc,
};

use rustix::net::sockopt::socket_peercred;
use vde_config::Permitted;
use vde_input::Keys;
use vde_kin::{Kin, Session, of_a_process};
use wayland_server::{Display, DisplayHandle};

use crate::{
    error::{Error, Result},
    shell::{Guest, Shell, Visitor},
};

pub struct Wayland {
    pub shell: Shell,
    display: Display<Shell>,
    door: UnixListener,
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
            session: Session::of_this_process(),
        })
    }

    pub fn door(&self) -> BorrowedFd<'_> {
        self.door.as_fd()
    }

    pub fn clients(&self) -> BorrowedFd<'_> {
        self.display.as_fd()
    }

    pub fn let_in(&mut self) {
        let Self {
            shell,
            display,
            door,
            session,
        } = self;
        let mut handle = display.handle();

        let_in_through(&mut handle, door, |client| {
            shell.meets(who_is(session, client))
        });

        for gate in shell.gates() {
            let_in_through(&mut handle, gate.listener(), |_| {
                shell.meets(gate.visitor())
            });
        }
    }

    pub fn hear(&mut self) -> Result<()> {
        self.display
            .dispatch_clients(&mut self.shell)
            .map_err(|source| Error::Clients { source })?;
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
    let stranger = (kin == Kin::Stranger)
        .then(|| socket_peercred(client).ok())
        .flatten()
        .map(|peer| peer.pid);

    Visitor {
        program: stranger.and_then(|process| of_a_process(process.as_raw_pid().unsigned_abs())),
        is_ours: kin != Kin::Stranger
            || stranger.is_some_and(|process| session.is_from_home(process)),
        ..Guest::from(kin).into()
    }
}

fn let_in_through(
    handle: &mut DisplayHandle,
    door: &UnixListener,
    mut who: impl FnMut(&UnixStream) -> Visitor,
) {
    loop {
        let entered = door.accept().and_then(|(client, _)| {
            let visitor = who(&client);

            handle.insert_client(client, Arc::new(visitor))
        });

        match entered {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "a program was not let in"
                );
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        env, fs,
        io::{PipeWriter, Read, pipe},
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
        time::Duration,
    };

    use rustix::process::getpid;
    use vde_config::{Offered, PROTOCOLS, Permitted, Powers, Strangers};
    use vde_input::Keys;
    use vde_kin::Session;
    use wayland_client::{
        Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
        protocol::wl_registry::{self, WlRegistry},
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
    struct Heard(Vec<(u32, String)>);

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
                heard.0.push((name, interface));
            }
        }
    }

    delegate_noop!(Heard: WpSecurityContextManagerV1);
    delegate_noop!(Heard: WpSecurityContextV1);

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

            wayland.let_in();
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
            self.heard.0.iter().any(|(_, offered)| offered == name)
        }

        fn makes_a_sandbox(&mut self, at: &UnixListener, wayland: &mut Wayland) -> PipeWriter {
            let (ends, open) = pipe().unwrap();
            let handle = self.queue.handle();
            let name = self
                .heard
                .0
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

        for (_, interface) in heard.0 {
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

            wayland.let_in();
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
