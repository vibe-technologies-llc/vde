use std::{
    collections::BTreeMap,
    ops::Range,
    sync::{Arc, atomic::AtomicU64},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use toml::{Spanned, Value as Toml};
use vde_fetching::{Address, Stop};

use crate::{
    Asker, Attached, Flaw, FlawKind, Request, Scope, Trouble, Value, Values, Written, hosts_of,
    read,
};

const PICTURE: &str = "picture";
const IN_LETTERS: &str = "picture_base64";
const FILENAME: &str = "filename";
const KIND: &str = "type";
const LINK: &str = "link";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: Spanned<String>,
    #[serde(default)]
    secrets: BTreeMap<String, String>,
    error: Option<Spanned<Toml>>,
    test: Option<Spanned<Written>>,
    upload: Spanned<Written>,
}

#[derive(Clone, Debug)]
pub struct Uploader {
    pub name: String,
    pub name_at: Range<usize>,
    pub secrets: Vec<(String, String)>,
    pub test: Option<Request>,
    upload: Request,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Uploaded {
    pub link: String,
    pub thumbnail: Option<String>,
    pub deletion: Option<String>,
}

impl std::fmt::Debug for Uploaded {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Uploaded")
    }
}

impl Uploader {
    pub fn read(text: &str) -> Result<Self, Flaw> {
        const FOUND: [&str; 3] = [LINK, "thumbnail", "deletion"];

        let file: File = read(text)?;
        let name = file.name.get_ref().trim().to_owned();
        let missing = |name: &str, at: Range<usize>| {
            FlawKind::Missing {
                name: name.to_owned(),
            }
            .within(at)
        };

        if name.is_empty() {
            return Err(missing("name", file.name.span()));
        }

        let secrets: Vec<(String, String)> = file.secrets.into_iter().collect();
        let names: Vec<&str> = secrets.iter().map(|(name, _)| name.as_str()).collect();
        let usual = file.error.as_ref();

        let test = file
            .test
            .as_ref()
            .map(|test| Request::read(test, &Scope::of(&names, &[]), usual))
            .transpose()?;
        let scope = Scope::of(&[FILENAME, KIND, IN_LETTERS], &[PICTURE])
            .with(names)
            .telling_again(&[FILENAME]);
        let upload = Request::read(&file.upload, &scope, usual)?;

        if !upload.uses(PICTURE) && !upload.uses(IN_LETTERS) {
            return Err(missing(&format!("{{{PICTURE}}}"), file.upload.span()));
        }

        if let Some(unknown) = upload.names_found().find(|name| !FOUND.contains(name)) {
            return Err(FlawKind::UnknownName {
                name: unknown.to_owned(),
            }
            .at(&file.upload));
        }

        if !upload.names_found().any(|name| name == LINK) {
            return Err(missing("finds.link", file.upload.span()));
        }

        Ok(Self {
            name,
            name_at: file.name.span(),
            secrets,
            test,
            upload,
        })
    }

    pub fn hosts(&self) -> Vec<String> {
        hosts_of(self.test.iter().chain([&self.upload]))
    }

    pub fn host(&self) -> &str {
        self.upload.server.bare_host()
    }

    pub fn uploads(
        &self,
        asker: &Asker,
        picture: Attached,
        secrets: &Values,
        (stop, sent): (&Stop, &Arc<AtomicU64>),
    ) -> Result<Uploaded, Trouble> {
        let mut given = Values::default()
            .with(FILENAME, Value::text(&picture.name))
            .with(KIND, Value::text(&picture.kind));

        if self.upload.uses(IN_LETTERS) {
            given.sets(IN_LETTERS, Value::text(STANDARD.encode(&picture.bytes)));
        }

        given.sets(PICTURE, Value::File(picture));

        let values = given.joined(secrets);
        let found = asker.asks_and_counts(&self.upload, &values, stop, sent)?;

        let address = |name: &str| {
            self.upload
                .value_of(name, &found, &values)?
                .written()
                .map(|link| link.trim().to_owned())
                .filter(|link| !link.is_empty())
        };

        let link = address(LINK).ok_or_else(|| Trouble::NotFound {
            name: LINK.to_owned(),
        })?;

        if !may_be_told(&link, secrets) {
            return Err(Trouble::NotAnAddress);
        }

        let more = |name| address(name).filter(|link| may_be_told(link, secrets));

        Ok(Uploaded {
            link,
            thumbnail: more("thumbnail"),
            deletion: more("deletion"),
        })
    }
}

fn may_be_told(link: &str, secrets: &Values) -> bool {
    let is_an_address = Address::read(link).is_ok_and(|address| address.scheme().is_http())
        && !link
            .chars()
            .any(|letter| letter.is_whitespace() || letter.is_control());

    is_an_address
        && !secrets
            .secrets()
            .any(|secret| link.contains(secret.reveal()))
}

#[cfg(test)]
mod tests {
    use super::Uploader;
    use crate::FlawKind;

    const PLAIN: &str = r#"
name = "Beach"

[secrets]
key = "API key"

[upload]
url = "https://up.beach.example/new"
headers.Authorization = "Bearer {key}"
file = { field = "image", content = "{picture}" }
finds = { link = { build = "https://beach.example/{id}/{filename}", from = { id = "id" } } }
"#;

    #[test]
    fn an_uploader_has_to_send_the_picture_and_find_its_link() {
        let uploader = Uploader::read(PLAIN).unwrap();

        assert_eq!(uploader.host(), "up.beach.example");
        assert_eq!(uploader.hosts(), ["up.beach.example"]);

        let flaw = |from: &str, to: &str| {
            assert!(PLAIN.contains(from));
            Uploader::read(&PLAIN.replace(from, to)).unwrap_err().kind
        };

        assert_eq!(
            flaw("file = { field = \"image\", content = \"{picture}\" }", ""),
            FlawKind::Missing {
                name: "{picture}".to_owned()
            }
        );
        assert_eq!(
            flaw("finds = { link", "finds = { address"),
            FlawKind::UnknownName {
                name: "address".to_owned()
            }
        );
        assert_eq!(
            flaw("/{id}/", "/{id}/{key}/"),
            FlawKind::UnknownName {
                name: "key".to_owned()
            }
        );
    }
}
