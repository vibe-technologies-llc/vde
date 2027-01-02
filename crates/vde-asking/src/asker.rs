use std::{
    net::{Ipv4Addr, Ipv6Addr},
    sync::{Arc, OnceLock, atomic::AtomicU64},
    time::Duration,
};

use serde_json::Value as Json;
use vde_core::Secret;
use vde_fetching::{
    Address, AskError, Call, Method, Proxies, Reason, Reply, Requests, Stop, Trust,
};

use crate::{
    Body, Place, Request, Said, Trouble, Value, Values,
    request::{Fields, FilePart},
    template::percent_encoded,
};

const LARGEST_ANSWER: usize = 4 * 1024 * 1024;

pub struct Asker {
    requests: Requests,
    agent: String,
    patience: Duration,
}

pub struct Found {
    reply: Reply,
    json: OnceLock<Option<Json>>,
}

struct Sending {
    kind: Option<String>,
    bytes: Arc<[u8]>,
}

impl Found {
    fn of(reply: Reply) -> Self {
        Self {
            reply,
            json: OnceLock::new(),
        }
    }

    pub const fn status(&self) -> u16 {
        self.reply.status
    }

    pub fn json(&self) -> Option<&Json> {
        self.json
            .get_or_init(|| serde_json::from_slice(&self.reply.body).ok())
            .as_ref()
    }

    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.reply.body).ok()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.reply
            .fields
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

impl std::fmt::Debug for Found {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Found {} with {} bytes",
            self.reply.status,
            self.reply.body.len()
        )
    }
}

impl Asker {
    pub fn new(agent: impl Into<String>, proxies: Proxies, trust: Trust) -> Self {
        const PATIENCE: Duration = Duration::from_secs(30);

        Self {
            requests: Requests::new(proxies, trust),
            agent: agent.into(),
            patience: PATIENCE,
        }
    }

    pub const fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    pub fn asks(&self, request: &Request, values: &Values, stop: &Stop) -> Result<Found, Trouble> {
        self.asks_and_counts(request, values, stop, &Arc::default())
    }

    pub fn asks_and_counts(
        &self,
        request: &Request,
        values: &Values,
        stop: &Stop,
        sent: &Arc<AtomicU64>,
    ) -> Result<Found, Trouble> {
        let call = self.call_of(request, values, sent)?;
        let found = Found::of(self.follows(call, values, stop)?);

        judged(request, values, found)
    }

    fn call_of(
        &self,
        request: &Request,
        values: &Values,
        sent: &Arc<AtomicU64>,
    ) -> Result<Call, Trouble> {
        let mut address = request.address.filled_as_an_address(values)?;

        address.truncate(address.find('#').unwrap_or(address.len()));

        for (name, value) in &request.query {
            address.push(if address.contains('?') { '&' } else { '?' });
            address.push_str(&percent_encoded(name));
            address.push('=');
            address.push_str(&value.filled(values, Place::Query)?);
        }

        let address = Address::read(&address).map_err(|_| Trouble::NotAnAddress)?;

        if !address.same_server(&request.server) {
            return Err(Trouble::LeadsOut);
        }

        let mut fields = vec![("user-agent".to_owned(), Secret::of(&self.agent))];

        for (name, value) in &request.headers {
            let name = name.to_ascii_lowercase();
            let value = Secret::new(value.filled(values, Place::Header)?);

            fields.retain(|(known, _)| *known != name);
            fields.push((name, value));
        }

        let body = body_of(&request.body, values)?;

        if let Some(kind) = body.as_ref().and_then(|body| body.kind.clone())
            && !fields.iter().any(|(name, _)| name == "content-type")
        {
            fields.push(("content-type".to_owned(), Secret::new(kind)));
        }

        Ok(Call {
            fields: fields
                .into_iter()
                .map(|(name, value)| (name, vde_fetching::Secret::new(value.reveal())))
                .collect(),
            body: body.map(|body| body.bytes),
            max_bytes: LARGEST_ANSWER,
            timeout: self.patience,
            sent: Arc::clone(sent),
            ..Call::to(request.method, address)
        })
    }

    fn follows(&self, mut call: Call, values: &Values, stop: &Stop) -> Result<Reply, Trouble> {
        const MOST_REDIRECTS: u32 = 5;

        for _ in 0..=MOST_REDIRECTS {
            let reply = self
                .requests
                .call(&call, stop)
                .map_err(|error| trouble_of(error, call.address.bare_host()))?;

            let leads_to = matches!(reply.status, 301 | 302 | 303 | 307 | 308)
                .then(|| {
                    reply
                        .fields
                        .iter()
                        .find(|(name, _)| name == "location")
                        .map(|(_, place)| place.as_str())
                })
                .flatten();
            let Some(place) = leads_to else {
                return Ok(reply);
            };

            call = led(call, place, reply.status, values)?;
        }

        Err(Trouble::TooManyRedirects {
            limit: MOST_REDIRECTS,
        })
    }
}

pub fn is_nearby(address: &Address) -> bool {
    const NEARBY: [&str; 4] = [".local", ".localhost", ".lan", ".home.arpa"];

    let host = address.bare_host();

    if let Ok(four) = host.parse::<Ipv4Addr>() {
        return four.is_loopback() || four.is_private() || four.is_link_local();
    }

    if let Ok(six) = host.parse::<Ipv6Addr>() {
        return six.is_loopback()
            || six.is_unique_local()
            || six.is_unicast_link_local()
            || six
                .to_ipv4_mapped()
                .is_some_and(|four| four.is_loopback() || four.is_private());
    }

    !host.contains('.') || NEARBY.iter().any(|ending| host.ends_with(ending))
}

fn led(call: Call, place: &str, status: u16, values: &Values) -> Result<Call, Trouble> {
    let from = &call.address;
    let to = from.led_to(place).map_err(|_| Trouble::NotAnAddress)?;
    let host_of = |address: &Address| address.bare_host().to_owned();

    if !to.is_secure() && (from.is_secure() || !is_nearby(&to)) {
        return Err(Trouble::LeavesEncryption { to: host_of(&to) });
    }

    let keeps_its_body = matches!(status, 307 | 308);
    let is_the_same_server = from.same_server(&to);
    let has_a_body = call.body.is_some();

    if !is_the_same_server {
        let written = to.to_string();
        let tells_a_secret = values.secrets().any(|secret| {
            written.contains(secret.reveal()) || written.contains(&percent_encoded(secret.reveal()))
        });
        let goes_inside = is_nearby(&to) && !is_nearby(from);

        if tells_a_secret || goes_inside || keeps_its_body && has_a_body {
            return Err(Trouble::LeadsElsewhere {
                from: host_of(from),
                to: host_of(&to),
            });
        }
    }

    if keeps_its_body && is_the_same_server {
        return Ok(Call {
            address: to,
            ..call
        });
    }

    let fields = call
        .fields
        .into_iter()
        .filter(|(name, _)| {
            name == "user-agent" && is_the_same_server
                || name == "accept"
                || is_the_same_server && name != "content-type"
        })
        .collect();

    Ok(Call {
        method: Method::Get,
        address: to,
        fields,
        body: None,
        ..call
    })
}

fn judged(request: &Request, values: &Values, found: Found) -> Result<Found, Trouble> {
    let status = found.status();
    let is_well = (200..300).contains(&status);

    if is_well {
        let Some(ok) = &request.ok else {
            return Ok(found);
        };

        if ok.holds(found.json().ok_or(Trouble::NotReadable)?) {
            return Ok(found);
        }
    }

    let said = request
        .error
        .as_ref()
        .and_then(|finder| finder.finds(&found))
        .and_then(|said| said.written())
        .and_then(|said| Said::by_the_service(&without_secrets(said, values)));

    Err(match (status, said) {
        (401, said) | (403, said @ None) => Trouble::KeyRefused { said },

        (429, said) => Trouble::TooOften {
            wait: found
                .header("retry-after")
                .and_then(|wait| wait.trim().parse().ok())
                .map(Duration::from_secs),
            said,
        },

        (status, Some(said)) => Trouble::Refused { status, said },
        (status, None) => Trouble::RefusedWithoutWords { status },
    })
}

fn without_secrets(mut said: String, values: &Values) -> String {
    for secret in values.secrets() {
        for shown in [secret.reveal().to_owned(), percent_encoded(secret.reveal())] {
            said = said.replace(&shown, "…");
        }
    }

    said
}

fn trouble_of(error: AskError, host: &str) -> Trouble {
    let host = host.to_owned();

    match error {
        AskError::Failed(reason) => match *reason {
            Reason::Garbled { .. } => Trouble::NotReadable,

            reason => Trouble::NotReached {
                host,
                reason: Box::new(reason),
            },
        },
        AskError::TooLarge { limit } => Trouble::TooLarge { limit },
        AskError::TimedOut { after } => Trouble::TooSlow { after },
        AskError::Stopped => Trouble::Stopped,
        AskError::NeedsSignIn { .. } => Trouble::KeyRefused { said: None },
    }
}

fn body_of(body: &Body, values: &Values) -> Result<Option<Sending>, Trouble> {
    let sending = |kind: &str, bytes: Vec<u8>| Sending {
        kind: Some(kind.to_owned()),
        bytes: bytes.into(),
    };

    Ok(Some(match body {
        Body::Nothing => return Ok(None),

        Body::Form(fields) => {
            let pairs = fields
                .iter()
                .map(|(name, value)| {
                    Ok(format!(
                        "{}={}",
                        percent_encoded(name),
                        value.filled(values, Place::Form)?
                    ))
                })
                .collect::<Result<Vec<_>, Trouble>>()?;

            sending(
                "application/x-www-form-urlencoded",
                pairs.join("&").into_bytes(),
            )
        }

        Body::Multipart(fields, file) => multipart(fields, file.as_ref(), values)?,

        Body::Json(json) => sending(
            "application/json",
            json.filled(values)?.to_string().into_bytes(),
        ),

        Body::Text(text) => sending(
            "text/plain; charset=utf-8",
            text.filled(values, Place::Plain)?.into_bytes(),
        ),

        Body::Raw(name) => match values.get(name) {
            Some(Value::File(file)) => Sending {
                kind: Some(kind_or_any(&file.kind)),
                bytes: Arc::clone(&file.bytes),
            },

            _ => return Err(Trouble::ValueMissing { name: name.clone() }),
        },
    }))
}

fn multipart(
    fields: &Fields,
    file: Option<&FilePart>,
    values: &Values,
) -> Result<Sending, Trouble> {
    let fields = fields
        .iter()
        .map(|(name, value)| Ok((name, value.filled(values, Place::Plain)?)))
        .collect::<Result<Vec<_>, Trouble>>()?;
    let file = file
        .map(|part| match values.get(&part.content) {
            Some(Value::File(file)) => Ok((part, file)),

            _ => Err(Trouble::ValueMissing {
                name: part.content.clone(),
            }),
        })
        .transpose()?;

    let is_within = |boundary: &str| {
        fields.iter().any(|(_, value)| value.contains(boundary))
            || file.is_some_and(|(_, file)| {
                file.bytes
                    .windows(boundary.len())
                    .any(|window| window == boundary.as_bytes())
            })
    };
    let boundary = std::iter::repeat_with(boundary)
        .find(|boundary| !is_within(boundary))
        .unwrap_or_default();
    let mut all = Vec::with_capacity(file.map_or(0, |(_, file)| file.bytes.len()) + 1024);

    for (name, value) in &fields {
        all.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                quoted(name)
            )
            .as_bytes(),
        );
    }

    if let Some((part, file)) = file {
        let name = match &part.name {
            Some(name) => name.filled(values, Place::Plain)?,
            None => file.name.clone(),
        };
        let kind = match &part.kind {
            Some(kind) => kind.filled(values, Place::Header)?,
            None => file.kind.clone(),
        };

        all.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                quoted(&part.field),
                quoted(&name),
                kind_or_any(&kind)
            )
            .as_bytes(),
        );
        all.extend_from_slice(&file.bytes);
        all.extend_from_slice(b"\r\n");
    }

    all.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    Ok(Sending {
        kind: Some(format!("multipart/form-data; boundary={boundary}")),
        bytes: all.into(),
    })
}

fn boundary() -> String {
    let mut bytes = [0; 16];

    let _ = getrandom::fill(&mut bytes);

    format!("vde-{:032x}", u128::from_ne_bytes(bytes))
}

fn quoted(name: &str) -> String {
    name.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn kind_or_any(kind: &str) -> String {
    const ANY: &str = "application/octet-stream";

    let fits = !kind.is_empty() && kind.bytes().all(|byte| (b' '..127).contains(&byte));

    if fits { kind } else { ANY }.to_owned()
}
