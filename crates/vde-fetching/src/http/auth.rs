use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{Algorithm, checksum::to_hex};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Challenge {
    Basic {
        realm: String,
    },
    Digest {
        realm: String,
        nonce: String,
        opaque: Option<String>,
        algorithm: Algorithm,
        by_session: bool,
        with_quality: bool,
        is_stale: bool,
    },
}

impl Challenge {
    pub(super) fn best<'a>(headers: impl Iterator<Item = &'a str>) -> Option<Self> {
        headers
            .flat_map(challenges)
            .max_by_key(|challenge| match challenge {
                Self::Basic { .. } => 0,
                Self::Digest { algorithm, .. } => match algorithm {
                    Algorithm::Md5 => 1,
                    _ => 2,
                },
            })
    }

    pub(super) fn realm(&self) -> &str {
        match self {
            Self::Basic { realm } | Self::Digest { realm, .. } => realm,
        }
    }

    pub(super) const fn is_stale(&self) -> bool {
        matches!(self, Self::Digest { is_stale: true, .. })
    }

    pub(super) fn answer(
        &self,
        user: &str,
        password: &str,
        path: &str,
        count: u32,
        own_nonce: &str,
    ) -> String {
        match self {
            Self::Basic { .. } => basic(user, password),

            Self::Digest {
                realm,
                nonce,
                opaque,
                algorithm,
                by_session,
                with_quality,
                ..
            } => {
                let hash = |text: String| {
                    let mut hasher = algorithm.hasher();

                    hasher.update(text.as_bytes());

                    to_hex(&hasher.finish())
                };
                let mut first = hash(format!("{user}:{realm}:{password}"));

                if *by_session {
                    first = hash(format!("{first}:{nonce}:{own_nonce}"));
                }

                let second = hash(format!("GET:{path}"));
                let response = if *with_quality {
                    hash(format!(
                        "{first}:{nonce}:{count:08x}:{own_nonce}:auth:{second}"
                    ))
                } else {
                    hash(format!("{first}:{nonce}:{second}"))
                };
                let session = if *by_session { "-sess" } else { "" };
                let algorithm = match algorithm {
                    Algorithm::Md5 => "MD5",
                    _ => "SHA-256",
                };
                let mut answer = format!(
                    "Digest username=\"{}\", realm=\"{}\", nonce=\"{}\", uri=\"{path}\", \
                     response=\"{response}\", algorithm={algorithm}{session}",
                    quoted(user),
                    quoted(realm),
                    quoted(nonce),
                );

                if *with_quality || *by_session {
                    answer.push_str(&format!(
                        ", qop=auth, nc={count:08x}, cnonce=\"{own_nonce}\""
                    ));
                }

                if let Some(opaque) = opaque {
                    answer.push_str(&format!(", opaque=\"{}\"", quoted(opaque)));
                }

                answer
            }
        }
    }
}

pub(super) fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{password}")))
}

fn quoted(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control())
        .flat_map(|letter| {
            matches!(letter, '"' | '\\')
                .then_some('\\')
                .into_iter()
                .chain([letter])
        })
        .collect()
}

fn challenges(header: &str) -> Vec<Challenge> {
    let mut found: Vec<(String, Vec<(String, String)>)> = Vec::new();

    for item in items(header) {
        let item = item.trim();
        let named = item
            .split_once('=')
            .filter(|(name, _)| !name.trim_end().contains(' '));

        if let Some((name, value)) = named {
            if let Some((_, parameters)) = found.last_mut() {
                parameters.push((name.trim().to_ascii_lowercase(), unquoted(value)));
            }
        } else {
            let (scheme, rest) = item.split_once(' ').unwrap_or((item, ""));
            let parameters = rest
                .split_once('=')
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), unquoted(value)))
                .into_iter()
                .collect();

            found.push((scheme.to_ascii_lowercase(), parameters));
        }
    }

    found
        .into_iter()
        .filter_map(|(scheme, parameters)| {
            let get = |wanted: &str| {
                parameters
                    .iter()
                    .find(|(name, _)| name == wanted)
                    .map(|(_, value)| value.clone())
            };
            let realm = get("realm").unwrap_or_default();

            match scheme.as_str() {
                "basic" => Some(Challenge::Basic { realm }),

                "digest" => {
                    let named = get("algorithm")
                        .unwrap_or_else(|| "MD5".to_owned())
                        .to_ascii_lowercase();
                    let (name, by_session) = named
                        .strip_suffix("-sess")
                        .map_or((named.as_str(), false), |name| (name, true));
                    let algorithm = match name {
                        "md5" => Algorithm::Md5,
                        "sha-256" => Algorithm::Sha256,
                        _ => return None,
                    };
                    let qualities = get("qop");
                    let with_quality = match &qualities {
                        None => false,

                        Some(ways) => {
                            if !ways.split(',').any(|way| way.trim() == "auth") {
                                return None;
                            }

                            true
                        }
                    };

                    Some(Challenge::Digest {
                        realm,
                        nonce: get("nonce")?,
                        opaque: get("opaque"),
                        algorithm,
                        by_session,
                        with_quality,
                        is_stale: get("stale")
                            .is_some_and(|stale| stale.eq_ignore_ascii_case("true")),
                    })
                }

                _ => None,
            }
        })
        .collect()
}

fn items(header: &str) -> Vec<String> {
    let mut items = vec![String::new()];
    let mut in_quotes = false;
    let mut escaped = false;

    for letter in header.chars() {
        if letter == ',' && !in_quotes {
            items.push(String::new());
            continue;
        }

        if letter == '"' && !escaped {
            in_quotes = !in_quotes;
        }

        escaped = letter == '\\' && !escaped;

        if let Some(item) = items.last_mut() {
            item.push(letter);
        }
    }

    items.retain(|item| !item.trim().is_empty());
    items
}

fn unquoted(text: &str) -> String {
    let text = text.trim();
    let Some(inner) = text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    else {
        return text.to_owned();
    };
    let mut plain = String::with_capacity(inner.len());
    let mut letters = inner.chars();

    while let Some(letter) = letters.next() {
        plain.push(if letter == '\\' {
            letters.next().unwrap_or('\\')
        } else {
            letter
        });
    }

    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strongest_way_to_sign_in_is_taken() {
        let header = "Basic realm=\"a, b\", Digest realm=\"x\", nonce=\"n\", qop=\"auth,auth-int\", algorithm=MD5, \
            Digest realm=\"x\", nonce=\"n\", qop=\"auth\", algorithm=SHA-256, Negotiate";
        let best = Challenge::best([header].into_iter()).expect("a challenge");

        assert!(matches!(
            best,
            Challenge::Digest {
                algorithm: Algorithm::Sha256,
                ..
            }
        ));
        assert_eq!(
            Challenge::best(["Basic realm=\"a, b\""].into_iter())
                .expect("a challenge")
                .realm(),
            "a, b"
        );
    }

    #[test]
    fn a_digest_is_answered_as_the_standard_shows() {
        let header = "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm=SHA-256, \
            nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\"";
        let answer = Challenge::best([header].into_iter())
            .expect("a challenge")
            .answer(
                "Mufasa",
                "Circle of Life",
                "/dir/index.html",
                1,
                "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
            );

        assert!(answer.contains(
            "response=\"753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1\""
        ));
    }
}
