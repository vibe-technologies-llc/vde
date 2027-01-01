use std::{
    collections::HashMap,
    io::{self, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
};

use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::words;

const GATEWAY: &str = "gateway";
const COOKIE: &str = "cookie";
const CERTIFICATE: &str = "gwcert";
const RESOLVE: &str = "resolve";

type Words = HashMap<String, String>;

#[derive(Clone, Debug)]
pub struct WebSignIn {
    programs: Vec<PathBuf>,
    browser: PathBuf,
}

#[derive(Debug)]
pub(crate) struct Running(Arc<Mutex<Child>>);

#[derive(Debug, thiserror::Error)]
pub(crate) enum NotSignedIn {
    #[error("{}", words::web_sign_in_not_installed())]
    Missing,
    #[error("{}", words::web_sign_in_not_started())]
    Unstarted {
        #[source]
        source: io::Error,
    },
    #[error("{}", words::web_sign_in_not_finished())]
    Unfinished,
}

impl WebSignIn {
    pub fn opened_by(browser: PathBuf) -> Self {
        const PLACES: [&str; 3] = [
            "openconnect",
            "/usr/sbin/openconnect",
            "/usr/local/sbin/openconnect",
        ];

        Self {
            programs: PLACES.map(PathBuf::from).to_vec(),
            browser,
        }
    }

    #[cfg(test)]
    pub(crate) fn with(program: PathBuf, browser: PathBuf) -> Self {
        Self {
            programs: vec![program],
            browser,
        }
    }

    pub(crate) fn begin(
        &self,
        data: &Words,
        ended: impl FnOnce(Result<Words, NotSignedIn>) + Send + 'static,
    ) -> Option<Running> {
        const LARGEST: u64 = 64 * 1024;

        let mut child = match self.begun(data) {
            Ok(child) => child,

            Err(why) => {
                ended(Err(why));
                return None;
            }
        };

        let told = child.stdout.take();
        let running = Arc::new(Mutex::new(child));
        let of_the_thread = Arc::clone(&running);

        thread::spawn(move || {
            let mut said = Zeroizing::new(String::new());

            let is_read =
                told.is_some_and(|told| told.take(LARGEST).read_to_string(&mut said).is_ok());

            stop(&of_the_thread);
            ended(
                is_read
                    .then(|| secrets_in(&said))
                    .flatten()
                    .ok_or(NotSignedIn::Unfinished),
            );
        });

        Some(Running(running))
    }

    fn begun(&self, data: &Words) -> Result<Child, NotSignedIn> {
        for program in &self.programs {
            let started = Command::new(program)
                .args(["--authenticate", "--non-inter"])
                .arg(format!("--external-browser={}", self.browser.display()))
                .args(arguments(data))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();

            match started {
                Ok(child) => return Ok(child),
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(NotSignedIn::Unstarted { source }),
            }
        }

        Err(NotSignedIn::Missing)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        stop(&self.0);
    }
}

pub(crate) fn has_a_gateway(data: &Words) -> bool {
    told_in(data, GATEWAY).is_some()
}

pub(crate) fn is_signed_in(secrets: &Words) -> bool {
    [GATEWAY, COOKIE, CERTIFICATE]
        .into_iter()
        .all(|key| told_in(secrets, key).is_some())
}

fn stop(running: &Mutex<Child>) {
    let mut child = running.lock();

    let _ = child.kill();
    let _ = child.wait();
}

fn told_in<'a>(words: &'a Words, key: &str) -> Option<&'a str> {
    words
        .get(key)
        .map(String::as_str)
        .filter(|told| !told.is_empty())
}

fn arguments(data: &Words) -> Vec<String> {
    const OPTIONS: [(&str, &str); 9] = [
        ("protocol", "protocol"),
        ("cacert", "cafile"),
        ("usercert", "certificate"),
        ("userkey", "sslkey"),
        ("mcacert", "mca-certificate"),
        ("mcakey", "mca-key"),
        ("proxy", "proxy"),
        ("reported_os", "os"),
        ("useragent", "useragent"),
    ];

    let is_on = |key| told_in(data, key) == Some("yes");
    let options = OPTIONS
        .into_iter()
        .filter_map(|(key, option)| Some(format!("--{option}={}", told_in(data, key)?)));
    let checks_this_computer = told_in(data, "csd_wrapper")
        .filter(|_| is_on("enable_csd_trojan"))
        .map(|script| format!("--csd-wrapper={script}"));
    let opens_the_key = is_on("pem_passphrase_fsid").then(|| "--key-password-from-fsid".to_owned());

    options
        .chain(checks_this_computer)
        .chain(opens_the_key)
        .chain(["--".to_owned()])
        .chain(told_in(data, GATEWAY).map(str::to_owned))
        .collect()
}

fn secrets_in(said: &str) -> Option<Words> {
    let told = |name: &str| {
        said.lines()
            .find_map(|line| {
                line.strip_prefix(name)?
                    .strip_prefix("='")?
                    .strip_suffix('\'')
            })
            .filter(|told| !told.is_empty())
    };
    let gateway = told("CONNECT_URL").or_else(|| told("HOST"))?;

    let needed = [
        (GATEWAY, gateway),
        (COOKIE, told("COOKIE")?),
        (CERTIFICATE, told("FINGERPRINT")?),
    ];

    Some(
        needed
            .into_iter()
            .chain(told("RESOLVE").map(|resolve| (RESOLVE, resolve)))
            .map(|(key, told)| (key.to_owned(), told.to_owned()))
            .collect(),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        sync::mpsc::channel,
        time::Duration,
    };

    use super::{NotSignedIn, WebSignIn, Words, arguments, secrets_in};

    const PATIENCE: Duration = Duration::from_secs(10);

    pub(crate) struct Stage(PathBuf);

    impl Stage {
        pub(crate) fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("vde-{name}-{}", std::process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        pub(crate) fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        pub(crate) fn says(&self, lines: &str) -> WebSignIn {
            let browser = self.script("browser", "printf '%s' \"$1\" > \"$0.visited\"");
            let program = self.script(
                "openconnect",
                &format!(
                    "printf '%s\\n' \"$@\" > \"$0.told\"\n\
                     for word in \"$@\"; do\n\
                     case \"$word\" in --external-browser=*) browser=\"${{word#*=}}\";; esac\n\
                     done\n\
                     \"$browser\" https://login.example.com/sso 1>&2\n\
                     {lines}"
                ),
            );

            WebSignIn::with(program, browser)
        }

        fn script(&self, name: &str, lines: &str) -> PathBuf {
            let path = self.path(name);

            fs::write(&path, format!("#!/bin/sh\n{lines}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn words(entries: &[(&str, &str)]) -> Words {
        entries
            .iter()
            .map(|(key, told)| ((*key).to_owned(), (*told).to_owned()))
            .collect()
    }

    fn ended(web: &WebSignIn, data: &Words) -> Result<Words, NotSignedIn> {
        let (says, hears) = channel();
        let _running = web.begin(data, move |done| says.send(done).unwrap());

        hears.recv_timeout(PATIENCE).unwrap()
    }

    #[test]
    fn the_page_is_opened_in_the_browser_and_what_openconnect_says_becomes_the_secrets() {
        let stage = Stage::new("web-signed-in");
        let web = stage.says(
            "echo \"COOKIE='a=b; c'\"\n\
             echo \"HOST='10.0.0.1'\"\n\
             echo \"CONNECT_URL='https://vpn.example.com/office'\"\n\
             echo \"FINGERPRINT='pin-sha256:abc='\"\n\
             echo \"RESOLVE='vpn.example.com:10.0.0.1'\"",
        );

        let signed = ended(&web, &words(&[("gateway", "vpn.example.com")])).unwrap();

        assert_eq!(
            signed,
            words(&[
                ("cookie", "a=b; c"),
                ("gateway", "https://vpn.example.com/office"),
                ("gwcert", "pin-sha256:abc="),
                ("resolve", "vpn.example.com:10.0.0.1"),
            ])
        );
        assert_eq!(
            fs::read_to_string(stage.path("browser.visited")).unwrap(),
            "https://login.example.com/sso"
        );

        let told = fs::read_to_string(stage.path("openconnect.told")).unwrap();

        assert!(told.starts_with("--authenticate\n--non-inter\n"), "{told}");
        assert!(told.ends_with("--\nvpn.example.com\n"), "{told}");
    }

    #[test]
    fn a_sign_in_that_ends_without_a_session_and_a_missing_openconnect_are_told_apart() {
        let stage = Stage::new("web-not-signed-in");
        let data = words(&[("gateway", "vpn.example.com")]);

        assert!(matches!(
            ended(&stage.says("exit 1"), &data),
            Err(NotSignedIn::Unfinished)
        ));

        let missing = WebSignIn::with(stage.path("nowhere"), stage.path("browser"));

        assert!(matches!(ended(&missing, &data), Err(NotSignedIn::Missing)));
    }

    #[test]
    fn what_is_called_off_does_not_run_on() {
        let stage = Stage::new("web-called-off");
        let web = stage.says("exec sleep 60");
        let (says, hears) = channel();

        let running = web.begin(&words(&[("gateway", "vpn.example.com")]), move |done| {
            says.send(done.is_err()).unwrap();
        });

        assert!(hears.recv_timeout(Duration::from_millis(300)).is_err());

        drop(running);

        assert_eq!(hears.recv_timeout(PATIENCE), Ok(true));
    }

    #[test]
    fn a_gateway_is_never_taken_for_an_option_and_a_script_runs_only_where_it_is_turned_on() {
        let script = Path::new("/home/x/check.sh").display().to_string();
        let data = |is_on| {
            words(&[
                ("gateway", "--config=/home/x/other"),
                ("protocol", "gp"),
                ("cacert", ""),
                ("csd_wrapper", &script),
                ("enable_csd_trojan", is_on),
            ])
        };

        assert_eq!(
            arguments(&data("no")),
            ["--protocol=gp", "--", "--config=/home/x/other"]
        );
        assert!(arguments(&data("yes")).contains(&"--csd-wrapper=/home/x/check.sh".to_owned()));
    }

    #[test]
    fn an_older_openconnect_names_only_the_host_and_half_an_answer_is_none() {
        let older = "COOKIE='c'\nHOST='10.0.0.1'\nFINGERPRINT='f'\nRESOLVE=";

        assert_eq!(
            secrets_in(older),
            Some(words(&[
                ("cookie", "c"),
                ("gateway", "10.0.0.1"),
                ("gwcert", "f")
            ]))
        );
        assert_eq!(secrets_in("COOKIE=''\nHOST='h'\nFINGERPRINT='f'"), None);
        assert_eq!(secrets_in("COOKIE='c'\nHOST='h'"), None);
    }
}
