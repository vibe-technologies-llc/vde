use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use parking_lot::Mutex;

use super::auth::Challenge;
use crate::{Address, Cookie, Secret, SignIn, checksum::to_hex};

const MOST_COOKIES: usize = 200;

pub(crate) struct Manners {
    home: Address,
    referrer: Option<String>,
    agent: Option<String>,
    may_leave_encryption: AtomicBool,
    sign_in: Mutex<Option<Known>>,
    jar: Mutex<Vec<Cookie>>,
    count: AtomicU32,
}

struct Known {
    server: Address,
    user: String,
    password: Secret,
    challenge: Option<Challenge>,
}

pub(super) enum Asked {
    Answered,
    Refused { realm: String },
    Unknown { realm: String },
}

impl Manners {
    pub(crate) fn new(
        home: Address,
        sign_in: Option<(Address, SignIn)>,
        referrer: Option<String>,
        may_leave_encryption: bool,
    ) -> Self {
        let (known, jar) = match sign_in {
            None => (None, Vec::new()),
            Some((_, SignIn::Cookies(cookies))) => (None, cookies),
            Some((server, SignIn::Password { user, password })) => (
                Some(Known {
                    server,
                    user,
                    password,
                    challenge: None,
                }),
                Vec::new(),
            ),
        };

        Self {
            home,
            referrer: referrer.filter(|text| text.bytes().all(|byte| byte.is_ascii_graphic())),
            agent: None,
            may_leave_encryption: AtomicBool::new(may_leave_encryption),
            sign_in: Mutex::new(known),
            jar: Mutex::new(jar),
            count: AtomicU32::new(0),
        }
    }

    pub(crate) fn with_agent(mut self, agent: impl Into<String>) -> Self {
        let agent = agent.into();

        self.agent = (!agent.is_empty() && agent.bytes().all(|byte| byte >= b' ' && byte != 127))
            .then_some(agent);
        self
    }

    pub(super) fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }

    pub(super) fn may_go(&self, from: &Address, to: &Address) -> bool {
        to.is_secure() || !from.is_secure() || self.may_leave_encryption.load(Ordering::Relaxed)
    }

    pub(crate) fn may_leave_encryption(&self) -> bool {
        self.may_leave_encryption.load(Ordering::Relaxed)
    }

    pub(crate) fn password_for(&self, address: &Address) -> Option<(String, Secret)> {
        let known = self.sign_in.lock();
        let known = known
            .as_ref()
            .filter(|known| known.server.same_server(address))?;

        Some((known.user.clone(), known.password.clone()))
    }

    pub(super) fn referrer(&self, address: &Address) -> Option<&str> {
        self.referrer
            .as_deref()
            .filter(|_| self.home.same_server(address))
    }

    pub(super) fn authorization(&self, address: &Address) -> Option<String> {
        let known = self.sign_in.lock();
        let known = known
            .as_ref()
            .filter(|known| known.server.same_server(address))?;
        let challenge = known.challenge.as_ref()?;
        let count = self.count.fetch_add(1, Ordering::Relaxed) + 1;

        Some(challenge.answer(
            &known.user,
            known.password.reveal(),
            address.path_and_query(),
            count,
            &own_nonce(),
        ))
    }

    pub(super) fn asked(
        &self,
        address: &Address,
        challenge: Option<Challenge>,
        answers: usize,
    ) -> Asked {
        const MOST_ANSWERS: usize = 3;

        let realm = challenge
            .as_ref()
            .map(|challenge| challenge.realm().to_owned())
            .unwrap_or_default();
        let gave_cookies = !self.jar.lock().is_empty();
        let mut known = self.sign_in.lock();

        match (
            known
                .as_mut()
                .filter(|known| known.server.same_server(address)),
            challenge,
        ) {
            (Some(known), Some(challenge))
                if answers == 0 || challenge.is_stale() && answers < MOST_ANSWERS =>
            {
                known.challenge = Some(challenge);

                Asked::Answered
            }

            (Some(_), _) => Asked::Refused { realm },
            (None, _) if gave_cookies => Asked::Refused { realm },
            (None, _) => Asked::Unknown { realm },
        }
    }

    pub(super) fn cookies(&self, address: &Address) -> Option<String> {
        let host = address.bare_host();
        let path = address.path();

        let fitting: Vec<String> = self
            .jar
            .lock()
            .iter()
            .filter(|cookie| {
                (address.is_secure() || !cookie.only_secure)
                    && (cookie.domain.eq_ignore_ascii_case(host)
                        || cookie.with_subdomains && is_under(host, &cookie.domain))
                    && path_fits(path, &cookie.path)
            })
            .map(|cookie| format!("{}={}", cookie.name, cookie.value.reveal()))
            .filter(|pair| {
                pair.bytes()
                    .all(|byte| byte >= b' ' && byte != 127 && byte != b';')
            })
            .collect();

        (!fitting.is_empty()).then(|| fitting.join("; "))
    }

    pub(super) fn keep_cookies<'a>(&self, address: &Address, given: impl Iterator<Item = &'a str>) {
        for cookie in given.filter_map(|text| read_cookie(address, text)) {
            let mut jar = self.jar.lock();

            jar.retain(|kept| {
                kept.name != cookie.name || kept.domain != cookie.domain || kept.path != cookie.path
            });

            if jar.len() < MOST_COOKIES {
                jar.push(cookie);
            }
        }
    }
}

fn read_cookie(address: &Address, text: &str) -> Option<Cookie> {
    let mut parts = text.split(';');

    let (name, value) = parts.next()?.split_once('=')?;
    let folder =
        address.path().rsplit_once('/').map_or(
            "/",
            |(folder, _)| if folder.is_empty() { "/" } else { folder },
        );

    let mut cookie = Cookie {
        name: name.trim().to_owned(),
        value: Secret::new(value.trim()),
        domain: address.bare_host().to_owned(),
        with_subdomains: false,
        path: folder.to_owned(),
        only_secure: false,
    };

    for part in parts {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        let value = value.trim();

        match key.trim().to_ascii_lowercase().as_str() {
            "domain" if !value.is_empty() => {
                let domain = value.trim_start_matches('.').to_ascii_lowercase();
                let host = address.bare_host();

                if host != domain && !(domain.contains('.') && is_under(host, &domain)) {
                    return None;
                }

                cookie.domain = domain;
                cookie.with_subdomains = true;
            }

            "path" if value.starts_with('/') => value.clone_into(&mut cookie.path),
            "secure" => cookie.only_secure = true,
            _ => {}
        }
    }

    (!cookie.name.is_empty()).then_some(cookie)
}

fn is_under(host: &str, domain: &str) -> bool {
    host.len() > domain.len()
        && host
            .to_ascii_lowercase()
            .strip_suffix(&domain.trim_start_matches('.').to_ascii_lowercase())
            .is_some_and(|rest| rest.ends_with('.'))
}

fn path_fits(path: &str, under: &str) -> bool {
    path.strip_prefix(under)
        .is_some_and(|rest| rest.is_empty() || under.ends_with('/') || rest.starts_with('/'))
}

fn own_nonce() -> String {
    let mut bytes = [0; 12];

    let _ = getrandom::fill(&mut bytes);

    to_hex(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> Address {
        Address::read(text).expect("an address")
    }

    fn manners(sign_in: SignIn) -> Manners {
        let home = address("https://a.example/x");

        Manners::new(home.clone(), Some((home, sign_in)), None, false)
    }

    #[test]
    fn a_server_that_calls_every_answer_stale_is_not_answered_without_end() {
        let manners = manners(SignIn::Password {
            user: "mira".to_owned(),
            password: Secret::new("secret"),
        });
        let asked = |answers| {
            let challenge = Challenge::best(
                ["Digest realm=\"a\", nonce=\"1\", qop=\"auth\", stale=true"].into_iter(),
            );

            assert!(challenge.as_ref().is_some_and(Challenge::is_stale));

            manners.asked(&address("https://a.example/"), challenge, answers)
        };

        assert!(matches!(asked(0), Asked::Answered));
        assert!(matches!(asked(1), Asked::Answered));
        assert!(matches!(asked(3), Asked::Refused { .. }));
    }

    #[test]
    fn a_password_goes_only_to_the_server_it_was_given_for() {
        let manners = manners(SignIn::Password {
            user: "mira".to_owned(),
            password: Secret::new("secret"),
        });
        let challenge = || {
            Some(Challenge::Basic {
                realm: String::new(),
            })
        };

        assert!(matches!(
            manners.asked(&address("https://b.example/"), challenge(), 0),
            Asked::Unknown { .. }
        ));
        assert!(matches!(
            manners.asked(&address("https://a.example/"), challenge(), 0),
            Asked::Answered
        ));
        assert!(
            manners
                .authorization(&address("https://a.example/y"))
                .is_some()
        );

        for other in [
            "https://b.example/",
            "http://a.example/",
            "https://a.example:8443/",
            "https://x.a.example/",
        ] {
            assert_eq!(manners.authorization(&address(other)), None, "{other}");
        }
    }

    #[test]
    fn cookies_go_only_where_they_belong() {
        let cookie = |name: &str, domain: &str, with_subdomains, path: &str, only_secure| Cookie {
            name: name.to_owned(),
            value: Secret::new("1"),
            domain: domain.to_owned(),
            with_subdomains,
            path: path.to_owned(),
            only_secure,
        };
        let manners = manners(SignIn::Cookies(vec![
            cookie("one", "a.example", false, "/", true),
            cookie("two", "a.example", true, "/files", false),
        ]));
        let sent = |to: &str| manners.cookies(&address(to));

        assert_eq!(
            sent("https://a.example/files/x"),
            Some("one=1; two=1".to_owned())
        );
        assert_eq!(sent("http://a.example/filesystem"), None);
        assert_eq!(sent("https://b.a.example/files"), Some("two=1".to_owned()));
        assert_eq!(sent("https://nota.example/files"), None);
    }

    #[test]
    fn a_server_sets_cookies_only_for_itself() {
        let from = address("https://get.a.example/one/two");

        assert!(read_cookie(&from, "x=1; Domain=b.example").is_none());
        assert!(read_cookie(&from, "x=1; Domain=example").is_none());
        assert_eq!(
            read_cookie(&from, "x=1; Domain=.a.example; Path=/; Secure").map(|cookie| (
                cookie.domain,
                cookie.with_subdomains,
                cookie.only_secure
            )),
            Some(("a.example".to_owned(), true, true))
        );
    }
}
