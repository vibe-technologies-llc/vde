use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rustix::process::{Signal, set_parent_process_death_signal};
use vde_kin::told_apart_by;
use vde_work::{TUNABLES, TUNABLES_BEFORE};
use zbus::{Connection, OwnedObjectPath, Variant, block_on};

pub fn stays_off_the_disk_and_is_wiped() {
    const PATIENCE: Duration = Duration::from_millis(500);

    if env::var_os(TUNABLES_BEFORE).is_some() {
        if !may_never_be_swapped_out() {
            eprintln!("vde-secrets: what it holds may be written to the swap space");
        }

        return;
    }

    if let Err(errno) = set_parent_process_death_signal(Some(Signal::TERM)) {
        eprintln!("vde-secrets: it may outlive the session: {errno}");
    }

    let (says, heard) = mpsc::channel();

    thread::spawn(move || says.send(block_on(moves_to_where_nothing_is_swapped_out())));

    match heard.recv_timeout(PATIENCE) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("vde-secrets: it has no memory of its own: {error}"),
        Err(_) => eprintln!("vde-secrets: nobody gives it memory of its own"),
    }

    let error = begins_again();

    eprintln!("vde-secrets: what it lets go of is not wiped everywhere: {error}");
}

fn begins_again() -> io::Error {
    const THIS_PROGRAM: &str = "/proc/self/exe";

    let before = env::var_os(TUNABLES).unwrap_or_default();
    let mut words = env::args_os();

    Command::new(THIS_PROGRAM)
        .arg0(words.next().unwrap_or_else(|| THIS_PROGRAM.into()))
        .args(words)
        .env(TUNABLES, that_wipe(&before))
        .env(TUNABLES_BEFORE, before)
        .exec()
}

fn that_wipe(before: &OsStr) -> OsString {
    const WIPE: &str = "glibc.malloc.perturb=165:glibc.malloc.tcache_count=0";

    let mut all = before.to_owned();

    if !all.is_empty() {
        all.push(":");
    }

    all.push(WIPE);
    all
}

async fn moves_to_where_nothing_is_swapped_out() -> zbus::Result<()> {
    let process = process::id();
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();

    let scope = format!(
        "vde-secrets-{}.scope",
        told_apart_by(process, since.subsec_nanos())
    );

    asks_for_a_scope(&Connection::session().await?, &scope, process).await?;
    waits_until_it_is_in(&scope);
    Ok(())
}

async fn asks_for_a_scope(bus: &Connection, scope: &str, process: u32) -> zbus::Result<()> {
    const SYSTEMD: &str = "org.freedesktop.systemd1";
    const SYSTEMD_AT: &str = "/org/freedesktop/systemd1";
    const MANAGER: &str = "org.freedesktop.systemd1.Manager";
    const NOTHING: u64 = 0;

    let properties: Vec<(&str, Variant<'_>)> = vec![
        ("Description", "The keyring of VDE".into()),
        ("PIDs", vec![process].into()),
        ("Slice", "session.slice".into()),
        ("CollectMode", "inactive-or-failed".into()),
        ("MemorySwapMax", NOTHING.into()),
    ];
    let others: Vec<(&str, Vec<(&str, Variant<'_>)>)> = Vec::new();

    bus.call_method(
        Some(SYSTEMD),
        SYSTEMD_AT,
        Some(MANAGER),
        "StartTransientUnit",
        &(scope, "fail", properties, others),
    )
    .await?
    .body()
    .deserialize::<OwnedObjectPath>()
    .map(drop)
}

fn waits_until_it_is_in(scope: &str) {
    const AT_MOST: Duration = Duration::from_millis(300);
    const BETWEEN: Duration = Duration::from_micros(500);

    let began = Instant::now();

    while began.elapsed() < AT_MOST
        && !own_groups().is_some_and(|groups| groups.trim_end().ends_with(scope))
    {
        thread::sleep(BETWEEN);
    }
}

fn own_groups() -> Option<String> {
    fs::read_to_string("/proc/self/cgroup").ok()
}

fn may_never_be_swapped_out() -> bool {
    const GROUPS: &str = "/sys/fs/cgroup";

    own_groups()
        .and_then(|groups| most_swap_of(&groups, Path::new(GROUPS)))
        .and_then(|most| fs::read_to_string(most).ok())
        .is_some_and(|most| most.trim() == "0")
}

fn most_swap_of(groups: &str, mounted: &Path) -> Option<PathBuf> {
    groups
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .map(|group| mounted.join(group).join("memory.swap.max"))
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsStr,
        fs::{self, File},
        os::unix::{fs::FileExt, net::UnixStream},
        path::Path,
        process::Command,
    };

    use parking_lot::Mutex;
    use zbus::{
        Guid, ObjectPath, OwnedObjectPath, OwnedVariant, block_on, connection::Builder, interface,
    };

    use super::{asks_for_a_scope, most_swap_of, that_wipe};

    const ROLE: &str = "VDE_TEST_LETS_GO_OF_A_SECRET";

    type Properties = Vec<(String, OwnedVariant)>;

    #[derive(Default)]
    struct Systemd(std::sync::Arc<Mutex<Vec<(String, String, Properties)>>>);

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        fn start_transient_unit(
            &self,
            name: String,
            mode: String,
            properties: Properties,
            _others: Vec<(String, Properties)>,
        ) -> OwnedObjectPath {
            self.0.lock().push((name, mode, properties));
            ObjectPath::try_from("/a/job").unwrap().into()
        }
    }

    #[test]
    fn it_asks_for_a_place_whose_memory_is_never_swapped_out() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let asked = std::sync::Arc::<Mutex<_>>::default();
        let systemd = Systemd(std::sync::Arc::clone(&asked));

        block_on(async {
            let served = Builder::unix_stream(ours)
                .server(Guid::generate())
                .p2p()
                .serve_at("/org/freedesktop/systemd1", systemd)
                .build();
            let (served, bus) =
                smol::future::zip(served, Builder::unix_stream(theirs).p2p().build()).await;

            let (_served, bus) = (served.unwrap(), bus.unwrap());

            asks_for_a_scope(&bus, "vde-secrets-1.scope", 42)
                .await
                .unwrap();
        });

        let asked = asked.lock();
        let (name, mode, properties) = &asked[0];
        let said = |wanted: &str| {
            properties
                .iter()
                .find(|(name, _)| name == wanted)
                .unwrap()
                .1
                .try_clone()
                .unwrap()
        };

        assert_eq!(
            (name.as_str(), mode.as_str()),
            ("vde-secrets-1.scope", "fail")
        );
        assert_eq!(u64::try_from(said("MemorySwapMax")).unwrap(), 0);
        assert_eq!(Vec::<u32>::try_from(said("PIDs")).unwrap(), [42]);
    }

    #[test]
    fn the_limit_of_the_swap_space_is_looked_up_where_the_process_is() {
        let groups = "1:net_cls:/\n0::/user.slice/a.scope\n";

        assert_eq!(
            most_swap_of(groups, Path::new("/groups")).as_deref(),
            Some(Path::new("/groups/user.slice/a.scope/memory.swap.max"))
        );
        assert_eq!(most_swap_of("1:net_cls:/\n", Path::new("/groups")), None);
    }

    #[test]
    fn what_the_person_tuned_stays_as_it_was() {
        let wipes = that_wipe(OsStr::new(""));
        let both = that_wipe(OsStr::new("glibc.malloc.arena_max=1"));

        assert!(!wipes.to_str().unwrap().starts_with(':'));
        assert_eq!(
            both.to_str().unwrap(),
            format!("glibc.malloc.arena_max=1:{}", wipes.to_str().unwrap())
        );
    }

    fn left_in_the_heap(sought: &[u8]) -> usize {
        let heap = fs::read_to_string("/proc/self/maps").unwrap();
        let memory = File::open("/proc/self/mem").unwrap();

        heap.lines()
            .filter(|line| line.ends_with("[heap]") || line.contains("rw-p 00000000 00:00 0"))
            .filter_map(|line| line.split_once(' ')?.0.split_once('-'))
            .map(|(from, to)| {
                let at = |text| u64::from_str_radix(text, 16).unwrap();
                let (from, to) = (at(from), at(to));
                let mut page = [0; 4096];

                (from..to)
                    .step_by(page.len())
                    .filter(|place| {
                        memory.read_exact_at(&mut page, *place).is_ok() && {
                            let holds = page.windows(sought.len()).any(|part| part == sought);

                            page.fill(0);
                            holds
                        }
                    })
                    .count()
            })
            .sum()
    }

    #[test]
    fn lets_go_of_a_secret() {
        if env::var_os(ROLE).is_none() {
            return;
        }

        let odd: Vec<u8> = (0..32_u8)
            .map(|at| at.wrapping_mul(7).wrapping_add(129))
            .collect();
        let told = |length: usize| odd.iter().map(|byte| byte ^ 255).cycle().take(length);

        for length in [64, 500, 5000, 60_000] {
            let secret: Vec<u8> = told(length).collect();
            let beside = vec![1_u8; 16];

            drop(std::hint::black_box(secret));
            drop(std::hint::black_box(beside));
        }

        let sought: Vec<u8> = told(32).collect();

        println!("left in {} pages", left_in_the_heap(&sought[..]));
    }

    #[test]
    fn what_was_let_go_of_is_wiped_even_where_nobody_wiped_it() {
        let left = |tuned: &OsStr| {
            let ran = Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "memory::tests::lets_go_of_a_secret",
                    "--nocapture",
                ])
                .env(ROLE, "1")
                .env(super::TUNABLES, tuned)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout).into_owned();

            said.split_once("left in ")
                .and_then(|(_, rest)| rest.split_once(' '))
                .unwrap()
                .0
                .parse::<usize>()
                .unwrap()
        };

        let (untouched, wiped) = (left(OsStr::new("")), left(&that_wipe(OsStr::new(""))));

        assert!(wiped < untouched, "{wiped} of {untouched}");
        assert!(wiped <= 1, "{wiped} of {untouched}");
    }
}
