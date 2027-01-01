use std::{iter, ops::Range};

pub(crate) const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) kind: [u8; 4],
    pub(crate) start: usize,
    pub(crate) body: Range<usize>,
    pub(crate) end: usize,
    pub(crate) is_whole: bool,
}

pub(crate) fn of_a_png(bytes: &[u8]) -> impl Iterator<Item = Part> {
    let mut at = PNG_SIGNATURE.len();

    iter::from_fn(move || {
        let start = at;
        let [a, b, c, d, kind @ ..] = *bytes.get(start..)?.first_chunk::<8>()?;

        let length = u32::from_be_bytes([a, b, c, d]) as usize;
        let body_end = start.saturating_add(8).saturating_add(length);
        let end = body_end.saturating_add(4);

        at = end.min(bytes.len());

        Some(Part {
            kind,
            start,
            body: start + 8..body_end.min(bytes.len()),
            end: at,
            is_whole: end <= bytes.len(),
        })
    })
}

pub fn said_in_a_png(bytes: &[u8], key: &str) -> Option<String> {
    if !bytes.starts_with(PNG_SIGNATURE) {
        return None;
    }

    of_a_png(bytes)
        .filter(|part| part.kind == *b"tEXt" && part.is_whole)
        .find_map(|part| {
            let said = bytes[part.body]
                .strip_prefix(key.as_bytes())?
                .strip_prefix(b"\0")?;

            Some(said.iter().copied().map(char::from).collect())
        })
}

pub(crate) fn of_a_riff(bytes: &[u8], from: usize) -> impl Iterator<Item = Part> {
    let mut at = from;

    iter::from_fn(move || {
        let start = at;
        let [kind @ .., a, b, c, d] = *bytes.get(start..)?.first_chunk::<8>()?;

        let length = u32::from_le_bytes([a, b, c, d]) as usize;
        let body_end = start.saturating_add(8).saturating_add(length);

        at = body_end.saturating_add(length % 2).min(bytes.len());

        Some(Part {
            kind,
            start,
            body: start + 8..body_end.min(bytes.len()),
            end: at,
            is_whole: body_end <= bytes.len(),
        })
    })
}

pub(crate) fn append_to_a_png(into: &mut Vec<u8>, kind: [u8; 4], body: &[u8]) {
    into.extend((body.len() as u32).to_be_bytes());

    let start = into.len();

    into.extend(kind);
    into.extend(body);

    let check = crc(&into[start..]);

    into.extend(check.to_be_bytes());
}

pub(crate) fn append_to_a_riff(into: &mut Vec<u8>, kind: [u8; 4], body: &[u8]) {
    into.extend(kind);
    into.extend((body.len() as u32).to_le_bytes());
    into.extend(body);

    if body.len() % 2 == 1 {
        into.push(0);
    }
}

pub(crate) fn append_to_a_jpeg(into: &mut Vec<u8>, marker: u8, body: &[u8]) -> Option<()> {
    let length = u16::try_from(body.len() + 2).ok()?;

    into.extend([0xff, marker]);
    into.extend(length.to_be_bytes());
    into.extend(body);
    Some(())
}

fn crc(bytes: &[u8]) -> u32 {
    const POLYNOMIAL: u32 = 0xedb8_8320;

    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (POLYNOMIAL & (crc & 1).wrapping_neg())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{of_a_png, of_a_riff};

    #[test]
    fn lengths_that_lie_end_the_walk_instead_of_leading_out_of_the_file() {
        let riff = [b"EXIF".as_slice(), &u32::MAX.to_le_bytes(), b"ab"].concat();
        let png = [
            b"\x89PNG\r\n\x1a\n".as_slice(),
            &u32::MAX.to_be_bytes(),
            b"eXIfab",
        ]
        .concat();
        let endless = vec![0; 1 << 16];

        let told: Vec<_> = of_a_riff(&riff, 0).collect();
        let cut: Vec<_> = of_a_png(&png).collect();

        assert_eq!(
            (told.len(), told[0].body.len(), told[0].is_whole),
            (1, 2, false)
        );
        assert_eq!(
            (cut.len(), cut[0].body.len(), cut[0].is_whole),
            (1, 2, false)
        );
        assert_eq!(of_a_riff(&endless, 0).count(), 1 << 13);
        assert_eq!(of_a_riff(&endless, 1 << 20).count(), 0);
    }
}
