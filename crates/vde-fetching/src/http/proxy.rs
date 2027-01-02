use crate::{
    Address, Proxies, Reason, SignIn,
    address::{host_and_port, percent_decoded},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Speaks {
    Http,
    Socks5,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Proxy {
    pub(crate) speaks: Speaks,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) sign_in: Option<SignIn>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ProxyTable {
    http: Option<String>,
    https: Option<String>,
    ftp: Option<String>,
    all: Option<String>,
    except: Vec<String>,
}

impl ProxyTable {
    pub(crate) fn new(proxies: &Proxies) -> Self {
        match proxies {
            Proxies::None => Self::default(),
            Proxies::These {
                http,
                https,
                except,
            } => Self {
                http: http.clone(),
                https: https.clone(),
                ftp: None,
                all: http.clone().or_else(|| https.clone()),
                except: except.clone(),
            },
            Proxies::FromEnvironment => Self::from_variables(|name| {
                std::env::var(name)
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            }),
        }
    }

    fn from_variables(read: impl Fn(&str) -> Option<String>) -> Self {
        let all = read("all_proxy").or_else(|| read("ALL_PROXY"));

        Self {
            http: read("http_proxy").or_else(|| all.clone()),
            https: read("https_proxy")
                .or_else(|| read("HTTPS_PROXY"))
                .or_else(|| all.clone()),
            ftp: read("ftp_proxy")
                .or_else(|| read("FTP_PROXY"))
                .or_else(|| all.clone()),
            all,
            except: read("no_proxy")
                .or_else(|| read("NO_PROXY"))
                .unwrap_or_default()
                .split([',', ' '])
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }

    pub(crate) fn has_proxy(&self) -> bool {
        self.http.is_some() || self.https.is_some() || self.ftp.is_some() || self.all.is_some()
    }

    pub(crate) fn check_non_http(&self, address: &Address) -> Result<(), Reason> {
        let configured = match address.scheme() {
            crate::Scheme::Ftp | crate::Scheme::Ftps => self.ftp.is_some() || self.all.is_some(),
            crate::Scheme::Sftp => self.all.is_some(),
            crate::Scheme::Http | crate::Scheme::Https => false,
        };

        if configured && !self.is_excepted(address) {
            return Err(Reason::ProxyNotSupported {
                scheme: address.scheme().name().to_owned(),
            });
        }

        Ok(())
    }

    pub(crate) fn for_address(&self, address: &Address) -> Result<Option<Proxy>, Reason> {
        let chosen = if address.is_secure() {
            &self.https
        } else {
            &self.http
        };
        let Some(text) = chosen else {
            return Ok(None);
        };

        if self.is_excepted(address) {
            return Ok(None);
        }

        Proxy::read(text)
            .map(Some)
            .ok_or_else(|| Reason::ProxyUnreadable {
                scheme: if address.is_secure() { "https" } else { "http" }.to_owned(),
            })
    }

    fn is_excepted(&self, address: &Address) -> bool {
        let host = address.bare_host();

        self.except.iter().any(|rule| {
            let (name, port) = match rule.rsplit_once(':') {
                Some((name, port)) if !name.contains(':') => (name, port.parse::<u16>().ok()),
                _ => (rule.as_str(), None),
            };
            let name = name
                .trim_start_matches('*')
                .trim_start_matches('.')
                .to_ascii_lowercase();

            port.is_none_or(|port| port == address.port())
                && (rule == "*"
                    || host == name
                    || host
                        .strip_suffix(name.as_str())
                        .is_some_and(|rest| !name.is_empty() && rest.ends_with('.')))
        })
    }
}

impl Proxy {
    fn read(text: &str) -> Option<Self> {
        let (speaks, rest) = match text.trim().split_once("://") {
            None => (Speaks::Http, text.trim()),
            Some((scheme, rest)) => match scheme.to_ascii_lowercase().as_str() {
                "http" => (Speaks::Http, rest),
                "socks5" | "socks5h" | "socks" => (Speaks::Socks5, rest),
                _ => return None,
            },
        };
        let rest = rest.trim_end_matches('/');
        let (who, server) = rest
            .rsplit_once('@')
            .map_or((None, rest), |(who, server)| (Some(who), server));
        let (host, port) = host_and_port(server).ok()?;
        let plain = |text: &str| String::from_utf8_lossy(&percent_decoded(text)).into_owned();

        Some(Self {
            speaks,
            host: host.trim_matches(['[', ']']).to_owned(),
            port: port.unwrap_or(match speaks {
                Speaks::Http => 3128,
                Speaks::Socks5 => 1080,
            }),
            sign_in: who.map(|who| {
                let (user, password) = who.split_once(':').unwrap_or((who, ""));

                SignIn::Password {
                    user: plain(user),
                    password: crate::Secret::new(plain(password)),
                }
            }),
        })
    }

    pub(crate) fn name(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_names_proxies_and_what_goes_around_them() {
        let table = ProxyTable::from_variables(|name| {
            match name {
                "http_proxy" => Some("http://me:se%40cret@proxy.example:8080/"),
                "ALL_PROXY" => Some("socks5h://tunnel.example"),
                "no_proxy" => Some("localhost, .inner.example,10.0.0.1:81"),
                _ => None,
            }
            .map(str::to_owned)
        });
        let proxy = |address: &str| {
            table
                .for_address(&Address::read(address).expect("an address"))
                .expect("a proxy that can be read")
        };

        let http = proxy("http://a.example/").expect("a proxy");

        assert_eq!(http.name(), "proxy.example:8080");
        assert_eq!(
            http.sign_in,
            Some(SignIn::Password {
                user: "me".to_owned(),
                password: crate::Secret::new("se@cret"),
            })
        );
        assert_eq!(
            proxy("https://a.example/").map(|proxy| (proxy.speaks, proxy.name())),
            Some((Speaks::Socks5, "tunnel.example:1080".to_owned()))
        );
        assert_eq!(proxy("http://localhost/"), None);
        assert_eq!(proxy("http://x.inner.example/"), None);
        assert!(proxy("http://notinner.example/").is_some());
        assert_eq!(proxy("http://10.0.0.1:81/"), None);
        assert!(proxy("http://10.0.0.1/").is_some());
    }
}
