use std::{
    collections::{BTreeMap, HashMap},
    env, fmt,
    fs::{self, DirBuilder, File},
    io::{self, Read, Write},
    net::{Ipv4Addr, Ipv6Addr},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
};

use vde_core::Secret;
use zbus::{Connection, OwnedObjectPath, Variant, block_on};
use zeroize::Zeroizing;

use crate::{
    around::{SETTINGS, SETTINGS_AT},
    network::MANAGER,
    served::{NotDone, answered},
    words,
};

pub(crate) const SERVICE: &str = "org.freedesktop.NetworkManager.openvpn";
const OURS: &str = "vde-";
const LARGEST: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Authority,
    Certificate,
    Key,
    Bundle,
    StaticKey,
    TlsAuth,
    TlsCrypt,
    TlsCryptSecond,
    Extra,
    Revoked,
}

#[derive(Clone, PartialEq, Eq)]
struct Contents(Zeroizing<Vec<u8>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Route {
    to: Ipv4Addr,
    prefix: u8,
    by: Option<Ipv4Addr>,
    metric: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenVpn {
    pub name: String,
    pub servers: Vec<String>,
    pub wants_a_name: bool,
    pub names_a_password_file: bool,
    pub commands: Vec<String>,
    pub left_out: Vec<String>,
    data: BTreeMap<&'static str, String>,
    files: Vec<(Part, Contents)>,
    routes: Vec<Route>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Unfinished,
    Value,
    TooMany,
}

#[derive(Debug, thiserror::Error)]
pub enum NotImported {
    #[error("{}", words::openvpn_unreadable())]
    Unreadable(#[source] io::Error),
    #[error("{}", words::openvpn_not_a_file())]
    NotAFile,
    #[error("{}", words::openvpn_too_large())]
    TooLarge,
    #[error("{}", words::openvpn_not_text())]
    NotText,
    #[error("{}", words::openvpn_line(*line, fault.told()))]
    Line { line: usize, fault: Fault },
    #[error("{}", words::openvpn_block(*line, name))]
    Block { line: usize, name: String },
    #[error("{}", words::openvpn_file_named(name))]
    FileNamed {
        name: String,
        #[source]
        source: Box<Self>,
    },
    #[error("{}", words::openvpn_not_a_client())]
    NotAClient,
    #[error("{}", words::openvpn_no_server())]
    NoServer,
    #[error("{}", words::openvpn_no_authority())]
    NoAuthority,
    #[error("{}", words::openvpn_half_a_certificate())]
    HalfACertificate,
    #[error("{}", words::openvpn_two_certificates())]
    TwoCertificates,
}

#[derive(Debug, thiserror::Error)]
pub enum NotAdded {
    #[error("{}", words::openvpn_no_home())]
    NoHome,
    #[error("{}", words::openvpn_not_kept())]
    NotKept(#[source] io::Error),
    #[error("{0}")]
    NotTaken(#[from] NotDone),
}

#[derive(Default)]
struct Reading {
    made: OpenVpn,
    direction: Option<&'static str>,
    is_a_client: bool,
}

impl Part {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ca" => Self::Authority,
            "cert" => Self::Certificate,
            "key" => Self::Key,
            "pkcs12" => Self::Bundle,
            "secret" => Self::StaticKey,
            "tls-auth" => Self::TlsAuth,
            "tls-crypt" => Self::TlsCrypt,
            "tls-crypt-v2" => Self::TlsCryptSecond,
            "extra-certs" => Self::Extra,
            "crl-verify" => Self::Revoked,
            _ => return None,
        })
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Authority => "ca",
            Self::Certificate => "cert",
            Self::Key | Self::Bundle => "key",
            Self::StaticKey => "static-key",
            Self::TlsAuth => "ta",
            Self::TlsCrypt => "tls-crypt",
            Self::TlsCryptSecond => "tls-crypt-v2",
            Self::Extra => "extra-certs",
            Self::Revoked => "crl-verify-file",
        }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Bundle => "p12",
            _ => "pem",
        }
    }
}

impl fmt::Debug for Contents {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Contents")
    }
}

impl Fault {
    pub fn told(self) -> &'static str {
        match self {
            Self::Unfinished => words::openvpn_unfinished(),
            Self::Value => words::openvpn_bad_value(),
            Self::TooMany => words::openvpn_too_many(),
        }
    }
}

impl OpenVpn {
    pub fn is_installed() -> bool {
        const PLACES: [&str; 3] = [
            "/usr/lib/NetworkManager/VPN",
            "/usr/lib64/NetworkManager/VPN",
            "/etc/NetworkManager/VPN",
        ];

        PLACES
            .iter()
            .any(|place| Path::new(place).join("nm-openvpn-service.name").is_file())
    }

    pub fn read(path: &Path) -> Result<Self, NotImported> {
        let bytes = bytes_of(path)?;
        let text = str::from_utf8(&bytes).map_err(|_| NotImported::NotText)?;
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = path.parent().unwrap_or_else(|| Path::new("/"));

        Self::parsed(&name, text, folder)
    }

    pub fn parsed(name: &str, text: &str, folder: &Path) -> Result<Self, NotImported> {
        let mut reading = Reading::default();
        let mut lines = text.trim_start_matches('\u{feff}').lines().enumerate();

        while let Some((at, line)) = lines.next() {
            let line_number = at + 1;
            let wrong = |fault| NotImported::Line {
                line: line_number,
                fault,
            };
            let mut words = words_of(line).ok_or_else(|| wrong(Fault::Unfinished))?;

            let Some(first) = words.first_mut() else {
                continue;
            };

            if let Some(bare) = first.strip_prefix("--") {
                *first = bare.to_owned();
            }

            let Some(block) = first
                .strip_prefix('<')
                .and_then(|rest| rest.strip_suffix('>'))
            else {
                reading.take(&words, folder, line_number)?;
                continue;
            };
            let part = Part::named(block).ok_or_else(|| NotImported::Block {
                line: line_number,
                name: plain(block),
            })?;
            let end = format!("</{block}>");
            let mut contents = Zeroizing::new(String::with_capacity(text.len()));

            loop {
                let (_, line) = lines.next().ok_or_else(|| wrong(Fault::Unfinished))?;

                if line.trim_start().starts_with(&end) {
                    break;
                }

                contents.push_str(line.trim_start());
                contents.push('\n');
            }

            let contents = match part {
                Part::Bundle => from_base64(&contents).ok_or_else(|| wrong(Fault::Value))?,
                _ => Zeroizing::new(contents.as_bytes().to_vec()),
            };

            reading.holds(part, Contents(contents));
        }

        reading.done(name)
    }

    pub fn add(
        self,
        username: String,
        password: Secret,
        told: impl FnOnce(Result<String, NotAdded>) + Send + 'static,
    ) {
        thread::spawn(move || {
            told(
                certificates_folder()
                    .ok_or(NotAdded::NoHome)
                    .and_then(|folder| {
                        block_on(async {
                            let connection = Connection::system().await.map_err(NotDone::from)?;

                            self.added_over(&connection, &folder, &username, &password)
                                .await
                        })
                    }),
            );
        });
    }

    pub fn server_is_reached_by_tcp(&self) -> bool {
        self.data.contains_key("proto-tcp")
    }

    pub fn key_is_locked(&self) -> bool {
        const MARK: &[u8] = b"ENCRYPTED";

        self.files.iter().any(|(part, contents)| match part {
            Part::Bundle => true,
            Part::Key => contents.0.windows(MARK.len()).any(|window| window == MARK),
            _ => false,
        })
    }

    pub(crate) async fn added_over(
        &self,
        connection: &Connection,
        folder: &Path,
        username: &str,
        password: &Secret,
    ) -> Result<String, NotAdded> {
        let written = self.written_in(folder).map_err(NotAdded::NotKept)?;
        let added = self
            .given_to(connection, &written, username, password)
            .await;

        if added.is_err() {
            for (_, path) in &written {
                let _ = fs::remove_file(path);
            }
        }

        added.map(|()| self.name.clone())
    }

    async fn given_to(
        &self,
        connection: &Connection,
        written: &[(Part, PathBuf)],
        username: &str,
        password: &Secret,
    ) -> Result<(), NotAdded> {
        const STORED: &str = "0";
        const NOT_SAVED: &str = "2";

        let mut data: HashMap<&str, &str> = self
            .data
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        let mut secrets: HashMap<&str, &str> = HashMap::new();

        for (part, path) in written {
            let path = path
                .to_str()
                .ok_or_else(|| NotAdded::NotKept(io::ErrorKind::InvalidFilename.into()))?;

            data.insert(part.key(), path);

            if *part == Part::Bundle {
                data.insert("cert", path);
                data.entry("ca").or_insert(path);
            }
        }

        if self.wants_a_name {
            if !username.is_empty() {
                data.insert("username", username);
            }

            if password.is_empty() {
                data.insert("password-flags", NOT_SAVED);
            } else {
                data.insert("password-flags", STORED);
                secrets.insert("password", password.reveal());
            }
        }

        if self.key_is_locked() {
            data.insert("cert-pass-flags", NOT_SAVED);
        }

        data.insert("challenge-response-flags", NOT_SAVED);

        let about = HashMap::from([
            ("id", Variant::from(self.name.as_str())),
            ("type", Variant::from("vpn")),
            ("autoconnect", Variant::from(false)),
        ]);
        let mut vpn = HashMap::from([
            ("service-type", Variant::from(SERVICE)),
            ("data", Variant::from(data)),
        ]);

        if !secrets.is_empty() {
            vpn.insert("secrets", Variant::from(secrets));
        }

        let mut v4 = HashMap::from([("method", Variant::from("auto"))]);

        if !self.routes.is_empty() {
            let routes: Vec<HashMap<&str, Variant<'_>>> =
                self.routes.iter().map(Route::said).collect();

            v4.insert("route-data", Variant::from(routes));
        }

        let settings = HashMap::from([
            ("connection", about),
            ("vpn", vpn),
            ("ipv4", v4),
            ("ipv6", HashMap::from([("method", Variant::from("auto"))])),
        ]);

        answered::<_, OwnedObjectPath>(
            connection,
            (MANAGER, SETTINGS_AT, SETTINGS),
            "AddConnection",
            &(settings,),
        )
        .await?;

        Ok(())
    }

    fn written_in(&self, folder: &Path) -> io::Result<Vec<(Part, PathBuf)>> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;

        let slug: String = self
            .name
            .chars()
            .map(|letter| {
                if letter.is_alphanumeric() || "-_.".contains(letter) {
                    letter
                } else {
                    '-'
                }
            })
            .collect();
        let mut written = Vec::new();

        for (part, contents) in &self.files {
            match written_anew(folder, &slug, *part, contents) {
                Ok(path) => written.push((*part, path)),

                Err(error) => {
                    for (_, path) in &written {
                        let _ = fs::remove_file(path);
                    }

                    return Err(error);
                }
            }
        }

        Ok(written)
    }
}

impl Route {
    fn said(&self) -> HashMap<&'static str, Variant<'static>> {
        let mut said = HashMap::from([
            ("dest", Variant::from(self.to.to_string())),
            ("prefix", Variant::from(u32::from(self.prefix))),
        ]);

        if let Some(by) = self.by {
            said.insert("next-hop", Variant::from(by.to_string()));
        }

        if let Some(metric) = self.metric {
            said.insert("metric", Variant::from(metric));
        }

        said
    }
}

impl Reading {
    fn take(&mut self, words: &[String], folder: &Path, line: usize) -> Result<(), NotImported> {
        const RUN_COMMANDS: [&str; 19] = [
            "up",
            "down",
            "up-restart",
            "down-pre",
            "route-up",
            "route-pre-down",
            "ipchange",
            "tls-verify",
            "tls-crypt-v2-verify",
            "client-connect",
            "client-disconnect",
            "learn-address",
            "auth-user-pass-verify",
            "script-security",
            "plugin",
            "iproute",
            "engine",
            "providers",
            "pkcs11-providers",
        ];
        const DONE_ANYWAY: [&str; 12] = [
            "pull",
            "nobind",
            "persist-key",
            "persist-tun",
            "resolv-retry",
            "verb",
            "mute",
            "mute-replay-warnings",
            "auth-nocache",
            "redirect-gateway",
            "connect-retry",
            "connect-retry-max",
        ];

        let Some((name, given)) = words.split_first() else {
            return Ok(());
        };
        let name = name.as_str();

        if RUN_COMMANDS.contains(&name) {
            named(&mut self.made.commands, name);
            return Ok(());
        }

        if DONE_ANYWAY.contains(&name) {
            return Ok(());
        }

        if let Some(part) = Part::named(name) {
            return self.names_a_file(part, given, folder, line);
        }

        self.directive(name, given)
            .map_err(|fault| NotImported::Line { line, fault })
    }

    fn names_a_file(
        &mut self,
        part: Part,
        given: &[String],
        folder: &Path,
        line: usize,
    ) -> Result<(), NotImported> {
        let wrong = || NotImported::Line {
            line,
            fault: Fault::Value,
        };
        let (file, rest) = given.split_first().ok_or_else(wrong)?;
        let takes_a_direction = matches!(part, Part::StaticKey | Part::TlsAuth);

        match rest {
            [] => {}

            [direction] if takes_a_direction => {
                self.direction = Some(direction_of(direction).ok_or_else(wrong)?);
            }

            [kind] if part == Part::Revoked && kind == "dir" => {
                let all = whole(folder, file).ok_or_else(wrong)?;

                self.made.data.insert("crl-verify-dir", all);
                return Ok(());
            }

            _ => return Err(wrong()),
        }

        if file == "[inline]" {
            return Ok(());
        }

        if part == Part::Revoked {
            let all = whole(folder, file).ok_or_else(wrong)?;

            self.made.data.insert(part.key(), all);
            return Ok(());
        }

        let contents = bytes_of(&folder.join(file)).map_err(|source| NotImported::FileNamed {
            name: plain(file),
            source: Box::new(source),
        })?;

        self.holds(part, Contents(contents));
        Ok(())
    }

    fn holds(&mut self, part: Part, contents: Contents) {
        self.made.files.retain(|(held, _)| *held != part);
        self.made.files.push((part, contents));
    }

    fn directive(&mut self, name: &str, given: &[String]) -> Result<(), Fault> {
        const MOST_SERVERS: usize = 64;

        let data = &mut self.made.data;

        match (name, given) {
            ("client" | "tls-client", []) => self.is_a_client = true,

            ("remote", [host, rest @ ..]) if rest.len() <= 2 => {
                if self.made.servers.len() == MOST_SERVERS {
                    return Err(Fault::TooMany);
                }

                self.made.servers.push(server_of(host, rest)?);
            }

            ("port" | "rport", [port]) => {
                data.insert("port", port_of(port)?);
            }

            ("proto", [protocol]) => {
                if !is_tcp(protocol)? {
                    data.remove("proto-tcp");
                } else {
                    data.insert("proto-tcp", "yes".to_owned());
                }
            }

            ("dev", [device]) if !device.is_empty() => {
                data.insert("dev", device.clone());
            }

            ("dev-type", [kind]) => {
                data.insert("dev-type", one_of(kind, &["tun", "tap"])?);
            }

            ("cipher", [value]) => {
                data.insert("cipher", value.clone());
            }

            ("data-ciphers", [value]) => {
                data.insert("data-ciphers", value.clone());
            }

            ("data-ciphers-fallback", [value]) => {
                data.insert("data-ciphers-fallback", value.clone());
            }

            ("tls-cipher", [value]) => {
                data.insert("tls-cipher", value.clone());
            }

            ("auth", [value]) => {
                data.insert("auth", value.clone());
            }

            ("tls-remote", [value]) => {
                data.insert("tls-remote", value.clone());
            }

            ("tls-version-max", [value]) => {
                data.insert("tls-version-max", value.clone());
            }

            ("tls-version-min", [value, rest @ ..]) if rest.len() <= 1 => {
                data.insert("tls-version-min", value.clone());

                if let [highest] = rest {
                    one_of(highest, &["or-highest"])?;
                    data.insert("tls-version-min-or-highest", "yes".to_owned());
                }
            }

            ("keepalive", [every, within]) => {
                data.insert("ping", number_of(every, u32::MAX)?);
                data.insert("ping-restart", number_of(within, u32::MAX)?);
            }

            ("ping", [value]) => {
                data.insert("ping", number_of(value, u32::MAX)?);
            }

            ("ping-exit", [value]) => {
                data.insert("ping-exit", number_of(value, u32::MAX)?);
            }

            ("ping-restart", [value]) => {
                data.insert("ping-restart", number_of(value, u32::MAX)?);
            }

            ("reneg-sec", [value]) => {
                data.insert("reneg-seconds", number_of(value, u32::MAX)?);
            }

            ("tun-mtu", [value]) => {
                data.insert("tunnel-mtu", number_of(value, 0xffff)?);
            }

            ("fragment", [value]) => {
                data.insert("fragment-size", number_of(value, 0xffff)?);
            }

            ("mssfix", []) => {
                data.insert("mssfix", "yes".to_owned());
            }

            ("mssfix", [value]) => {
                data.insert("mssfix", number_of(value, 0xffff)?);
            }

            ("mtu-disc", [value]) => {
                data.insert("mtu-disc", one_of(value, &["no", "maybe", "yes"])?);
            }

            ("connect-timeout" | "server-poll-timeout", [value]) => {
                data.insert("connect-timeout", number_of(value, u32::MAX)?);
            }

            ("keysize", [value]) => {
                data.insert("keysize", number_of(value, 0xffff)?);
            }

            ("max-routes", [value]) => {
                data.insert("max-routes", number_of(value, 100_000_000)?);
            }

            ("ns-cert-type", [value]) => {
                data.insert("ns-cert-type", one_of(value, &["client", "server"])?);
            }

            ("remote-cert-tls", [value]) => {
                data.insert("remote-cert-tls", one_of(value, &["client", "server"])?);
            }

            ("verify-x509-name", [called, rest @ ..]) if rest.len() <= 1 => {
                let kind = match rest {
                    [kind] => one_of(kind, &["subject", "name", "name-prefix"])?,
                    _ => "subject".to_owned(),
                };

                data.insert("verify-x509-name", format!("{kind}:{called}"));
            }

            ("comp-lzo", rest) if rest.len() <= 1 => {
                let value = match rest.first().map(String::as_str) {
                    None | Some("adaptive") => "adaptive",
                    Some("yes") => "yes",
                    Some("no") => "no-by-default",
                    Some(_) => return Err(Fault::Value),
                };

                data.insert("comp-lzo", value.to_owned());
            }

            ("compress", []) => {
                data.insert("compress", "yes".to_owned());
            }

            ("compress", [value]) => {
                data.insert("compress", value.clone());
            }

            ("allow-compression", [value]) => {
                data.insert("allow-compression", one_of(value, &["no", "asym", "yes"])?);
            }

            ("ncp-disable", []) => {
                data.insert("ncp-disable", "yes".to_owned());
            }

            ("float", []) => {
                data.insert("float", "yes".to_owned());
            }

            ("remote-random", []) => {
                data.insert("remote-random", "yes".to_owned());
            }

            ("remote-random-hostname", []) => {
                data.insert("remote-random-hostname", "yes".to_owned());
            }

            ("allow-pull-fqdn", []) => {
                data.insert("allow-pull-fqdn", "yes".to_owned());
            }

            ("tun-ipv6", []) => {
                data.insert("tun-ipv6", "yes".to_owned());
            }

            ("push-peer-info", []) => {
                data.insert("push-peer-info", "yes".to_owned());
            }

            ("http-proxy-retry" | "socks-proxy-retry", []) => {
                data.insert("proxy-retry", "yes".to_owned());
            }

            ("http-proxy", [server, port, rest @ ..]) if rest.len() <= 2 => {
                data.insert("proxy-type", "http".to_owned());
                data.insert("proxy-server", server.clone());
                data.insert("proxy-port", port_of(port)?);

                if !rest.is_empty() {
                    named(&mut self.made.left_out, "http-proxy auth");
                }
            }

            ("socks-proxy", [server, rest @ ..]) if rest.len() <= 2 => {
                data.insert("proxy-type", "socks".to_owned());
                data.insert("proxy-server", server.clone());

                if let [port, auth @ ..] = rest {
                    data.insert("proxy-port", port_of(port)?);

                    if !auth.is_empty() {
                        named(&mut self.made.left_out, "socks-proxy auth");
                    }
                }
            }

            ("ifconfig", [local, remote]) => {
                data.insert("local-ip", local.clone());
                data.insert("remote-ip", remote.clone());
            }

            ("key-direction", [direction]) => {
                self.direction = Some(direction_of(direction).ok_or(Fault::Value)?);
            }

            ("auth-user-pass", rest) if rest.len() <= 1 => {
                self.made.wants_a_name = true;
                self.made.names_a_password_file = !rest.is_empty();
            }

            ("route", [to, rest @ ..]) if rest.len() <= 3 => match route_of(to, rest) {
                Some(route) => {
                    if self.made.routes.len() == 1024 {
                        return Err(Fault::TooMany);
                    }

                    self.made.routes.push(route);
                }

                None => named(&mut self.made.left_out, "route"),
            },

            _ if is_known(name) => return Err(Fault::Value),
            _ => named(&mut self.made.left_out, name),
        }

        Ok(())
    }

    fn done(mut self, name: &str) -> Result<OpenVpn, NotImported> {
        let has = |part| self.made.files.iter().any(|(held, _)| *held == part);
        let is_static = has(Part::StaticKey);
        let (has_certificate, has_key) = (has(Part::Certificate), has(Part::Key));
        let has_bundle = has(Part::Bundle);

        if !self.is_a_client && !is_static {
            return Err(NotImported::NotAClient);
        }

        if self.made.servers.is_empty() {
            return Err(NotImported::NoServer);
        }

        if !is_static && !has_bundle && !has(Part::Authority) {
            return Err(NotImported::NoAuthority);
        }

        if has_certificate != has_key {
            return Err(NotImported::HalfACertificate);
        }

        if has_bundle && has_certificate {
            return Err(NotImported::TwoCertificates);
        }

        let has_its_own = has_certificate || has_bundle;
        let kind = match (self.made.wants_a_name, has_its_own, is_static) {
            (true, true, _) => "password-tls",
            (true, false, _) => "password",
            (false, false, true) => "static-key",
            (false, ..) => "tls",
        };

        if kind == "tls" && !has_its_own {
            return Err(NotImported::HalfACertificate);
        }

        if let Some(direction) = self.direction {
            let key = if is_static {
                "static-key-direction"
            } else {
                "ta-dir"
            };

            self.made.data.insert(key, direction.to_owned());
        }

        self.made.data.insert("connection-type", kind.to_owned());
        self.made
            .data
            .insert("remote", self.made.servers.join(", "));
        self.made.name = a_name(name);

        Ok(self.made)
    }
}

pub(crate) fn certificates_folder() -> Option<PathBuf> {
    env::home_dir()
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".cert/nm-openvpn"))
}

pub(crate) fn forget_the_files<'a>(folder: &Path, named: impl Iterator<Item = &'a String>) {
    for path in named.map(Path::new) {
        let is_ours = path.parent() == Some(folder)
            && path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(OURS));

        if is_ours {
            let _ = fs::remove_file(path);
        }
    }
}

fn written_anew(folder: &Path, slug: &str, part: Part, contents: &Contents) -> io::Result<PathBuf> {
    const TRIES: u32 = 1000;

    let (kind, extension) = (part.key(), part.extension());

    for number in 1..TRIES {
        let numbered = match number {
            1 => String::new(),
            _ => format!("-{number}"),
        };
        let path = folder.join(format!("{OURS}{slug}{numbered}-{kind}.{extension}"));
        let opened = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path);

        match opened {
            Ok(mut file) => {
                return match file.write_all(&contents.0) {
                    Ok(()) => Ok(path),

                    Err(error) => {
                        let _ = fs::remove_file(&path);

                        Err(error)
                    }
                };
            }

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::ErrorKind::AlreadyExists.into())
}

fn bytes_of(path: &Path) -> Result<Zeroizing<Vec<u8>>, NotImported> {
    let file = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed())
        .open(path)
        .map_err(NotImported::Unreadable)?;

    if !file.metadata().map_err(NotImported::Unreadable)?.is_file() {
        return Err(NotImported::NotAFile);
    }

    let mut bytes = Zeroizing::new(Vec::with_capacity(LARGEST as usize + 1));

    file.take(LARGEST + 1)
        .read_to_end(&mut bytes)
        .map_err(NotImported::Unreadable)?;

    if bytes.len() as u64 > LARGEST {
        return Err(NotImported::TooLarge);
    }

    Ok(bytes)
}

fn words_of(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut letters = line.trim_start().chars().peekable();

    while let Some(&first) = letters.peek() {
        if first == '#' || first == ';' {
            break;
        }

        letters.next();

        let mut word = String::new();

        if first == '"' || first == '\'' {
            loop {
                match letters.next()? {
                    letter if letter == first => break,
                    '\\' if first == '"' => word.push(letters.next()?),
                    letter => word.push(letter),
                }
            }
        } else {
            let mut letter = first;

            loop {
                if letter == '\\' {
                    letter = letters.next()?;
                }

                word.push(letter);

                match letters.next() {
                    Some(next) if !next.is_whitespace() => letter = next,
                    _ => break,
                }
            }
        }

        words.push(word);

        while letters.next_if(|letter| letter.is_whitespace()).is_some() {}
    }

    Some(words)
}

fn from_base64(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(text.len()));
    let (mut held, mut bits) = (0_u32, 0);

    for letter in text.bytes().filter(|letter| !letter.is_ascii_whitespace()) {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };

        held = (held << 6 | u32::from(value)) & 0x00ff_ffff;
        bits += 6;

        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }

    (!bytes.is_empty()).then_some(bytes)
}

fn is_known(name: &str) -> bool {
    const KNOWN: [&str; 50] = [
        "client",
        "tls-client",
        "remote",
        "port",
        "rport",
        "proto",
        "dev",
        "dev-type",
        "cipher",
        "data-ciphers",
        "data-ciphers-fallback",
        "tls-cipher",
        "auth",
        "tls-remote",
        "tls-version-max",
        "tls-version-min",
        "keepalive",
        "ping",
        "ping-exit",
        "ping-restart",
        "reneg-sec",
        "tun-mtu",
        "fragment",
        "mssfix",
        "mtu-disc",
        "connect-timeout",
        "server-poll-timeout",
        "keysize",
        "max-routes",
        "ns-cert-type",
        "remote-cert-tls",
        "verify-x509-name",
        "comp-lzo",
        "compress",
        "allow-compression",
        "ncp-disable",
        "float",
        "remote-random",
        "remote-random-hostname",
        "allow-pull-fqdn",
        "tun-ipv6",
        "push-peer-info",
        "http-proxy-retry",
        "socks-proxy-retry",
        "http-proxy",
        "socks-proxy",
        "ifconfig",
        "key-direction",
        "auth-user-pass",
        "route",
    ];

    KNOWN.contains(&name)
}

fn named(list: &mut Vec<String>, name: &str) {
    const MOST: usize = 32;

    let name = plain(name);

    if list.len() < MOST && !list.contains(&name) {
        list.push(name);
    }
}

fn plain(text: &str) -> String {
    const LONGEST: usize = 60;

    text.chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST)
        .collect()
}

fn a_name(name: &str) -> String {
    const LONGEST: usize = 40;

    let name: String = name
        .chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST)
        .collect();

    match name.trim() {
        "" => "OpenVPN".to_owned(),
        name => name.to_owned(),
    }
}

fn whole(folder: &Path, file: &str) -> Option<String> {
    folder.join(file).to_str().map(str::to_owned)
}

fn server_of(host: &str, rest: &[String]) -> Result<String, Fault> {
    if host.is_empty() || host.contains([' ', ',']) {
        return Err(Fault::Value);
    }

    let is_of_six = host.parse::<Ipv6Addr>().is_ok();
    let host = if is_of_six {
        format!("[{host}]")
    } else {
        host.to_owned()
    };

    Ok(match rest {
        [] if is_of_six => format!("{host}::"),
        [] => host,
        [port] if is_of_six => format!("{host}:{}:", port_of(port)?),
        [port] => format!("{host}:{}", port_of(port)?),

        [port, protocol, ..] => {
            is_tcp(protocol)?;

            format!("{host}:{}:{protocol}", port_of(port)?)
        }
    })
}

fn port_of(text: &str) -> Result<String, Fault> {
    text.parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .map(|port| port.to_string())
        .ok_or(Fault::Value)
}

fn number_of(text: &str, largest: u32) -> Result<String, Fault> {
    text.parse::<u32>()
        .ok()
        .filter(|number| *number <= largest)
        .map(|number| number.to_string())
        .ok_or(Fault::Value)
}

fn one_of(text: &str, all: &[&str]) -> Result<String, Fault> {
    all.contains(&text)
        .then(|| text.to_owned())
        .ok_or(Fault::Value)
}

fn is_tcp(protocol: &str) -> Result<bool, Fault> {
    match protocol {
        "udp" | "udp4" | "udp6" => Ok(false),
        "tcp" | "tcp4" | "tcp6" | "tcp-client" | "tcp4-client" | "tcp6-client" => Ok(true),
        _ => Err(Fault::Value),
    }
}

fn direction_of(text: &str) -> Option<&'static str> {
    match text {
        "0" => Some("0"),
        "1" => Some("1"),
        _ => None,
    }
}

fn route_of(to: &str, rest: &[String]) -> Option<Route> {
    let to = to.parse().ok()?;
    let prefix = match rest.first() {
        Some(mask) => {
            let mask = u32::from(mask.parse::<Ipv4Addr>().ok()?);

            (mask.count_ones() == mask.leading_ones()).then(|| mask.leading_ones() as u8)?
        }

        None => 32,
    };
    let by = match rest.get(1).map(String::as_str) {
        None | Some("vpn_gateway" | "default") => None,
        Some(gateway) => Some(gateway.parse().ok()?),
    };
    let metric = match rest.get(2).map(String::as_str) {
        None | Some("default") => None,
        Some(metric) => Some(metric.parse().ok()?),
    };

    Some(Route {
        to,
        prefix,
        by,
        metric,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
    };

    use vde_core::Secret;
    use zbus::{OwnedVariant, block_on};

    use super::{Fault, NotAdded, NotImported, OpenVpn, forget_the_files, words_of};
    use crate::around::tests::{Done, reached};

    const PROVIDER: &str = "\
# A provider's file
client
dev tun
proto udp
remote vpn.example.com 1194
remote 2001:db8::1 443 tcp
resolv-retry infinite
nobind
persist-tun
remote-cert-tls server
verify-x509-name vpn.example.com name
cipher AES-256-GCM
data-ciphers AES-256-GCM:CHACHA20-POLY1305
auth SHA512
auth-user-pass
comp-lzo no
keepalive 10 60
key-direction 1
route 10.20.0.0 255.255.0.0
script-security 2
up /etc/openvpn/update-resolv-conf
down /etc/openvpn/update-resolv-conf
plugin /tmp/evil.so
sndbuf 393216
<ca>
-----BEGIN CERTIFICATE-----
AUTHORITY
-----END CERTIFICATE-----
</ca>
<tls-auth>
STATIC
</tls-auth>
";

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("vde-openvpn-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn parsed(text: &str) -> Result<OpenVpn, NotImported> {
        OpenVpn::parsed("Provider", text, Path::new("/nowhere"))
    }

    fn data(read: &OpenVpn) -> HashMap<&str, &str> {
        read.data
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect()
    }

    fn words(value: &OwnedVariant) -> HashMap<String, String> {
        HashMap::try_from(value.clone()).unwrap()
    }

    #[test]
    fn a_file_is_read_into_what_the_plugin_keeps() {
        let read = parsed(PROVIDER).unwrap();

        assert_eq!(
            data(&read),
            HashMap::from([
                ("auth", "SHA512"),
                ("cipher", "AES-256-GCM"),
                ("comp-lzo", "no-by-default"),
                ("connection-type", "password"),
                ("data-ciphers", "AES-256-GCM:CHACHA20-POLY1305"),
                ("dev", "tun"),
                ("ping", "10"),
                ("ping-restart", "60"),
                ("remote", "vpn.example.com:1194, [2001:db8::1]:443:tcp"),
                ("remote-cert-tls", "server"),
                ("ta-dir", "1"),
                ("verify-x509-name", "name:vpn.example.com"),
            ])
        );
        assert_eq!(read.routes[0].prefix, 16);
        assert!(read.wants_a_name && !read.names_a_password_file);
        assert!(!read.server_is_reached_by_tcp() && !read.key_is_locked());
    }

    #[test]
    fn what_runs_commands_is_refused_by_name_and_what_is_not_known_is_told() {
        let read = parsed(PROVIDER).unwrap();

        assert_eq!(read.commands, ["script-security", "up", "down", "plugin"]);
        assert_eq!(read.left_out, ["sndbuf"]);

        let kept = format!("{:?}", read.data);

        assert!(!kept.contains("update-resolv-conf") && !kept.contains("evil"));
    }

    #[test]
    fn the_words_of_a_line_are_read_as_openvpn_reads_them() {
        for (line, words) in [
            ("remote host 1194 # here", vec!["remote", "host", "1194"]),
            ("ca \"a file\\\".crt\"", vec!["ca", "a file\".crt"]),
            ("ca 'a\\b'", vec!["ca", "a\\b"]),
            ("ca a\\ b", vec!["ca", "a b"]),
            ("  ; nothing", vec![]),
        ] {
            assert_eq!(words_of(line).unwrap(), words, "{line}");
        }

        assert_eq!(words_of("ca \"open"), None);
    }

    #[test]
    fn what_cannot_be_a_tunnel_is_said_with_why() {
        let authority = "<ca>\nA\n</ca>\n";
        let of = |body: &str| parsed(&format!("client\nremote h\n{authority}{body}")).unwrap_err();

        assert!(matches!(
            parsed("remote h\n").unwrap_err(),
            NotImported::NotAClient
        ));
        assert!(matches!(
            parsed("client\n").unwrap_err(),
            NotImported::NoServer
        ));
        assert!(matches!(
            parsed("client\nremote h\nauth-user-pass\n").unwrap_err(),
            NotImported::NoAuthority
        ));
        assert!(matches!(of(""), NotImported::HalfACertificate));
        assert!(matches!(
            of("<cert>\nC\n</cert>\n"),
            NotImported::HalfACertificate
        ));
        assert!(matches!(
            of("port 70000\n"),
            NotImported::Line {
                line: 6,
                fault: Fault::Value
            }
        ));
        assert!(matches!(
            of("dev-type gre\n"),
            NotImported::Line {
                fault: Fault::Value,
                ..
            }
        ));
        assert!(matches!(
            of("<key>\nno end\n"),
            NotImported::Line {
                fault: Fault::Unfinished,
                ..
            }
        ));
        assert!(matches!(
            of("<connection>\nremote x\n</connection>\n"),
            NotImported::Block { name, .. } if name == "connection"
        ));
    }

    #[test]
    fn files_named_beside_it_are_taken_along_and_a_password_file_is_not_read() {
        let folder = folder("beside");
        let file = |name: &str, contents: &str| fs::write(folder.join(name), contents).unwrap();

        file("ca.crt", "AUTHORITY");
        file("me.crt", "CERTIFICATE");
        file("me.key", "-----BEGIN ENCRYPTED PRIVATE KEY-----");
        file("secret.txt", "somebody\nhunter2");
        file(
            "office.ovpn",
            "client\nremote h\nca ca.crt\ncert me.crt\nkey me.key\nauth-user-pass secret.txt\n",
        );

        let read = OpenVpn::read(&folder.join("office.ovpn")).unwrap();

        assert_eq!(read.name, "office");
        assert_eq!(data(&read)["connection-type"], "password-tls");
        assert!(read.names_a_password_file && read.key_is_locked());
        assert_eq!(read.files.len(), 3);
        assert!(!format!("{read:?}").contains("hunter2"));
        assert!(!format!("{read:?}").contains("PRIVATE"));

        file("office.ovpn", "client\nremote h\nca gone.crt\n");

        assert!(matches!(
            OpenVpn::read(&folder.join("office.ovpn")),
            Err(NotImported::FileNamed { name, .. }) if name == "gone.crt"
        ));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn it_is_added_with_its_certificates_written_for_the_owner_alone() {
        let folder = folder("added").join("nm-openvpn");
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = parsed(PROVIDER).unwrap();

        let name =
            block_on(read.added_over(&client, &folder, "nora", &Secret::of("hunter2"))).unwrap();

        assert_eq!(name, "Provider");

        let added = done.added.lock();
        let vpn = &added[0]["vpn"];
        let data = words(&vpn["data"]);

        assert_eq!(
            String::try_from(vpn["service-type"].clone()).unwrap(),
            super::SERVICE
        );
        assert_eq!(data["username"], "nora");
        assert_eq!(data["password-flags"], "0");
        assert_eq!(data["challenge-response-flags"], "2");
        assert_eq!(words(&vpn["secrets"])["password"], "hunter2");

        for (key, contents) in [("ca", "AUTHORITY"), ("ta", "STATIC")] {
            let path = Path::new(&data[key]);
            let mode = fs::metadata(path).unwrap().permissions().mode();

            assert_eq!(path.parent(), Some(folder.as_path()));
            assert_eq!(mode & 0o777, 0o600);
            assert!(fs::read_to_string(path).unwrap().contains(contents));
        }

        let mode = fs::metadata(&folder).unwrap().permissions().mode();

        assert_eq!(mode & 0o777, 0o700);
        assert!(added[0]["ipv4"].contains_key("route-data"));

        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_password_that_was_not_given_is_asked_each_time() {
        let folder = folder("asked");
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = parsed(PROVIDER).unwrap();

        block_on(read.added_over(&client, &folder, "nora", &Secret::default())).unwrap();

        let added = done.added.lock();

        assert_eq!(words(&added[0]["vpn"]["data"])["password-flags"], "2");
        assert!(!added[0]["vpn"].contains_key("secrets"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_refused_leaves_no_file_behind_and_no_file_is_written_over() {
        let folder = folder("refused");
        let done = Done::default();
        let (client, _server, ..) = reached(&done);
        let read = parsed(PROVIDER).unwrap();
        let taken = folder.join("vde-Provider-ca.pem");

        fs::write(&taken, "somebody else's").unwrap();
        *done.refuses.lock() = Some("no");

        let outcome = block_on(read.added_over(&client, &folder, "nora", &Secret::default()));

        assert!(matches!(
            outcome,
            Err(NotAdded::NotTaken(crate::served::NotDone::NotAllowed))
        ));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(&taken).unwrap(), "somebody else's");

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_files_that_were_written_here_are_taken_away_with_a_tunnel() {
        let folder = folder("forgotten");
        let ours = folder.join("vde-office-key.pem");
        let theirs = folder.join("office-key.pem");

        for path in [&ours, &theirs] {
            fs::write(path, "key").unwrap();
        }

        let named: Vec<String> = [&ours, &theirs]
            .iter()
            .map(|path| path.display().to_string())
            .collect();

        forget_the_files(&folder, named.iter());

        assert!(!ours.exists() && theirs.exists());

        fs::remove_dir_all(folder).unwrap();
    }
}
