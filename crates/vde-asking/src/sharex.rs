use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value as Json;
use thiserror::Error;
use toml::{Table, Value as Toml};
use vde_core::Secret;

use crate::{Path, words};

const DEEPEST: usize = 16;

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct File {
    version: String,
    name: String,
    destination_type: String,
    #[serde(alias = "RequestType")]
    request_method: String,
    #[serde(rename = "RequestURL")]
    request_url: String,
    parameters: Option<BTreeMap<String, String>>,
    headers: Option<BTreeMap<String, String>>,
    body: String,
    arguments: Option<BTreeMap<String, String>>,
    file_form_name: String,
    data: String,
    #[serde(rename = "URL")]
    url: String,
    #[serde(rename = "ThumbnailURL")]
    thumbnail_url: String,
    #[serde(rename = "DeletionURL")]
    deletion_url: String,
    error_message: String,
    regex_list: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct Brought {
    pub name: String,
    pub text: String,
    pub secrets: Vec<(String, Secret)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum NotBrought {
    #[error("{}", words::sharex_not_read())]
    NotRead,
    #[error("{}", words::sharex_not_for_pictures())]
    NotForPictures,
    #[error("{}", words::sharex_no_address())]
    NoAddress,
    #[error("{}", words::sharex_sends_no_picture())]
    SendsNoPicture,
    #[error("{}", words::sharex_function(said, field))]
    Function { said: String, field: &'static str },
    #[error("{}", words::sharex_body(said))]
    Body { said: String },
    #[error("{}", words::sharex_data())]
    Data,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Filename,
    Picture,
    Json(String),
    Header(String),
    Pattern(String, usize),
    Response,
}

#[derive(Default)]
struct Keys {
    labels: Table,
    values: Vec<(String, Secret)>,
}

struct Maker {
    file: File,
    has_dollars: bool,
}

struct Reader<'a> {
    letters: Vec<char>,
    at: usize,
    field: &'static str,
    has_a_list: bool,
    text: &'a str,
}

pub fn brought(name: &str, bytes: &[u8]) -> Result<Brought, NotBrought> {
    const LAST_WITH_DOLLARS: [u32; 3] = [13, 7, 1];

    let text = std::str::from_utf8(bytes)
        .map_err(|_| NotBrought::NotRead)?
        .trim_start_matches('\u{feff}');
    let file: File = serde_json::from_str(text).map_err(|_| NotBrought::NotRead)?;

    if !file.takes_pictures() {
        return Err(NotBrought::NotForPictures);
    }

    if file.request_url.trim().is_empty() {
        return Err(NotBrought::NoAddress);
    }

    let has_dollars = match version_in(&file.version) {
        Some(version) => version <= LAST_WITH_DOLLARS,
        None => !file.request_url.contains('{') && !file.url.contains('{'),
    };

    let maker = Maker { file, has_dollars };

    maker.made(name)
}

impl File {
    fn takes_pictures(&self) -> bool {
        let wanted = self.destination_type.trim();

        wanted.is_empty()
            || wanted
                .split(',')
                .any(|one| matches!(one.trim(), "ImageUploader" | "FileUploader" | "None"))
    }
}

impl Maker {
    fn made(&self, file_name: &str) -> Result<Brought, NotBrought> {
        let file = &self.file;
        let mut keys = Keys::default();
        let mut upload = Table::new();

        let (address, in_the_address) = self.address(&mut keys)?;
        let host = address
            .split_once("://")
            .map_or("", |(_, rest)| rest)
            .split(['/', ':'])
            .next()
            .unwrap_or_default()
            .to_owned();

        let method = match file.request_method.trim() {
            "" => "POST".to_owned(),
            method => method.to_ascii_uppercase(),
        };

        upload.insert("url".to_owned(), address.into());
        upload.insert("method".to_owned(), method.into());

        let query = self.fields(file.parameters.as_ref(), "Parameters", &mut keys)?;
        let mut query: Table = query;

        for (name, value) in in_the_address {
            query.entry(name).or_insert(value);
        }

        let headers = self.fields(file.headers.as_ref(), "Headers", &mut keys)?;
        let headers: Table = headers
            .into_iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("content-type"))
            .collect();

        for (name, fields) in [("query", query), ("headers", headers)] {
            if !fields.is_empty() {
                upload.insert(name.to_owned(), fields.into());
            }
        }

        self.body(&mut upload, &mut keys)?;

        let link = if file.url.trim().is_empty() {
            finder_of(&[Piece::Response])
        } else {
            self.finder(&file.url, "URL")?
        };
        let mut finds = Table::from_iter([("link".to_owned(), link)]);

        for (name, said, field) in [
            ("thumbnail", &file.thumbnail_url, "ThumbnailURL"),
            ("deletion", &file.deletion_url, "DeletionURL"),
        ] {
            if !said.trim().is_empty() {
                finds.insert(name.to_owned(), self.finder(said, field)?);
            }
        }

        upload.insert("finds".to_owned(), finds.into());

        let name = [file.name.trim(), &host, file_name.trim_end_matches(".sxcu")]
            .into_iter()
            .find(|name| !name.is_empty())
            .unwrap_or_default()
            .to_owned();
        let mut whole = Table::from_iter([("name".to_owned(), Toml::from(name.clone()))]);

        if !file.error_message.trim().is_empty() {
            let error = self.finder(&file.error_message, "ErrorMessage")?;

            whole.insert("error".to_owned(), error);
        }

        if !keys.labels.is_empty() {
            whole.insert("secrets".to_owned(), keys.labels.into());
        }

        whole.insert("upload".to_owned(), upload.into());

        Ok(Brought {
            name,
            text: toml::to_string_pretty(&whole).map_err(|_| NotBrought::NotRead)?,
            secrets: keys.values,
        })
    }

    fn address(&self, keys: &mut Keys) -> Result<(String, Table), NotBrought> {
        const FIELD: &str = "RequestURL";

        let whole = self.file.request_url.trim();
        let whole = whole.split_once('#').map_or(whole, |(before, _)| before);
        let (path, query) = whole.split_once('?').unwrap_or((whole, ""));
        let path = if path.contains("://") {
            path.to_owned()
        } else {
            format!("https://{path}")
        };
        let server = path
            .match_indices('/')
            .nth(2)
            .map_or(path.len(), |(at, _)| at);

        let (server, steps) = path.split_at(server);

        let steps = steps
            .split('/')
            .map(|step| {
                if looks_like_a_key(step) {
                    Ok(keys.takes("address", "API key", step))
                } else {
                    self.request_text(step, FIELD)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let server = self.request_text(server, FIELD)?;

        let query = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));

                (decoded(name), decoded(value))
            })
            .collect();
        let query = self.fields(Some(&query), FIELD, keys)?;

        Ok((format!("{server}{}", steps.join("/")), query))
    }

    fn fields(
        &self,
        all: Option<&BTreeMap<String, String>>,
        field: &'static str,
        keys: &mut Keys,
    ) -> Result<Table, NotBrought> {
        all.into_iter()
            .flatten()
            .map(|(name, value)| Ok((name.clone(), self.field(name, value, field, keys)?.into())))
            .collect()
    }

    fn field(
        &self,
        name: &str,
        value: &str,
        field: &'static str,
        keys: &mut Keys,
    ) -> Result<String, NotBrought> {
        const KINDS: [&str; 4] = ["Bearer ", "Basic ", "Token ", "Client-ID "];

        if let Some(code) = name_code_in(value) {
            return Err(NotBrought::Function { said: code, field });
        }

        let pieces = self.pieces(value, field)?;

        let [Piece::Text(text)] = pieces.as_slice() else {
            return in_a_request(&pieces, field);
        };

        if text.trim().is_empty() || !is_named_like_a_key(name) {
            return in_a_request(&pieces, field);
        }

        let kind = KINDS
            .into_iter()
            .find(|kind| {
                text.len() > kind.len() && text.is_char_boundary(kind.len()) && {
                    text[..kind.len()].eq_ignore_ascii_case(kind)
                }
            })
            .map_or("", |kind| &text[..kind.len()]);
        let label = if name.eq_ignore_ascii_case("authorization") {
            "API key"
        } else {
            name
        };

        Ok(format!(
            "{kind}{}",
            keys.takes(name, label, &text[kind.len()..])
        ))
    }

    fn body(&self, upload: &mut Table, keys: &mut Keys) -> Result<(), NotBrought> {
        let file = &self.file;
        let field = file.file_form_name.trim();

        let said = match file.body.trim() {
            "" if !field.is_empty() => "MultipartFormData",
            said => said,
        };
        let arguments = |keys: &mut Keys| self.fields(file.arguments.as_ref(), "Arguments", keys);

        match said {
            "MultipartFormData" => {
                if field.is_empty() {
                    return Err(NotBrought::SendsNoPicture);
                }

                let arguments = arguments(keys)?;

                if !arguments.is_empty() {
                    upload.insert("multipart".to_owned(), arguments.into());
                }

                let sent = Table::from_iter([
                    ("field".to_owned(), Toml::from(field)),
                    ("content".to_owned(), Toml::from("{picture}")),
                ]);

                upload.insert("file".to_owned(), sent.into());
            }

            "Binary" => {
                upload.insert("raw".to_owned(), "{picture}".into());
            }

            "FormURLEncoded" => {
                upload.insert("form".to_owned(), arguments(keys)?.into());
            }

            "JSON" => {
                let data = if self.has_dollars {
                    file.data
                        .replace("$input$", "{input}")
                        .replace("$filename$", "{filename}")
                } else {
                    file.data.clone()
                };
                let data: Json = serde_json::from_str(&data).map_err(|_| NotBrought::Data)?;

                upload.insert("json".to_owned(), in_toml("", &data, keys, 0)?);
            }

            "" | "None" => return Err(NotBrought::SendsNoPicture),

            said => {
                return Err(NotBrought::Body {
                    said: said.to_owned(),
                });
            }
        }

        let has_a_file = upload.contains_key("file") || upload.contains_key("raw");
        let has_letters = ["form", "json"].iter().any(|name| {
            upload
                .get(*name)
                .is_some_and(|body| body.to_string().contains("{picture_base64}"))
        });

        if has_a_file || has_letters {
            Ok(())
        } else {
            Err(NotBrought::SendsNoPicture)
        }
    }

    fn request_text(&self, said: &str, field: &'static str) -> Result<String, NotBrought> {
        in_a_request(&self.pieces(said, field)?, field)
    }

    fn finder(&self, said: &str, field: &'static str) -> Result<Toml, NotBrought> {
        let pieces = self.pieces(said, field)?;

        if pieces.contains(&Piece::Picture) {
            return Err(NotBrought::Function {
                said: "base64".to_owned(),
                field,
            });
        }

        Ok(finder_of(&pieces))
    }

    fn pieces(&self, said: &str, field: &'static str) -> Result<Vec<Piece>, NotBrought> {
        let said = if self.has_dollars {
            with_braces(said)
        } else {
            said.to_owned()
        };
        let mut reader = Reader {
            letters: said.chars().collect(),
            at: 0,
            field,
            has_a_list: self
                .file
                .regex_list
                .as_ref()
                .is_some_and(|all| !all.is_empty()),
            text: &said,
        };

        reader.all()
    }
}

impl Reader<'_> {
    fn all(&mut self) -> Result<Vec<Piece>, NotBrought> {
        let pieces = self.run(0)?;

        if self.at < self.letters.len() {
            return Err(self.refused(self.text));
        }

        Ok(pieces)
    }

    fn run(&mut self, depth: usize) -> Result<Vec<Piece>, NotBrought> {
        let mut all = Vec::new();

        while let Some(&letter) = self.letters.get(self.at) {
            match letter {
                '{' => {
                    self.at += 1;
                    all.extend(self.function(depth + 1)?);
                }

                '}' | '|' => break,

                '\\' => {
                    self.at += 1;

                    if let Some(&letter) = self.letters.get(self.at) {
                        adds_a_letter(&mut all, letter);
                        self.at += 1;
                    }
                }

                letter => {
                    adds_a_letter(&mut all, letter);
                    self.at += 1;
                }
            }
        }

        Ok(all)
    }

    fn function(&mut self, depth: usize) -> Result<Vec<Piece>, NotBrought> {
        let mut name = String::new();

        loop {
            match self.letters.get(self.at) {
                Some(':' | '}') => break,
                Some(letter) if depth <= DEEPEST && letter.is_alphanumeric() => name.push(*letter),
                _ => return Err(self.refused(&name)),
            }

            self.at += 1;
        }

        let mut given = Vec::new();

        while matches!(self.letters.get(self.at), Some(':' | '|')) {
            self.at += 1;
            given.push(self.run(depth)?);
        }

        if self.letters.get(self.at) != Some(&'}') {
            return Err(self.refused(&name));
        }

        self.at += 1;
        self.made(&name, &given)
    }

    fn made(&self, name: &str, given: &[Vec<Piece>]) -> Result<Vec<Piece>, NotBrought> {
        let refused = || self.refused(name);
        let text = |pieces: &[Piece]| match pieces {
            [Piece::Text(text)] => Some(text.clone()),
            _ => None,
        };

        let piece = match (name.to_ascii_lowercase().as_str(), given) {
            ("filename", []) => Piece::Filename,
            ("response", []) => Piece::Response,
            ("header", [name]) => Piece::Header(text(name).ok_or_else(refused)?),

            ("json", [path]) => self.json(path)?,
            ("json", [from, path]) if *from == [Piece::Response] => self.json(path)?,

            ("regex", [pattern]) => self.pattern(pattern, &[])?,
            ("regex", [pattern, group]) => self.pattern(pattern, group)?,

            ("regex", [from, pattern, group]) if *from == [Piece::Response] => {
                self.pattern(pattern, group)?
            }

            ("base64", [inner]) => match inner.as_slice() {
                [Piece::Text(text)] => Piece::Text(STANDARD.encode(text)),
                [Piece::Picture] => Piece::Picture,
                _ => return Err(refused()),
            },

            ("input", []) => Piece::Picture,
            _ => return Err(refused()),
        };

        Ok(vec![piece])
    }

    fn json(&self, path: &[Piece]) -> Result<Piece, NotBrought> {
        let said = match path {
            [Piece::Text(said)] => said,
            _ => return Err(self.refused("json")),
        };
        let path = said.strip_prefix("$.").unwrap_or(said);
        let path = path.strip_prefix('$').unwrap_or(path);
        let path = path.replace("['", ".\"").replace("']", "\"");
        let path = path.trim_start_matches('.').to_owned();

        match Path::read(&path) {
            Ok(_) => Ok(Piece::Json(path)),
            Err(_) => Err(self.refused(&format!("json:{said}"))),
        }
    }

    fn pattern(&self, pattern: &[Piece], group: &[Piece]) -> Result<Piece, NotBrought> {
        let [Piece::Text(said)] = pattern else {
            return Err(self.refused("regex"));
        };
        let refused = || self.refused(&format!("regex:{said}"));

        if self.has_a_list && said.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(refused());
        }

        let group = match group {
            [] => None,
            [Piece::Text(group)] => Some(group.as_str()),
            _ => return Err(refused()),
        };
        let (said, group) = match (group, without_looking_around(said)) {
            (None, Some(plain)) => (plain, Some("1")),
            (group, _) => (said.clone(), group),
        };
        let pattern = Regex::new(&said).map_err(|_| refused())?;

        let group = match group {
            None => 0,
            Some(group) => group
                .parse()
                .ok()
                .or_else(|| pattern.capture_names().position(|name| name == Some(group)))
                .filter(|group| *group < pattern.captures_len())
                .ok_or_else(refused)?,
        };

        Ok(Piece::Pattern(said, group))
    }

    fn refused(&self, said: &str) -> NotBrought {
        NotBrought::Function {
            said: said.chars().take(60).collect(),
            field: self.field,
        }
    }
}

impl Keys {
    fn takes(&mut self, name: &str, label: &str, value: &str) -> String {
        let plain: String = name
            .to_ascii_lowercase()
            .chars()
            .map(|letter| {
                if letter.is_ascii_alphanumeric() {
                    letter
                } else {
                    '-'
                }
            })
            .take(40)
            .collect();
        let first = if matches!(plain.as_str(), "authorization" | "address" | "") {
            "key".to_owned()
        } else {
            plain
        };
        let name = std::iter::once(first.clone())
            .chain((2_u32..).map(|count| format!("{first}-{count}")))
            .find(|name| !self.labels.contains_key(name))
            .unwrap_or(first);

        self.labels.insert(name.clone(), label.into());
        self.values.push((name.clone(), Secret::of(value)));
        format!("{{{name}}}")
    }
}

fn in_toml(name: &str, data: &Json, keys: &mut Keys, depth: usize) -> Result<Toml, NotBrought> {
    if depth > DEEPEST {
        return Err(NotBrought::Data);
    }

    Ok(match data {
        Json::Null => return Err(NotBrought::Data),
        Json::Bool(is_true) => (*is_true).into(),

        Json::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(whole), _) => whole.into(),
            (None, Some(number)) => number.into(),
            (None, None) => return Err(NotBrought::Data),
        },

        Json::String(text) => {
            if let Some(code) = name_code_in(text) {
                return Err(NotBrought::Function {
                    said: code,
                    field: "Data",
                });
            }

            let has_a_function = ["{input}", "{filename}"]
                .iter()
                .any(|function| text.contains(function));

            if is_named_like_a_key(name) && !has_a_function && !text.trim().is_empty() {
                keys.takes(name, name, text).into()
            } else {
                escaped(text)
                    .replace("{{input}}", "{picture_base64}")
                    .replace("{{filename}}", "{filename}")
                    .into()
            }
        }

        Json::Array(all) => all
            .iter()
            .map(|value| in_toml(name, value, keys, depth + 1))
            .collect::<Result<Vec<_>, _>>()?
            .into(),

        Json::Object(all) => all
            .iter()
            .map(|(name, value)| Ok((name.clone(), in_toml(name, value, keys, depth + 1)?)))
            .collect::<Result<Table, NotBrought>>()?
            .into(),
    })
}

fn in_a_request(pieces: &[Piece], field: &'static str) -> Result<String, NotBrought> {
    pieces
        .iter()
        .map(|piece| {
            let refused = |said: &str| {
                Err(NotBrought::Function {
                    said: said.to_owned(),
                    field,
                })
            };

            match piece {
                Piece::Text(text) => Ok(escaped(text)),
                Piece::Filename => Ok("{filename}".to_owned()),
                Piece::Picture if field == "Arguments" => Ok("{picture_base64}".to_owned()),
                Piece::Picture => refused("input"),
                Piece::Json(_) => refused("json"),
                Piece::Header(_) => refused("header"),
                Piece::Pattern(..) => refused("regex"),
                Piece::Response => refused("response"),
            }
        })
        .collect()
}

fn finder_of(pieces: &[Piece]) -> Toml {
    let one = |piece: &Piece| -> Option<Toml> {
        Some(match piece {
            Piece::Json(path) => path.as_str().into(),

            Piece::Header(name) => {
                Table::from_iter([("header".to_owned(), name.as_str().into())]).into()
            }

            Piece::Response => Table::from_iter([("text".to_owned(), true.into())]).into(),

            Piece::Pattern(pattern, group) => {
                let mut table = Table::from_iter([("pattern".to_owned(), pattern.as_str().into())]);

                if *group > 0 {
                    table.insert("group".to_owned(), (*group as i64).into());
                }

                table.into()
            }

            Piece::Text(_) | Piece::Filename | Piece::Picture => return None,
        })
    };

    if let [piece] = pieces
        && let Some(finder) = one(piece)
    {
        return finder;
    }

    let mut from = Table::new();
    let mut build = String::new();

    for piece in pieces {
        match (piece, one(piece)) {
            (Piece::Text(text), _) => build.push_str(&escaped(text)),

            (_, Some(finder)) => {
                let name = format!("part-{}", from.len() + 1);

                build.push_str(&format!("{{{name}}}"));
                from.insert(name, finder);
            }

            _ => build.push_str("{filename}"),
        }
    }

    let mut table = Table::from_iter([("build".to_owned(), build.into())]);

    if !from.is_empty() {
        table.insert("from".to_owned(), from.into());
    }

    table.into()
}

fn adds_a_letter(all: &mut Vec<Piece>, letter: char) {
    if let Some(Piece::Text(text)) = all.last_mut() {
        text.push(letter);
    } else {
        all.push(Piece::Text(letter.to_string()));
    }
}

fn with_braces(said: &str) -> String {
    let mut all = String::new();
    let mut is_open = false;
    let mut letters = said.chars();

    while let Some(letter) = letters.next() {
        match letter {
            '$' => {
                all.push(if is_open { '}' } else { '{' });
                is_open = !is_open;
            }

            '\\' => {
                if let Some(letter) = letters.next() {
                    all.extend(['\\', letter]);
                }
            }

            '{' | '}' => all.extend(['\\', letter]),
            letter => all.push(letter),
        }
    }

    all
}

fn without_looking_around(said: &str) -> Option<String> {
    const BEHIND: &str = "(?<=";
    const AHEAD: &str = "(?=";

    let (before, rest) = match said.strip_prefix(BEHIND) {
        Some(rest) => {
            let end = end_of_the_group(rest)?;

            (&rest[..end], &rest[end + 1..])
        }

        None => ("", said),
    };
    let (middle, after) = match rest.rfind(AHEAD) {
        Some(at) if rest.ends_with(')') => {
            let inner = &rest[at + AHEAD.len()..];

            if end_of_the_group(inner)? + 1 != inner.len() {
                return None;
            }

            (&rest[..at], &inner[..inner.len() - 1])
        }

        _ => (rest, ""),
    };

    let is_changed = !before.is_empty() || !after.is_empty();

    is_changed.then(|| format!("(?:{before})({middle})(?:{after})"))
}

fn end_of_the_group(said: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut is_escaped = false;
    let mut is_a_set = false;

    for (at, letter) in said.char_indices() {
        match letter {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '[' => is_a_set = true,
            ']' => is_a_set = false,
            _ if is_a_set => {}
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }

    None
}

fn escaped(text: &str) -> String {
    text.replace('{', "{{").replace('}', "}}")
}

fn version_in(said: &str) -> Option<[u32; 3]> {
    let mut numbers = said
        .trim()
        .split('.')
        .map(|number| number.parse::<u32>().ok());

    let first = numbers.next()??;
    let mut next = || numbers.next().flatten().unwrap_or_default();

    Some([first, next(), next()])
}

fn name_code_in(value: &str) -> Option<String> {
    const CODES: [&str; 39] = [
        "%guid",
        "%height",
        "%iAa",
        "%ia",
        "%ib",
        "%iso",
        "%ix",
        "%i",
        "%width",
        "%mon2",
        "%mon",
        "%mo",
        "%mi",
        "%ms",
        "%yy",
        "%y",
        "%d",
        "%h",
        "%s",
        "%pm",
        "%pn",
        "%pid",
        "%w2",
        "%w",
        "%wy",
        "%unix",
        "%uln",
        "%un",
        "%cn",
        "%t",
        "%rna",
        "%rn",
        "%ra",
        "%rx",
        "%rf",
        "%remoji",
        "%radjective",
        "%ranimal",
        "%n",
    ];

    CODES
        .into_iter()
        .filter(|code| value.contains(code))
        .max_by_key(|code| code.len())
        .map(str::to_owned)
}

fn is_named_like_a_key(name: &str) -> bool {
    const SIGNS: [&str; 11] = [
        "auth",
        "key",
        "token",
        "secret",
        "pass",
        "client-id",
        "client_id",
        "cookie",
        "session",
        "credential",
        "signature",
    ];

    let name = name.to_ascii_lowercase();

    SIGNS.iter().any(|sign| name.contains(sign))
}

fn looks_like_a_key(step: &str) -> bool {
    const LONG: usize = 24;

    step.len() >= LONG
        && step
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        && step.bytes().any(|byte| byte.is_ascii_digit())
        && step.bytes().any(|byte| byte.is_ascii_alphabetic())
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut all = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while let Some(&byte) = bytes.get(at) {
        let pair = bytes
            .get(at + 1..at + 3)
            .filter(|_| byte == b'%')
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());

        match pair {
            Some(byte) => {
                all.push(byte);
                at += 3;
            }

            None => {
                all.push(if byte == b'+' { b' ' } else { byte });
                at += 1;
            }
        }
    }

    String::from_utf8_lossy(&all).into_owned()
}
