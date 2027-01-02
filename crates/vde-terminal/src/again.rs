use std::{
    env,
    ffi::{OsStr, OsString},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

const SSH: &str = "ssh";
const ADDRESS: &str = "ssh://";
const LONGEST_NAME: usize = 253;
const LONGEST_USER: usize = 64;
const FLAGS_KEPT: &str = "46Cakx";
const FLAGS_LEFT_OUT: &str = "AfgKMNnqTtvXYy";
const TAKE_A_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
const VALUES_KEPT: &str = "BbcFiJlmp";
const VALUES_LEFT_OUT: &str = "DEeLPRSWw";
const SETTINGS_KEPT: [&str; 14] = [
    "addressfamily",
    "compression",
    "connecttimeout",
    "hostkeyalias",
    "identitiesonly",
    "identityfile",
    "port",
    "preferredauthentications",
    "proxyjump",
    "pubkeyauthentication",
    "serveralivecountmax",
    "serveraliveinterval",
    "user",
    "userknownhostsfile",
];
const SETTINGS_OF_FILES: [&str; 2] = ["identityfile", "userknownhostsfile"];
const SETTINGS_LEFT_OUT: [&str; 13] = [
    "controlmaster",
    "controlpath",
    "controlpersist",
    "dynamicforward",
    "forkafterauthentication",
    "forwardagent",
    "forwardx11",
    "localforward",
    "remotecommand",
    "remoteforward",
    "requesttty",
    "sessiontype",
    "tunnel",
];

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("`{host}` is not the name of a host")]
    HostUnusable { host: String },
    #[error("`{user}` is not the name of a user")]
    UserUnusable { user: String },
    #[error("`{port}` is not a port")]
    PortUnusable { port: String },
    #[error("`{option}` is not done again without being typed")]
    OptionUnknown { option: String },
    #[error("an argument is not text")]
    ArgumentUnreadable,
    #[error("no destination was given")]
    NoDestination,
    #[error("ssh is not on the path")]
    SshMissing,
    #[error("the ssh that runs is not the ssh on the path")]
    AnotherSsh,
    #[error("the folder ssh was started in is gone, and a path was said from there")]
    FolderGone,
    #[error("this pane is not connected by ssh")]
    NoConnection,
}

struct Destination<'a> {
    user: Option<&'a str>,
    host: &'a str,
    port: Option<u16>,
}

pub fn arguments_again(started: &[OsString]) -> Result<Vec<OsString>, Refusal> {
    let mut kept = Vec::new();
    let mut destination = None;
    let mut left = started.iter().skip(1);
    let mut takes_options = true;

    while let Some(argument) = left.next() {
        let said = argument.to_str().ok_or(Refusal::ArgumentUnreadable)?;

        if takes_options && said == "--" {
            takes_options = false;
            continue;
        }

        let Some(letters) = said
            .strip_prefix('-')
            .filter(|letters| takes_options && !letters.is_empty())
        else {
            if destination.is_some() {
                break;
            }

            destination = Some(said);
            continue;
        };

        keeps_of(letters, &mut left, &mut kept)?;
    }

    let destination = parted(destination.ok_or(Refusal::NoDestination)?)?;

    if let Some(port) = destination.port {
        kept.extend(["-p".into(), port.to_string().into()]);
    }

    let address = match destination.user {
        Some(user) => format!("{user}@{}", destination.host),
        None => destination.host.to_owned(),
    };

    kept.extend(["--".into(), address.into()]);
    Ok(kept)
}

fn keeps_of<'a>(
    letters: &str,
    left: &mut impl Iterator<Item = &'a OsString>,
    kept: &mut Vec<OsString>,
) -> Result<(), Refusal> {
    let unknown = |option: String| Refusal::OptionUnknown { option };

    for (place, letter) in letters.char_indices() {
        if !TAKE_A_VALUE.contains(letter) {
            if FLAGS_KEPT.contains(letter) {
                kept.push(format!("-{letter}").into());
            } else if !FLAGS_LEFT_OUT.contains(letter) {
                return Err(unknown(format!("-{letter}")));
            }

            continue;
        }

        let beside = &letters[place + letter.len_utf8()..];
        let value: OsString = if beside.is_empty() {
            left.next()
                .cloned()
                .ok_or_else(|| unknown(format!("-{letter}")))?
        } else {
            beside.into()
        };

        if letter == 'o' {
            let said = value.to_str().ok_or(Refusal::ArgumentUnreadable)?;
            let name = said
                .trim_start()
                .split(['=', ' ', '\t'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();

            if SETTINGS_LEFT_OUT.contains(&name.as_str()) {
                return Ok(());
            }

            if !SETTINGS_KEPT.contains(&name.as_str()) {
                return Err(unknown(format!("-o {name}")));
            }
        } else if VALUES_LEFT_OUT.contains(letter) {
            return Ok(());
        } else if !VALUES_KEPT.contains(letter) {
            return Err(unknown(format!("-{letter}")));
        }

        kept.extend([format!("-{letter}").into(), value]);
        return Ok(());
    }

    Ok(())
}

fn parted(said: &str) -> Result<Destination<'_>, Refusal> {
    let is_an_address = said
        .get(..ADDRESS.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(ADDRESS));
    let whole = if is_an_address {
        let rest = &said[ADDRESS.len()..];

        rest.split(['/', '?', '#']).next().unwrap_or(rest)
    } else {
        said
    };
    let (user, place) = match whole.rsplit_once('@') {
        Some((user, place)) => (Some(user), place),
        None => (None, whole),
    };

    let (host, port) = if is_an_address {
        parted_from_its_port(place)
    } else {
        (place, None)
    };

    if !is_a_name(host, "._-:%") {
        return Err(Refusal::HostUnusable {
            host: host.to_owned(),
        });
    }

    if let Some(user) = user
        && !(is_a_name(user, "._-+") && user.len() <= LONGEST_USER)
    {
        return Err(Refusal::UserUnusable {
            user: user.to_owned(),
        });
    }

    let port = port
        .map(|port| {
            port.parse()
                .ok()
                .filter(|port| *port > 0)
                .ok_or_else(|| Refusal::PortUnusable {
                    port: port.to_owned(),
                })
        })
        .transpose()?;

    Ok(Destination { user, host, port })
}

fn parted_from_its_port(place: &str) -> (&str, Option<&str>) {
    if let Some((host, rest)) = place
        .strip_prefix('[')
        .and_then(|place| place.split_once(']'))
    {
        return (host, rest.strip_prefix(':'));
    }

    match place.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (place, None),
    }
}

fn is_a_name(name: &str, marks: &str) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST_NAME
        && name
            .starts_with(|first: char| first.is_ascii_alphanumeric() || matches!(first, '_' | ':'))
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || marks.contains(letter))
}

pub fn says_something_relative(again: &[OsString]) -> bool {
    let options = again
        .iter()
        .position(|argument| argument == "--")
        .map_or(again, |end| &again[..end]);

    options.windows(2).any(|pair| {
        let [option, value] = pair else {
            return false;
        };
        let value = value.to_string_lossy();

        match option.to_str() {
            Some("-i" | "-F") => is_relative(&value),

            Some("-o") => value
                .trim_start()
                .split_once(['=', ' ', '\t'])
                .filter(|(name, _)| {
                    SETTINGS_OF_FILES
                        .iter()
                        .any(|of_files| name.eq_ignore_ascii_case(of_files))
                })
                .is_some_and(|(_, files)| {
                    files
                        .trim_start_matches(['=', ' ', '\t'])
                        .split_whitespace()
                        .any(is_relative)
                }),

            _ => false,
        }
    })
}

fn is_relative(file: &str) -> bool {
    let file = file.trim_matches('"');

    file != "none" && !["/", "~", "%d"].iter().any(|start| file.starts_with(start))
}

pub fn ssh_on(path: &OsStr) -> Option<PathBuf> {
    env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(SSH))
        .find(|file| is_run(file))
}

fn is_run(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::{OsStr, OsString},
        fs,
        os::unix::{ffi::OsStringExt, fs::PermissionsExt},
        process,
    };

    use super::{Refusal, arguments_again, says_something_relative, ssh_on};

    fn again(line: &str) -> Result<String, Refusal> {
        let started = line.split(' ').map(OsString::from).collect::<Vec<_>>();
        let said = arguments_again(&started)?
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();

        Ok(said.join(" "))
    }

    fn assert_again(cases: &[(&str, &str)]) {
        for (line, wanted) in cases {
            assert_eq!(again(line).as_deref(), Ok(*wanted), "{line}");
        }
    }

    #[test]
    fn the_destination_port_user_jump_identity_and_config_are_kept() {
        assert_again(&[
            ("ssh box", "-- box"),
            ("ssh me@box", "-- me@box"),
            ("ssh -p 2222 box", "-p 2222 -- box"),
            ("ssh -p2222 box", "-p 2222 -- box"),
            ("ssh -l me box", "-l me -- box"),
            ("ssh box -l me", "-l me -- box"),
            ("ssh -J hop box", "-J hop -- box"),
            ("ssh -i /k box", "-i /k -- box"),
            ("ssh -F /c box", "-F /c -- box"),
            ("ssh -o ProxyJump=hop box", "-o ProxyJump=hop -- box"),
            (
                "ssh -oIdentitiesOnly=yes -- box",
                "-o IdentitiesOnly=yes -- box",
            ),
            ("ssh -o Port=9 box", "-o Port=9 -- box"),
            ("ssh -4 box", "-4 -- box"),
            ("ssh -6Ca box", "-6 -C -a -- box"),
            (
                "ssh -b 10.0.0.1 -B eth0 -c x -m y box",
                "-b 10.0.0.1 -B eth0 -c x -m y -- box",
            ),
            ("ssh ssh://me@box:2222/path", "-p 2222 -- me@box"),
            ("ssh ssh://[fe80::1]:22", "-p 22 -- fe80::1"),
            ("ssh me@fe80::1%eth0", "-- me@fe80::1%eth0"),
        ]);
    }

    #[test]
    fn what_the_connection_carried_is_left_out() {
        assert_again(&[
            ("ssh box ls -la", "-- box"),
            ("ssh box -- ls", "-- box"),
            ("ssh -L 80:a:80 box", "-- box"),
            ("ssh -L80:a:80 box", "-- box"),
            ("ssh -R 80:a:80 box", "-- box"),
            ("ssh -D 1080 box", "-- box"),
            ("ssh -W a:1 box", "-- box"),
            ("ssh -w 0:0 box", "-- box"),
            ("ssh -N box", "-- box"),
            ("ssh -f box", "-- box"),
            ("ssh -M box", "-- box"),
            ("ssh -S /s box", "-- box"),
            ("ssh -A box", "-- box"),
            ("ssh -tvXnT box", "-- box"),
            ("ssh -o ControlMaster=auto box", "-- box"),
            ("ssh -oControlPath=/s box", "-- box"),
            ("ssh -o ControlPersist=10m box", "-- box"),
            ("ssh -o LocalForward=1 box", "-- box"),
            ("ssh -o RemoteForward=1 box", "-- box"),
            ("ssh -o DynamicForward=1 box", "-- box"),
            ("ssh -o RemoteCommand=x box", "-- box"),
            ("ssh -o ForwardAgent=yes box", "-- box"),
            ("ssh -E /log -e none box", "-- box"),
            ("ssh -Nfp 22 box", "-p 22 -- box"),
        ]);
    }

    #[test]
    fn what_is_not_known_refuses_the_whole_command() {
        for line in [
            "ssh -Z box",
            "ssh -s box sftp",
            "ssh -G box",
            "ssh -V",
            "ssh -I /tmp/x.so box",
            "ssh -O exit box",
            "ssh -Q cipher",
            "ssh -o ProxyCommand=x box",
            "ssh -oLocalCommand=x box",
            "ssh -o StrictHostKeyChecking=no box",
            "ssh box -p",
            "ssh --help box",
        ] {
            assert!(
                matches!(again(line), Err(Refusal::OptionUnknown { .. })),
                "{line}: {:?}",
                again(line)
            );
        }

        assert_eq!(again("ssh"), Err(Refusal::NoDestination));
        assert_eq!(again("ssh -v"), Err(Refusal::NoDestination));

        for line in [
            "ssh -- -oProxyCommand=x",
            "ssh ho'st",
            "ssh a;b",
            "ssh ssh://",
        ] {
            assert!(
                matches!(again(line), Err(Refusal::HostUnusable { .. })),
                "{line}"
            );
        }

        assert!(matches!(
            again("ssh a:b@box"),
            Err(Refusal::UserUnusable { .. })
        ));
        assert!(matches!(
            again("ssh ssh://box:0"),
            Err(Refusal::PortUnusable { .. })
        ));

        let unreadable = [OsString::from("ssh"), OsString::from_vec(vec![b'b', 0xff])];

        assert_eq!(
            arguments_again(&unreadable),
            Err(Refusal::ArgumentUnreadable)
        );
    }

    #[test]
    fn a_path_said_from_the_folder_it_was_started_in_is_told_apart() {
        let says = |line: &str| {
            let started = line.split(' ').map(OsString::from).collect::<Vec<_>>();

            says_something_relative(&arguments_again(&started).unwrap())
        };

        for line in [
            "ssh -i key box",
            "ssh -ikey box",
            "ssh -F conf box",
            "ssh -o IdentityFile=key box",
            "ssh -oUserKnownHostsFile=known box",
        ] {
            assert!(says(line), "{line}");
        }

        for line in [
            "ssh box",
            "ssh -i /k box",
            "ssh -i ~/k box",
            "ssh -F none box",
            "ssh -o IdentityFile=%d/k box",
            "ssh -J hop -l me -p 2 box",
            "ssh box cat key",
        ] {
            assert!(!says(line), "{line}");
        }
    }

    #[test]
    fn ssh_is_the_first_on_the_path_that_may_be_run() {
        let folder = env::temp_dir().join(format!("vde-terminal-ssh-path-{}", process::id()));
        let (plain, run) = (folder.join("plain"), folder.join("run"));

        for (folder, mode) in [(&plain, 0o644), (&run, 0o755)] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("ssh"), "").unwrap();
            fs::set_permissions(folder.join("ssh"), fs::Permissions::from_mode(mode)).unwrap();
        }

        let path = env::join_paths([&plain, &run]).unwrap();
        let found = ssh_on(&path);

        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(found, Some(run.join("ssh")));
        assert_eq!(ssh_on(OsStr::new("")), None);
        assert_eq!(ssh_on(OsStr::new("relative")), None);
    }
}
