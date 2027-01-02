const MAX_LINE_BYTES: usize = 4096;
const MAX_LINES_PER_REPLY: usize = 128;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const PRIVILEGED_PORT_LIMIT: u16 = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) code: u16,
    pub(crate) lines: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyError {
    TooLong,
    TooManyLines,
    Malformed,
    UnexpectedEof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataPortError {
    Malformed,
    PrivilegedPort,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Features {
    pub(crate) auth_tls: bool,
    pub(crate) utf8: bool,
    pub(crate) size: bool,
    pub(crate) mdtm: bool,
    pub(crate) rest_stream: bool,
}

#[derive(Default)]
pub(crate) struct ReplyParser {
    buffer: Vec<u8>,
    multiline_code: Option<u16>,
    lines: Vec<String>,
    reply_bytes: usize,
}

impl Reply {
    pub(crate) fn first_line(&self) -> &str {
        self.lines.first().map_or("", String::as_str)
    }
}

impl ReplyParser {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Reply>, ReplyError> {
        if bytes.contains(&0) {
            return Err(ReplyError::Malformed);
        }

        let mut replies = Vec::new();
        let mut rest = bytes;

        while !rest.is_empty() {
            if let Some(newline) = rest.iter().position(|byte| *byte == b'\n') {
                let take = &rest[..=newline];

                if self.buffer.len() + take.len() > MAX_LINE_BYTES {
                    return Err(ReplyError::TooLong);
                }

                self.buffer.extend_from_slice(take);
                rest = &rest[newline + 1..];

                let line = std::mem::take(&mut self.buffer);

                if let Some(reply) = self.consume_line(&line)? {
                    replies.push(reply);
                }
            } else {
                if self.buffer.len() + rest.len() > MAX_LINE_BYTES {
                    return Err(ReplyError::TooLong);
                }

                self.buffer.extend_from_slice(rest);
                break;
            }
        }

        Ok(replies)
    }

    pub(crate) fn finish(&self) -> Result<(), ReplyError> {
        if !self.buffer.is_empty() || self.multiline_code.is_some() {
            return Err(ReplyError::UnexpectedEof);
        }

        Ok(())
    }

    fn consume_line(&mut self, raw: &[u8]) -> Result<Option<Reply>, ReplyError> {
        let stripped = raw
            .strip_suffix(b"\r\n")
            .or_else(|| raw.strip_suffix(b"\n"))
            .ok_or(ReplyError::Malformed)?;

        if stripped.contains(&b'\r') {
            return Err(ReplyError::Malformed);
        }

        self.reply_bytes = self.reply_bytes.saturating_add(stripped.len());

        if self.reply_bytes > MAX_REPLY_BYTES {
            return Err(ReplyError::TooLong);
        }

        let text = String::from_utf8_lossy(stripped).into_owned();

        match self.multiline_code {
            None => {
                let code = parse_code(stripped).ok_or(ReplyError::Malformed)?;

                match stripped.get(3).copied() {
                    Some(b' ') | None => {
                        let body = stripped
                            .get(4..)
                            .map(|body| String::from_utf8_lossy(body).into_owned())
                            .unwrap_or_default();

                        self.reply_bytes = 0;

                        Ok(Some(Reply {
                            code,
                            lines: vec![body],
                        }))
                    }

                    Some(b'-') => {
                        let body = String::from_utf8_lossy(&stripped[4..]).into_owned();

                        self.multiline_code = Some(code);
                        self.lines.clear();
                        self.lines.push(body);

                        Ok(None)
                    }

                    Some(_) => Err(ReplyError::Malformed),
                }
            }

            Some(expected) => {
                if self.lines.len() >= MAX_LINES_PER_REPLY {
                    return Err(ReplyError::TooManyLines);
                }

                if parse_code(stripped) == Some(expected)
                    && matches!(stripped.get(3).copied(), Some(b' ') | None)
                {
                    let body = stripped
                        .get(4..)
                        .map(|body| String::from_utf8_lossy(body).into_owned())
                        .unwrap_or_default();

                    self.lines.push(body);

                    let lines = std::mem::take(&mut self.lines);

                    self.multiline_code = None;
                    self.reply_bytes = 0;

                    Ok(Some(Reply {
                        code: expected,
                        lines,
                    }))
                } else {
                    self.lines.push(text);

                    Ok(None)
                }
            }
        }
    }
}

fn parse_code(line: &[u8]) -> Option<u16> {
    let [a, b, c, ..] = line else {
        return None;
    };

    if !(a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit()) {
        return None;
    }

    let code = u16::from(a - b'0') * 100 + u16::from(b - b'0') * 10 + u16::from(c - b'0');

    (100..=599).contains(&code).then_some(code)
}

pub(crate) fn parse_feat(reply: &Reply) -> Features {
    let mut features = Features::default();

    for line in &reply.lines {
        let trimmed = line.trim();
        let upper = trimmed.to_ascii_uppercase();

        if upper == "AUTH TLS" || upper == "AUTH TLS-C" || upper.starts_with("AUTH TLS ") {
            features.auth_tls = true;
        } else if upper == "UTF8" {
            features.utf8 = true;
        } else if upper == "SIZE" {
            features.size = true;
        } else if upper == "MDTM" {
            features.mdtm = true;
        } else if upper == "REST STREAM" {
            features.rest_stream = true;
        }
    }

    features
}

pub(crate) fn parse_size(reply: &Reply) -> Option<u64> {
    if reply.code != 213 {
        return None;
    }

    let token = reply.first_line().split_whitespace().next()?;

    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    token.parse().ok()
}

pub(crate) fn parse_mdtm(reply: &Reply) -> Option<String> {
    if reply.code != 213 {
        return None;
    }

    let token = reply.first_line().split_whitespace().next()?;

    if token.len() < 14 || !token.bytes().take(14).all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    Some(token.to_owned())
}

pub(crate) fn parse_epsv_port(line: &str) -> Result<u16, DataPortError> {
    let start = line.find('(').ok_or(DataPortError::Malformed)?;
    let rest = &line[start + 1..];
    let end = rest.find(')').ok_or(DataPortError::Malformed)?;

    let inner = &rest[..end];
    let bytes = inner.as_bytes();

    if bytes.len() < 5 {
        return Err(DataPortError::Malformed);
    }

    let delimiter = bytes[0];

    if !(33..=126).contains(&delimiter) {
        return Err(DataPortError::Malformed);
    }

    if bytes[1] != delimiter || bytes[2] != delimiter || *bytes.last().unwrap_or(&0) != delimiter {
        return Err(DataPortError::Malformed);
    }

    let digits = &inner[3..inner.len() - 1];

    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(DataPortError::Malformed);
    }

    let port: u16 = digits.parse().map_err(|_| DataPortError::Malformed)?;

    if port < PRIVILEGED_PORT_LIMIT {
        return Err(DataPortError::PrivilegedPort);
    }

    Ok(port)
}

pub(crate) fn parse_pasv_port(line: &str) -> Result<u16, DataPortError> {
    let start = line.find('(').ok_or(DataPortError::Malformed)?;
    let rest = &line[start + 1..];
    let end = rest.find(')').ok_or(DataPortError::Malformed)?;

    let inner = &rest[..end];
    let parts: Vec<u8> = inner
        .split(',')
        .map(|part| part.trim().parse::<u8>())
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| DataPortError::Malformed)?;

    if parts.len() != 6 {
        return Err(DataPortError::Malformed);
    }

    let port = (u16::from(parts[4]) << 8) | u16::from(parts[5]);

    if port < PRIVILEGED_PORT_LIMIT {
        return Err(DataPortError::PrivilegedPort);
    }

    Ok(port)
}

#[cfg(feature = "fuzzing")]
pub fn fuzz_reply_parser(data: &[u8]) {
    let mut whole = ReplyParser::new();

    if let Ok(replies) = whole.feed(data) {
        for reply in &replies {
            let _ = parse_feat(reply);
            let _ = parse_size(reply);
            let _ = parse_mdtm(reply);
            let _ = parse_epsv_port(reply.first_line());
            let _ = parse_pasv_port(reply.first_line());
        }

        let _ = whole.finish();
    }

    let mut chunked = ReplyParser::new();

    for chunk in data.chunks(7) {
        if chunked.feed(chunk).is_err() {
            break;
        }
    }

    let _ = chunked.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_multiline_replies_are_parsed_across_chunks() {
        let mut parser = ReplyParser::new();
        let raw = b"220-Welcome\r\n 220 not the end\r\n220 Ready\r\n211-Features:\r\n AUTH TLS\r\n UTF8\r\n REST STREAM\r\n211 End\r\n";
        let mut replies = Vec::new();

        for chunk in raw.chunks(5) {
            replies.extend(parser.feed(chunk).expect("valid"));
        }

        parser.finish().expect("complete");

        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0].code, 220);
        assert_eq!(replies[0].lines.len(), 3);
        assert_eq!(replies[1].code, 211);

        let features = parse_feat(&replies[1]);

        assert!(features.auth_tls && features.utf8 && features.rest_stream);
    }

    #[test]
    fn endless_or_unterminated_replies_are_refused() {
        let mut long_line = ReplyParser::new();

        assert_eq!(
            long_line.feed(&vec![b'a'; MAX_LINE_BYTES + 1]),
            Err(ReplyError::TooLong)
        );

        let mut many_lines = ReplyParser::new();

        many_lines.feed(b"220-start\r\n").expect("start");

        let mut hit_limit = false;

        for _ in 0..=MAX_LINES_PER_REPLY {
            if many_lines.feed(b" line\r\n").is_err() {
                hit_limit = true;
                break;
            }
        }

        assert!(hit_limit);

        let mut unterminated = ReplyParser::new();

        unterminated.feed(b"220-still going\r\n").expect("open");

        assert_eq!(unterminated.finish(), Err(ReplyError::UnexpectedEof));
    }

    #[test]
    fn pasv_and_epsv_ignore_hosts_and_refuse_privileged_ports() {
        assert_eq!(
            parse_epsv_port("Entering Extended Passive Mode (|||6446|)"),
            Ok(6446)
        );
        assert_eq!(
            parse_epsv_port("Entering Extended Passive Mode (|||22|)"),
            Err(DataPortError::PrivilegedPort)
        );
        assert_eq!(
            parse_pasv_port("Entering Passive Mode (192,0,2,99,195,149)"),
            Ok(195 * 256 + 149)
        );
        assert_eq!(
            parse_pasv_port("Entering Passive Mode (127,0,0,1,0,22)"),
            Err(DataPortError::PrivilegedPort)
        );
    }
}
