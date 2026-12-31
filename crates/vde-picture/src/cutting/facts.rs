use crate::shot::{ExifColours, Tag, Tiff};

const MORE: u16 = 0x8769;
const PLACE: u16 = 0x8825;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const FIRST: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Samples {
    Kept,
    Converted,
}

struct Fact {
    number: u16,
    kind: u16,
    count: u32,
    value: Vec<u8>,
}

pub(super) fn kept(tiff: &[u8], samples: Samples) -> Option<Vec<u8>> {
    let (read, first) = Tiff::of(tiff)?;

    let main = read.tags(first);
    let within = |number| {
        let tag = main.iter().find(|tag| tag.number == number)?;

        read.whole(tag).map(|at| read.tags(at))
    };
    let mut more = facts_of(&read, &within(MORE).unwrap_or_default(), is_kept_of_more);
    let is_still_in_adobe_rgb =
        samples == Samples::Kept && ExifColours::of(tiff) == Some(ExifColours::AdobeRgb);
    let option = is_still_in_adobe_rgb.then(|| Fact {
        number: ExifColours::INDEX,
        kind: ASCII,
        count: ExifColours::OF_ADOBE_RGB.len() as u32,
        value: ExifColours::OF_ADOBE_RGB.to_vec(),
    });

    if option.is_some() {
        const UNCALIBRATED: u16 = 0xffff;

        more.push(Fact {
            number: ExifColours::SPACE,
            kind: SHORT,
            count: 1,
            value: read.short_bytes(UNCALIBRATED).to_vec(),
        });
        more.push(Fact {
            number: ExifColours::INTEROPERABILITY,
            kind: LONG,
            count: 1,
            value: vec![0; 4],
        });
        more.sort_by_key(|fact| fact.number);
    }

    let place = facts_of(&read, &within(PLACE).unwrap_or_default(), is_kept_of_place);
    let mut main = facts_of(&read, &main, is_kept_of_main);

    if main.is_empty() && more.is_empty() && place.is_empty() {
        return None;
    }

    let mut parts = Vec::new();

    for (number, facts) in [(MORE, more), (PLACE, place)] {
        if !facts.is_empty() {
            main.push(Fact {
                number,
                kind: LONG,
                count: 1,
                value: vec![0; 4],
            });
            parts.push((number, facts));
        }
    }

    main.sort_by_key(|fact| fact.number);

    let mut at = FIRST + length_of(&main);
    let mut directories = Vec::new();

    for (number, mut facts) in parts {
        point(&read, &mut main, number, at)?;

        let mut beyond = Vec::new();

        if number == MORE
            && let Some(option) = &option
        {
            let after = at + length_of(&facts);

            point(&read, &mut facts, ExifColours::INTEROPERABILITY, after)?;
            beyond = directory(&read, std::slice::from_ref(option), after)?;
        }

        let written = [directory(&read, &facts, at)?, beyond].concat();

        at += written.len();
        directories.extend(written);
    }

    Some(
        [
            tiff.get(..4)?,
            &read.long_bytes(FIRST as u32),
            &directory(&read, &main, FIRST)?,
            &directories,
        ]
        .concat(),
    )
}

fn point(read: &Tiff, facts: &mut [Fact], number: u16, at: usize) -> Option<()> {
    let value = read.long_bytes(u32::try_from(at).ok()?).to_vec();

    facts.iter_mut().find(|fact| fact.number == number)?.value = value;
    Some(())
}

const fn is_kept_of_main(number: u16) -> bool {
    matches!(
        number,
        0x010e | 0x010f | 0x0110 | 0x0131 | 0x0132 | 0x013b | 0x8298
    )
}

const fn is_kept_of_more(number: u16) -> bool {
    matches!(
        number,
        0x829a
            | 0x829d
            | 0x8822
            | 0x8827
            | 0x8830..=0x8832
            | 0x9000
            | 0x9003
            | 0x9004
            | 0x9010..=0x9012
            | 0x9201..=0x920a
            | 0x9290..=0x9292
            | 0xa402..=0xa406
            | 0xa431..=0xa435
    )
}

const fn is_kept_of_place(number: u16) -> bool {
    number <= 0x1f
}

fn facts_of(read: &Tiff, tags: &[Tag], is_kept: impl Fn(u16) -> bool) -> Vec<Fact> {
    let mut facts: Vec<Fact> = tags
        .iter()
        .filter(|tag| is_kept(tag.number))
        .filter_map(|tag| {
            Some(Fact {
                number: tag.number,
                kind: tag.kind,
                count: tag.count,
                value: read.raw(tag)?.to_vec(),
            })
        })
        .collect();

    facts.sort_by_key(|fact| fact.number);
    facts.dedup_by_key(|fact| fact.number);
    facts
}

fn length_of(facts: &[Fact]) -> usize {
    let beside: usize = facts
        .iter()
        .map(|fact| fact.value.len())
        .filter(|length| *length > 4)
        .map(|length| length.next_multiple_of(2))
        .sum();

    2 + 12 * facts.len() + 4 + beside
}

fn directory(read: &Tiff, facts: &[Fact], at: usize) -> Option<Vec<u8>> {
    let mut entries = read.short_bytes(u16::try_from(facts.len()).ok()?).to_vec();
    let mut beside = Vec::new();

    let beside_at = at + 2 + 12 * facts.len() + 4;

    for fact in facts {
        entries.extend(read.short_bytes(fact.number));
        entries.extend(read.short_bytes(fact.kind));
        entries.extend(read.long_bytes(fact.count));

        if fact.value.len() > 4 {
            let place = u32::try_from(beside_at + beside.len()).ok()?;

            entries.extend(read.long_bytes(place));
            beside.extend(&fact.value);
            beside.resize(beside.len().next_multiple_of(2), 0);
        } else {
            let mut value = fact.value.clone();

            value.resize(4, 0);
            entries.extend(value);
        }
    }

    entries.extend([0; 4]);
    entries.extend(beside);
    Some(entries)
}
