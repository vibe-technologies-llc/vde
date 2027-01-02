use std::time::Instant;

use vde_config::{FocusRing, LetterSpacing, LineSpacing, Settings, Text};
use vde_core::{Key, Modifiers};
use vde_render::Renderer;
use vde_widgets::{Caret, Moving, Rect, Shape, Size, runs_of};

use super::{Face, press, sized};
use crate::{
    app::App,
    desk::Desk,
    element::{Element, Setting, Tone},
    window::writing_of,
};

struct Sample;

impl App for Sample {
    type Message = ();

    fn title(&self) -> String {
        "Sample".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::column(vec![
            Element::prose(
                "More room between letters and lines makes reading easier for everyone.",
                Tone::Plain,
            ),
            Element::button("Continue", ()),
        ])
    }

    fn update(&mut self, _: (), _: &mut Desk<()>) {}
}

fn ring_width_of<A: App>(face: &Face<A>) -> Option<f32> {
    face.shapes.iter().find_map(|shape| match shape {
        Shape::Moving(Moving::Ring { width, .. }) => Some(*width),
        _ => None,
    })
}

fn text_lines_of<A: App>(face: &Face<A>) -> Vec<f32> {
    face.shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { y, text, .. } if text.as_str() != "Continue" => Some(*y),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_running_program_heeds_room_to_read_changes_without_a_restart() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings::default();
    let now = Instant::now();

    renderer.letters().write_with(&writing_of(&settings));

    let measure = renderer.letters().measure(1.0);
    let mut face = sized(
        Face::new(Sample, &settings, Desk::default(), measure),
        260,
        400,
    );

    press(&mut face, Key::Tab, Modifiers::NONE);
    face.settle(now);

    let usual_shapes = face.shapes.clone();
    let usual_ring = ring_width_of(&face).unwrap();
    let usual_lines = text_lines_of(&face);

    assert!(usual_lines.len() >= 2);

    settings.text.letter_spacing = LetterSpacing::Widest;
    settings.text.line_spacing = LineSpacing::Widest;
    settings.ease.focus_ring = FocusRing::Heavier;

    assert!(renderer.letters().write_with(&writing_of(&settings)));

    let wider_measure = renderer.letters().measure(1.0);

    face.fits(face.extent, Some(wider_measure));
    face.is_settled(&settings, now);
    face.settle(now);

    let heavy_ring = ring_width_of(&face).unwrap();
    let wider_lines = text_lines_of(&face);

    assert_eq!(heavy_ring, 2.0 * usual_ring);
    assert!(wider_lines.len() >= usual_lines.len());
    assert!(wider_lines[1] - wider_lines[0] > usual_lines[1] - usual_lines[0]);

    let back = Settings::default();

    assert!(renderer.letters().write_with(&writing_of(&back)));

    let back_measure = renderer.letters().measure(1.0);

    face.fits(face.extent, Some(back_measure));
    face.is_settled(&back, now);
    face.settle(now);

    assert_eq!(face.shapes, usual_shapes);
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn caret_selection_presses_wrapping_and_cutting_follow_room_between_letters() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut settings = Settings::default();

    renderer.letters().write_with(&writing_of(&settings));

    let usual = renderer.letters().measure(1.0);
    let phrase = "Hello world";
    let sentence = "one two three four five six";
    let wrap_at = usual.width_of("one two three") + 2.0;

    let usual_width = usual.width_of(phrase);
    let usual_fitted = usual.fitted(phrase, usual_width);
    let usual_wrapped = usual.wrapped(Size::Plain, sentence, wrap_at, 10);

    settings.text.letter_spacing = LetterSpacing::Widest;
    settings.text.line_spacing = LineSpacing::Widest;
    renderer.letters().write_with(&writing_of(&settings));

    let wider = renderer.letters().measure(1.0);
    let wider_width = wider.width_of(phrase);
    let spans = wider.letter_spans(phrase);

    assert!(wider_width > usual_width + 10.0);
    assert_eq!(spans.len(), phrase.len());
    assert!(
        spans
            .windows(2)
            .all(|pair| (pair[0].right - pair[1].left).abs() < 0.05)
    );

    let rect = Rect::new(0.0, 0.0, 400.0, 30.0);
    let caret = Caret::ahead_of(0);

    for (index, span) in spans.iter().enumerate() {
        let hit = caret.under(phrase, rect, span.left + 0.5, &wider);

        assert_eq!(hit.place, index);
    }

    let mut runs = Vec::new();

    runs_of(&spans, 0..5, |left, right| runs.push((left, right)));

    assert_eq!(runs.len(), 1);
    assert!((runs[0].0 - spans[0].left).abs() < 0.05);
    assert!((runs[0].1 - spans[4].right).abs() < 0.05);

    assert_eq!(usual_fitted, phrase);
    assert!(wider.fitted(phrase, usual_width).ends_with('…'));

    let wider_wrapped = wider.wrapped(Size::Plain, sentence, wrap_at, 10);

    assert!(wider_wrapped.len() > usual_wrapped.len());

    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}";
    let hebrew_spans = wider.letter_spans(hebrew);
    let mut hebrew_runs = Vec::new();

    runs_of(&hebrew_spans, 0..8, |left, right| {
        hebrew_runs.push((left, right))
    });

    assert_eq!(hebrew_runs.len(), 1);
    assert!(hebrew_spans[0].left > hebrew_spans[1].left);

    let hit = Caret::nearest(&hebrew_spans, hebrew_spans[0].right - 0.5);

    assert_eq!(hit.place, 0);
}

struct Told;

impl App for Told {
    type Message = ();

    fn title(&self) -> String {
        "Told".to_owned()
    }

    fn view(&self) -> Element<()> {
        Element::setting(
            "Screen reader",
            "Orca reads the screen",
            Setting::Switch {
                is_on: true,
                turned: (),
            },
            None,
        )
    }

    fn update(&mut self, _: (), _: &mut Desk<()>) {}
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_setting_and_what_it_is_about_have_room_between_them_as_well() {
    let renderer = Renderer::open_to_draw().unwrap();

    let mut settings = Settings::default();

    settings.text.size = Text::LARGEST;
    settings.text.line_spacing = LineSpacing::Widest;
    renderer.letters().write_with(&writing_of(&settings));

    let measure = renderer.letters().measure(1.0);
    let least = (measure.plain.height + measure.small.height) / 2.0;
    let mut face = sized(
        Face::new(Told, &settings, Desk::default(), measure),
        600,
        400,
    );

    face.settle(Instant::now());

    let lines: Vec<f32> = face
        .shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { y, text, .. } if text.as_str() != "Told" => Some(*y),
            _ => None,
        })
        .collect();

    assert_eq!(lines.len(), 2);
    assert!(lines[1] - lines[0] >= least - 2.0, "{lines:?} {least}");
}
