use std::ffi::OsString;

use vde_toolkit::widgets::{Host, Name};

const LONGEST_NAME: usize = 64;
const KEPT_OF_ITS_START: usize = 40;
const ADDRESS: &str = "ssh://";
const BETWEEN: &str = " · ";
const OF_MOSH: &str = "-# ";
const INVISIBLE_LETTERS: [char; 5] = ['\u{115f}', '\u{1160}', '\u{17b4}', '\u{3164}', '\u{ffa0}'];

const OF_A_CONTAINER: Guide = Guide {
    verbs: &["exec", "attach"],
    before_the_verb: Options {
        flags: "D",
        letters: "Hcl",
        long_flags: &["--debug", "--tls", "--tlsverify", "--remote", "--syslog"],
        long_words: &[
            "--host",
            "--context",
            "--config",
            "--log-level",
            "--url",
            "--connection",
            "--identity",
            "--root",
            "--runroot",
            "--namespace",
        ],
    },
    after_the_verb: Options {
        flags: "itd",
        letters: "euw",
        long_flags: &[
            "--interactive",
            "--tty",
            "--detach",
            "--privileged",
            "--no-stdin",
            "--sig-proxy",
        ],
        long_words: &[
            "--env",
            "--env-file",
            "--user",
            "--workdir",
            "--detach-keys",
            "--preserve-fd",
            "--preserve-fds",
        ],
    },
    also_named: &["container"],
    ends_at_dashes: true,
};

const OF_LXD: Guide = Guide {
    verbs: &["exec", "shell", "console"],
    before_the_verb: Options {
        flags: "qv",
        letters: "",
        long_flags: &["--debug", "--verbose", "--quiet", "--force-local"],
        long_words: &["--project"],
    },
    after_the_verb: Options {
        flags: "tTnq",
        letters: "",
        long_flags: &[
            "--force-interactive",
            "--force-noninteractive",
            "--disable-stdin",
        ],
        long_words: &["--env", "--user", "--group", "--cwd", "--mode", "--project"],
    },
    also_named: &[],
    ends_at_dashes: true,
};

#[derive(Clone, Copy)]
struct Options {
    flags: &'static str,
    letters: &'static str,
    long_flags: &'static [&'static str],
    long_words: &'static [&'static str],
}

#[derive(Clone, Copy)]
struct Guide {
    verbs: &'static [&'static str],
    before_the_verb: Options,
    after_the_verb: Options,
    also_named: &'static [&'static str],
    ends_at_dashes: bool,
}

const fn straight_to(options: Options) -> Guide {
    Guide {
        verbs: &[],
        before_the_verb: options,
        after_the_verb: options,
        also_named: &[],
        ends_at_dashes: false,
    }
}

const fn short(flags: &'static str, letters: &'static str) -> Options {
    Options {
        flags,
        letters,
        long_flags: &[],
        long_words: &[],
    }
}

impl Guide {
    fn of(program: &str) -> Option<Self> {
        Some(match program {
            "ssh" => straight_to(short("46AaCfgKkMNnqsTtVvXxYy", "BbcDEeFIiJLlmOoPpQRSWw")),
            "sftp" => straight_to(short("1246AaCfNpqrv", "BbcDFiJloPRSsX")),

            "mosh-client" => straight_to(Options {
                flags: "46an",
                letters: "p",
                long_flags: &["--no-init", "--local"],
                long_words: &["--port", "--predict", "--ssh", "--server"],
            }),

            "et" => straight_to(Options {
                flags: "efxhN",
                letters: "cprtukv",
                long_flags: &["--forward-ssh-agent", "--no-terminal"],
                long_words: &[
                    "--command",
                    "--port",
                    "--tunnel",
                    "--reversetunnel",
                    "--username",
                    "--jumphost",
                    "--jport",
                    "--terminal-path",
                ],
            }),

            "telnet" => straight_to(short("468EFKLacdfrx", "belnXSk")),
            "docker" | "podman" => OF_A_CONTAINER,
            "lxc" | "incus" => OF_LXD,

            "kubectl" => Self {
                verbs: &["exec", "attach"],
                before_the_verb: Options {
                    flags: "",
                    letters: "ns",
                    long_flags: &["--insecure-skip-tls-verify"],
                    long_words: &[
                        "--namespace",
                        "--context",
                        "--cluster",
                        "--kubeconfig",
                        "--server",
                        "--user",
                        "--token",
                        "--as",
                    ],
                },
                after_the_verb: Options {
                    flags: "itq",
                    letters: "ncs",
                    long_flags: &["--stdin", "--tty", "--quiet"],
                    long_words: &[
                        "--namespace",
                        "--container",
                        "--context",
                        "--cluster",
                        "--kubeconfig",
                        "--pod-running-timeout",
                    ],
                },
                also_named: &[],
                ends_at_dashes: true,
            },

            "machinectl" => Self {
                verbs: &["shell", "login"],
                before_the_verb: Options {
                    flags: "ql",
                    letters: "EMHp",
                    long_flags: &["--quiet", "--full", "--no-pager", "--no-ask-password"],
                    long_words: &["--uid", "--setenv", "--machine", "--host", "--property"],
                },
                after_the_verb: Options {
                    flags: "ql",
                    letters: "EMHp",
                    long_flags: &["--quiet", "--full", "--no-pager", "--no-ask-password"],
                    long_words: &["--uid", "--setenv", "--machine", "--host", "--property"],
                },
                also_named: &[],
                ends_at_dashes: true,
            },

            _ => return None,
        })
    }

    fn led_to<'a>(&self, arguments: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
        let mut left = arguments.into_iter();
        let mut has_its_verb = self.verbs.is_empty();
        let mut takes_options = true;

        while let Some(argument) = left.next() {
            let options = if has_its_verb {
                self.after_the_verb
            } else {
                self.before_the_verb
            };

            if takes_options && argument == "--" {
                if self.ends_at_dashes {
                    return None;
                }

                takes_options = false;
                continue;
            }

            if takes_options && let Some(long) = argument.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, _)) => (&argument[..name.len() + 2], true),
                    None => (argument, false),
                };

                if options.long_words.contains(&name) {
                    if !value {
                        left.next()?;
                    }
                } else if !options.long_flags.contains(&name) {
                    return None;
                }

                continue;
            }

            if takes_options
                && let Some(letters) = argument
                    .strip_prefix('-')
                    .filter(|letters| !letters.is_empty())
            {
                for (place, letter) in letters.char_indices() {
                    if options.letters.contains(letter) {
                        if place + letter.len_utf8() == letters.len() {
                            left.next()?;
                        }

                        break;
                    }

                    if !options.flags.contains(letter) {
                        return None;
                    }
                }

                continue;
            }

            if has_its_verb {
                return Some(argument);
            }

            if self.verbs.contains(&argument) {
                has_its_verb = true;
            } else if !self.also_named.contains(&argument) {
                return None;
            }
        }

        None
    }
}

pub fn host_in(program: &str, arguments: &[OsString]) -> Option<Host> {
    let guide = Guide::of(program)?;
    let said = arguments
        .iter()
        .skip(1)
        .map_while(|argument| argument.to_str())
        .collect::<Vec<_>>();

    let led_to = match said.first() {
        Some(asked) if program == "mosh-client" => {
            let asked = asked.strip_prefix(OF_MOSH)?.trim_end_matches('|');

            guide.led_to(asked.split_whitespace())
        }

        _ if program == "sftp" => guide.led_to(said).map(without_its_path),
        _ => guide.led_to(said),
    }?;
    let whole = led_to
        .strip_prefix(ADDRESS)
        .unwrap_or(led_to)
        .trim_end_matches('/');
    let place = whole.rsplit_once('@').map_or(whole, |(_, place)| place);

    let name = shown(without_its_port(place));

    Host::of(&name, whole)
}

fn shown(name: &str) -> String {
    let seen = name
        .chars()
        .filter(|letter| is_seen_in_a_name(*letter))
        .collect::<Vec<_>>();

    if seen.len() <= LONGEST_NAME {
        return seen.into_iter().collect();
    }

    let start = seen.iter().take(KEPT_OF_ITS_START);
    let end = seen
        .iter()
        .skip(seen.len() + 1 + KEPT_OF_ITS_START - LONGEST_NAME);

    start.chain([&'…']).chain(end).collect()
}

fn is_seen_in_a_name(letter: char) -> bool {
    (letter.is_alphanumeric() || "._-:%+/".contains(letter)) && !INVISIBLE_LETTERS.contains(&letter)
}

fn without_its_path(place: &str) -> &str {
    if let Some(address) = place.strip_prefix("sftp://") {
        return address.split('/').next().unwrap_or(address);
    }

    let after = place.find(']').unwrap_or(0);

    place[after..]
        .find(':')
        .map_or(place, |end| &place[..after + end])
}

fn without_its_port(place: &str) -> &str {
    if let Some((host, _)) = place
        .strip_prefix('[')
        .and_then(|place| place.split_once(']'))
    {
        return host;
    }

    match place.split_once(':') {
        Some((host, port)) if port.bytes().all(|letter| letter.is_ascii_digit()) => host,
        _ => place,
    }
}

fn names(title: &str, host: &Host) -> bool {
    title.split_whitespace().any(|word| {
        let (after_the_at, place) = match word.rsplit_once('@') {
            Some((_, place)) => (true, place),
            None => (false, word.strip_prefix(ADDRESS).unwrap_or(word)),
        };
        let place = place.trim_end_matches([':', '/', ',', ')', ']']);
        let place = without_its_port(place.trim_start_matches(['(', '[']));

        place.eq_ignore_ascii_case(&host.name) || after_the_at && host.is_called(place)
    })
}

pub fn folder_of_a_prompt(title: &str) -> Option<&str> {
    let title = title.trim();
    let is_a_path = |text: &&str| {
        *text == "~" || (text.starts_with('/') || text.starts_with("~/")) && !text.contains(' ')
    };

    Some(title).filter(is_a_path).or_else(|| {
        let (who, path) = title.split_once(':')?;
        let is_a_person = who.contains('@') && !who.contains(char::is_whitespace);

        Some(path.trim_start()).filter(|path| is_a_person && is_a_path(path))
    })
}

pub fn name_of_a_folder(path: &str) -> Name {
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|last| !last.is_empty())
        .unwrap_or("/");

    Name {
        what: last.to_owned(),
        folder: None,
        whole: path.to_owned(),
    }
}

pub fn titled(title: &str, program: &str, host: Option<&Host>) -> (String, Name) {
    let name = Name::of(title, program, "");
    let Some(host) = host.filter(|host| !names(title, host)) else {
        return (title.to_owned(), name);
    };

    if title.is_empty() || title == program {
        let alone = Name {
            what: host.name.clone(),
            folder: None,
            whole: host.name.clone(),
        };

        return (host.name.clone(), alone);
    }

    let beside = |text: &str| format!("{}{BETWEEN}{text}", host.name);
    let name = Name {
        what: beside(&name.what),
        whole: beside(&name.whole),
        folder: name.folder,
    };

    (beside(title), name)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use vde_toolkit::widgets::Host;

    use super::{LONGEST_NAME, host_in, titled};

    fn led_to(arguments: &[&str]) -> Option<String> {
        let words = arguments.iter().map(OsString::from).collect::<Vec<_>>();

        host_in(arguments[0], &words).map(|host| host.name)
    }

    fn by_words(line: &str) -> Option<String> {
        led_to(&line.split(' ').collect::<Vec<_>>())
    }

    #[test]
    fn every_program_of_the_guide_is_led_to_its_computer_among_its_options() {
        for (line, wanted) in [
            ("ssh box", "box"),
            (
                "ssh -vp2222 -i /key -L 80:a:80 -A me@box.lan ls -la",
                "box.lan",
            ),
            ("ssh -l me -J hop -- box", "box"),
            ("ssh box -l me", "box"),
            ("ssh ssh://me@box:2222/", "box"),
            ("ssh fe80::1", "fe80::1"),
            ("ssh ssh://[fe80::1]:22", "fe80::1"),
            ("ssh me@[::1]", "::1"),
            ("sftp -P 2222 me@box:/srv", "box"),
            ("sftp -- box:src", "box"),
            ("sftp sftp://me@box:2222/srv/a", "box"),
            ("sftp me@[fe80::1]:a:b", "fe80::1"),
            ("et -p 2022 me@box:2022", "box"),
            ("et --port=2022 box", "box"),
            ("telnet -l me box 23", "box"),
            ("docker exec -it -u root web bash", "web"),
            ("docker container exec web sh", "web"),
            ("docker attach --detach-keys=x web", "web"),
            ("podman --log-level=debug exec -ite A=1 db sh", "db"),
            ("lxc exec --env A=1 c1 -- bash", "c1"),
            ("incus exec c1 -- bash", "c1"),
            ("incus shell remote:c1", "remote:c1"),
            ("kubectl -n prod exec -it pod-1 -c app -- sh", "pod-1"),
            ("kubectl attach pod/web", "pod/web"),
            ("machinectl shell me@fedora", "fedora"),
            ("machinectl --uid=me login box", "box"),
        ] {
            assert_eq!(by_words(line).as_deref(), Some(wanted), "{line}");
        }

        assert_eq!(
            led_to(&["mosh-client", "-# -p 60001 me@box |", "10.0.0.7", "60001"]).as_deref(),
            Some("box")
        );
    }

    #[test]
    fn what_cannot_be_read_surely_names_no_computer() {
        for line in [
            "ssh",
            "ssh -V",
            "ssh -p",
            "ssh -Z box",
            "ssh --port 22 box",
            "sftp -Z box",
            "docker compose up",
            "docker ps",
            "docker exec",
            "docker web",
            "docker exec --gpus all web sh",
            "docker exec --latest sh",
            "docker exec -- sh",
            "kubectl get pods",
            "kubectl exec -f pod.yaml -- sh",
            "kubectl exec --unheard-of web sh",
            "machinectl list",
            "machinectl shell",
            "lxc list",
            "adb shell",
            "nsenter -t 1",
            "vim box",
        ] {
            assert_eq!(by_words(line), None, "{line}");
        }

        assert_eq!(led_to(&["mosh-client", "10.0.0.7", "60001"]), None);
        assert_eq!(led_to(&["ssh", ""]), None);
    }

    #[test]
    fn a_hostile_name_is_shown_without_what_cannot_be_seen_or_turns_the_writing_around() {
        for (said, shown) in [
            ("ssh\u{0}x", "sshx"),
            ("bo\u{1b}]0;x\u{7}x", "bo0xx"),
            ("\u{202e}moc.elpmaxe", "moc.elpmaxe"),
            ("a\u{200b}b\u{2066}c\u{200f}d\u{feff}e\u{ad}f", "abcdef"),
            ("a\u{3164}b\u{115f}c", "abc"),
            ("a\u{e0041}b", "ab"),
        ] {
            assert_eq!(led_to(&["ssh", said]).as_deref(), Some(shown), "{said:?}");
        }

        assert_eq!(led_to(&["ssh", "\u{202e}\u{200b}"]), None);

        let long = format!("a{}.evil.org", "b".repeat(10_000));
        let cut = led_to(&["ssh", &long]).unwrap();

        assert_eq!(cut.chars().count(), LONGEST_NAME);
        assert!(cut.starts_with("abbbb") && cut.ends_with("bbb.evil.org") && cut.contains('…'));
    }

    #[test]
    fn a_title_says_the_computer_first_and_never_twice() {
        let box_ = Host::of("box", "me@box").unwrap();
        let beside = |title: &str, program: &str| titled(title, program, Some(&box_));

        for (title, program, wanted) in [
            ("vim notes", "bash", "box · vim notes"),
            ("bash", "bash", "box"),
            ("ssh", "ssh", "box"),
            ("", "fish", "box"),
            ("me@box: ~/code", "bash", "me@box: ~/code"),
            ("me@box.lan:~", "bash", "me@box.lan:~"),
            ("ssh me@box:2222", "bash", "ssh me@box:2222"),
            ("SSH BOX", "bash", "SSH BOX"),
            ("htop on box,", "bash", "htop on box,"),
            ("vim box.txt", "bash", "box · vim box.txt"),
            ("boxer", "bash", "box · boxer"),
        ] {
            assert_eq!(beside(title, program).0, wanted, "{title}");
        }

        let (_, name) = beside("me@pi: ~/code", "bash");

        assert_eq!(name.what, "box · me@pi");
        assert_eq!(name.folder.as_deref(), Some("code"));
        assert_eq!(titled("vim", "bash", None).0, "vim");
    }
}
