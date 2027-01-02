use std::{ffi::OsString, path::PathBuf};

use crate::asked::Start;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    pub address: String,
    pub folder: Option<PathBuf>,
    options: Vec<OsString>,
}

impl Connection {
    pub fn made_by(ssh: &Start) -> Option<Self> {
        let [_, options @ .., _, address] = &ssh.command[..] else {
            return None;
        };

        Some(Self {
            name: ssh.reaches.clone()?,
            address: address.to_str()?.to_owned(),
            folder: ssh.folder.clone(),
            options: options.to_vec(),
        })
    }

    pub fn place_of(&self, path: &str) -> String {
        let (user, host) = match self.address.rsplit_once('@') {
            Some((user, host)) => (format!("{user}@"), host),
            None => (String::new(), self.address.as_str()),
        };

        if host.contains(':') {
            format!("{user}[{host}]:{path}")
        } else {
            format!("{user}{host}:{path}")
        }
    }

    pub fn options_of_a_transfer(&self) -> Vec<OsString> {
        let mut arguments = Vec::new();
        let mut options = self.options.iter();

        while let Some(option) = options.next() {
            let named = match option.to_str() {
                Some("-4" | "-6" | "-C") => {
                    arguments.push(option.clone());
                    continue;
                }

                Some("-c" | "-F" | "-i" | "-J" | "-o") => None,
                Some("-b") => Some("BindAddress="),
                Some("-B") => Some("BindInterface="),
                Some("-l") => Some("User="),
                Some("-m") => Some("MACs="),
                Some("-p") => Some("Port="),
                _ => continue,
            };
            let value = options.next().cloned().unwrap_or_default();

            match named {
                None => arguments.extend([option.clone(), value]),

                Some(name) => {
                    let mut said = OsString::from(name);

                    said.push(value);
                    arguments.extend(["-o".into(), said]);
                }
            }
        }

        arguments
    }
}

#[cfg(test)]
pub mod tests {
    use std::ffi::OsString;

    use super::Connection;
    use crate::{again::arguments_again, asked::Start, elsewhere::host_in};

    pub fn made_by(line: &str) -> Connection {
        let started: Vec<OsString> = line.split(' ').map(OsString::from).collect();
        let again = arguments_again(&started).unwrap();

        let ssh = Start {
            command: ["/usr/bin/ssh".into()].into_iter().chain(again).collect(),
            reaches: host_in("ssh", &started).map(|host| host.name),
            ..Start::default()
        };

        Connection::made_by(&ssh).unwrap()
    }

    #[test]
    fn files_take_the_way_of_a_connection_without_what_it_carried() {
        for (line, wanted) in [
            (
                "ssh -vp2222 -i /k -L 80:a:80 -A me@host ls -la",
                "-o Port=2222 -i /k me@host:a",
            ),
            ("ssh host -l me -J hop", "-o User=me -J hop host:a"),
            (
                "ssh -o Port=9 -oIdentitiesOnly=yes -- host",
                "-o Port=9 -o IdentitiesOnly=yes host:a",
            ),
            ("ssh -4akx host", "-4 host:a"),
            ("ssh ssh://me@host:22/", "-o Port=22 me@host:a"),
            ("ssh me@fe80::1%eth0", "me@[fe80::1%eth0]:a"),
        ] {
            let connection = made_by(line);
            let said: Vec<String> = connection
                .options_of_a_transfer()
                .into_iter()
                .map(|option| option.into_string().unwrap())
                .chain([connection.place_of("a")])
                .collect();

            assert_eq!(said.join(" "), wanted, "{line}");
        }
    }

    #[test]
    fn what_connects_nowhere_carries_nothing() {
        assert_eq!(Connection::made_by(&Start::default()), None);

        let unnamed = Start {
            command: ["ssh", "--", "box"].map(Into::into).to_vec(),
            ..Start::default()
        };

        assert_eq!(Connection::made_by(&unnamed), None);
    }
}
