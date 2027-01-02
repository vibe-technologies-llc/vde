use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use serde::Deserialize;
use toml::{Spanned, Value as Toml};
use vde_fetching::{Address, Method};

use crate::{
    Condition, Finder, Flaw, FlawKind, Found, Template, Trouble, Value, Values, asker::is_nearby,
    template::is_a_name,
};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Written {
    pub method: Option<Spanned<String>>,
    pub url: Option<Spanned<String>>,
    pub query: BTreeMap<String, Spanned<String>>,
    pub headers: BTreeMap<String, Spanned<String>>,
    pub form: Option<BTreeMap<String, Spanned<String>>>,
    pub multipart: Option<BTreeMap<String, Spanned<String>>>,
    pub file: Option<Spanned<WrittenFile>>,
    pub json: Option<Spanned<Toml>>,
    pub text: Option<Spanned<String>>,
    pub raw: Option<Spanned<String>>,
    pub finds: BTreeMap<String, Spanned<Toml>>,
    pub ok: Option<Spanned<String>>,
    pub error: Option<Spanned<Toml>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrittenFile {
    pub field: String,
    pub content: Spanned<String>,
    pub name: Option<Spanned<String>>,
    #[serde(rename = "type")]
    pub kind: Option<Spanned<String>>,
}

#[derive(Clone, Debug, Default)]
pub struct Scope {
    texts: BTreeSet<String>,
    files: BTreeSet<String>,
    told_again: BTreeSet<String>,
}

pub type Fields = Vec<(String, Template)>;

#[derive(Clone, Debug)]
pub struct FilePart {
    pub field: String,
    pub content: String,
    pub name: Option<Template>,
    pub kind: Option<Template>,
}

#[derive(Clone, Debug)]
pub enum Json {
    Exact(serde_json::Value),
    Filled(Template),
    List(Vec<Self>),
    Object(Vec<(String, Self)>),
}

#[derive(Clone, Debug)]
pub enum Body {
    Nothing,
    Form(Fields),
    Multipart(Fields, Option<FilePart>),
    Json(Json),
    Text(Template),
    Raw(String),
}

#[derive(Clone, Debug)]
pub struct Request {
    pub method: Method,
    pub address: Template,
    pub server: Address,
    pub query: Fields,
    pub headers: Fields,
    pub body: Body,
    pub ok: Option<Condition>,
    pub error: Option<Finder>,
    finds: BTreeMap<String, Finder>,
}

impl Scope {
    pub fn of(texts: &[&str], files: &[&str]) -> Self {
        let owned = |all: &[&str]| all.iter().map(|name| (*name).to_owned()).collect();

        Self {
            texts: owned(texts),
            files: owned(files),
            told_again: BTreeSet::new(),
        }
    }

    pub fn telling_again(mut self, names: &[&str]) -> Self {
        self.told_again = names.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    pub fn with<'a>(&self, more: impl IntoIterator<Item = &'a str>) -> Self {
        let mut all = self.clone();

        all.texts.extend(more.into_iter().map(str::to_owned));
        all
    }

    pub fn template(&self, written: &Spanned<String>) -> Result<Template, Flaw> {
        let template = Template::read(written)?;

        template.checked(&|name| self.texts.contains(name))?;
        Ok(template)
    }

    fn fields(&self, all: &BTreeMap<String, Spanned<String>>) -> Result<Fields, Flaw> {
        all.iter()
            .map(|(name, value)| Ok((name.clone(), self.template(value)?)))
            .collect()
    }

    fn file(&self, written: &Spanned<String>) -> Result<String, Flaw> {
        let template = Template::read(written)?;

        template
            .only_name()
            .filter(|name| self.files.contains(*name))
            .map(str::to_owned)
            .ok_or_else(|| {
                FlawKind::File {
                    name: self.files.iter().next().cloned().unwrap_or_default(),
                }
                .at(written)
            })
    }

    fn json(&self, written: &Toml, at: &Range<usize>) -> Result<Json, Flaw> {
        Ok(match written {
            Toml::String(text) => {
                let template = Template::within(text, at.clone())?;

                template.checked(&|name| self.texts.contains(name))?;
                Json::Filled(template)
            }

            Toml::Integer(number) => Json::Exact((*number).into()),
            Toml::Float(number) => Json::Exact((*number).into()),
            Toml::Boolean(is_true) => Json::Exact((*is_true).into()),
            Toml::Datetime(_) => return Err(FlawKind::BodyValue.within(at.clone())),

            Toml::Array(all) => Json::List(
                all.iter()
                    .map(|value| self.json(value, at))
                    .collect::<Result<_, _>>()?,
            ),

            Toml::Table(all) => Json::Object(
                all.iter()
                    .map(|(name, value)| Ok((name.clone(), self.json(value, at)?)))
                    .collect::<Result<_, _>>()?,
            ),
        })
    }
}

impl Request {
    pub fn read(
        written: &Spanned<Written>,
        scope: &Scope,
        usual: Option<&Spanned<Toml>>,
    ) -> Result<Self, Flaw> {
        let said = written.get_ref();
        let Some(url) = &said.url else {
            return Err(FlawKind::Missing {
                name: "url".to_owned(),
            }
            .at(written));
        };

        let (address, server) = address_in(url, scope)?;
        let body = body_in(said, written, scope)?;
        let method = method_in(said, &body)?;

        let headers = scope.fields(&said.headers)?;

        for (name, value) in &headers {
            check_the_header(name, &body).map_err(|kind| kind.within(value.at()))?;
        }

        let finds = said
            .finds
            .iter()
            .map(|(name, finder)| {
                if is_a_name(name) {
                    let finder = Finder::knowing(finder, &|name| scope.told_again.contains(name))?;

                    Ok((name.clone(), finder))
                } else {
                    Err(FlawKind::NoName { said: name.clone() }.at(finder))
                }
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            method,
            address,
            server,
            query: scope.fields(&said.query)?,
            headers,
            body,
            ok: said.ok.as_ref().map(condition_in).transpose()?,
            error: said
                .error
                .as_ref()
                .or(usual)
                .map(Finder::read)
                .transpose()?,
            finds,
        })
    }

    pub fn names_found(&self) -> impl Iterator<Item = &str> {
        self.finds.keys().map(String::as_str)
    }

    pub fn values_in(&self, answer: &Found) -> Result<Values, Trouble> {
        self.finds
            .iter()
            .map(|(name, finder)| {
                let found = finder
                    .finds(answer)
                    .ok_or_else(|| Trouble::NotFound { name: name.clone() })?;

                Ok((name.clone(), found))
            })
            .collect()
    }

    pub fn value_of(&self, name: &str, answer: &Found, given: &Values) -> Option<Value> {
        self.finds.get(name)?.finds_with(answer, given)
    }

    pub fn uses(&self, wanted: &str) -> bool {
        let uses = |template: &Template| template.names().any(|name| name == wanted);
        let any = |fields: &Fields| fields.iter().any(|(_, template)| uses(template));

        uses(&self.address)
            || any(&self.query)
            || any(&self.headers)
            || match &self.body {
                Body::Nothing => false,
                Body::Form(fields) => any(fields),

                Body::Multipart(fields, file) => {
                    any(fields) || file.as_ref().is_some_and(|file| file.content == wanted)
                }

                Body::Json(json) => json.uses(wanted),
                Body::Text(template) => uses(template),
                Body::Raw(file) => file == wanted,
            }
    }
}

impl Json {
    fn uses(&self, wanted: &str) -> bool {
        match self {
            Self::Exact(_) => false,
            Self::Filled(template) => template.names().any(|name| name == wanted),
            Self::List(all) => all.iter().any(|value| value.uses(wanted)),
            Self::Object(all) => all.iter().any(|(_, value)| value.uses(wanted)),
        }
    }

    pub fn filled(&self, values: &Values) -> Result<serde_json::Value, Trouble> {
        Ok(match self {
            Self::Exact(exact) => exact.clone(),

            Self::Filled(template) => match template.only_name() {
                Some(name) => values
                    .get(name)
                    .and_then(crate::Value::in_json)
                    .ok_or_else(|| Trouble::ValueMissing {
                        name: name.to_owned(),
                    })?,

                None => template.filled(values, crate::Place::Plain)?.into(),
            },

            Self::List(all) => all
                .iter()
                .map(|value| value.filled(values))
                .collect::<Result<Vec<_>, _>>()?
                .into(),

            Self::Object(all) => serde_json::Value::Object(
                all.iter()
                    .map(|(name, value)| Ok((name.clone(), value.filled(values)?)))
                    .collect::<Result<_, _>>()?,
            ),
        })
    }
}

pub fn condition_in(written: &Spanned<String>) -> Result<Condition, Flaw> {
    Condition::read(written.get_ref()).map_err(|kind| kind.at(written))
}

pub fn hosts_of<'a>(requests: impl IntoIterator<Item = &'a Request>) -> Vec<String> {
    requests
        .into_iter()
        .map(|request| request.server.authority())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn address_in(written: &Spanned<String>, scope: &Scope) -> Result<(Template, Address), Flaw> {
    let template = scope.template(written)?;
    let begins = template.begins_with();

    let refused = || {
        FlawKind::Address {
            said: written.get_ref().clone(),
        }
        .at(written)
    };
    let (scheme, rest) = begins.split_once("://").ok_or_else(refused)?;
    let end = rest.find(['/', '?', '#', '\\']);

    if end.is_none() && template.names().next().is_some() {
        return Err(FlawKind::HostIsFilled.at(written));
    }

    let named = &rest[..end.unwrap_or(rest.len())];

    if named.contains('@') {
        return Err(refused());
    }

    let server = Address::read(&format!("{scheme}://{named}/")).map_err(|_| refused())?;

    if !server.scheme().is_http() {
        return Err(refused());
    }

    if !server.is_secure() && !is_nearby(&server) {
        return Err(FlawKind::NotEncrypted {
            host: server.bare_host().to_owned(),
        }
        .at(written));
    }

    Ok((template, server))
}

fn method_in(said: &Written, body: &Body) -> Result<Method, Flaw> {
    let has_a_body = !matches!(body, Body::Nothing);
    let Some(written) = &said.method else {
        return Ok(if has_a_body {
            Method::Post
        } else {
            Method::Get
        });
    };

    let method = Method::ALL
        .into_iter()
        .find(|method| method.name().eq_ignore_ascii_case(written.get_ref()))
        .ok_or_else(|| {
            FlawKind::Method {
                said: written.get_ref().clone(),
            }
            .at(written)
        })?;

    if has_a_body && method == Method::Get {
        return Err(FlawKind::BodyWithGet.at(written));
    }

    Ok(method)
}

fn body_in(said: &Written, whole: &Spanned<Written>, scope: &Scope) -> Result<Body, Flaw> {
    let is_multipart = said.multipart.is_some() || said.file.is_some();
    let count = [
        said.form.is_some(),
        is_multipart,
        said.json.is_some(),
        said.text.is_some(),
        said.raw.is_some(),
    ]
    .into_iter()
    .filter(|is_there| *is_there)
    .count();

    if count > 1 {
        return Err(FlawKind::SeveralBodies.at(whole));
    }

    if is_multipart {
        let fields = said
            .multipart
            .as_ref()
            .map(|fields| scope.fields(fields))
            .transpose()?;
        let file = said
            .file
            .as_ref()
            .map(|file| {
                let file = file.get_ref();
                let template = |written: &Option<Spanned<String>>| {
                    written.as_ref().map(|it| scope.template(it)).transpose()
                };

                Ok::<_, Flaw>(FilePart {
                    field: file.field.clone(),
                    content: scope.file(&file.content)?,
                    name: template(&file.name)?,
                    kind: template(&file.kind)?,
                })
            })
            .transpose()?;

        return Ok(Body::Multipart(fields.unwrap_or_default(), file));
    }

    if let Some(fields) = &said.form {
        return Ok(Body::Form(scope.fields(fields)?));
    }

    if let Some(json) = &said.json {
        return Ok(Body::Json(scope.json(json.get_ref(), &json.span())?));
    }

    if let Some(text) = &said.text {
        return Ok(Body::Text(scope.template(text)?));
    }

    match &said.raw {
        Some(raw) => Ok(Body::Raw(scope.file(raw)?)),
        None => Ok(Body::Nothing),
    }
}

fn check_the_header(name: &str, body: &Body) -> Result<(), FlawKind> {
    const KEPT_BY_US: [&str; 13] = [
        "accept-encoding",
        "connection",
        "content-length",
        "expect",
        "host",
        "http2-settings",
        "keep-alive",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ];

    let is_a_token = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
    let is_kept_by_us = KEPT_BY_US
        .iter()
        .any(|kept| kept.eq_ignore_ascii_case(name))
        || matches!(body, Body::Multipart(..)) && name.eq_ignore_ascii_case("content-type");

    if is_a_token && !is_kept_by_us {
        Ok(())
    } else {
        Err(FlawKind::Header {
            name: name.to_owned(),
        })
    }
}
