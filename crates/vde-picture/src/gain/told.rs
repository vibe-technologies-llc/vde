use std::{io::Cursor, ops::ControlFlow};

use crate::{
    gain::{
        EXIF_AND_XMP_HOLDER, IN_THE_BASE_COLOURS, ISO, ISO_AND_MPF_HOLDER, MANY_CHANNELS, MPF,
        Stops, XMP,
    },
    parts::append_to_a_jpeg,
    shot::walk_a_jpeg,
};

const VERSION_OF_ISO: [u8; 4] = [0; 4];

pub(super) fn together(
    base: &[u8],
    map: &[u8],
    stops: &Stops,
    says_ultra_hdr: bool,
) -> Option<Vec<u8>> {
    let mut of_the_map = Vec::new();

    if says_ultra_hdr {
        append_xmp(&mut of_the_map, &numbers_in_xmp(stops))?;
    }

    append_iso(&mut of_the_map, &numbers_in_iso(stops))?;

    let (begins, rest) = map.split_at_checked(end_of_what_leads(map))?;

    let map = [begins, &of_the_map, rest].concat();

    let mut of_the_base = Vec::new();

    if says_ultra_hdr {
        append_xmp(&mut of_the_base, &directory_in_xmp(map.len()))?;
    }

    append_iso(&mut of_the_base, &[])?;

    let (begins, rest) = base.split_at_checked(end_of_what_leads(base))?;
    let before = begins.len() + of_the_base.len();

    append_to_a_jpeg(
        &mut of_the_base,
        ISO_AND_MPF_HOLDER,
        &index_of_pictures(before, rest.len(), map.len())?,
    )?;

    Some([begins, &of_the_base, rest, &map].concat())
}

fn end_of_what_leads(jpeg: &[u8]) -> usize {
    const HOLDERS: std::ops::RangeInclusive<u8> = 0xe0..=0xef;

    let mut end = 2;

    walk_a_jpeg(&mut Cursor::new(jpeg), |_, kind, at, length| {
        if HOLDERS.contains(&kind) {
            end = (at + length) as usize;
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });

    end
}

fn append_xmp(into: &mut Vec<u8>, said: &str) -> Option<()> {
    let xmp = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" \
         xmlns:hdrgm=\"http://ns.adobe.com/hdr-gain-map/1.0/\" {said}\
         </rdf:Description></rdf:RDF></x:xmpmeta>"
    );

    append_to_a_jpeg(into, EXIF_AND_XMP_HOLDER, &[XMP, xmp.as_bytes()].concat())
}

fn append_iso(into: &mut Vec<u8>, numbers: &[u8]) -> Option<()> {
    append_to_a_jpeg(
        into,
        ISO_AND_MPF_HOLDER,
        &[ISO, &VERSION_OF_ISO, numbers].concat(),
    )
}

fn directory_in_xmp(length_of_the_map: usize) -> String {
    let item = |said: &str| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\">\
             <Container:Item Item:Mime=\"image/jpeg\" {said}/></rdf:li>"
        )
    };
    let primary = item("Item:Semantic=\"Primary\"");
    let map = item(&format!(
        "Item:Semantic=\"GainMap\" Item:Length=\"{length_of_the_map}\""
    ));

    format!(
        "xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" \
         xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" \
         hdrgm:Version=\"1.0\"><Container:Directory><rdf:Seq>{primary}{map}</rdf:Seq>\
         </Container:Directory>"
    )
}

fn numbers_in_xmp(stops: &Stops) -> String {
    let (mut for_all, mut for_each) = (String::new(), String::new());

    for (name, numbers) in [
        ("GainMapMin", stops.least),
        ("GainMapMax", stops.most),
        ("Gamma", stops.gamma),
        ("OffsetSDR", stops.offset_of_the_base),
        ("OffsetHDR", stops.offset_of_the_bright),
        ("HDRCapacityMin", [stops.from; 3]),
        ("HDRCapacityMax", [stops.to; 3]),
    ] {
        let [red, green, blue] = numbers;

        if red == green && green == blue {
            for_all += &format!(" hdrgm:{name}=\"{red}\"");
        } else {
            let list = numbers
                .map(|number| format!("<rdf:li>{number}</rdf:li>"))
                .concat();

            for_each += &format!("<hdrgm:{name}><rdf:Seq>{list}</rdf:Seq></hdrgm:{name}>");
        }
    }

    format!("hdrgm:Version=\"1.0\"{for_all} hdrgm:BaseRenditionIsHDR=\"False\">{for_each}")
}

fn numbers_in_iso(stops: &Stops) -> Vec<u8> {
    let (channels, flag_of_the_channels) = if stops.are_the_same() {
        (1, 0)
    } else {
        (3, MANY_CHANNELS)
    };
    let flag_of_the_colours = if stops.is_in_other_colours {
        0
    } else {
        IN_THE_BASE_COLOURS
    };

    let mut numbers = vec![flag_of_the_channels | flag_of_the_colours];

    numbers.extend(fraction(stops.from));
    numbers.extend(fraction(stops.to));

    for channel in 0..channels {
        for of in [
            stops.least,
            stops.most,
            stops.gamma,
            stops.offset_of_the_base,
            stops.offset_of_the_bright,
        ] {
            numbers.extend(fraction(of[channel]));
        }
    }

    numbers
}

fn fraction(number: f64) -> [u8; 8] {
    const MOST_ABOVE: u64 = i32::MAX as u64;
    const MOST_BELOW: u64 = u32::MAX as u64;

    let wanted = number.abs();
    let away = |(above, below): (u64, u64)| (above as f64 / below as f64 - wanted).abs();

    let (mut before, mut nearest) = ((1_u64, 0_u64), (wanted.floor() as u64, 1_u64));
    let mut rest = wanted.fract();

    while rest > 0.0 && away(nearest) > 0.0 {
        let turned = rest.recip();

        let room = ((MOST_BELOW - before.1) / nearest.1).min(
            (MOST_ABOVE - before.0)
                .checked_div(nearest.0)
                .unwrap_or(u64::MAX),
        );
        let whole = (turned.floor() as u64).min(room);
        let next = (whole * nearest.0 + before.0, whole * nearest.1 + before.1);

        if whole == 0 || away(next) >= away(nearest) {
            break;
        }

        before = nearest;
        nearest = next;
        rest = turned.fract();
    }

    let above = nearest.0 as i32;
    let above = if number < 0.0 { -above } else { above };

    let mut bytes = [0; 8];

    bytes[..4].copy_from_slice(&above.to_be_bytes());
    bytes[4..].copy_from_slice(&(nearest.1 as u32).to_be_bytes());
    bytes
}

fn index_of_pictures(before: usize, after: usize, length_of_the_map: usize) -> Option<Vec<u8>> {
    const TIFF: &[u8] = b"MM\0*";
    const FIRST: u32 = 8;
    const UNDEFINED: u16 = 7;
    const LONG: u16 = 4;
    const PRIMARY: u32 = 0x0003_0000;
    const OF_NO_KIND: u32 = 0;
    const ENTRIES_LENGTH: usize = 2 * 16;
    const ENTRIES_AT: usize = FIRST as usize + 2 + 3 * 12 + 4;
    const MARKER_AND_LENGTH: usize = 4;

    let header_at = before + MARKER_AND_LENGTH + MPF.len();
    let length_of_the_base = header_at + ENTRIES_AT + ENTRIES_LENGTH + after;

    let tag = |number: u16, kind: u16, count: u32, value: [u8; 4]| {
        [
            &number.to_be_bytes()[..],
            &kind.to_be_bytes(),
            &count.to_be_bytes(),
            &value,
        ]
        .concat()
    };
    let entry = |kind: u32, length: usize, offset: usize| -> Option<Vec<u8>> {
        Some(
            [
                kind,
                u32::try_from(length).ok()?,
                u32::try_from(offset).ok()?,
                0,
            ]
            .map(u32::to_be_bytes)
            .concat(),
        )
    };

    Some(
        [
            MPF,
            TIFF,
            &FIRST.to_be_bytes(),
            &3_u16.to_be_bytes(),
            &tag(0xb000, UNDEFINED, 4, *b"0100"),
            &tag(0xb001, LONG, 1, 2_u32.to_be_bytes()),
            &tag(
                0xb002,
                UNDEFINED,
                ENTRIES_LENGTH as u32,
                (ENTRIES_AT as u32).to_be_bytes(),
            ),
            &0_u32.to_be_bytes(),
            &entry(PRIMARY, length_of_the_base, 0)?,
            &entry(
                OF_NO_KIND,
                length_of_the_map,
                length_of_the_base - header_at,
            )?,
        ]
        .concat(),
    )
}

#[cfg(test)]
mod tests {
    use super::fraction;

    fn read(bytes: [u8; 8]) -> (i32, u32) {
        let [a, b, c, d, e, f, g, h] = bytes;

        (
            i32::from_be_bytes([a, b, c, d]),
            u32::from_be_bytes([e, f, g, h]),
        )
    }

    #[test]
    fn a_number_that_was_a_fraction_is_written_as_the_very_same_number() {
        for (above, below) in [
            (0_i32, 1_u32),
            (1, 64),
            (-1, 64),
            (9, 4),
            (2_321_928, 1_000_000),
            (1_234_567_891, 987_654_321),
            (-2_147_483_647, 4_294_967_295),
            (7, 4_294_967_295),
        ] {
            let number = f64::from(above) / f64::from(below);
            let (above, below) = read(fraction(number));

            assert_eq!(f64::from(above) / f64::from(below), number);
        }
    }

    #[test]
    fn a_number_that_is_no_fraction_is_written_as_the_nearest_one() {
        for number in [
            6.4_f64.log2(),
            std::f64::consts::PI,
            -0.123_456_789_012,
            1e-12,
            16.0,
        ] {
            let (above, below) = read(fraction(number));

            assert!(below > 0);
            assert!(
                (f64::from(above) / f64::from(below) - number).abs() < 1e-9,
                "{number}"
            );
        }
    }
}
