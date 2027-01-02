use crate::choices::{Chosen, Subject};

const BEGINNING: &[u8] = b"*PPD-Adobe";

fn names(subject: Subject) -> &'static [&'static str] {
    match subject {
        Subject::Paper => &["PageSize", "PageRegion", "ImageableArea", "PaperDimension"],
        Subject::Sides => &["Duplex"],
        Subject::Colour => &["ColorModel"],
        Subject::Quality => &["cupsPrintQuality"],
        Subject::Tray => &["InputSlot"],
    }
}

fn choice_of<'a>(line: &'a [u8], option: &str) -> Option<&'a str> {
    let rest = line
        .strip_prefix(b"*")?
        .strip_prefix(option.as_bytes())?
        .strip_prefix(b" ")?;
    let end = rest
        .iter()
        .position(|byte| matches!(byte, b'/' | b':') || byte.is_ascii_whitespace())?;

    str::from_utf8(&rest[..end])
        .ok()
        .filter(|choice| !choice.is_empty())
}

pub(crate) fn with_the_default(description: &[u8], chosen: &Chosen) -> Option<Vec<u8>> {
    if !description.starts_with(BEGINNING) {
        return None;
    }

    let names = names(chosen.subject());
    let lines = || description.split_inclusive(|byte| *byte == b'\n');

    let choice = lines()
        .filter_map(|line| choice_of(line, names.first()?))
        .find(|choice| chosen.is_called(choice))?;
    let beginnings: Vec<String> = names
        .iter()
        .map(|name| format!("*Default{name}:"))
        .collect();

    let mut changed = Vec::with_capacity(description.len() + choice.len());

    for line in lines() {
        let beginning = beginnings
            .iter()
            .find(|beginning| line.starts_with(beginning.as_bytes()));

        match beginning {
            Some(beginning) => {
                let end: &[u8] = if line.ends_with(b"\r\n") {
                    b"\r\n"
                } else {
                    b"\n"
                };

                changed.extend_from_slice(beginning.as_bytes());
                changed.push(b' ');
                changed.extend_from_slice(choice.as_bytes());
                changed.extend_from_slice(end);
            }

            None => changed.extend_from_slice(line),
        }
    }

    (changed != description).then_some(changed)
}

#[cfg(test)]
mod tests {
    use super::with_the_default;
    use crate::choices::{Chosen, Colour, Paper, Quality, Sides, Tray, Worded};

    const DESCRIPTION: &str = "*PPD-Adobe: \"4.3\"\n\
        *OpenUI *PageSize: PickOne\n*DefaultPageSize: Letter\n\
        *PageSize Letter/US Letter: \"<<>>setpagedevice\"\n*PageSize A4/A4: \"\"\n\
        *DefaultPageRegion: Letter\n*DefaultImageableArea: Letter\n\
        *DefaultPaperDimension: Letter\n\
        *DefaultInputSlot: Auto\r\n*InputSlot Auto: \"\"\n*InputSlot Tray2/Tray 2: \"\"\n\
        *DefaultColorModel: RGB\n*ColorModel Gray/Gray: \"\"\n*ColorModel RGB/RGB: \"\"\n\
        *DefaultDuplex: None\n*Duplex None/Off: \"\"\n*Duplex DuplexNoTumble/Long: \"\"\n\
        *DefaultcupsPrintQuality: Normal\n*cupsPrintQuality Normal: \"\"\n";

    fn after(chosen: &Chosen) -> Option<String> {
        with_the_default(DESCRIPTION.as_bytes(), chosen)
            .map(|changed| String::from_utf8(changed).unwrap())
    }

    #[test]
    fn a_default_is_changed_where_it_stands_and_nowhere_else() {
        for (chosen, before, now) in [
            (
                Chosen::Sides(Sides::BothTurnedOverTheLongEdge),
                "*DefaultDuplex: None",
                "*DefaultDuplex: DuplexNoTumble",
            ),
            (
                Chosen::Colour(Colour::Monochrome),
                "*DefaultColorModel: RGB",
                "*DefaultColorModel: Gray",
            ),
            (
                Chosen::Tray(Tray::Numbered(2)),
                "*DefaultInputSlot: Auto\r",
                "*DefaultInputSlot: Tray2\r",
            ),
        ] {
            assert_eq!(after(&chosen), Some(DESCRIPTION.replace(before, now)));
        }

        let paper = after(&Chosen::Paper(Paper::read("iso_a4_210x297mm").unwrap())).unwrap();

        for name in ["PageSize", "PageRegion", "ImageableArea", "PaperDimension"] {
            assert!(paper.contains(&format!("*Default{name}: A4\n")), "{name}");
        }
    }

    #[test]
    fn what_the_description_does_not_know_leaves_it_alone() {
        assert_eq!(after(&Chosen::Quality(Quality::Best)), None);
        assert_eq!(after(&Chosen::Quality(Quality::Normal)), None);
        assert_eq!(
            with_the_default(b"<html>", &Chosen::Sides(Sides::One)),
            None
        );
    }
}
