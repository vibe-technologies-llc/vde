use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
};

use encoding_rs::{MACINTOSH, WINDOWS_1252};
use flate2::read::ZlibDecoder;
use unicode_normalization::UnicodeNormalization;

const DEEPEST: usize = 48;

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Number(f64),
    Name(String),
    Text(Vec<u8>),
    List(Vec<Self>),
    Map(HashMap<String, Self>),
    Of(u32),
    Word(Vec<u8>),
}

#[derive(Clone, Copy, Debug)]
struct Lexer<'a> {
    bytes: &'a [u8],
    at: usize,
}

#[derive(Debug)]
struct Object<'a> {
    value: Value,
    stream: &'a [u8],
}

struct Pdf<'a> {
    objects: BTreeMap<u32, Object<'a>>,
    left: u64,
}

#[derive(Debug)]
struct Font {
    is_wide: bool,
    letters: HashMap<u32, String>,
    widths: HashMap<u32, f64>,
    usual_width: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    across: [f64; 2],
    down: [f64; 2],
    at: [f64; 2],
}

struct Pen<'a> {
    text: &'a mut String,
    font: Option<&'a Font>,
    size: f64,
    lead: f64,
    between_letters: f64,
    between_words: f64,
    line: Place,
    now: Place,
    ended: Option<[f64; 2]>,
}

impl Value {
    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    fn name(&self) -> Option<&str> {
        match self {
            Self::Name(name) => Some(name),
            _ => None,
        }
    }

    fn map(&self) -> Option<&HashMap<String, Self>> {
        match self {
            Self::Map(map) => Some(map),
            _ => None,
        }
    }

    fn list(&self) -> Option<&[Self]> {
        match self {
            Self::List(list) => Some(list),
            _ => None,
        }
    }

    fn get(&self, key: &str) -> Option<&Self> {
        self.map()?.get(key)
    }

    fn code(&self) -> Option<u32> {
        match self {
            Self::Number(number) => Some(*number as u32),

            Self::Text(bytes) if bytes.len() <= 4 => Some(code_of(bytes)),
            _ => None,
        }
    }
}

impl<'a> Lexer<'a> {
    fn of(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn rest(&self) -> &'a [u8] {
        self.bytes.get(self.at..).unwrap_or_default()
    }

    fn skip_what_says_nothing(&mut self) {
        while let Some(byte) = self.bytes.get(self.at) {
            if *byte == b'%' {
                self.at += self
                    .rest()
                    .iter()
                    .position(|byte| matches!(byte, b'\r' | b'\n'))
                    .unwrap_or(self.rest().len());
            } else if is_blank(*byte) {
                self.at += 1;
            } else {
                return;
            }
        }
    }

    fn next(&mut self, depth: usize) -> Option<Value> {
        self.skip_what_says_nothing();

        let rest = self.rest();

        match rest {
            [b'<', b'<', ..] => {
                self.at += 2;
                Some(Value::Map(pairs_of(self.until(b">>", depth)?)))
            }

            [b'<', ..] => Some(self.hexed()),
            [b'(', ..] => Some(self.quoted()),

            [b'[', ..] => {
                self.at += 1;
                Some(Value::List(self.until(b"]", depth)?))
            }

            [b'/', ..] => {
                self.at += 1;
                Some(Value::Name(named(self.plain())))
            }

            [b'>', b'>', ..] => {
                self.at += 2;
                Some(Value::Word(b">>".to_vec()))
            }

            [byte, ..] if is_a_mark(*byte) => {
                self.at += 1;
                Some(Value::Word(vec![*byte]))
            }

            [_, ..] => {
                let word = self.plain();
                let number = std::str::from_utf8(word)
                    .ok()
                    .filter(|word| word.starts_with(|first: char| !first.is_ascii_alphabetic()))
                    .and_then(|word| word.parse::<f64>().ok())
                    .filter(|number| number.is_finite());

                Some(number.map_or_else(|| Value::Word(word.to_vec()), Value::Number))
            }

            [] => None,
        }
    }

    fn plain(&mut self) -> &'a [u8] {
        let rest = self.rest();
        let length = rest
            .iter()
            .position(|byte| is_blank(*byte) || is_a_mark(*byte))
            .unwrap_or(rest.len());

        self.at += length;
        &rest[..length]
    }

    fn until(&mut self, end: &[u8], depth: usize) -> Option<Vec<Value>> {
        let depth = depth.checked_sub(1)?;
        let mut held = Vec::new();

        while let Some(value) = self.next(depth) {
            match value {
                Value::Word(word) if word == end => break,

                Value::Word(word) if word == b"R" => {
                    let number = held
                        .len()
                        .checked_sub(2)
                        .and_then(|at| held.drain(at..).next())
                        .and_then(|number: Value| number.number());

                    held.extend(number.map(|number| Value::Of(number as u32)));
                }

                value => held.push(value),
            }
        }

        Some(held)
    }

    fn hexed(&mut self) -> Value {
        let rest = &self.rest()[1..];
        let length = rest
            .iter()
            .position(|byte| *byte == b'>')
            .unwrap_or(rest.len());

        self.at += length + 2;
        Value::Text(from_hex(&rest[..length]))
    }

    fn quoted(&mut self) -> Value {
        let mut said = Vec::new();
        let mut open = 1;

        self.at += 1;

        while let Some(byte) = self.bytes.get(self.at).copied() {
            self.at += 1;

            match byte {
                b'(' => open += 1,

                b')' => {
                    open -= 1;

                    if open == 0 {
                        break;
                    }
                }

                b'\\' => {
                    said.extend(self.escaped());
                    continue;
                }

                _ => {}
            }

            said.push(byte);
        }

        Value::Text(said)
    }

    fn escaped(&mut self) -> Option<u8> {
        const MOST_DIGITS: usize = 3;

        let byte = *self.bytes.get(self.at)?;

        self.at += 1;

        match byte {
            b'n' => Some(b'\n'),
            b'r' => Some(b'\r'),
            b't' => Some(b'\t'),
            b'b' | b'f' => Some(b' '),

            b'0'..=b'7' => {
                let more = self
                    .rest()
                    .iter()
                    .take(MOST_DIGITS - 1)
                    .take_while(|byte| matches!(byte, b'0'..=b'7'))
                    .count();
                let digits = &self.bytes[self.at - 1..self.at + more];

                self.at += more;
                Some(digits.iter().fold(0_u8, |number, digit| {
                    number.wrapping_mul(8).wrapping_add(digit - b'0')
                }))
            }

            b'\r' => {
                self.at += usize::from(self.bytes.get(self.at) == Some(&b'\n'));
                None
            }

            b'\n' => None,
            byte => Some(byte),
        }
    }
}

impl Object<'_> {
    fn is(&self, kind: &str) -> bool {
        self.value.get("Type").and_then(Value::name) == Some(kind)
    }
}

impl<'a> Pdf<'a> {
    fn read(bytes: &'a [u8], most: u64) -> Option<Self> {
        let mut pdf = Self {
            objects: BTreeMap::new(),
            left: most,
        };
        let mut at = 0;

        while let Some(found) = position_of(&bytes[at..], b"obj") {
            let begins = at + found + b"obj".len();

            let Some(number) = number_before(&bytes[..at + found]) else {
                at = begins;
                continue;
            };
            let mut lexer = Lexer { bytes, at: begins };

            let Some(value) = lexer.next(DEEPEST) else {
                at = begins;
                continue;
            };

            let stream = stream_at(&mut lexer, &value);

            at = lexer.at.clamp(begins, bytes.len());

            let object = Object { value, stream };

            if object.is("XRef") && object.value.get("Encrypt").is_some() {
                return None;
            }

            if object.is("ObjStm") {
                pdf.unpack(&object);
            }

            pdf.objects.insert(number, object);
        }

        let mut at = 0;

        while let Some(found) = position_of(&bytes[at..], b"trailer") {
            at += found + b"trailer".len();

            let trailer = Lexer { bytes, at }.next(DEEPEST);

            if trailer.is_some_and(|trailer| trailer.get("Encrypt").is_some()) {
                return None;
            }
        }

        Some(pdf)
    }

    fn unpack(&mut self, packed: &Object<'_>) {
        let bytes = self.unfiltered(packed);
        let first = packed.value.get("First").and_then(Value::number);
        let mut heads = Lexer::of(&bytes);

        let places: Vec<(u32, usize)> = std::iter::from_fn(|| {
            let number = heads.next(0)?.number()?;
            let at = heads.next(0)?.number()?;

            Some((number as u32, at as usize))
        })
        .collect();

        for (number, at) in places {
            let begins = at.saturating_add(first.unwrap_or_default() as usize);
            let value = Lexer {
                bytes: &bytes,
                at: begins,
            }
            .next(DEEPEST);

            if let Some(value) = value {
                self.objects.insert(number, Object { value, stream: &[] });
            }
        }
    }

    fn unfiltered(&mut self, object: &Object<'_>) -> Vec<u8> {
        let filters: Vec<String> = match object.value.get("Filter") {
            Some(Value::Name(name)) => vec![name.clone()],

            Some(Value::List(names)) => names
                .iter()
                .filter_map(|name| name.name().map(str::to_owned))
                .collect(),

            Some(_) => return Vec::new(),
            None => Vec::new(),
        };
        let mut bytes = object.stream.to_vec();

        for filter in filters {
            bytes = match filter.as_str() {
                "FlateDecode" | "Fl" => {
                    let mut plain = Vec::new();

                    let _ = ZlibDecoder::new(&*bytes)
                        .take(self.left)
                        .read_to_end(&mut plain);

                    self.left -= plain.len() as u64;
                    plain
                }

                "ASCIIHexDecode" | "AHx" => from_hex(&bytes),
                "ASCII85Decode" | "A85" => from_base_85(&bytes),
                _ => return Vec::new(),
            };
        }

        bytes
    }

    fn settled<'b>(&'b self, mut value: &'b Value) -> Option<&'b Value> {
        const MOST_STEPS: usize = 8;

        for _ in 0..MOST_STEPS {
            match value {
                Value::Of(number) => value = &self.objects.get(number)?.value,
                value => return Some(value),
            }
        }

        None
    }

    fn under<'b>(&'b self, value: &'b Value, key: &str) -> Option<&'b Value> {
        self.settled(self.settled(value)?.get(key)?)
    }

    fn inherited<'b>(&'b self, page: &'b Value, key: &str) -> Option<&'b Value> {
        const MOST_STEPS: usize = 32;

        let mut page = page;

        for _ in 0..MOST_STEPS {
            if let Some(found) = self.under(page, key) {
                return Some(found);
            }

            page = self.under(page, "Parent")?;
        }

        None
    }

    fn stream_of(&mut self, number: u32) -> Vec<u8> {
        let Some(object) = self.objects.get(&number) else {
            return Vec::new();
        };
        let object = Object {
            value: object.value.clone(),
            stream: object.stream,
        };

        self.unfiltered(&object)
    }

    fn drawn_on(&mut self, page: &Value) -> Vec<u8> {
        let parts: Vec<u32> = match page.get("Contents") {
            Some(Value::Of(number)) => match self.objects.get(number).map(|held| &held.value) {
                Some(Value::List(parts)) => numbers_in(parts),
                _ => vec![*number],
            },

            Some(Value::List(parts)) => numbers_in(parts),
            _ => Vec::new(),
        };
        let mut drawn = Vec::new();

        for part in parts {
            drawn.extend(self.stream_of(part));
            drawn.push(b'\n');
        }

        drawn
    }

    fn font_of(&mut self, value: &Value) -> Option<Font> {
        let value = self.settled(value)?.clone();
        let is_wide = value.get("Subtype").and_then(Value::name) == Some("Type0");

        let told = match value.get("ToUnicode") {
            Some(Value::Of(number)) => self.stream_of(*number),
            _ => Vec::new(),
        };
        let (mut letters, told_wide) = letters_told(&told);

        if !is_wide {
            for (code, letter) in self.letters_by_encoding(&value) {
                letters.entry(code).or_insert(letter);
            }
        }

        let (widths, usual_width) = self.widths_of(&value, is_wide);

        Some(Font {
            is_wide: is_wide && told_wide.unwrap_or(true),
            letters,
            widths,
            usual_width,
        })
    }

    fn letters_by_encoding(&self, font: &Value) -> HashMap<u32, String> {
        let encoding = self.under(font, "Encoding");
        let base = encoding
            .and_then(|encoding| {
                encoding
                    .name()
                    .or_else(|| encoding.get("BaseEncoding")?.name())
            })
            .filter(|name| *name == "MacRomanEncoding")
            .map_or(WINDOWS_1252, |_| MACINTOSH);
        let mut letters: HashMap<u32, String> = (b' '..=u8::MAX)
            .map(|byte| {
                let written = [byte];
                let (letter, _) = base.decode_without_bom_handling(&written);

                (u32::from(byte), letter.into_owned())
            })
            .collect();

        let differences = encoding
            .and_then(|encoding| self.under(encoding, "Differences"))
            .and_then(Value::list)
            .unwrap_or_default();
        let mut code = 0_u32;

        for difference in differences {
            match difference {
                Value::Number(number) => code = *number as u32,

                Value::Name(name) => {
                    if let Some(letter) = letter_called(name) {
                        letters.insert(code, letter);
                    }

                    code = code.saturating_add(1);
                }

                _ => {}
            }
        }

        letters
    }

    fn widths_of(&self, font: &Value, is_wide: bool) -> (HashMap<u32, f64>, f64) {
        const USUAL: f64 = 500.0;
        const USUAL_WIDE: f64 = 1000.0;
        const LAST_CODE: u32 = 0xffff;

        let number = |value: &Value| self.settled(value).and_then(Value::number);

        if !is_wide {
            let first = font.get("FirstChar").and_then(number).unwrap_or_default() as u32;
            let widths = self
                .under(font, "Widths")
                .and_then(Value::list)
                .unwrap_or_default();

            return (
                (first..).zip(widths.iter().filter_map(number)).collect(),
                USUAL,
            );
        }

        let below = self
            .under(font, "DescendantFonts")
            .and_then(Value::list)
            .and_then(|fonts| self.settled(fonts.first()?));
        let Some(below) = below else {
            return (HashMap::new(), USUAL_WIDE);
        };

        let told = self
            .under(below, "W")
            .and_then(Value::list)
            .unwrap_or_default();
        let mut widths = HashMap::new();
        let mut at = 0;

        while let Some(first) = told.get(at).and_then(number) {
            let first = first as u32;

            match told.get(at + 1).and_then(|value| self.settled(value)) {
                Some(Value::List(each)) => {
                    widths.extend((first..).zip(each.iter().filter_map(number)));
                    at += 2;
                }

                Some(Value::Number(last)) => {
                    let Some(width) = told.get(at + 2).and_then(number) else {
                        break;
                    };

                    widths
                        .extend((first..=(*last as u32).min(LAST_CODE)).map(|code| (code, width)));
                    at += 3;
                }

                _ => break,
            }
        }

        (
            widths,
            below.get("DW").and_then(number).unwrap_or(USUAL_WIDE),
        )
    }

    fn fonts_in(
        &mut self,
        resources: &Value,
        known: &mut HashMap<u32, Option<Font>>,
    ) -> HashMap<String, u32> {
        let named: Vec<(String, u32)> = self
            .under(resources, "Font")
            .and_then(Value::map)
            .into_iter()
            .flatten()
            .filter_map(|(name, font)| match font {
                Value::Of(number) => Some((name.clone(), *number)),
                _ => None,
            })
            .collect();

        for (_, number) in &named {
            if !known.contains_key(number) {
                let font = self.font_of(&Value::Of(*number));

                known.insert(*number, font);
            }
        }

        named.into_iter().collect()
    }
}

impl Font {
    fn says(&self, said: &[u8]) -> Vec<(u32, &str)> {
        said.chunks(if self.is_wide { 2 } else { 1 })
            .map(|code| {
                let code = code_of(code);

                (code, self.letters.get(&code).map_or("", String::as_str))
            })
            .collect()
    }

    fn width_of(&self, code: u32) -> f64 {
        const OF_A_LETTER: f64 = 1000.0;

        self.widths.get(&code).copied().unwrap_or(self.usual_width) / OF_A_LETTER
    }
}

impl Place {
    const START: Self = Self {
        across: [1.0, 0.0],
        down: [0.0, 1.0],
        at: [0.0, 0.0],
    };

    fn moved(self, across: f64, down: f64) -> Self {
        let along = |axis: usize| self.across[axis] * across + self.down[axis] * down;

        Self {
            at: [self.at[0] + along(0), self.at[1] + along(1)],
            ..self
        }
    }
}

impl Pen<'_> {
    fn begins_a_line(&mut self, across: f64, down: f64) {
        self.line = self.line.moved(across, down);
        self.now = self.line;
    }

    fn shows(&mut self, said: &[u8]) {
        let Some(font) = self.font else {
            return;
        };

        for (code, letters) in font.says(said) {
            if self.is_apart_from_what_it_said() {
                self.text.push(' ');
            }

            self.text.push_str(letters);

            let is_a_space = !font.is_wide && code == u32::from(b' ');
            let words = if is_a_space { self.between_words } else { 0.0 };
            let width = font.width_of(code) * self.size;

            self.now = self.now.moved(width, 0.0);
            self.ended = Some(self.now.at);
            self.now = self.now.moved(self.between_letters + words, 0.0);
        }
    }

    fn is_apart_from_what_it_said(&self) -> bool {
        const A_SPACE: f64 = 0.18;
        const A_LINE: f64 = 0.5;

        let Some(ended) = self.ended else {
            return false;
        };
        let gone = [self.now.at[0] - ended[0], self.now.at[1] - ended[1]];
        let along = |axis: [f64; 2]| {
            let length = axis[0].hypot(axis[1]) * self.size.abs();

            (gone[0] * axis[0] + gone[1] * axis[1]) / (axis[0].hypot(axis[1]) * length)
        };
        let (across, down) = (along(self.now.across), along(self.now.down));

        let is_near = (-A_LINE..A_SPACE).contains(&across) && down.abs() < A_LINE;

        !is_near && !self.text.ends_with(' ')
    }

    fn does(&mut self, word: &[u8], given: &[Value]) {
        let number = |at: usize| given.get(at).and_then(Value::number).unwrap_or_default();

        match word {
            b"BT" => {
                self.line = Place::START;
                self.now = Place::START;
            }

            b"Tc" => self.between_letters = number(0),
            b"Tw" => self.between_words = number(0),
            b"TL" => self.lead = number(0),
            b"Td" => self.begins_a_line(number(0), number(1)),

            b"TD" => {
                self.lead = -number(1);
                self.begins_a_line(number(0), number(1));
            }

            b"T*" => self.begins_a_line(0.0, -self.lead),

            b"Tm" => {
                self.line = Place {
                    across: [number(0), number(1)],
                    down: [number(2), number(3)],
                    at: [number(4), number(5)],
                };
                self.now = self.line;
            }

            b"Tj" => self.shows_all(given),

            b"'" => {
                self.begins_a_line(0.0, -self.lead);
                self.shows_all(given);
            }

            b"\"" => {
                self.between_words = number(0);
                self.between_letters = number(1);
                self.begins_a_line(0.0, -self.lead);
                self.shows_all(given.get(2..).unwrap_or_default());
            }

            b"TJ" => {
                if let Some(Value::List(given)) = given.first() {
                    self.shows_all(given);
                }
            }

            _ => {}
        }
    }

    fn shows_all(&mut self, given: &[Value]) {
        const OF_A_LETTER: f64 = 1000.0;

        for value in given {
            match value {
                Value::Text(said) => self.shows(said),

                Value::Number(back) => {
                    self.now = self.now.moved(-back / OF_A_LETTER * self.size, 0.0);
                }

                _ => {}
            }
        }
    }
}

pub fn text_of(bytes: &[u8], most: u64) -> Option<String> {
    const MOST_UNPACKED: u64 = 256 << 20;

    let mut pdf = Pdf::read(bytes, MOST_UNPACKED)?;
    let mut known = HashMap::new();
    let mut text = String::new();
    let mut drawn = HashSet::new();

    let pages: Vec<u32> = pdf
        .objects
        .iter()
        .filter(|(_, object)| object.is("Page"))
        .map(|(number, _)| *number)
        .collect();

    for number in pages {
        let page = pdf.objects.get(&number)?.value.clone();
        let resources = pdf.inherited(&page, "Resources").cloned();
        let content = pdf.drawn_on(&page);

        let mut waiting = vec![(content, resources.unwrap_or(Value::Map(HashMap::new())))];

        while let Some((content, resources)) = waiting.pop() {
            let fonts = pdf.fonts_in(&resources, &mut known);

            for name in reads_what_is_drawn(&content, &fonts, &known, &mut text) {
                let form = pdf
                    .under(&resources, "XObject")
                    .and_then(|forms| forms.get(&name));
                let Some(Value::Of(number)) = form.cloned() else {
                    continue;
                };
                let Some(form) = pdf.objects.get(&number) else {
                    continue;
                };

                if form.value.get("Subtype").and_then(Value::name) != Some("Form")
                    || !drawn.insert(number)
                {
                    continue;
                }

                let of_its_own = pdf.under(&form.value, "Resources").cloned();

                waiting.push((
                    pdf.stream_of(number),
                    of_its_own.unwrap_or_else(|| resources.clone()),
                ));
            }

            text.push('\n');

            if text.len() as u64 > most {
                return Some(text);
            }
        }
    }

    Some(text)
}

fn reads_what_is_drawn(
    content: &[u8],
    fonts: &HashMap<String, u32>,
    known: &HashMap<u32, Option<Font>>,
    text: &mut String,
) -> Vec<String> {
    const MOST_GIVEN: usize = 64;

    let mut lexer = Lexer::of(content);
    let mut given = Vec::new();
    let mut forms = Vec::new();
    let mut pen = Pen {
        text,
        font: None,
        size: 1.0,
        lead: 0.0,
        between_letters: 0.0,
        between_words: 0.0,
        line: Place::START,
        now: Place::START,
        ended: None,
    };

    while let Some(value) = lexer.next(DEEPEST) {
        let Value::Word(word) = value else {
            if given.len() < MOST_GIVEN {
                given.push(value);
            }

            continue;
        };

        match (&*word, &*given) {
            (b"Tf", [Value::Name(name), Value::Number(size)]) => {
                pen.font = fonts
                    .get(name)
                    .and_then(|number| known.get(number))
                    .and_then(Option::as_ref);
                pen.size = *size;
            }

            (b"Do", [Value::Name(name)]) => forms.push(name.clone()),

            (b"ID", _) => {
                lexer.at += position_of(lexer.rest(), b"EI").unwrap_or(lexer.rest().len());
            }

            (word, given) => pen.does(word, given),
        }

        given.clear();
    }

    forms
}

fn letters_told(told: &[u8]) -> (HashMap<u32, String>, Option<bool>) {
    const MOST_IN_A_ROW: u32 = 0xffff;

    let mut lexer = Lexer::of(told);
    let mut given: Vec<Value> = Vec::new();
    let mut letters = HashMap::new();
    let mut is_wide = None;

    while let Some(value) = lexer.next(DEEPEST) {
        let Value::Word(word) = value else {
            given.push(value);
            continue;
        };

        match &*word {
            b"endcodespacerange" => {
                if let Some(Value::Text(first)) = given.first() {
                    is_wide = Some(first.len() > 1);
                }
            }

            b"endbfchar" => {
                for [code, letter] in given.as_chunks::<2>().0 {
                    if let (Some(code), Value::Text(letter)) = (code.code(), letter) {
                        letters.insert(code, from_utf_16(letter));
                    }
                }
            }

            b"endbfrange" => {
                for [first, last, letter] in given.as_chunks::<3>().0 {
                    let (Some(first), Some(last)) = (first.code(), last.code()) else {
                        continue;
                    };

                    let codes = first..=last.min(first.saturating_add(MOST_IN_A_ROW));

                    match letter {
                        Value::List(each) => {
                            letters.extend(codes.zip(each).filter_map(
                                |(code, letter)| match letter {
                                    Value::Text(letter) => Some((code, from_utf_16(letter))),
                                    _ => None,
                                },
                            ));
                        }

                        Value::Text(from) => {
                            letters.extend(
                                codes.map(|code| (code, from_utf_16(&further(from, code - first)))),
                            );
                        }

                        _ => {}
                    }
                }
            }

            _ => {}
        }

        given.clear();
    }

    (letters, is_wide)
}

fn further(from: &[u8], by: u32) -> Vec<u8> {
    let mut letter = from.to_vec();

    if let [.., high, low] = &mut *letter {
        let last = u16::from_be_bytes([*high, *low]).wrapping_add(by as u16);

        [*high, *low] = last.to_be_bytes();
    }

    letter
}

fn from_utf_16(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair)),
    )
    .filter_map(Result::ok)
    .filter(|letter| *letter != '\0')
    .collect()
}

fn letter_called(name: &str) -> Option<String> {
    const MARKS: [(&str, char); 14] = [
        ("acute", '\u{301}'),
        ("breve", '\u{306}'),
        ("caron", '\u{30c}'),
        ("cedilla", '\u{327}'),
        ("circumflex", '\u{302}'),
        ("commaaccent", '\u{326}'),
        ("dieresis", '\u{308}'),
        ("dotaccent", '\u{307}'),
        ("grave", '\u{300}'),
        ("hungarumlaut", '\u{30b}'),
        ("macron", '\u{304}'),
        ("ogonek", '\u{328}'),
        ("ring", '\u{30a}'),
        ("tilde", '\u{303}'),
    ];
    const NAMED: [(&str, &str); 62] = [
        ("AE", "Æ"),
        ("Eth", "Ð"),
        ("Euro", "€"),
        ("Lslash", "Ł"),
        ("OE", "Œ"),
        ("Oslash", "Ø"),
        ("Thorn", "Þ"),
        ("ae", "æ"),
        ("ampersand", "&"),
        ("asterisk", "*"),
        ("at", "@"),
        ("bullet", "•"),
        ("colon", ":"),
        ("comma", ","),
        ("degree", "°"),
        ("dollar", "$"),
        ("dotlessi", "ı"),
        ("eight", "8"),
        ("emdash", "—"),
        ("endash", "–"),
        ("equal", "="),
        ("eth", "ð"),
        ("exclam", "!"),
        ("ff", "ff"),
        ("ffi", "ffi"),
        ("ffl", "ffl"),
        ("fi", "fi"),
        ("five", "5"),
        ("fl", "fl"),
        ("four", "4"),
        ("germandbls", "ß"),
        ("greater", ">"),
        ("guillemotleft", "«"),
        ("guillemotright", "»"),
        ("hyphen", "-"),
        ("less", "<"),
        ("lslash", "ł"),
        ("mu", "µ"),
        ("nine", "9"),
        ("numbersign", "#"),
        ("oe", "œ"),
        ("one", "1"),
        ("oslash", "ø"),
        ("parenleft", "("),
        ("parenright", ")"),
        ("percent", "%"),
        ("period", "."),
        ("plus", "+"),
        ("question", "?"),
        ("quotedbl", "\""),
        ("quotedblleft", "“"),
        ("quotedblright", "”"),
        ("quoteleft", "‘"),
        ("quoteright", "’"),
        ("semicolon", ";"),
        ("seven", "7"),
        ("six", "6"),
        ("slash", "/"),
        ("space", " "),
        ("three", "3"),
        ("two", "2"),
        ("zero", "0"),
    ];

    let name = name.split('.').next()?;
    let only_letter = |name: &str| {
        let mut letters = name.chars();

        letters
            .next()
            .filter(|letter| letter.is_ascii_alphabetic() && letters.next().is_none())
    };

    if let Some(letter) = only_letter(name) {
        return Some(letter.to_string());
    }

    if let Ok(at) = NAMED.binary_search_by_key(&name, |(named, _)| named) {
        return Some(NAMED[at].1.to_owned());
    }

    let marked = MARKS.iter().find_map(|(ending, mark)| {
        let letter = only_letter(name.strip_suffix(ending)?)?;

        Some([letter, *mark].into_iter().nfc().collect())
    });

    marked.or_else(|| {
        let code = name
            .strip_prefix("uni")
            .and_then(|code| code.get(..4))
            .or_else(|| name.strip_prefix('u'))?;

        char::from_u32(u32::from_str_radix(code, 16).ok()?).map(String::from)
    })
}

fn stream_at<'a>(lexer: &mut Lexer<'a>, value: &Value) -> &'a [u8] {
    const BEGINS: &[u8] = b"stream";
    const ENDS: &[u8] = b"endstream";

    lexer.skip_what_says_nothing();

    let Some(rest) = lexer.rest().strip_prefix(BEGINS) else {
        return &[];
    };
    let rest = rest.strip_prefix(b"\r").unwrap_or(rest);
    let rest = rest.strip_prefix(b"\n").unwrap_or(rest);

    let told = value
        .get("Length")
        .and_then(Value::number)
        .map(|length| length as usize)
        .filter(|length| {
            rest.get(*length..)
                .is_some_and(|after| after.trim_ascii_start().starts_with(ENDS))
        });
    let length = told
        .or_else(|| position_of(rest, ENDS))
        .unwrap_or(rest.len());

    lexer.at = lexer.bytes.len() - rest.len() + length;
    &rest[..length]
}

fn number_before(bytes: &[u8]) -> Option<u32> {
    const LONGEST: usize = 32;

    let near = &bytes[bytes.len().saturating_sub(LONGEST)..];
    let mut words = near.trim_ascii_end().rsplit(|byte| is_blank(*byte));

    let generation = words.next()?;
    let number = words.find(|word| !word.is_empty())?;
    let is_a_number = |word: &[u8]| !word.is_empty() && word.iter().all(u8::is_ascii_digit);

    if !is_a_number(generation) {
        return None;
    }

    let begins = number
        .iter()
        .rposition(|byte| !byte.is_ascii_digit())
        .map_or(0, |at| at + 1);

    std::str::from_utf8(&number[begins..]).ok()?.parse().ok()
}

fn numbers_in(values: &[Value]) -> Vec<u32> {
    values
        .iter()
        .filter_map(|value| match value {
            Value::Of(number) => Some(*number),
            _ => None,
        })
        .collect()
}

fn pairs_of(values: Vec<Value>) -> HashMap<String, Value> {
    let mut pairs = HashMap::new();
    let mut values = values.into_iter();

    while let Some(key) = values.next() {
        if let Value::Name(key) = key
            && let Some(value) = values.next()
        {
            pairs.insert(key, value);
        }
    }

    pairs
}

fn named(written: &[u8]) -> String {
    let mut name = Vec::with_capacity(written.len());
    let mut at = 0;

    while at < written.len() {
        let code = written
            .get(at + 1..at + 3)
            .filter(|digits| written[at] == b'#' && digits.iter().all(u8::is_ascii_hexdigit))
            .map(from_hex);

        at += if code.is_some() { 3 } else { 1 };
        name.extend(code.unwrap_or_else(|| vec![written[at - 1]]));
    }

    String::from_utf8_lossy(&name).into_owned()
}

fn code_of(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(0, |code, byte| code << 8 | u32::from(*byte))
}

fn from_hex(written: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = written
        .iter()
        .take_while(|byte| **byte != b'>')
        .filter_map(|byte| char::from(*byte).to_digit(16))
        .map(|digit| digit as u8)
        .collect();

    digits
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or_default())
        .collect()
}

fn from_base_85(written: &[u8]) -> Vec<u8> {
    const FIRST: u8 = b'!';
    const LAST: u8 = b'u';
    const IN_A_GROUP: usize = 5;

    let mut plain = Vec::new();
    let mut group = Vec::new();

    let mut spells = |group: &mut Vec<u8>| {
        let missing = IN_A_GROUP - group.len();

        group.resize(IN_A_GROUP, LAST - FIRST);

        let number = group.iter().fold(0_u32, |number, digit| {
            number.wrapping_mul(85).wrapping_add(u32::from(*digit))
        });

        plain.extend(&number.to_be_bytes()[..4 - missing.min(4)]);
        group.clear();
    };

    for byte in written.iter().take_while(|byte| **byte != b'~') {
        match byte {
            b'z' if group.is_empty() => {
                group.resize(IN_A_GROUP, 0);
                spells(&mut group);
            }

            FIRST..=LAST => {
                group.push(byte - FIRST);

                if group.len() == IN_A_GROUP {
                    spells(&mut group);
                }
            }

            _ => {}
        }
    }

    if group.len() > 1 {
        spells(&mut group);
    }

    plain
}

fn position_of(bytes: &[u8], sought: &[u8]) -> Option<usize> {
    let first = *sought.first()?;
    let mut at = 0;

    loop {
        at += bytes[at..].iter().position(|byte| *byte == first)?;

        if bytes[at..].starts_with(sought) {
            return Some(at);
        }

        at += 1;
    }
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn is_a_mark(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::text_of;

    fn squeezed(plain: &str) -> Vec<u8> {
        let mut squeezes = ZlibEncoder::new(Vec::new(), Compression::default());

        squeezes.write_all(plain.as_bytes()).unwrap();
        squeezes.finish().unwrap()
    }

    fn stream(number: u32, more: &str, plain: &str) -> Vec<u8> {
        let squeezed = squeezed(plain);
        let mut object = format!(
            "{number} 0 obj\n<< /Length {} /Filter /FlateDecode {more} >>\nstream\n",
            squeezed.len()
        )
        .into_bytes();

        object.extend(squeezed);
        object.extend(b"\nendstream\nendobj\n");
        object
    }

    fn a_page(drawn: &str, fonts: &str, more: &[Vec<u8>]) -> Vec<u8> {
        let mut pdf = format!(
            "%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
             2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1\n\
             /Resources << /Font << {fonts} >> /XObject << /Fm0 9 0 R >> >> >> endobj\n\
             3 0 obj << /Type /Page /Parent 2 0 R /Contents [4 0 R] >> endobj\n"
        )
        .into_bytes();

        pdf.extend(stream(4, "", drawn));
        pdf.extend(more.concat());
        pdf.extend(b"trailer << /Root 1 0 R >>\n%%EOF");
        pdf
    }

    fn words(pdf: &[u8]) -> Vec<String> {
        text_of(pdf, 1 << 20)
            .unwrap()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn letters_are_words_where_they_stand_together_and_apart_where_they_do_not() {
        let font = b"5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /A /FirstChar 32 \
                     /Widths [250 500 500] /Encoding /WinAnsiEncoding >> endobj\n";
        let drawn = "BT /F1 10 Tf 1 0 0 1 50 700 Tm [(Dea) 20 (r) -300 (Mi)] TJ 32 0 Td (ra) Tj \
                     0 -12 Td (caf\\351 \\(new\\)) Tj T* ET \
                     BT /F1 10 Tf 1 0 0 1 50 600 Tm (Hel) Tj 1 0 0 1 65 600 Tm <6c6f> Tj ET";

        assert_eq!(
            words(&a_page(drawn, "/F1 5 0 R", &[font.to_vec()])),
            ["Dear", "Mira", "café", "(new)", "Hello"]
        );
    }

    #[test]
    fn a_font_that_numbers_its_letters_tells_which_they_are() {
        let font =
            b"5 0 obj << /Type /Font /Subtype /Type0 /Encoding /Identity-H /ToUnicode 6 0 R \
                     /DescendantFonts [7 0 R] >> endobj\n\
                     7 0 obj << /Type /Font /DW 500 /W [1 [400 600] 3 9 500] >> endobj\n";
        let letters = stream(
            6,
            "",
            "1 begincodespacerange <0000> <ffff> endcodespacerange \
             2 beginbfchar <0001> <0053> <0002> <00660069> endbfchar \
             2 beginbfrange <0003> <0005> <0061> <0006> <0007> [<00e9> <d83d de00>] endbfrange",
        );
        let drawn = "BT /F1 1 Tf <0001000300040005> Tj 5 0 Td <00020006 0007> Tj ET";

        assert_eq!(
            words(&a_page(drawn, "/F1 5 0 R", &[font.to_vec(), letters])),
            ["Sabc", "fié😀"]
        );
    }

    #[test]
    fn letters_that_are_named_and_forms_that_are_drawn_are_read_and_packed_objects_too() {
        let font = "<< /Type /Font /Subtype /Type1 /Encoding 8 0 R >>";
        let named = "<< /Differences [1 /S /udieresis /germandbls /fi /uni0416 /a.alt] >>";
        let heads = format!("5 0 8 {} ", font.len() + 1);
        let packed = stream(
            10,
            &format!("/Type /ObjStm /N 2 /First {}", heads.len()),
            &format!("{heads}{font} {named}"),
        );
        let form = stream(
            9,
            "/Type /XObject /Subtype /Form",
            "BT /F1 9 Tf (\\001\\002\\003\\004\\005\\006) Tj ET /Fm0 Do",
        );

        assert_eq!(
            words(&a_page("q /Fm0 Do Q", "/F1 5 0 R", &[packed, form])),
            ["SüßfiЖa"]
        );
    }

    #[test]
    fn what_is_locked_broken_or_no_pdf_says_nothing_and_hurts_nothing() {
        let font = b"5 0 obj << /Type /Font /Subtype /Type1 >> endobj\n".to_vec();
        let whole = a_page("BT /F1 10 Tf (Hello) Tj ET", "/F1 5 0 R", &[font]);
        let locked = [&*whole, b"trailer << /Encrypt 9 0 R >>"].concat();

        assert_eq!(words(&whole), ["Hello"]);
        assert_eq!(text_of(&locked, 1000), None);
        assert_eq!(text_of(b"no pdf", 1000).unwrap(), "");
        assert_eq!(
            text_of(&[b"1 0 obj ".as_slice(), &[b'['; 9999]].concat(), 9).unwrap(),
            ""
        );

        for end in 0..whole.len() {
            let _ = text_of(&whole[..end], 1000);
        }

        for at in 0..whole.len() {
            for byte in [0, b'<', b'>', b'9', b'-', 0xff] {
                let mut broken = whole.clone();

                broken[at] = byte;

                let _ = text_of(&broken, 1000);
            }
        }
    }

    #[test]
    fn bytes_written_in_letters_are_read() {
        assert_eq!(super::from_base_85(b"87cURD]i,\"Ebo7~>"), b"Hello World");
        assert_eq!(super::from_hex(b"48 65 6C6c6F7>"), b"Hellop");
    }
}
