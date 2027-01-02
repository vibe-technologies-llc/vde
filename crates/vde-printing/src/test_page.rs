use std::fmt::Write;

pub(crate) const A4: (u32, u32) = (21_000, 29_700);

const POINTS_IN_A_HUNDREDTH: f64 = 72.0 / 2540.0;
const MARGIN: f64 = 36.0;
const GREYS: u32 = 11;
const LINES: u32 = 8;
const INKS: [(f64, f64, f64); 7] = [
    (0.0, 1.0, 1.0),
    (1.0, 0.0, 1.0),
    (1.0, 1.0, 0.0),
    (1.0, 0.0, 0.0),
    (0.0, 1.0, 0.0),
    (0.0, 0.0, 1.0),
    (0.0, 0.0, 0.0),
];

fn drawing(width: f64, height: f64) -> String {
    let margin = MARGIN.min(width / 8.0).min(height / 8.0);
    let (left, bottom) = (margin, margin);
    let (wide, high) = (width - 2.0 * margin, height - 2.0 * margin);

    let inside = wide * 0.05;
    let row = high / 6.0;
    let across = wide - 2.0 * inside;

    let mut drawn = String::new();

    let mut put = |line: std::fmt::Arguments<'_>| {
        let _ = writeln!(drawn, "{line}");
    };

    put(format_args!(
        "1 w 0 G {left:.2} {bottom:.2} {wide:.2} {high:.2} re S"
    ));

    for (at, (red, green, blue)) in (0_u32..).zip(INKS) {
        let one = across / INKS.len() as f64;
        let x = left + inside + one * f64::from(at);
        let y = bottom + high - 1.5 * row;

        put(format_args!(
            "{red} {green} {blue} rg {x:.2} {y:.2} {one:.2} {row:.2} re f"
        ));
    }

    for at in 0..GREYS {
        let one = across / f64::from(GREYS);
        let x = left + inside + one * f64::from(at);
        let y = bottom + high - 3.0 * row;
        let grey = f64::from(at) / f64::from(GREYS - 1);

        put(format_args!(
            "{grey:.1} g {x:.2} {y:.2} {one:.2} {row:.2} re f"
        ));
    }

    put(format_args!(
        "0 G 0.5 w {:.2} {:.2} {across:.2} {row:.2} re S",
        left + inside,
        bottom + high - 3.0 * row
    ));

    for at in 0..LINES {
        let y = bottom + high - 3.5 * row - row * f64::from(at) / f64::from(LINES);

        put(format_args!(
            "{:.2} w {:.2} {y:.2} m {:.2} {y:.2} l S",
            0.1 + 0.25 * f64::from(at),
            left + inside,
            left + inside + across
        ));
    }

    let (centre, middle, arm) = (left + wide / 2.0, bottom + row * 0.8, row * 0.5);

    put(format_args!(
        "0.5 w {:.2} {middle:.2} m {:.2} {middle:.2} l S {centre:.2} {:.2} m {centre:.2} {:.2} l S",
        centre - arm,
        centre + arm,
        middle - arm,
        middle + arm
    ));

    drawn
}

pub(crate) fn drawn((width, height): (u32, u32)) -> Vec<u8> {
    let points = |length: u32| f64::from(length) * POINTS_IN_A_HUNDREDTH;
    let (width, height) = (points(width), points(height));

    let drawing = drawing(width, height);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
             /Resources << >> /Contents 4 0 R >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{drawing}endstream",
            drawing.len()
        ),
    ];

    let mut whole = "%PDF-1.4\n".to_owned();
    let mut starts = Vec::new();

    for (number, object) in (1_u32..).zip(&objects) {
        starts.push(whole.len());

        let _ = write!(whole, "{number} 0 obj\n{object}\nendobj\n");
    }

    let table = whole.len();
    let count = objects.len() + 1;

    let _ = write!(whole, "xref\n0 {count}\n0000000000 65535 f \n");

    for start in starts {
        let _ = writeln!(whole, "{start:010} 00000 n ");
    }

    let _ = write!(
        whole,
        "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    );

    whole.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{A4, drawn};

    #[test]
    fn every_object_of_the_page_stands_where_its_table_says() {
        let page = String::from_utf8(drawn(A4)).unwrap();

        let (_, table) = page.split_once("xref\n0 5\n").unwrap();
        let starts: Vec<usize> = table
            .lines()
            .skip(1)
            .take(4)
            .map(|line| line[..10].parse().unwrap())
            .collect();

        for (number, start) in starts.into_iter().enumerate() {
            assert!(page[start..].starts_with(&format!("{} 0 obj\n", number + 1)));
        }

        assert!(page.contains("/MediaBox [0 0 595.28 841.89]"));
    }

    #[test]
    fn it_is_drawn_for_the_smallest_paper_too() {
        let page = String::from_utf8(drawn((100, 100))).unwrap();

        assert!(!page.contains("NaN") && !page.contains("inf"));
    }
}
