const HEAD: &str = concat!(
    r#"<?xml version="1.0" encoding="utf-8"?>"#,
    r#"<soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope""#,
    r#" xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing""#,
    r#" xmlns:wsd="http://schemas.xmlsoap.org/ws/2005/04/discovery""#,
    r#" xmlns:wsdp="http://schemas.xmlsoap.org/ws/2006/02/devprof">"#,
);
const DISCOVERY: &str = "urn:schemas-xmlsoap-org:ws:2005:04:discovery";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Match {
    pub endpoint: String,
    pub is_a_computer: bool,
    pub addresses: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub answers_to: String,
    pub matches: Vec<Match>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part<'a> {
    Opens(&'a str),
    Says(&'a str),
    Closes(&'a str),
}

pub fn probe(id: &str) -> String {
    format!(
        "{HEAD}<soap:Header><wsa:To>{DISCOVERY}</wsa:To>\
         <wsa:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</wsa:Action>\
         <wsa:MessageID>{id}</wsa:MessageID></soap:Header>\
         <soap:Body><wsd:Probe><wsd:Types>wsdp:Device</wsd:Types></wsd:Probe></soap:Body>\
         </soap:Envelope>"
    )
}

pub fn resolve(id: &str, endpoint: &str) -> String {
    format!(
        "{HEAD}<soap:Header><wsa:To>{DISCOVERY}</wsa:To>\
         <wsa:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/Resolve</wsa:Action>\
         <wsa:MessageID>{id}</wsa:MessageID></soap:Header>\
         <soap:Body><wsd:Resolve><wsa:EndpointReference><wsa:Address>{endpoint}</wsa:Address>\
         </wsa:EndpointReference></wsd:Resolve></soap:Body></soap:Envelope>"
    )
}

pub fn get(id: &str, from: &str, endpoint: &str) -> String {
    format!(
        "{HEAD}<soap:Header><wsa:To>{endpoint}</wsa:To>\
         <wsa:Action>http://schemas.xmlsoap.org/ws/2004/09/transfer/Get</wsa:Action>\
         <wsa:MessageID>{id}</wsa:MessageID>\
         <wsa:ReplyTo><wsa:Address>\
         http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous\
         </wsa:Address></wsa:ReplyTo>\
         <wsa:From><wsa:Address>{from}</wsa:Address></wsa:From></soap:Header>\
         <soap:Body/></soap:Envelope>"
    )
}

pub fn answer(xml: &str) -> Option<Answer> {
    const MOST_MATCHES: usize = 16;
    const MOST_ADDRESSES: usize = 8;

    let is_a_match = |name| matches!(name, "ProbeMatch" | "ResolveMatch");

    let mut answers_to = None;
    let mut matches = Vec::new();
    let mut open = "";
    let mut found: Option<Match> = None;

    for part in parts(xml) {
        match part {
            Part::Opens(name) => {
                open = name;

                if is_a_match(name) {
                    found = Some(Match::default());
                }
            }

            Part::Says(said) => match (open, &mut found) {
                ("RelatesTo", None) => answers_to = Some(said.to_owned()),

                ("Address", Some(found)) if is_an_endpoint(said) => {
                    said.clone_into(&mut found.endpoint);
                }

                ("Types", Some(found)) => {
                    found.is_a_computer = said
                        .split_ascii_whitespace()
                        .any(|kind| local(kind) == "Computer");
                }

                ("XAddrs", Some(found)) => {
                    found.addresses = said
                        .split_ascii_whitespace()
                        .take(MOST_ADDRESSES)
                        .map(without_entities)
                        .collect();
                }

                _ => {}
            },

            Part::Closes(name) => {
                open = "";

                if is_a_match(name)
                    && let Some(one) = found.take()
                    && !one.endpoint.is_empty()
                    && matches.len() < MOST_MATCHES
                {
                    matches.push(one);
                }
            }
        }
    }

    answers_to.map(|answers_to| Answer {
        answers_to,
        matches,
    })
}

pub fn computer_name(xml: &str) -> Option<String> {
    let mut open = "";

    for part in parts(xml) {
        match part {
            Part::Opens(name) => open = name,
            Part::Closes(_) => open = "",
            Part::Says(said) if open == "Computer" => return as_a_name(&without_entities(said)),
            Part::Says(_) => {}
        }
    }

    None
}

fn as_a_name(said: &str) -> Option<String> {
    const LONGEST: usize = 63;

    let is_seen = |letter: &char| {
        !letter.is_control()
            && !matches!(
                letter,
                '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
            )
    };
    let name: String = said
        .split(['/', '\\'])
        .next()?
        .chars()
        .filter(is_seen)
        .take(LONGEST)
        .collect();
    let name = name.trim();

    (!name.is_empty()).then(|| name.to_owned())
}

fn is_an_endpoint(said: &str) -> bool {
    const LONGEST: usize = 128;

    said.len() <= LONGEST
        && said
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":-._".contains(&byte))
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn parts(mut xml: &str) -> impl Iterator<Item = Part<'_>> {
    std::iter::from_fn(move || {
        loop {
            if xml.is_empty() {
                return None;
            }

            let Some(rest) = xml.strip_prefix('<') else {
                let (said, after) = xml.split_at(xml.find('<').unwrap_or(xml.len()));

                xml = after;

                if said.trim().is_empty() {
                    continue;
                }

                return Some(Part::Says(said.trim()));
            };

            if let Some(comment) = rest.strip_prefix("!--") {
                xml = comment.split_once("-->")?.1;
                continue;
            }

            let (tag, after) = rest.split_once('>')?;

            xml = after;

            if tag.starts_with(['?', '!']) || tag.ends_with('/') {
                continue;
            }

            if let Some(name) = tag.strip_prefix('/') {
                return Some(Part::Closes(local(name.trim())));
            }

            let name = tag.split_ascii_whitespace().next().unwrap_or_default();

            return Some(Part::Opens(local(name)));
        }
    })
}

fn without_entities(said: &str) -> String {
    const LONGEST_ENTITY: usize = 10;

    let mut plain = String::with_capacity(said.len());
    let mut rest = said;

    while let Some((before, after)) = rest.split_once('&') {
        plain.push_str(before);

        let meant = after
            .bytes()
            .take(LONGEST_ENTITY)
            .position(|byte| byte == b';')
            .and_then(|end| {
                let letter = match &after[..end] {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),

                    number => {
                        let number = number.strip_prefix('#')?;

                        number
                            .strip_prefix('x')
                            .map_or_else(
                                || number.parse().ok(),
                                |hex| u32::from_str_radix(hex, 16).ok(),
                            )
                            .and_then(char::from_u32)
                    }
                };

                Some((letter?, end))
            });

        match meant {
            Some((letter, end)) => {
                plain.push(letter);
                rest = &after[end + 1..];
            }

            None => {
                plain.push('&');
                rest = after;
            }
        }
    }

    plain.push_str(rest);
    plain
}

#[cfg(test)]
mod tests {
    use super::{Answer, Match, answer, computer_name, probe};

    const FROM_WINDOWS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope">
  <soap:Header>
    <wsa:RelatesTo>urn:uuid:asked</wsa:RelatesTo>
  </soap:Header>
  <soap:Body>
    <wsd:ProbeMatches>
      <wsd:ProbeMatch>
        <wsa:EndpointReference><wsa:Address>urn:uuid:one</wsa:Address></wsa:EndpointReference>
        <wsd:Types>wsdp:Device pub:Computer</wsd:Types>
        <wsd:XAddrs>http://10.0.0.2:5357/one/ http://[fe80::1]:5357/one/</wsd:XAddrs>
        <wsd:MetadataVersion>4</wsd:MetadataVersion>
      </wsd:ProbeMatch>
      <wsd:ProbeMatch>
        <wsa:EndpointReference><wsa:Address>urn:uuid:printer</wsa:Address></wsa:EndpointReference>
        <wsd:Types>wsdp:Device wprt:PrintDeviceType</wsd:Types>
      </wsd:ProbeMatch>
    </wsd:ProbeMatches>
  </soap:Body>
</soap:Envelope>"#;

    #[test]
    fn an_answer_says_what_it_answers_and_which_of_them_are_computers() {
        assert_eq!(
            answer(FROM_WINDOWS),
            Some(Answer {
                answers_to: "urn:uuid:asked".to_owned(),
                matches: vec![
                    Match {
                        endpoint: "urn:uuid:one".to_owned(),
                        is_a_computer: true,
                        addresses: vec![
                            "http://10.0.0.2:5357/one/".to_owned(),
                            "http://[fe80::1]:5357/one/".to_owned(),
                        ],
                    },
                    Match {
                        endpoint: "urn:uuid:printer".to_owned(),
                        is_a_computer: false,
                        addresses: Vec::new(),
                    },
                ],
            })
        );
    }

    #[test]
    fn a_computer_is_called_as_it_says_without_its_workgroup() {
        let told =
            |name: &str| computer_name(&format!("<a><pub:Computer>{name}</pub:Computer></a>"));

        assert_eq!(told("TOWER/Workgroup:WORKGROUP").as_deref(), Some("TOWER"));
        assert_eq!(told(r"DESK\Domain:HOME").as_deref(), Some("DESK"));
        assert_eq!(told("R&amp;D-&#x50;C&#49;").as_deref(), Some("R&D-PC1"));
        assert_eq!(told("a\u{202e}b\u{7}c\u{200b}").as_deref(), Some("abc"));
        assert_eq!(told(&"x".repeat(500)).map(|name| name.len()), Some(63));
        assert_eq!(told("  /Workgroup:W"), None);
        assert_eq!(
            told("&#0;&#x110000;&bogus;").as_deref(),
            Some("&#x110000;&bogus;")
        );
    }

    #[test]
    fn what_is_broken_or_made_to_harm_is_read_as_nothing_or_left_out() {
        for text in [
            "",
            "<",
            ">",
            "<<<<<<",
            "</></>",
            "<!--",
            "<RelatesTo>",
            "<ProbeMatch><Address>urn:uuid:a</Address></ProbeMatch>",
            "not xml at all",
        ] {
            assert_eq!(answer(text), None, "{text:?}");
            assert_eq!(computer_name(text), None, "{text:?}");
        }

        let injected = "<RelatesTo>a</RelatesTo><ProbeMatch>\
            <Address>urn:uuid:a&lt;/wsa:Address&gt;</Address></ProbeMatch>\
            <ProbeMatch><Address>urn uuid</Address></ProbeMatch>\
            <ProbeMatch></ProbeMatch>";

        assert_eq!(answer(injected).unwrap().matches, []);

        let long = format!(
            "<RelatesTo>a</RelatesTo><ProbeMatch><Address>{}</Address></ProbeMatch>",
            "a".repeat(10_000)
        );

        assert_eq!(answer(&long).unwrap().matches, []);

        let crowd = format!(
            "<RelatesTo>a</RelatesTo>{}",
            "<ProbeMatch><Address>a</Address></ProbeMatch>".repeat(1000)
        );

        assert_eq!(answer(&crowd).unwrap().matches.len(), 16);
    }

    #[test]
    fn what_is_asked_says_nothing_but_what_it_looks_for() {
        let asked = probe("urn:uuid:a");
        let said: Vec<&str> = asked
            .split(['<', '>'])
            .filter(|part| !part.is_empty() && !part.starts_with(['?', '/', 's', 'w']))
            .collect();

        assert_eq!(
            said,
            [
                "urn:schemas-xmlsoap-org:ws:2005:04:discovery",
                "http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe",
                "urn:uuid:a",
            ]
        );
    }
}
