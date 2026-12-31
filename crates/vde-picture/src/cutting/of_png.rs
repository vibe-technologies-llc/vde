use std::io::Cursor;

use vde_core::Rect;

use crate::{
    cutting::facts::{self, Samples},
    error::Result,
    parts::{self, PNG_SIGNATURE, append_to_a_png},
    read::correction_of_a_png,
    shot::{EXIF, shot_in},
    turn::Turn,
    turning::of_png::{stored, with_sides_swapped},
};

pub(super) fn cut_with_its_samples(bytes: &[u8], part: Rect) -> Result<Option<Vec<u8>>> {
    const DEPTH_AT: usize = 24;

    if bytes.get(DEPTH_AT) != Some(&16) && !is_bright(bytes) {
        return Ok(None);
    }

    let turn = shot_in(&mut Cursor::new(bytes)).turn;
    let held = stored(bytes)?;

    let upright = if turn == Turn::default() {
        held
    } else {
        held.turned(turn)
    };
    let Some(part) = part.shared_with(&Rect {
        size: upright.size,
        ..Rect::default()
    }) else {
        return Ok(None);
    };

    let new = upright.cut(part).encoded()?;
    let new_parts: Vec<parts::Part> = parts::of_a_png(&new).collect();
    let mut cut = PNG_SIGNATURE.to_vec();
    let mut has_the_picture = false;

    for part in parts::of_a_png(bytes).take_while(|part| part.is_whole) {
        let whole = &bytes[part.start..part.end];
        let body = &bytes[part.body.clone()];

        match &part.kind {
            b"IHDR" | b"IDAT" => {
                let is_wanted =
                    &part.kind == b"IHDR" || !std::mem::replace(&mut has_the_picture, true);

                for new_part in new_parts
                    .iter()
                    .filter(|new_part| is_wanted && new_part.kind == part.kind)
                {
                    cut.extend(&new[new_part.start..new_part.end]);
                }
            }

            b"PLTE" | b"cHRM" | b"gAMA" | b"iCCP" | b"sRGB" | b"cICP" | b"mDCV" | b"cLLI"
            | b"sBIT" | b"tRNS" | b"bKGD" => cut.extend(whole),

            b"pHYs" | b"sCAL" => {
                match with_sides_swapped(part.kind, body).filter(|_| turn.swaps_sides) {
                    Some(swapped) => append_to_a_png(&mut cut, part.kind, &swapped),
                    None => cut.extend(whole),
                }
            }

            b"eXIf" => {
                if let Some(facts) =
                    facts::kept(body.strip_prefix(EXIF).unwrap_or(body), Samples::Kept)
                {
                    append_to_a_png(&mut cut, part.kind, &facts);
                }
            }

            b"IEND" => break,
            _ => {}
        }
    }

    append_to_a_png(&mut cut, *b"IEND", &[]);
    Ok(Some(cut))
}

fn is_bright(bytes: &[u8]) -> bool {
    png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .ok()
        .and_then(|reader| correction_of_a_png(reader.info())?.said())
        .is_some_and(|said| said.signal.is_hdr())
}
