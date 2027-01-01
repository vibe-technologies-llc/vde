const ARMS: &[u8; 4 * 0x80] = b"\
0101020210102020010102021010202001010202101020200110021001200220\
0011001200210022110012002100220010011002200120021110121021101120\
2120221012202220101110122011102120212012102220220111011202110212\
0121012202210222110111021201120221012102220122021111111212111212\
2111112121212112221111221221221212222122222122220101020210102020\
0303303003100130033000130031003313003100330010033001300313103130\
3330101330313033031301310333130331013303131331313333000000000000\
0000000000000000000110000100001000022000020000200201102001022010";
const LIGHT: u8 = b'1';
const HEAVY: u8 = b'2';
const DOUBLE: u8 = b'3';
const FULL: u8 = u8::MAX;
const HALF_SHADE: u8 = 127;
const SAMPLES: u32 = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct SignRoom {
    pub width: u32,
    pub height: u32,
    pub baseline: u32,
    pub capital: u32,
    pub thin: u32,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Drawn {
    Sign(char),
    Wavy,
    Dotted,
    Dashed,
}

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

pub(crate) fn is_drawn(letter: char) -> bool {
    matches!(
        letter,
        '\u{2500}'..='\u{259f}'
            | '\u{2800}'..='\u{28ff}'
            | '\u{e0b0}'..='\u{e0bf}'
            | '\u{ee00}'..='\u{ee05}'
            | '\u{1fb00}'..='\u{1fb92}'
            | '\u{1fb94}'
            | '\u{1fb9a}'..='\u{1fb9b}'
            | '\u{1fbe6}'..='\u{1fbe7}'
            | '\u{1cd00}'..='\u{1cde5}'
            | '\u{1cea0}'
            | '\u{1cea3}'
            | '\u{1cea8}'
            | '\u{1ceab}'
    )
}

pub(crate) fn drawn(letter: char, room: SignRoom) -> Option<Vec<u8>> {
    let mut canvas = Canvas::blank(room);
    let code = u32::from(letter);
    let line = room.thin.max(room.width / 8).max(1);

    match letter {
        '\u{2504}'..='\u{250b}' | '\u{254c}'..='\u{254f}' => dashes(&mut canvas, code, line),
        '\u{256d}'..='\u{2570}' => arc(&mut canvas, code, line),
        '\u{2571}'..='\u{2573}' => diagonals(&mut canvas, code, line),
        '\u{2500}'..='\u{257f}' => arms(&mut canvas, code, line),
        '\u{2580}'..='\u{259f}' => blocks(&mut canvas, code),
        '\u{2800}'..='\u{28ff}' => braille(&mut canvas, code),
        '\u{e0b0}'..='\u{e0bf}' => separators(&mut canvas, code, line),
        '\u{ee00}'..='\u{ee05}' => progress(&mut canvas, code, room, line),
        '\u{1fb00}'..='\u{1fb3b}' => sextants(&mut canvas, code),
        '\u{1fb3c}'..='\u{1fb67}' => wedges(&mut canvas, code),
        '\u{1fb68}'..='\u{1fb6f}' | '\u{1fb9a}' | '\u{1fb9b}' => triangles(&mut canvas, code),
        '\u{1fb70}'..='\u{1fb94}' => eighths_and_shades(&mut canvas, code),
        '\u{1fbe6}'..='\u{1fbe7}' | '\u{1cd00}'..='\u{1ceab}' => octants(&mut canvas, code),
        _ => return None,
    }

    canvas
        .pixels
        .iter()
        .any(|covered| *covered > 0)
        .then_some(canvas.pixels)
}

pub(crate) const fn height_of_a_line(thin: u32) -> u32 {
    4 * thin
}

pub(crate) fn line_below(drawn: Drawn, room: SignRoom) -> Vec<u8> {
    let mut canvas = Canvas::blank(SignRoom {
        height: height_of_a_line(room.thin),
        ..room
    });

    let (width, thin) = (canvas.width as i32, room.thin as i32);

    match drawn {
        Drawn::Sign(_) => {}
        Drawn::Wavy => wave(&mut canvas, room.thin as f32),

        Drawn::Dotted => {
            let count = ((width + thin) / (2 * thin).max(2))
                .min(width / (thin + 1))
                .max(1);

            for dot in 0..count {
                let left = (2 * dot * width + count) / (2 * count);

                canvas.fill(left, 0, left + thin, thin, FULL);
            }
        }

        Drawn::Dashed => {
            let gap = (width / 4).max(1);

            canvas.fill(0, 0, width - gap, thin, FULL);
        }
    }

    canvas.pixels
}

impl Canvas {
    fn blank(SignRoom { width, height, .. }: SignRoom) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height) as usize],
        }
    }

    fn fill(&mut self, left: i32, top: i32, right: i32, bottom: i32, with: u8) {
        let across =
            left.clamp(0, self.width as i32) as usize..right.clamp(0, self.width as i32) as usize;
        let down =
            top.clamp(0, self.height as i32) as usize..bottom.clamp(0, self.height as i32) as usize;

        if across.is_empty() {
            return;
        }

        for row in down {
            let start = row * self.width as usize;

            self.pixels[start + across.start..start + across.end].fill(with);
        }
    }

    fn fill_parts(&mut self, across: (u32, u32, u32), down: (u32, u32, u32)) {
        self.fill_parts_with(across, down, FULL);
    }

    fn fill_parts_with(&mut self, across: (u32, u32, u32), down: (u32, u32, u32), with: u8) {
        let place =
            |part: u32, of: u32, length: u32| ((part * length) as f32 / of as f32).round() as i32;

        self.fill(
            place(across.0, across.2, self.width),
            place(down.0, down.2, self.height),
            place(across.1, across.2, self.width),
            place(down.1, down.2, self.height),
            with,
        );
    }

    fn fill_an_eighth(&mut self, place: u32, is_upright: bool) {
        let length = if is_upright { self.width } else { self.height } as i32;
        let thick = an_eighth_of(length);

        let from = (place as i32 * (length - thick) + 3) / 7;
        let (width, height) = (self.width as i32, self.height as i32);

        if is_upright {
            self.fill(from, 0, from + thick, height, FULL);
        } else {
            self.fill(0, from, width, from + thick, FULL);
        }
    }

    fn shade_parts(&mut self, across: (u32, u32, u32), down: (u32, u32, u32)) {
        self.fill_parts_with(across, down, HALF_SHADE);
    }

    fn fill_where(&mut self, is_within: impl Fn(f32, f32) -> bool) {
        for row in 0..self.height {
            for column in 0..self.width {
                let mut hits = 0;

                for sample in 0..SAMPLES * SAMPLES {
                    let across = (sample % SAMPLES) as f32 + 0.5;
                    let down = (sample / SAMPLES) as f32 + 0.5;
                    let x = column as f32 + across / SAMPLES as f32;
                    let y = row as f32 + down / SAMPLES as f32;

                    hits += u32::from(is_within(x, y));
                }

                let place = (row * self.width + column) as usize;
                let covered = (hits * u32::from(FULL) / (SAMPLES * SAMPLES)) as u8;

                self.pixels[place] = self.pixels[place].max(covered);
            }
        }
    }
}

fn an_eighth_of(length: i32) -> i32 {
    ((length + 3) / 8).max(1)
}

fn wave(canvas: &mut Canvas, thin: f32) {
    let width = canvas.width as f32;
    let (middle, swing) = (canvas.height as f32 / 2.0, thin * 1.2);

    canvas.fill_where(|x, y| {
        let along = x / width * std::f32::consts::TAU;
        let slope = along.cos() * swing * std::f32::consts::TAU / width;
        let away = y - middle - along.sin() * swing;

        away.abs() / 1.0_f32.hypot(slope) <= thin / 2.0
    });
}

fn arms(canvas: &mut Canvas, code: u32, line: u32) {
    let start = 4 * (code - 0x2500) as usize;
    let [up, right, down, left] = [0, 1, 2, 3].map(|arm| ARMS[start + arm]);

    let line = line as i32;
    let width = canvas.width as i32;
    let height = canvas.height as i32;

    let x = (width - line) / 2;
    let y = (height - line) / 2;

    let outer = |arm: u8| match arm {
        HEAVY => (beside_a_heavy_line(line), beside_a_heavy_line(line)),
        DOUBLE => (line, line),
        _ => (0, 0),
    };
    let widest = |one: u8, other: u8| outer(one).0.max(outer(other).0);
    let over_y = widest(left, right);
    let over_x = widest(up, down);

    if up >= LIGHT {
        let (before, after) = outer(up);

        canvas.fill(x - before, 0, x + line + after, y + line + over_y, FULL);
    }

    if down >= LIGHT {
        let (before, after) = outer(down);

        canvas.fill(x - before, y - over_y, x + line + after, height, FULL);
    }

    if left >= LIGHT {
        let (before, after) = outer(left);

        canvas.fill(0, y - before, x + line + over_x, y + line + after, FULL);
    }

    if right >= LIGHT {
        let (before, after) = outer(right);

        canvas.fill(x - over_x, y - before, width, y + line + after, FULL);
    }

    let is_crossed_across = up == LIGHT && down == LIGHT;
    let is_crossed_down = left == LIGHT && right == LIGHT;
    let has_single_across = up == LIGHT || down == LIGHT;
    let has_single_down = left == LIGHT || right == LIGHT;
    let ends_early = |has_single: bool, is_crossed: bool, goes_on: bool| {
        if is_crossed || has_single && !goes_on {
            line
        } else {
            0
        }
    };

    if right == DOUBLE {
        let from = x + ends_early(has_single_across, is_crossed_across, left == DOUBLE);

        canvas.fill(from, y, width, y + line, 0);
    }

    if left == DOUBLE {
        let to = x + line - ends_early(has_single_across, is_crossed_across, right == DOUBLE);

        canvas.fill(0, y, to, y + line, 0);
    }

    if down == DOUBLE {
        let from = y + ends_early(has_single_down, is_crossed_down, up == DOUBLE);

        canvas.fill(x, from, x + line, height, 0);
    }

    if up == DOUBLE {
        let to = y + line - ends_early(has_single_down, is_crossed_down, down == DOUBLE);

        canvas.fill(x, 0, x + line, to, 0);
    }
}

const fn beside_a_heavy_line(line: i32) -> i32 {
    line / 2 + line % 2
}

fn dashes(canvas: &mut Canvas, code: u32, line: u32) {
    let (count, place) = match code {
        0x2504..=0x2507 => (3, code - 0x2504),
        0x2508..=0x250b => (4, code - 0x2508),
        _ => (2, code - 0x254c),
    };
    let is_heavy = place % 2 == 1;
    let is_upright = place >= 2;
    let line = line as i32;

    let beside = if is_heavy {
        beside_a_heavy_line(line)
    } else {
        0
    };
    let thick = line + 2 * beside;
    let length = if is_upright {
        canvas.height
    } else {
        canvas.width
    } as i32;
    let across = if is_upright {
        canvas.width
    } else {
        canvas.height
    } as i32;

    let start = (across - line) / 2 - beside;
    let gap = (length / (count * 4)).max(1);

    for dash in 0..count {
        let from = dash * length / count + gap / 2;
        let to = (dash + 1) * length / count - (gap - gap / 2);

        if is_upright {
            canvas.fill(start, from, start + thick, to, FULL);
        } else {
            canvas.fill(from, start, to, start + thick, FULL);
        }
    }
}

fn arc(canvas: &mut Canvas, code: u32, line: u32) {
    let line = line as i32;
    let width = canvas.width as f32;
    let height = canvas.height as f32;
    let half = line as f32 / 2.0;

    let x = ((canvas.width as i32 - line) / 2) as f32 + half;
    let y = ((canvas.height as i32 - line) / 2) as f32 + half;

    let radius = x.min(y).min(width - x).min(height - y);

    let (goes_right, goes_down) = match code {
        0x256d => (true, true),
        0x256e => (false, true),
        0x256f => (false, false),
        _ => (true, false),
    };

    canvas.fill_where(|at_x, at_y| {
        let across = if goes_right { at_x - x } else { x - at_x };
        let down = if goes_down { at_y - y } else { y - at_y };

        if across >= radius {
            down.abs() <= half
        } else if down >= radius {
            across.abs() <= half
        } else {
            ((across - radius).hypot(down - radius) - radius).abs() <= half
        }
    });
}

fn diagonals(canvas: &mut Canvas, code: u32, line: u32) {
    if code != 0x2572 {
        slash(canvas, true, line);
    }

    if code != 0x2571 {
        slash(canvas, false, line);
    }
}

fn slash(canvas: &mut Canvas, rises: bool, line: u32) {
    let width = canvas.width as f32;
    let height = canvas.height as f32;
    let half = line as f32 / 2.0;

    let length = width.hypot(height);

    canvas.fill_where(|x, y| {
        let y = if rises { height - y } else { y };

        (height * x - width * y).abs() / length <= half
    });
}

fn blocks(canvas: &mut Canvas, code: u32) {
    const UPPER_LEFT: u32 = 1;
    const UPPER_RIGHT: u32 = 1 << 1;
    const LOWER_LEFT: u32 = 1 << 2;
    const LOWER_RIGHT: u32 = 1 << 3;

    let whole = (0, 1, 1);

    match code {
        0x2580 => canvas.fill_parts(whole, (0, 1, 2)),
        0x2581 => canvas.fill_an_eighth(7, false),
        0x2582..=0x2588 => canvas.fill_parts(whole, (0x2588 - code, 8, 8)),
        0x258f => canvas.fill_an_eighth(0, true),
        0x2589..=0x258e => canvas.fill_parts((0, 0x2590 - code, 8), whole),
        0x2590 => canvas.fill_parts((1, 2, 2), whole),

        0x2591..=0x2593 => {
            let shade = (code - 0x2590) * u32::from(FULL) / 4;

            canvas.pixels.fill(shade as u8);
        }

        0x2594 => canvas.fill_an_eighth(0, false),
        0x2595 => canvas.fill_an_eighth(7, true),

        _ => {
            let quarters = [
                LOWER_LEFT,
                LOWER_RIGHT,
                UPPER_LEFT,
                UPPER_LEFT | LOWER_LEFT | LOWER_RIGHT,
                UPPER_LEFT | LOWER_RIGHT,
                UPPER_LEFT | UPPER_RIGHT | LOWER_LEFT,
                UPPER_LEFT | UPPER_RIGHT | LOWER_RIGHT,
                UPPER_RIGHT,
                UPPER_RIGHT | LOWER_LEFT,
                UPPER_RIGHT | LOWER_LEFT | LOWER_RIGHT,
            ][(code - 0x2596) as usize];

            for quarter in 0..4 {
                if quarters & 1 << quarter != 0 {
                    let (across, down) = (quarter % 2, quarter / 2);

                    canvas.fill_parts((across, across + 1, 2), (down, down + 1, 2));
                }
            }
        }
    }
}

fn sextants(canvas: &mut Canvas, code: u32) {
    const LEFT_HALF: u32 = 0b1_0101;
    const RIGHT_HALF: u32 = 0b10_1010;

    let mut parts = code - 0x1fb00 + 1;

    if parts >= LEFT_HALF {
        parts += 1;
    }

    if parts >= RIGHT_HALF {
        parts += 1;
    }

    for part in 0..6 {
        if parts & 1 << part != 0 {
            let (across, down) = (part % 2, part / 2);

            canvas.fill_parts((across, across + 1, 2), (down, down + 1, 3));
        }
    }
}

fn octants(canvas: &mut Canvas, code: u32) {
    const ELSEWHERE: [(u32, u8); 6] = [
        (0x1cea0, 0b1000_0000),
        (0x1cea3, 0b0100_0000),
        (0x1cea8, 0b0000_0001),
        (0x1ceab, 0b0000_0010),
        (0x1fbe6, 0b0001_0100),
        (0x1fbe7, 0b0010_1000),
    ];
    const IN_QUARTERS_OF_THE_HEIGHT: [u8; 4] = [0b0000_0011, 0b0011_1111, 0b1100_0000, 0b1111_1100];
    const UPPER_OF_A_PAIR: u8 = 0b0011_0011;

    let is_in_the_row = |parts: &u8| {
        let has_quadrants_alone = parts & UPPER_OF_A_PAIR == parts >> 2 & UPPER_OF_A_PAIR;

        !has_quadrants_alone
            && !IN_QUARTERS_OF_THE_HEIGHT.contains(parts)
            && ELSEWHERE.iter().all(|(_, other)| other != parts)
    };
    let found = ELSEWHERE
        .into_iter()
        .find(|(other, _)| *other == code)
        .map(|(_, parts)| parts)
        .or_else(|| {
            (0..=u8::MAX)
                .filter(is_in_the_row)
                .nth(code.checked_sub(0x1cd00)? as usize)
        });

    for part in 0..8 {
        if found.is_some_and(|parts| parts & 1 << part != 0) {
            let (across, down) = (part % 2, part / 2);

            canvas.fill_parts((across, across + 1, 2), (down, down + 1, 4));
        }
    }
}

fn wedges(canvas: &mut Canvas, code: u32) {
    const KINDS: u32 = 22;
    const ENDS: [[(f32, f32); 2]; KINDS as usize] = {
        const UPPER: f32 = 1.0 / 3.0;
        const LOWER: f32 = 2.0 / 3.0;

        [
            [(0.0, LOWER), (0.5, 1.0)],
            [(0.0, LOWER), (1.0, 1.0)],
            [(0.0, UPPER), (0.5, 1.0)],
            [(0.0, UPPER), (1.0, 1.0)],
            [(0.0, 0.0), (0.5, 1.0)],
            [(0.0, UPPER), (0.5, 0.0)],
            [(0.0, UPPER), (1.0, 0.0)],
            [(0.0, LOWER), (0.5, 0.0)],
            [(0.0, LOWER), (1.0, 0.0)],
            [(0.0, 1.0), (0.5, 0.0)],
            [(0.0, LOWER), (1.0, UPPER)],
            [(0.5, 1.0), (1.0, LOWER)],
            [(0.0, 1.0), (1.0, LOWER)],
            [(0.5, 1.0), (1.0, UPPER)],
            [(0.0, 1.0), (1.0, UPPER)],
            [(0.5, 1.0), (1.0, 0.0)],
            [(0.5, 0.0), (1.0, UPPER)],
            [(0.0, 0.0), (1.0, UPPER)],
            [(0.5, 0.0), (1.0, LOWER)],
            [(0.0, 0.0), (1.0, LOWER)],
            [(0.5, 0.0), (1.0, 1.0)],
            [(0.0, UPPER), (1.0, LOWER)],
        ]
    };

    let place = code - 0x1fb3c;
    let is_lower = place < KINDS;
    let [from, to] = ENDS[(place % KINDS) as usize];
    let (width, height) = (canvas.width as f32, canvas.height as f32);

    canvas.fill_where(|x, y| {
        let along = (x / width - from.0) / (to.0 - from.0);
        let edge = from.1 + along * (to.1 - from.1);

        (y / height >= edge) == is_lower
    });
}

fn triangles(canvas: &mut Canvas, code: u32) {
    const LEFT: u8 = 1;
    const UPPER: u8 = 1 << 1;
    const RIGHT: u8 = 1 << 2;
    const LOWER: u8 = 1 << 3;

    let shown = match code {
        0x1fb68 => UPPER | RIGHT | LOWER,
        0x1fb69 => LEFT | LOWER | RIGHT,
        0x1fb6a => UPPER | LEFT | LOWER,
        0x1fb6b => LEFT | UPPER | RIGHT,
        0x1fb6c => LEFT,
        0x1fb6d => UPPER,
        0x1fb6e => RIGHT,
        0x1fb6f => LOWER,
        0x1fb9a => UPPER | LOWER,
        _ => LEFT | RIGHT,
    };
    let (width, height) = (canvas.width as f32, canvas.height as f32);

    canvas.fill_where(|x, y| {
        let (across, down) = (x / width, y / height);

        let lies_in = match (across >= down, across + down >= 1.0) {
            (false, false) => LEFT,
            (true, false) => UPPER,
            (true, true) => RIGHT,
            (false, true) => LOWER,
        };

        shown & lies_in != 0
    });
}

fn eighths_and_shades(canvas: &mut Canvas, code: u32) {
    let whole = (0, 1, 1);
    let (first, last) = ((0, 1, 2), (1, 2, 2));
    let (width, height) = (canvas.width as i32, canvas.height as i32);

    match code {
        0x1fb70..=0x1fb75 => canvas.fill_an_eighth(code - 0x1fb6f, true),
        0x1fb76..=0x1fb7b => canvas.fill_an_eighth(code - 0x1fb75, false),

        0x1fb7c..=0x1fb7f => {
            let is_right = code >= 0x1fb7e;
            let is_lower = matches!(code, 0x1fb7c | 0x1fb7f);

            canvas.fill_an_eighth(if is_right { 7 } else { 0 }, true);
            canvas.fill_an_eighth(if is_lower { 7 } else { 0 }, false);
        }

        0x1fb80 => [0, 7]
            .into_iter()
            .for_each(|place| canvas.fill_an_eighth(place, false)),
        0x1fb81 => [0, 2, 4, 7]
            .into_iter()
            .for_each(|place| canvas.fill_an_eighth(place, false)),

        0x1fb82 => canvas.fill_parts(whole, (0, 2, 8)),
        0x1fb83 => canvas.fill_parts(whole, (0, 3, 8)),
        0x1fb84 => canvas.fill_parts(whole, (0, 5, 8)),
        0x1fb85 => canvas.fill_parts(whole, (0, 6, 8)),
        0x1fb86 => canvas.fill(0, 0, width, height - an_eighth_of(height), FULL),
        0x1fb87 => canvas.fill_parts((6, 8, 8), whole),
        0x1fb88 => canvas.fill_parts((5, 8, 8), whole),
        0x1fb89 => canvas.fill_parts((3, 8, 8), whole),
        0x1fb8a => canvas.fill_parts((2, 8, 8), whole),
        0x1fb8b => canvas.fill(an_eighth_of(width), 0, width, height, FULL),

        0x1fb8c => canvas.shade_parts(first, whole),
        0x1fb8d => canvas.shade_parts(last, whole),
        0x1fb8e => canvas.shade_parts(whole, first),
        0x1fb8f => canvas.shade_parts(whole, last),

        _ => {
            canvas.shade_parts(whole, whole);

            match code {
                0x1fb91 => canvas.fill_parts(whole, first),
                0x1fb92 => canvas.fill_parts(whole, last),
                0x1fb94 => canvas.fill_parts(last, whole),
                _ => {}
            }
        }
    }
}

fn braille(canvas: &mut Canvas, code: u32) {
    const PLACES: [(u32, u32); 8] = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 2),
        (0, 3),
        (1, 3),
    ];

    let dots = code - 0x2800;
    let width = canvas.width as f32;
    let height = canvas.height as f32;

    let radius = (width / 2.0).min(height / 4.0) * 0.32;

    for (dot, (column, row)) in PLACES.into_iter().enumerate() {
        if dots & 1 << dot == 0 {
            continue;
        }

        let center_x = (column as f32 + 0.5) * width / 2.0;
        let center_y = (row as f32 + 0.5) * height / 4.0;

        canvas.fill_where(|x, y| (x - center_x).hypot(y - center_y) <= radius.max(0.6));
    }
}

fn separators(canvas: &mut Canvas, code: u32, line: u32) {
    let width = canvas.width as f32;
    let height = canvas.height as f32;
    let middle = height / 2.0;
    let half = line as f32 / 2.0;

    let slope = middle.hypot(width);

    let from_the_point =
        move |x: f32, y: f32| (width * (y - middle).abs() + middle * x - width * middle) / slope;
    let from_the_curve = move |x: f32, y: f32| {
        let across = x / width;
        let down = (y - middle) / middle;

        (across.hypot(down) - 1.0) * width.min(middle)
    };

    match code {
        0xe0b0 => canvas.fill_where(|x, y| from_the_point(x, y) <= 0.0),
        0xe0b1 => canvas.fill_where(|x, y| (from_the_point(x, y) + half).abs() <= half),
        0xe0b2 => canvas.fill_where(|x, y| from_the_point(width - x, y) <= 0.0),
        0xe0b3 => canvas.fill_where(|x, y| (from_the_point(width - x, y) + half).abs() <= half),
        0xe0b4 => canvas.fill_where(|x, y| from_the_curve(x, y) <= 0.0),
        0xe0b5 => canvas.fill_where(|x, y| (from_the_curve(x, y) + half).abs() <= half),
        0xe0b6 => canvas.fill_where(|x, y| from_the_curve(width - x, y) <= 0.0),
        0xe0b7 => canvas.fill_where(|x, y| (from_the_curve(width - x, y) + half).abs() <= half),
        0xe0b8 => canvas.fill_where(|x, y| height * x <= width * y),
        0xe0ba => canvas.fill_where(|x, y| height * (width - x) <= width * y),
        0xe0bc => canvas.fill_where(|x, y| height * x <= width * (height - y)),
        0xe0be => canvas.fill_where(|x, y| height * (width - x) <= width * (height - y)),
        0xe0b9 | 0xe0bf => slash(canvas, false, line),
        _ => slash(canvas, true, line),
    }
}

fn progress(canvas: &mut Canvas, code: u32, room: SignRoom, line: u32) {
    let line = line as i32;
    let width = canvas.width as i32;
    let baseline = room.baseline as i32;

    let above = (baseline - room.capital as i32 - 2 * line).max(0);
    let below = (baseline + 2 * line).min(canvas.height as i32);
    let begins = matches!(code, 0xee00 | 0xee03);
    let ends = matches!(code, 0xee02 | 0xee05);
    let is_full = code >= 0xee03;

    let left = if begins { line } else { 0 };
    let right = if ends { width - line } else { width };

    canvas.fill(left, above, right, above + line, FULL);
    canvas.fill(left, below - line, right, below, FULL);

    if begins {
        canvas.fill(left, above, left + line, below, FULL);
    }

    if ends {
        canvas.fill(right - line, above, right, below, FULL);
    }

    if is_full {
        canvas.fill(
            if begins { left + 2 * line } else { 0 },
            above + 2 * line,
            if ends { right - 2 * line } else { width },
            below - 2 * line,
            FULL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawn, SignRoom, drawn, height_of_a_line, is_drawn, line_below};

    const fn room(width: u32, height: u32) -> SignRoom {
        SignRoom {
            width,
            height,
            baseline: height * 3 / 4,
            capital: height / 2,
            thin: 1,
        }
    }

    fn picture(letter: char, width: u32, height: u32) -> Vec<String> {
        drawn(letter, room(width, height))
            .unwrap()
            .chunks(width as usize)
            .map(|row| {
                row.iter()
                    .map(|pixel| if *pixel > 127 { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn double_lines_meet_as_they_should() {
        assert_eq!(
            picture('╬', 7, 7),
            [
                "..#.#..", "..#.#..", "###.###", ".......", "###.###", "..#.#..", "..#.#.."
            ]
        );
        assert_eq!(
            picture('╔', 7, 7),
            [
                ".......", ".......", "..#####", "..#....", "..#.###", "..#.#..", "..#.#.."
            ]
        );
        assert_eq!(
            picture('╞', 7, 7),
            [
                "...#...", "...#...", "...####", "...#...", "...####", "...#...", "...#..."
            ]
        );
        assert_eq!(
            picture('╤', 7, 7),
            [
                ".......", ".......", "#######", ".......", "#######", "...#...", "...#..."
            ]
        );
        assert_eq!(
            picture('╪', 7, 7),
            [
                "...#...", "...#...", "#######", "...#...", "#######", "...#...", "...#..."
            ]
        );
    }

    #[test]
    fn lines_reach_the_edges_they_go_to_and_no_other() {
        for (letter, up, right, down, left) in [
            ('─', false, true, false, true),
            ('│', true, false, true, false),
            ('┌', false, true, true, false),
            ('╯', true, false, false, true),
            ('╭', false, true, true, false),
            ('╼', false, true, false, true),
            ('┫', true, false, true, true),
            ('╽', true, false, true, false),
        ] {
            let rows = picture(letter, 9, 19);
            let ends = |row: &String| (row.starts_with('#'), row.ends_with('#'));

            assert_eq!(rows[0].contains('#'), up, "{letter} up");
            assert_eq!(rows[18].contains('#'), down, "{letter} down");
            assert_eq!(rows.iter().any(|row| ends(row).0), left, "{letter} left");
            assert_eq!(rows.iter().any(|row| ends(row).1), right, "{letter} right");
        }
    }

    #[test]
    fn blocks_fill_their_part() {
        assert_eq!(picture('▀', 2, 4), ["##", "##", "..", ".."]);
        assert_eq!(picture('▂', 2, 4), ["..", "..", "..", "##"]);
        assert_eq!(picture('▌', 4, 1), ["##.."]);
        assert_eq!(picture('▞', 2, 2), [".#", "#."]);
        assert_eq!(picture('\u{1fb00}', 2, 3), ["#.", "..", ".."]);
        assert_eq!(picture('\u{1fb3b}', 2, 3), [".#", "##", "##"]);
        assert_eq!(picture('⣿', 2, 4).concat(), "########");
    }

    #[test]
    fn a_bar_of_progress_is_one_from_end_to_end() {
        let bar = |letters: &str| -> Vec<String> {
            let parts: Vec<Vec<String>> = letters
                .chars()
                .map(|letter| picture(letter, 6, 16))
                .collect();

            (0..16)
                .map(|row| parts.iter().map(|part| part[row].as_str()).collect())
                .filter(|row: &String| row.contains('#'))
                .collect()
        };

        assert_eq!(
            bar("\u{ee03}\u{ee04}\u{ee05}"),
            [
                ".################.",
                ".#..............#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#.############.#.",
                ".#..............#.",
                ".################.",
            ]
        );
        assert_eq!(bar("\u{ee03}\u{ee01}\u{ee02}")[5], ".#.###..........#.");
    }

    #[test]
    fn every_letter_that_is_drawn_draws_something_at_any_size() {
        let letters = ('\u{2500}'..='\u{28ff}')
            .chain('\u{e0b0}'..='\u{e0bf}')
            .chain('\u{ee00}'..='\u{ee05}')
            .chain('\u{1cd00}'..='\u{1ceab}')
            .chain('\u{1fb00}'..='\u{1fbe7}')
            .filter(|letter| is_drawn(*letter) && *letter != '\u{2800}');

        for letter in letters {
            for (width, height) in [(1, 1), (5, 11), (9, 20), (31, 64)] {
                let glyph = drawn(letter, room(width, height));

                assert!(
                    glyph.is_some() || width == 1,
                    "{letter} at {width} by {height}"
                );
            }
        }
    }

    #[test]
    fn a_wavy_line_goes_on_from_one_cell_into_the_next() {
        let (width, height) = (8, height_of_a_line(1) as usize);
        let wave = line_below(Drawn::Wavy, room(width, 16));

        let columns: Vec<Vec<u8>> = (0..width as usize)
            .map(|x| (0..height).map(|y| wave[y * width as usize + x]).collect())
            .collect();
        let middle_of = |column: &[u8]| {
            let whole: f32 = column.iter().map(|part| f32::from(*part)).sum();

            column
                .iter()
                .enumerate()
                .map(|(y, part)| y as f32 * f32::from(*part))
                .sum::<f32>()
                / whole
        };

        let heights: Vec<f32> = columns.iter().map(|column| middle_of(column)).collect();

        assert!((heights[0] - heights[width as usize - 1]).abs() < 1.2);
        assert!(heights.iter().fold(0.0_f32, |most, y| most.max(*y)) > 2.0);
    }

    #[test]
    fn a_dotted_line_keeps_its_dots_apart_from_one_cell_into_the_next() {
        for thin in 1..=3 {
            for width in 2 * thin..40 {
                let sized = SignRoom {
                    thin,
                    ..room(width, 20)
                };
                let line = line_below(Drawn::Dotted, sized);
                let row = &line[..width as usize];

                let dots = row.repeat(2);
                let longest = |covered: bool| {
                    dots.split(|part| (*part > 0) != covered)
                        .map(<[u8]>::len)
                        .max()
                };

                assert_eq!(longest(true), Some(thin as usize), "{thin} in {width}");
                assert!(
                    longest(false) <= Some(2 * thin as usize),
                    "{thin} in {width}"
                );
            }
        }
    }

    #[test]
    fn heavy_dashes_are_as_thick_and_lie_as_high_as_a_heavy_line() {
        for (width, height) in [(7, 15), (8, 18), (10, 22), (12, 27), (16, 36)] {
            let rows_of = |letter| -> Vec<usize> {
                picture(letter, width, height)
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.contains('#'))
                    .map(|(at, _)| at)
                    .collect()
            };

            assert_eq!(rows_of('┅'), rows_of('━'), "{width} by {height}");
            assert_eq!(rows_of('╌'), rows_of('─'), "{width} by {height}");
        }
    }

    #[test]
    fn parts_of_a_block_that_make_it_whole_leave_no_gap_and_do_not_overlap() {
        for (width, height) in [(7, 15), (8, 18), (9, 19), (10, 22), (12, 27), (16, 36)] {
            for (one, other) in [
                ('▀', '▄'),
                ('▌', '▐'),
                ('▘', '▟'),
                ('▚', '▞'),
                ('\u{1fb82}', '▆'),
                ('\u{1fb86}', '▁'),
                ('\u{1fb87}', '▊'),
                ('\u{1fb8b}', '▏'),
                ('\u{1fb3c}', '\u{1fb52}'),
                ('\u{1fb51}', '\u{1fb67}'),
                ('\u{1fb68}', '\u{1fb6c}'),
                ('\u{1fb9a}', '\u{1fb9b}'),
                ('\u{1cd00}', '\u{1cde3}'),
            ] {
                let first = drawn(one, room(width, height)).unwrap();
                let second = drawn(other, room(width, height)).unwrap();

                let is_whole = first.iter().zip(&second).all(|(one, other)| {
                    (254..=255).contains(&(u16::from(*one) + u16::from(*other)))
                });

                assert!(is_whole, "{one} and {other} at {width} by {height}");
            }
        }
    }

    #[test]
    fn octants_show_the_parts_they_are_named_after() {
        for (letter, parts) in [
            ('\u{1cd00}', "3"),
            ('\u{1cd01}', "23"),
            ('\u{1cd08}', "234"),
            ('\u{1cd09}', "5"),
            ('\u{1cde5}', "2345678"),
            ('\u{1cea0}', "8"),
            ('\u{1cea3}', "7"),
            ('\u{1cea8}', "1"),
            ('\u{1ceab}', "2"),
            ('\u{1fbe6}', "35"),
            ('\u{1fbe7}', "46"),
        ] {
            let seen: String = (1..)
                .zip(picture(letter, 2, 4).concat().chars())
                .filter(|(_, pixel)| *pixel == '#')
                .map(|(part, _)| part.to_string())
                .collect();

            assert_eq!(seen, parts, "{letter}");
        }
    }

    #[test]
    fn lines_of_an_eighth_are_equally_thick_and_reach_both_edges() {
        for (width, height) in [(7, 15), (8, 18), (10, 22), (12, 27), (16, 36)] {
            let rows_of = |letter| {
                picture(letter, width, height)
                    .iter()
                    .filter(|row| !row.contains('.'))
                    .count()
            };

            for letter in ('\u{1fb76}'..='\u{1fb7b}').chain(['▔']) {
                assert_eq!(rows_of(letter), rows_of('▁'), "{letter} {width}x{height}");
            }

            let corner = picture('\u{1fb7f}', width, height);

            assert!(corner.iter().all(|row| row.ends_with('#')));
            assert!(corner.last().is_some_and(|row| !row.contains('.')));
        }
    }
}
