use std::time::Duration;

use jiff::{Timestamp, fmt::rfc2822};

use crate::{
    Address, Checksum, Garbled, names::name_from_disposition, source::checksum_from_base64,
};

pub(crate) const LONGEST: usize = 64 * 1024;
const LONGEST_WAIT: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Head {
    pub(crate) status: u16,
    pub(crate) keeps_open: bool,
    fields: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) size: Option<u64>,
}

impl Head {
    pub(crate) fn new(status: u16) -> Self {
        Self {
            status,
            keeps_open: true,
            fields: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, name: &str, value: &[u8]) {
        let value = std::str::from_utf8(value).map_or_else(
            |_| value.iter().copied().map(char::from).collect(),
            str::to_owned,
        );

        self.fields
            .push((name.to_ascii_lowercase(), value.trim().to_owned()));
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, Garbled> {
        let mut lines = bytes
            .split(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\r").unwrap_or(line));

        let first = lines
            .next()
            .and_then(|line| std::str::from_utf8(line.get(..12.min(line.len()))?).ok())
            .ok_or(Garbled::Head)?;
        let (version, status) = first.split_once(' ').ok_or(Garbled::Head)?;
        let status = status
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|status| (100..1000).contains(status))
            .ok_or(Garbled::Head)?;

        let mut head = Self::new(status);

        head.keeps_open = match version {
            "HTTP/1.1" => true,
            "HTTP/1.0" => false,
            _ => return Err(Garbled::Head),
        };

        for line in lines {
            if line.is_empty() {
                continue;
            }

            if line[0] == b' ' || line[0] == b'\t' {
                return Err(Garbled::Head);
            }

            let colon = line
                .iter()
                .position(|byte| *byte == b':')
                .filter(|at| *at > 0)
                .ok_or(Garbled::Head)?;
            let name = std::str::from_utf8(&line[..colon]).map_err(|_| Garbled::Head)?;

            if name.contains(|letter: char| letter.is_whitespace()) {
                return Err(Garbled::Head);
            }

            head.push(name, &line[colon + 1..]);
        }

        if let Some(connection) = head.get("connection") {
            let connection = connection.to_ascii_lowercase();

            if connection.contains("close") {
                head.keeps_open = false;
            } else if connection.contains("keep-alive") {
                head.keeps_open = true;
            }
        }

        Ok(head)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn into_fields(self) -> Vec<(String, String)> {
        self.fields
    }

    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.fields
            .iter()
            .filter(move |(field, _)| field == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn length(&self) -> Result<Option<u64>, Garbled> {
        let mut found = None;

        for value in self
            .all("content-length")
            .flat_map(|value| value.split(','))
        {
            let value = value.trim();
            let length = value
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| value.parse::<u64>().ok())
                .flatten()
                .ok_or(Garbled::Length)?;

            if found.is_some_and(|found| found != length) {
                return Err(Garbled::Length);
            }

            found = Some(length);
        }

        Ok(found)
    }

    pub(crate) fn part(&self) -> Option<Part> {
        let value = self.get("content-range")?.strip_prefix("bytes")?.trim();
        let (range, size) = value.split_once('/')?;
        let size = match size.trim() {
            "*" => None,
            size => Some(size.parse::<u64>().ok()?),
        };
        let (start, last) = range.trim().split_once('-')?;
        let start = start.parse::<u64>().ok()?;
        let end = last.parse::<u64>().ok()?.checked_add(1)?;

        (start < end && size.is_none_or(|size| end <= size)).then_some(Part { start, end, size })
    }

    pub(crate) fn size_of_a_refused_range(&self) -> Option<u64> {
        self.get("content-range")?
            .strip_prefix("bytes")?
            .trim()
            .strip_prefix("*/")?
            .parse()
            .ok()
    }

    pub(crate) fn name(&self) -> Option<String> {
        self.get("content-disposition")
            .and_then(name_from_disposition)
    }

    pub(crate) fn checksum(&self) -> Option<Checksum> {
        ["repr-digest", "digest"]
            .into_iter()
            .flat_map(|name| self.all(name))
            .flat_map(|value| value.split(','))
            .filter_map(|digest| {
                let (algorithm, value) = digest.trim().split_once('=')?;

                checksum_from_base64(algorithm, value.trim_matches(':'))
            })
            .chain(
                self.get("content-md5")
                    .and_then(|value| checksum_from_base64("md5", value)),
            )
            .max_by_key(Checksum::algorithm)
    }

    pub(crate) fn mirrors(&self, from: &Address) -> Vec<Address> {
        self.all("link")
            .flat_map(|value| value.split(",<"))
            .filter_map(|link| {
                let (target, parameters) = link.trim().trim_start_matches('<').split_once('>')?;
                let parameters = parameters.to_ascii_lowercase().replace(['"', ' '], "");

                parameters
                    .split(';')
                    .any(|parameter| parameter == "rel=duplicate")
                    .then(|| from.led_to(target).ok())
                    .flatten()
            })
            .filter(|mirror| mirror.is_secure() || !from.is_secure())
            .take(16)
            .collect()
    }

    pub(crate) fn wait(&self) -> Option<Duration> {
        let value = self.get("retry-after")?;
        let wait = value
            .parse::<u64>()
            .map(Duration::from_secs)
            .ok()
            .or_else(|| {
                let at = rfc2822::DateTimeParser::new()
                    .parse_timestamp(value.replace("GMT", "+0000"))
                    .ok()?;

                Duration::try_from(at.duration_since(Timestamp::now())).ok()
            })?;

        Some(wait.min(LONGEST_WAIT))
    }
}

pub(crate) fn end_of_head(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from.saturating_sub(3);

    while let Some(found) = bytes[at..].iter().position(|byte| *byte == b'\n') {
        let next = at + found + 1;

        match bytes.get(next..) {
            Some([b'\n', ..]) => return Some(next + 1),
            Some([b'\r', b'\n', ..]) => return Some(next + 2),
            _ => at = next,
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> Head {
        Head::read(text.as_bytes()).expect("a head")
    }

    #[test]
    fn a_head_is_read_with_its_parts() {
        let head = head(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-9/20\r\ncontent-length:5\r\n\
             Accept-Ranges: bytes\r\nRetry-After: 7\r\n\r\n",
        );

        assert_eq!(head.status, 206);
        assert!(head.keeps_open);
        assert_eq!(head.length(), Ok(Some(5)));
        assert_eq!(
            head.part(),
            Some(Part {
                start: 5,
                end: 10,
                size: Some(20)
            })
        );
        assert_eq!(head.wait(), Some(Duration::from_secs(7)));
    }

    #[test]
    fn lengths_that_contradict_or_are_no_numbers_are_refused() {
        for length in [
            "5\r\nContent-Length: 6",
            "-1",
            "+5",
            "5x",
            "99999999999999999999999",
        ] {
            let head = head(&format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n"
            ));

            assert_eq!(head.length(), Err(Garbled::Length), "{length}");
        }

        assert_eq!(
            head("HTTP/1.1 200 OK\r\nContent-Length: 5, 5\r\n\r\n").length(),
            Ok(Some(5))
        );
    }

    #[test]
    fn a_broken_head_is_refused() {
        for broken in [
            "",
            "HTTP/1.1",
            "ICY 200 OK\r\n\r\n",
            "HTTP/1.1 abc\r\n\r\n",
            "HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
            "HTTP/1.1 200 OK\r\nA: b\r\n folded\r\n\r\n",
            "HTTP/1.1 200 OK\r\nA : b\r\n\r\n",
        ] {
            assert_eq!(
                Head::read(broken.as_bytes()),
                Err(Garbled::Head),
                "{broken:?}"
            );
        }
    }

    #[test]
    fn a_part_that_cannot_be_is_no_part() {
        for range in [
            "bytes 9-5/20",
            "bytes 0-20/20",
            "bytes */20",
            "items 0-1/2",
            "bytes 0-",
        ] {
            let head = head(&format!("HTTP/1.1 206 x\r\nContent-Range: {range}\r\n\r\n"));

            assert_eq!(head.part(), None, "{range}");
        }
    }

    #[test]
    fn mirrors_and_checksums_are_taken_from_the_head() {
        let from = Address::read("https://a.example/x").expect("an address");
        let head = head(
            "HTTP/1.1 200 OK\r\nLink: <https://b.example/x>; rel=duplicate; pri=1,<http://c.example/x>; rel=\"duplicate\"\r\n\
             Link: <https://d.example/x>; rel=next\r\n\
             Repr-Digest: md5=:XUFAKrxLKna5cZ2REBfFkg==:, sha-256=:LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=:\r\n\r\n",
        );

        assert_eq!(
            head.mirrors(&from),
            [Address::read("https://b.example/x").expect("an address")]
        );
        assert_eq!(
            head.checksum().map(|checksum| checksum.digits()),
            Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".to_owned())
        );
    }

    #[test]
    fn the_end_of_a_head_is_found_wherever_the_line_was_cut() {
        let text = b"HTTP/1.1 200 OK\r\nA: b\r\n\r\nbody";

        for from in 0..25 {
            assert_eq!(end_of_head(text, from), Some(25), "{from}");
        }

        assert_eq!(end_of_head(b"HTTP/1.1 200 OK\r\nA: b\r\n", 0), None);
    }
}
