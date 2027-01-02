use std::fmt::Write;

use md5::{Digest, Md5};

pub const A4: (f32, f32) = (595.0, 842.0);
const PADDING: [u8; 32] = [
    0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08,
    0x2e, 0x2e, 0x00, 0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c, 0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a,
];
const NUMBER: &[u8; 16] = b"made for a test.";
const CATALOG: usize = 1;
const PAGES: usize = 2;
const FONTS: usize = 3;
const FIRST_SHEET: usize = 8;

#[derive(Clone, Debug)]
pub enum LeadsTo {
    Sheet(usize, f32),
    Named(String),
    Address(String),
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub size: (f32, f32),
    pub drawing: String,
    pub links: Vec<([f32; 4], LeadsTo)>,
    pub turned: u16,
}

#[derive(Clone, Debug, Default)]
pub struct Made {
    pub title: String,
    pub sheets: Vec<Sheet>,
    pub chapters: Vec<(String, usize, f32)>,
    pub password: Option<String>,
}

#[derive(Debug)]
struct Chance(u64);

impl Default for Sheet {
    fn default() -> Self {
        Self {
            size: A4,
            drawing: String::new(),
            links: Vec::new(),
            turned: 0,
        }
    }
}

impl Chance {
    fn of(&mut self, most: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }
}

impl Sheet {
    pub fn says(&mut self, font: u8, size: f32, (left, top): (f32, f32), text: &str) {
        let down = self.size.1 - top;
        let text = text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");

        let _ = writeln!(
            self.drawing,
            "BT /F{font} {size} Tf {left} {down} Td ({text}) Tj ET"
        );
    }

    pub fn fills(&mut self, [left, top, width, height]: [f32; 4], colour: [f32; 3]) {
        let down = self.size.1 - top - height;
        let [red, green, blue] = colour;

        let _ = writeln!(
            self.drawing,
            "{red} {green} {blue} rg {left} {down} {width} {height} re f 0 g"
        );
    }

    pub fn shows_the_picture(&mut self, [left, top, width, height]: [f32; 4]) {
        let down = self.size.1 - top - height;

        let _ = writeln!(
            self.drawing,
            "q {width} 0 0 {height} {left} {down} cm /Im Do Q"
        );
    }
}

impl Made {
    pub fn written(&self) -> Vec<u8> {
        let key = self.password.as_deref().map(key_of);
        let count = self.sheets.len();
        let first_chapter = FIRST_SHEET + 2 * count;
        let mut written = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut places = Vec::new();

        let text = |number: usize, text: &str| -> String {
            let mut bytes = text.as_bytes().to_vec();

            if let Some((key, _)) = &key {
                rc4(&key_of_an_object(key, number), &mut bytes);
            }

            format!("<{}>", hex(&bytes))
        };
        let mut puts = |body: &str, stream: Option<&[u8]>| {
            let number = places.len() + 1;

            places.push(written.len());
            written.extend_from_slice(format!("{number} 0 obj\n{body}\n").as_bytes());

            if let Some(stream) = stream {
                let mut stream = stream.to_vec();

                if let Some((key, _)) = &key {
                    rc4(&key_of_an_object(key, number), &mut stream);
                }

                written.extend_from_slice(b"stream\n");
                written.extend_from_slice(&stream);
                written.extend_from_slice(b"\nendstream\n");
            }

            written.extend_from_slice(b"endobj\n");
        };

        let outlines = if self.chapters.is_empty() {
            String::new()
        } else {
            format!("/Outlines {first_chapter} 0 R")
        };
        let kids: String = (0..count)
            .map(|sheet| format!("{} 0 R ", FIRST_SHEET + 2 * sheet))
            .collect();

        puts(
            &format!(
                "<< /Type /Catalog /Pages {PAGES} 0 R {outlines} /Dests << /last [{} 0 R /XYZ 0 600 0] >> >>",
                FIRST_SHEET + 2 * count.saturating_sub(1)
            ),
            None,
        );
        puts(
            &format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>"),
            None,
        );

        for font in ["Helvetica", "Helvetica-Bold", "Times-Roman"] {
            puts(
                &format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"
                ),
                None,
            );
        }

        puts(
            &format!("<< /Title {} >>", text(FONTS + 3, &self.title)),
            None,
        );

        let picture = a_picture();

        puts(
            &format!(
                "<< /Type /XObject /Subtype /Image /Width 96 /Height 64 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>",
                picture.len()
            ),
            Some(&picture),
        );

        for (place, sheet) in self.sheets.iter().enumerate() {
            let number = FIRST_SHEET + 2 * place;
            let (width, height) = sheet.size;

            let links: String = sheet
                .links
                .iter()
                .map(|([left, top, right, bottom], leads)| {
                    let goal = match leads {
                        LeadsTo::Sheet(sheet, top) => format!(
                            "/Dest [{} 0 R /XYZ 0 {} null]",
                            FIRST_SHEET + 2 * sheet,
                            self.sheets.get(*sheet).map_or(0.0, |sheet| sheet.size.1) - top
                        ),
                        LeadsTo::Named(name) => format!("/A << /S /GoTo /D /{name} >>"),

                        LeadsTo::Address(address) => {
                            format!("/A << /S /URI /URI {} >>", text(number, address))
                        }
                    };

                    format!(
                        "<< /Type /Annot /Subtype /Link /Border [0 0 0] /Rect [{left} {} {right} {}] {goal} >> ",
                        height - bottom,
                        height - top
                    )
                })
                .collect();

            puts(
                &format!(
                    "<< /Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {width} {height}] /Rotate {} /Contents {} 0 R \
                     /Resources << /Font << /F1 {FONTS} 0 R /F2 {} 0 R /F3 {} 0 R >> /XObject << /Im {} 0 R >> >> /Annots [{links}] >>",
                    sheet.turned,
                    number + 1,
                    FONTS + 1,
                    FONTS + 2,
                    FONTS + 4,
                ),
                None,
            );
            puts(
                &format!("<< /Length {} >>", sheet.drawing.len()),
                Some(sheet.drawing.as_bytes()),
            );
        }

        self.puts_the_chapters(first_chapter, &text, &mut puts);

        let root = match &key {
            None => format!("/Root {CATALOG} 0 R /Info {} 0 R", FONTS + 3),

            Some((_, [owner, user])) => {
                let number = places.len() + 1;

                places.push(written.len());
                written.extend_from_slice(
                    format!(
                        "{number} 0 obj\n<< /Filter /Standard /V 2 /R 3 /Length 128 /P -4 /O <{}> /U <{}> >>\nendobj\n",
                        hex(owner),
                        hex(user)
                    )
                    .as_bytes(),
                );
                format!(
                    "/Root {CATALOG} 0 R /Info {} 0 R /Encrypt {number} 0 R /ID [<{}> <{}>]",
                    FONTS + 3,
                    hex(NUMBER),
                    hex(NUMBER)
                )
            }
        };
        let table = written.len();
        let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);

        for place in &places {
            let _ = writeln!(end, "{place:010} 00000 n ");
        }

        let _ = writeln!(
            end,
            "trailer\n<< /Size {} {root} >>\nstartxref\n{table}\n%%EOF",
            places.len() + 1
        );

        written.extend_from_slice(end.as_bytes());
        written
    }

    fn puts_the_chapters(
        &self,
        first: usize,
        text: &impl Fn(usize, &str) -> String,
        puts: &mut impl FnMut(&str, Option<&[u8]>),
    ) {
        if self.chapters.is_empty() {
            return;
        }

        let number = |place: usize| first + 1 + place;
        let is_below = |title: &str| title.starts_with(' ');
        let tops: Vec<usize> = (0..self.chapters.len())
            .filter(|place| !is_below(&self.chapters[*place].0))
            .collect();

        puts(
            &format!(
                "<< /Type /Outlines /First {} 0 R /Last {} 0 R >>",
                number(tops[0]),
                number(tops[tops.len() - 1])
            ),
            None,
        );

        for (place, (title, sheet, top)) in self.chapters.iter().enumerate() {
            let height = self.sheets.get(*sheet).map_or(0.0, |sheet| sheet.size.1);
            let next = if is_below(title) {
                self.chapters
                    .get(place + 1)
                    .filter(|(title, ..)| is_below(title))
                    .map(|_| place + 1)
            } else {
                tops.iter().copied().find(|other| *other > place)
            };
            let below = self
                .chapters
                .get(place + 1)
                .filter(|(other, ..)| !is_below(title) && is_below(other))
                .map(|_| place + 1);

            let leads = |name: &str, to: Option<usize>| {
                to.map(|to| format!("/{name} {} 0 R ", number(to)))
                    .unwrap_or_default()
            };

            puts(
                &format!(
                    "<< /Title {} /Dest [{} 0 R /XYZ 0 {} 0] {}{} >>",
                    text(number(place), title.trim_start()),
                    FIRST_SHEET + 2 * sheet,
                    height - top,
                    leads("Next", next),
                    leads("First", below),
                ),
                None,
            );
        }
    }
}

pub fn handbook(sheets: usize) -> Made {
    const TO_A_CHAPTER: usize = 12;
    const TOPICS: [&str; 12] = [
        "Arriving at the harbour",
        "Berths and moorings",
        "Signals by day and night",
        "Tides and currents",
        "Weather and warnings",
        "Cranes and loading",
        "Fuel, water and power",
        "Customs and papers",
        "Fishing and markets",
        "Repairs and the slipway",
        "Fire and first aid",
        "Ferries and timetables",
    ];

    let mut chance = Chance(7);
    let mut made = Made {
        title: "Harbour handbook".to_owned(),
        ..Made::default()
    };

    for place in 0..sheets {
        let mut sheet = Sheet::default();
        let chapter = place / TO_A_CHAPTER;
        let topic = TOPICS[chapter % TOPICS.len()];
        let mut top = 90.0;

        if place.is_multiple_of(TO_A_CHAPTER) {
            let title = format!("{}. {topic}", chapter + 1);

            sheet.says(2, 24.0, (72.0, top), &title);
            sheet.fills([72.0, top + 12.0, 451.0, 1.5], [0.16, 0.36, 0.6]);
            made.chapters.push((title, place, top - 24.0));
            top += 50.0;
        } else if place % TO_A_CHAPTER % 4 == 1 {
            let title = format!(
                "{}.{} {}",
                chapter + 1,
                place % TO_A_CHAPTER / 4 + 1,
                words(&mut chance, 3)
            );

            sheet.says(2, 15.0, (72.0, top), &title);
            made.chapters.push((format!(" {title}"), place, top - 15.0));
            top += 30.0;
        }

        if place % 5 == 2 {
            sheet.shows_the_picture([72.0, top - 10.0, 240.0, 160.0]);
            sheet.says(
                1,
                8.5,
                (322.0, top + 4.0),
                "The north quay as seen from the tower",
            );
            top += 176.0;
        }

        if place % 7 == 3 {
            for bar in 0..9 {
                let tall = 20.0 + chance.of(90) as f32;

                sheet.fills(
                    [80.0 + 46.0 * bar as f32, top + 110.0 - tall, 30.0, tall],
                    [0.16, 0.36 + 0.05 * bar as f32, 0.6],
                );
            }

            top += 136.0;
        }

        while top < 760.0 {
            for _ in 0..3 + chance.of(4) {
                let line = sentence(&mut chance);

                if top < 770.0 {
                    sheet.says(3, 11.0, (72.0, top), &line);
                }

                top += 15.0;
            }

            top += 9.0;
        }

        sheet.says(1, 9.0, (72.0, 806.0), topic);
        sheet.says(1, 9.0, (500.0, 806.0), &(place + 1).to_string());

        if place == 0 {
            sheet.links = vec![
                (
                    [72.0, 796.0, 180.0, 810.0],
                    LeadsTo::Address("https://example.org/harbour".to_owned()),
                ),
                (
                    [495.0, 796.0, 523.0, 810.0],
                    LeadsTo::Sheet(sheets / 2, 90.0),
                ),
            ];
        }

        made.sheets.push(sheet);
    }

    made
}

fn sentence(chance: &mut Chance) -> String {
    const WIDE: usize = 86;

    let mut line = words(chance, 4);

    while line.len() < WIDE - 10 {
        let more = words(chance, 1).to_lowercase();
        let between = if chance.of(9) == 0 { ", " } else { " " };

        line.push_str(between);
        line.push_str(&more);
    }

    line.push('.');
    line
}

fn words(chance: &mut Chance, count: usize) -> String {
    const WORDS: [&str; 48] = [
        "harbour", "vessel", "the", "a", "berth", "with", "tide", "before", "signal", "after",
        "crane", "under", "pilot", "and", "master", "of", "north", "quay", "to", "buoy", "must",
        "lamp", "be", "rope", "kept", "clear", "anchor", "when", "channel", "wind", "from", "west",
        "ferry", "cargo", "until", "light", "morning", "crew", "is", "ready", "fog", "bell",
        "every", "hour", "watch", "low", "water", "depth",
    ];

    let all: Vec<&str> = (0..count).map(|_| WORDS[chance.of(WORDS.len())]).collect();
    let mut text = all.join(" ");

    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }

    text
}

fn a_picture() -> Vec<u8> {
    (0..64_u32)
        .flat_map(|row| {
            (0..96_u32).flat_map(move |column| {
                let is_water = row > 38 + (column / 9) % 3;

                if is_water {
                    [30, 80 + row as u8, 120 + (column % 12) as u8 * 4]
                } else {
                    [200 - row as u8 * 2, 170 - row as u8, 150 + column as u8 / 2]
                }
            })
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn rc4(key: &[u8], bytes: &mut [u8]) {
    let mut state: [u8; 256] = std::array::from_fn(|at| at as u8);
    let mut other = 0_u8;

    for at in 0..256 {
        other = other
            .wrapping_add(state[at])
            .wrapping_add(key[at % key.len()]);
        state.swap(at, other.into());
    }

    let (mut one, mut other) = (0_u8, 0_u8);

    for byte in bytes {
        one = one.wrapping_add(1);
        other = other.wrapping_add(state[usize::from(one)]);
        state.swap(one.into(), other.into());
        *byte ^=
            state[usize::from(state[usize::from(one)].wrapping_add(state[usize::from(other)]))];
    }
}

fn digest(parts: &[&[u8]]) -> [u8; 16] {
    let mut digest = Md5::new();

    for part in parts {
        digest.update(part);
    }

    digest.finalize().into()
}

fn rc4_twenty_times(key: &[u8; 16], bytes: &mut [u8]) {
    for round in 0..20_u8 {
        rc4(&key.map(|part| part ^ round), bytes);
    }
}

fn key_of(password: &str) -> ([u8; 16], [Vec<u8>; 2]) {
    const MAY: [u8; 4] = (-4_i32).to_le_bytes();

    let padded: Vec<u8> = password
        .bytes()
        .chain(PADDING)
        .take(PADDING.len())
        .collect();
    let again = |first: [u8; 16]| (0..50).fold(first, |before, _| digest(&[&before]));
    let mut owner = padded.clone();

    rc4_twenty_times(&again(digest(&[&padded])), &mut owner);

    let key = again(digest(&[&padded, &owner, &MAY, NUMBER]));
    let mut user = digest(&[&PADDING, NUMBER]).to_vec();

    rc4_twenty_times(&key, &mut user);
    user.extend_from_slice(&[0; 16]);
    (key, [owner, user])
}

fn key_of_an_object(key: &[u8; 16], number: usize) -> [u8; 16] {
    let number = (number as u32).to_le_bytes();

    digest(&[key, &number[..3], &[0, 0]])
}
