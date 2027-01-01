use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use vde_core::{Secret, without_percents};
use vde_secrets_client::{Attributes, Client, Item, Result};
use vde_work::Question;

use crate::{caller::Tool, words};

const SCHEMA: &str = "xdg:schema";
const OF_A_KEY: &str = "org.freedesktop.Secret.Generic";
const OF_A_HOST: &str = "org.gnome.keyring.NetworkPassword";
const OF_GIT: &str = "org.git.Password";
const OF_A_GIT_NAME: &str = "org.vde.askpass.GitName";
const OURS: (&str, &str) = ("application", "vde-askpass");
const KEY_FILE: &str = "vde-key-file";

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    wanted: Attributes,
    label: String,
    key: Option<PathBuf>,
}

#[derive(Debug)]
pub enum Kept {
    Nothing,
    Value(Secret),
    OfAnotherKey,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Remote {
    protocol: String,
    person: Option<String>,
    server: String,
    port: Option<String>,
    object: Option<String>,
}

impl Entry {
    pub fn of(question: &Question, tool: Tool, folder: Option<&Path>) -> Option<Self> {
        match (question, tool) {
            (Question::Passphrase { key }, Tool::Ssh | Tool::SshKeygen) => {
                Self::of_a_key(key, folder)
            }

            (Question::Password { person, host }, Tool::Ssh) => Some(Self {
                wanted: attributes([
                    (SCHEMA, OF_A_HOST),
                    ("protocol", "ssh"),
                    ("server", host),
                    ("user", person),
                ]),
                label: words::kept_password(host, person),
                key: None,
            }),

            (Question::GitName { at }, Tool::GitRemote) => {
                let remote = Remote::at(at)?;

                Some(Self {
                    wanted: remote.attributes(OF_A_GIT_NAME),
                    label: words::kept_git_name(&remote.server),
                    key: None,
                })
            }

            (Question::GitPassword { at }, Tool::GitRemote) => {
                let remote = Remote::at(at)?;
                let mut wanted = remote.attributes(OF_GIT);

                wanted.extend(remote.person.map(|person| ("user".to_owned(), person)));

                Some(Self {
                    wanted,
                    label: words::kept_git_password(&remote.server),
                    key: None,
                })
            }

            _ => None,
        }
    }

    fn of_a_key(key: &str, folder: Option<&Path>) -> Option<Self> {
        let key = Path::new(key);
        let path: PathBuf = if key.is_absolute() {
            key.components().collect()
        } else {
            folder?.join(key).components().collect()
        };
        let name = path.file_name()?.to_string_lossy().into_owned();
        let unique = format!("ssh-store:{}", path.to_str()?);

        Some(Self {
            wanted: attributes([(SCHEMA, OF_A_KEY), ("unique", &unique)]),
            label: words::kept_key(name),
            key: Some(path),
        })
    }

    pub fn key(&self) -> Option<&Path> {
        self.key.as_deref()
    }

    pub fn named(&self) -> Vec<(&str, &str)> {
        let mut named: Vec<(&str, &str)> = self
            .wanted
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();

        named.sort_unstable();
        named
    }

    pub fn remembered(&self, client: &Client) -> Result<Kept> {
        let Some(item) = self.found(client)?.into_iter().next() else {
            return Ok(Kept::Nothing);
        };
        let kept = client.attributes_of(&item)?;
        let is_of_another_key = kept
            .get(KEY_FILE)
            .is_some_and(|mark| Some(mark) != self.key_mark().as_ref());

        if is_of_another_key {
            return Ok(Kept::OfAnotherKey);
        }

        let value = client.value_of(&item)?;
        let first = value.reveal().lines().next().unwrap_or_default();

        Ok(if first.is_empty() {
            Kept::Nothing
        } else {
            Kept::Value(Secret::of(first))
        })
    }

    pub fn keeps(&self, client: &Client, value: &Secret) -> Result<()> {
        let mut attributes = self.ours();

        attributes.extend(self.key_mark().map(|mark| (KEY_FILE.to_owned(), mark)));
        self.forgets(client)?;
        client.keeps(self.label.clone(), attributes, value)
    }

    pub fn forgets(&self, client: &Client) -> Result<()> {
        for item in client.found(&self.ours())? {
            client.forgets(&item)?;
        }

        Ok(())
    }

    fn found(&self, client: &Client) -> Result<Vec<Item>> {
        let ours = client.found(&self.ours())?;

        if !ours.is_empty() {
            return Ok(ours);
        }

        let mut others = Vec::new();

        for item in client.found(&self.wanted)? {
            let kept = client.attributes_of(&item)?;
            let is_of_the_same_place = ["port", "object"]
                .into_iter()
                .all(|name| kept.get(name) == self.wanted.get(name));

            if is_of_the_same_place {
                others.push(item);
            }
        }

        Ok(others)
    }

    fn ours(&self) -> Attributes {
        let mut ours = self.wanted.clone();

        ours.insert(OURS.0.to_owned(), OURS.1.to_owned());
        ours
    }

    fn key_mark(&self) -> Option<String> {
        let file = fs::metadata(self.key.as_ref()?).ok()?;

        Some(format!(
            "{}.{:09}:{}",
            file.mtime(),
            file.mtime_nsec(),
            file.len()
        ))
    }
}

impl Remote {
    fn at(url: &str) -> Option<Self> {
        let (protocol, rest) = url.split_once("://")?;
        let (authority, object) = rest.split_once('/').unwrap_or((rest, ""));
        let (person, host) = authority
            .rsplit_once('@')
            .map_or((None, authority), |(person, host)| (Some(person), host));
        let (server, port) = host
            .rsplit_once(':')
            .filter(|(_, port)| port.parse::<u16>().is_ok())
            .map_or((host, None), |(server, port)| (server, Some(port)));
        let decoded = |text: &str| String::from_utf8_lossy(&without_percents(text)).into_owned();
        let object = Some(decoded(object)).filter(|object| !object.is_empty());

        Some(Self {
            protocol: protocol.to_owned(),
            person: person.map(decoded),
            server: decoded(server),
            port: port.map(str::to_owned),
            object,
        })
    }

    fn attributes(&self, schema: &str) -> Attributes {
        let mut attributes = attributes([
            (SCHEMA, schema),
            ("protocol", &self.protocol),
            ("server", &self.server),
        ]);
        let told = [("port", &self.port), ("object", &self.object)];

        attributes.extend(
            told.into_iter()
                .filter_map(|(name, value)| Some((name.to_owned(), value.clone()?))),
        );
        attributes
    }
}

pub fn forgets_a_rejected_login(client: &Client, told: &str) -> Result<()> {
    let said = |name: &str| {
        told.lines().find_map(|line| {
            line.strip_prefix(name)?
                .strip_prefix('=')
                .filter(|value| !value.is_empty())
        })
    };
    let (Some(protocol), Some(host)) = (said("protocol"), said("host")) else {
        return Ok(());
    };
    let path = said("path").map_or_else(String::new, |path| format!("/{path}"));
    let Some(mut remote) = Remote::at(&format!("{protocol}://{host}{path}")) else {
        return Ok(());
    };

    remote.person = said("username").map(str::to_owned);

    let mut password = remote.attributes(OF_GIT);

    password.extend(
        remote
            .person
            .clone()
            .map(|person| ("user".to_owned(), person)),
    );

    for mut wanted in [password, remote.attributes(OF_A_GIT_NAME)] {
        wanted.insert(OURS.0.to_owned(), OURS.1.to_owned());

        for item in client.found(&wanted)? {
            client.forgets(&item)?;
        }
    }

    Ok(())
}

fn attributes<const MANY: usize>(told: [(&str, &str); MANY]) -> Attributes {
    told.into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use vde_work::Question;

    use super::{Entry, Remote};
    use crate::caller::Tool;

    fn passphrase(key: &str) -> Question {
        Question::Passphrase {
            key: key.to_owned(),
        }
    }

    #[test]
    fn a_key_is_one_entry_however_it_is_named_and_the_one_other_tools_look_for() {
        let folder = Some(Path::new("/home/ada/.ssh"));
        let whole = Entry::of(&passphrase("/home/ada/.ssh/id_ed25519"), Tool::Ssh, None).unwrap();
        let near = Entry::of(&passphrase("./id_ed25519"), Tool::Ssh, folder).unwrap();

        assert_eq!(near, whole);
        assert_eq!(
            whole.named(),
            [
                ("unique", "ssh-store:/home/ada/.ssh/id_ed25519"),
                ("xdg:schema", "org.freedesktop.Secret.Generic"),
            ]
        );
        assert_eq!(whole.label, "SSH key id_ed25519");
        assert_eq!(Entry::of(&passphrase("id_ed25519"), Tool::Ssh, None), None);
    }

    #[test]
    fn only_the_tool_that_asks_such_a_thing_has_it_remembered() {
        let password = Question::Password {
            person: "ada".to_owned(),
            host: "files.example".to_owned(),
        };
        let git = Question::GitPassword {
            at: "https://ada@git.example".to_owned(),
        };

        assert!(Entry::of(&password, Tool::Ssh, None).is_some());
        assert!(Entry::of(&password, Tool::GitRemote, None).is_none());
        assert!(Entry::of(&git, Tool::GitRemote, None).is_some());
        assert!(Entry::of(&git, Tool::Ssh, None).is_none());

        for never in [
            Question::Sudo { person: None },
            Question::Pin {
                of: "card".to_owned(),
            },
            Question::UnknownHost {
                host: "files.example".to_owned(),
                kind: "ED25519".to_owned(),
                fingerprint: "SHA256:abc".to_owned(),
            },
            Question::FromAServer {
                server: "ada@files.example".to_owned(),
                said: "Verification code: ".to_owned(),
            },
            Question::Other {
                said: "Enter lock password: ".to_owned(),
            },
        ] {
            for tool in [Tool::Ssh, Tool::SshKeygen, Tool::Git, Tool::GitRemote] {
                assert_eq!(Entry::of(&never, tool, None), None, "{never:?}");
            }
        }
    }

    #[test]
    fn a_server_of_git_is_told_apart_by_its_protocol_port_and_path() {
        assert_eq!(
            Remote::at("https://ada%40work@git.example:8443/team/the%20thing.git"),
            Some(Remote {
                protocol: "https".to_owned(),
                person: Some("ada@work".to_owned()),
                server: "git.example".to_owned(),
                port: Some("8443".to_owned()),
                object: Some("team/the thing.git".to_owned()),
            })
        );
        assert_eq!(
            Remote::at("https://git.example"),
            Some(Remote {
                protocol: "https".to_owned(),
                server: "git.example".to_owned(),
                ..Remote::default()
            })
        );
        assert_eq!(Remote::at("git.example"), None);
    }
}
