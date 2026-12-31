const KEY: u8 = 5;
const SEQUENCE: u8 = 7;
const PICTURES: u8 = 8;
const KIND: u8 = 0b1_1111;

pub fn units(coded: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut left = after_the_mark(coded);

    std::iter::from_fn(move || {
        let from = left?;
        let end = (0..from.len())
            .find(|at| from[*at..].starts_with(&[0, 0, 0]) || from[*at..].starts_with(&[0, 0, 1]))
            .unwrap_or(from.len());

        left = after_the_mark(&from[end..]);
        Some(&from[..end])
    })
    .filter(|unit| !unit.is_empty())
}

pub fn is_key(coded: &[u8]) -> bool {
    units(coded).any(|unit| unit[0] & KIND == KEY)
}

pub fn heads(coded: &[u8]) -> Option<(&[u8], &[u8])> {
    let find = |kind| units(coded).find(|unit| unit[0] & KIND == kind);
    let sequence = find(SEQUENCE).filter(|unit| unit.len() > 3)?;

    Some((sequence, find(PICTURES)?))
}

pub fn with_lengths(coded: &[u8]) -> Vec<u8> {
    let mut into = Vec::with_capacity(coded.len() + 4);

    for unit in units(coded).filter(|unit| !matches!(unit[0] & KIND, SEQUENCE | PICTURES)) {
        into.extend((unit.len() as u32).to_be_bytes());
        into.extend(unit);
    }

    into
}

fn after_the_mark(coded: &[u8]) -> Option<&[u8]> {
    const MARK: [u8; 3] = [0, 0, 1];

    coded
        .windows(MARK.len())
        .position(|bytes| bytes == MARK)
        .map(|at| &coded[at + MARK.len()..])
}

#[cfg(test)]
mod tests {
    use super::{heads, is_key, units, with_lengths};

    #[test]
    fn units_are_told_apart_by_marks_of_three_and_of_four_bytes() {
        let coded = [
            0, 0, 0, 1, 0x67, 1, 2, 3, 0, 0, 1, 0x68, 9, 0, 0, 0, 1, 0x65, 5, 0, 7,
        ];

        assert_eq!(
            units(&coded).collect::<Vec<_>>(),
            [&[0x67, 1, 2, 3][..], &[0x68, 9], &[0x65, 5, 0, 7]]
        );
        assert_eq!(heads(&coded), Some((&[0x67, 1, 2, 3][..], &[0x68, 9][..])));
        assert_eq!(with_lengths(&coded), [0, 0, 0, 4, 0x65, 5, 0, 7]);
        assert!(is_key(&coded) && !is_key(&[0, 0, 1, 0x41, 9]));
        assert_eq!(units(&[1, 2]).count(), 0);
    }
}
