use std::{
    array, env, fs,
    io::{BufRead, BufReader, Write, stdin},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{self, Child, Command, Stdio},
    slice, thread,
    time::Duration,
};

use rustix::process::{
    DumpableBehavior, Pid, Signal, getpid, getppid, kill_process, set_dumpable_behavior,
};

use super::{Held, Keeper, Kin, Process, Session, parent_in, parent_of, still_stands, who_is};

const STARTS_AND_WAITS: &str = r#""$0" 30 & echo $!; wait"#;
const RUNS_ANOTHER_AND_WAITS: &str = r#""$0" -c '"$0" 30 & echo $!; wait' "$1" & echo $!; wait"#;
const LEAVES_IT_BEHIND: &str = r#""$0" -c '"$0" 30 >/dev/null & echo $!' "$1"; sleep 30"#;
const IN_OTHER_MOUNTS: &str = r#"unshare --user --map-root-user --mount "$0" 30 & echo $!; wait"#;
const PASSES_ITS_WORDS_ON: &str = r#"exec 3<&0; "$0" "$@" <&3 & echo $!; wait"#;
const SLEEPER: &str = "VDE_TEST_SLEEPER";
const HIDES: &str = "kin::tests::a_helper_that_hides_itself_before_it_starts_another";

struct Home {
    folder: PathBuf,
    started: Vec<Child>,
    named: Vec<Pid>,
}

impl Home {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-{name}-{}", process::id()));
        let home = Self {
            folder,
            started: Vec::new(),
            named: Vec::new(),
        };

        fs::create_dir_all(home.folder.join("ours")).unwrap();
        home.takes("/usr/bin/bash", "bash");
        home.takes("/usr/bin/sleep", "sleep");
        home
    }

    fn ours(&self) -> PathBuf {
        self.folder.join("ours")
    }

    fn at(&self, name: &str) -> PathBuf {
        self.ours().join(name)
    }

    fn takes(&self, program: impl AsRef<Path>, name: &str) -> PathBuf {
        let taken = self.at(name);

        fs::copy(program, &taken).unwrap();
        taken
    }

    fn session(&self) -> Session {
        Session::led_by(Some(getpid()), Some(self.ours()))
    }

    fn starts(&mut self, command: &mut Command) -> Pid {
        let child = command.spawn().unwrap();
        let pid = Pid::from_child(&child);

        self.started.push(child);
        pid
    }

    fn runs<const SAID: usize>(
        &mut self,
        shell: &Path,
        script: &str,
        arguments: &[PathBuf],
    ) -> (Pid, [Pid; SAID]) {
        let mut child = Command::new(shell)
            .arg("-c")
            .arg(script)
            .args(arguments)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let top = Pid::from_child(&child);
        let mut said = BufReader::new(child.stdout.take().unwrap()).lines();

        let pids = array::from_fn(|_| {
            let line = said.next().unwrap().unwrap();

            Pid::from_raw(line.parse().unwrap()).unwrap()
        });

        self.started.push(child);
        self.named.extend(pids);
        (top, pids)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for &pid in &self.named {
            let _ = kill_process(pid, Signal::KILL);
        }

        for child in &mut self.started {
            let _ = child.kill();
            let _ = child.wait();
        }

        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn wait_until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..500 {
        if holds() {
            return;
        }

        thread::sleep(Duration::from_millis(10));
    }

    panic!("{what} never happened");
}

fn runs_from(process: Pid, program: &Path) -> bool {
    let told = format!("/proc/{}/cmdline", process.as_raw_nonzero());

    fs::read(told).is_ok_and(|words| words.starts_with(program.as_os_str().as_encoded_bytes()))
}

#[test]
fn a_process_is_not_taken_for_another_by_its_name() {
    assert_eq!(parent_in("7 (vde-panel) S 5 7 7 0"), Some(5));
    assert_eq!(parent_in("7 (evil) S 1 ) S 9 7 7 0"), Some(9));
    assert_eq!(parent_in("7 (cut"), None);
}

#[test]
fn who_was_started_beside_is_known_and_nobody_is_without_a_session() {
    let (one, _other) = UnixStream::pair().unwrap();

    assert_eq!(Session::of_this_process().knows(&one), Kin::Part);
    assert_eq!(
        Session::led_by(None, Some(env::temp_dir())).knows(&one),
        Kin::Stranger
    );
    assert_eq!(
        Session::led_by(Some(getpid()), None).knows(&one),
        Kin::Stranger
    );
}

#[test]
fn a_pid_that_was_used_again_is_not_taken_for_who_came() {
    let mut gone = Command::new("sleep").arg("30").spawn().unwrap();

    let held = Held::of(Pid::from_child(&gone)).unwrap();

    assert!(who_is(process::id(), None).is_some());

    gone.kill().unwrap();
    gone.wait().unwrap();

    assert_eq!(who_is(process::id(), Some(held.pidfd)), None);
    assert_eq!(who_is(gone.id(), None), None);
}

#[test]
fn a_process_is_the_same_until_it_ends() {
    let mut child = Command::new("sleep").arg("30").spawn().unwrap();

    let process = Process::of(child.id()).unwrap();

    assert!(process.is_there());
    assert_ne!(Some(process), Process::of(process::id()));

    child.kill().unwrap();
    child.wait().unwrap();

    assert!(!process.is_there());
}

#[test]
fn a_door_is_kept_by_the_session_or_what_it_began_and_by_nobody_else() {
    let mut home = Home::new("door");

    let path = home.at("door");
    let _listener = UnixListener::bind(&path).unwrap();
    let door = UnixStream::connect(&path).unwrap();
    let another = home.starts(Command::new("/usr/bin/sleep").arg("30"));
    let led_by = |leader| Session::led_by(leader, None);

    assert_eq!(
        led_by(Some(getpid())).who_keeps(&door),
        Keeper::OfTheSession
    );
    assert_eq!(led_by(getppid()).who_keeps(&door), Keeper::OfTheSession);
    assert_eq!(led_by(Some(another)).who_keeps(&door), Keeper::Another);
    assert_eq!(led_by(None).who_keeps(&door), Keeper::CannotBeTold);
}

#[test]
fn what_ended_or_has_another_parent_when_looked_at_again_does_not_stand() {
    let mut child = Command::new("sleep").arg("30").spawn().unwrap();

    let chain = [Held::of(Pid::from_child(&child)).unwrap()];

    assert!(still_stands(getpid(), &chain));
    assert!(!still_stands(getppid().unwrap(), &chain));

    child.kill().unwrap();

    wait_until("the child has ended", || !chain[0].is_alive());

    assert!(!still_stands(getpid(), &chain));

    child.wait().unwrap();

    assert!(!still_stands(getpid(), &chain));
}

#[test]
fn what_the_session_started_is_a_part_and_nobody_is_once_it_is_gone() {
    let mut home = Home::new("part");
    let mut leader = Command::new("sleep").arg("30").spawn().unwrap();

    let led = Pid::from_child(&leader);
    let mut of_another = Session::led_by(Some(led), Some(home.ours()));

    let ours = home.starts(Command::new(home.at("sleep")).arg("30"));
    let foreign = home.starts(Command::new("/usr/bin/sleep").arg("30"));
    let mut session = home.session();

    assert_eq!(session.knows_the_process(ours), Kin::Part);
    assert_eq!(session.knows_the_process(foreign), Kin::Part);
    assert_eq!(of_another.knows_the_process(ours), Kin::Stranger);

    leader.kill().unwrap();
    leader.wait().unwrap();

    assert_eq!(of_another.knows_the_process(ours), Kin::Stranger);
}

#[test]
fn what_a_part_starts_of_our_own_programs_helps_it_however_far_down() {
    let mut home = Home::new("helper");

    let (bash, sleep) = (home.at("bash"), home.at("sleep"));
    let mut session = home.session();

    let (top, [helper]) = home.runs(&bash, STARTS_AND_WAITS, slice::from_ref(&sleep));
    let (_, [between, below]) = home.runs(&bash, RUNS_ANOTHER_AND_WAITS, &[bash.clone(), sleep]);

    assert_eq!(session.knows_the_process(top), Kin::Part);
    assert_eq!(session.knows_the_process(helper), Kin::Helper);
    assert_eq!(session.knows_the_process(between), Kin::Helper);
    assert_eq!(session.knows_the_process(below), Kin::Helper);
}

#[test]
fn a_copy_that_a_program_started_and_a_program_that_a_part_started_help_nobody() {
    let mut home = Home::new("stranger");

    let (bash, sleep) = (home.at("bash"), home.at("sleep"));
    let mut session = home.session();

    let (_, [program]) = home.runs(&bash, STARTS_AND_WAITS, &["/usr/bin/sleep".into()]);
    let (_, [between, copy]) = home.runs(
        &bash,
        RUNS_ANOTHER_AND_WAITS,
        &["/usr/bin/bash".into(), sleep.clone()],
    );
    let (_, [_, under_a_foreign_part]) = home.runs(
        Path::new("/usr/bin/bash"),
        RUNS_ANOTHER_AND_WAITS,
        &[bash, sleep],
    );

    assert_eq!(session.knows_the_process(program), Kin::Stranger);
    assert_eq!(session.knows_the_process(between), Kin::Stranger);
    assert_eq!(session.knows_the_process(copy), Kin::Stranger);
    assert_eq!(
        session.knows_the_process(under_a_foreign_part),
        Kin::Stranger
    );
}

#[test]
fn what_lost_its_parent_is_no_part_and_helps_nobody() {
    let mut home = Home::new("orphan");

    let (bash, sleep) = (home.at("bash"), home.at("sleep"));
    let mut session = home.session();

    let (top, [orphan]) = home.runs(&bash, LEAVES_IT_BEHIND, &[bash.clone(), sleep]);

    wait_until("the orphan is taken in", || {
        parent_of(orphan).is_some_and(|parent| parent != getpid() && parent != top)
            && Command::new("test")
                .arg("-e")
                .arg(format!("/proc/{}", top.as_raw_nonzero()))
                .status()
                .unwrap()
                .success()
    });

    assert_eq!(session.knows_the_process(orphan), Kin::Stranger);
}

#[test]
fn a_program_that_put_another_file_where_ours_lie_is_not_believed() {
    let mut home = Home::new("mounts");

    let (bash, sleep) = (home.at("bash"), home.at("sleep"));
    let mut session = home.session();

    let (_, [elsewhere]) = home.runs(&bash, IN_OTHER_MOUNTS, slice::from_ref(&sleep));

    wait_until("the program is in mounts of its own", || {
        runs_from(elsewhere, &sleep)
    });

    assert_eq!(session.knows_the_process(elsewhere), Kin::Stranger);
}

#[test]
fn a_process_that_cannot_be_looked_at_counts_only_as_a_part_or_if_it_was_seen_before() {
    let mut home = Home::new("hidden");

    let (bash, sleep) = (home.at("bash"), home.at("sleep"));
    let hidden = home.takes("/usr/bin/bash", "hidden-bash");
    let mut session = home.session();

    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o111)).unwrap();

    let (_, [below_a_hidden_part]) = home.runs(&hidden, STARTS_AND_WAITS, slice::from_ref(&sleep));
    let (_, [_, below_a_hidden_stranger]) =
        home.runs(&bash, RUNS_ANOTHER_AND_WAITS, &[hidden, sleep]);

    assert_eq!(session.knows_the_process(below_a_hidden_part), Kin::Helper);
    assert_eq!(
        session.knows_the_process(below_a_hidden_stranger),
        Kin::Stranger
    );
}

#[test]
fn a_helper_that_hides_itself_still_vouches_for_what_it_starts() {
    let mut home = Home::new("hides");

    let tests = home.takes(env::current_exe().unwrap(), "vde-tests");

    let mut part = Command::new(home.at("bash"))
        .arg("-c")
        .arg(PASSES_ITS_WORDS_ON)
        .arg(tests)
        .args(["--exact", HIDES, "--nocapture"])
        .env(SLEEPER, home.at("sleep"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut words = part.stdin.take().unwrap();
    let mut said = BufReader::new(part.stdout.take().unwrap()).lines();

    let mut next = |after: &str| {
        let pid = said
            .find_map(|line| {
                let line = line.unwrap();

                if after.is_empty() {
                    line.parse().ok()
                } else {
                    line.strip_prefix(after)?.parse().ok()
                }
            })
            .unwrap();

        Pid::from_raw(pid).unwrap()
    };
    let mut session = home.session();

    let helper = next("");

    home.started.push(part);
    home.named.push(helper);
    wait_until("the helper runs", || {
        runs_from(helper, &home.at("vde-tests"))
    });

    assert_eq!(session.knows_the_process(helper), Kin::Helper);

    words.write_all(b"hide\n").unwrap();

    let started = next("started ");

    home.named.push(started);
    wait_until("what it starts runs", || {
        runs_from(started, &home.at("sleep"))
    });

    assert_eq!(session.knows_the_process(started), Kin::Helper);
    assert_eq!(home.session().knows_the_process(started), Kin::Stranger);
}

#[test]
fn a_helper_that_hides_itself_before_it_starts_another() {
    let Some(sleeper) = env::var_os(SLEEPER) else {
        return;
    };

    assert!(getppid().is_some());

    stdin().read_line(&mut String::new()).unwrap();
    set_dumpable_behavior(DumpableBehavior::NotDumpable).unwrap();

    let mut started = Command::new(sleeper).arg("30").spawn().unwrap();

    println!("\nstarted {}", started.id());
    started.wait().unwrap();
}
