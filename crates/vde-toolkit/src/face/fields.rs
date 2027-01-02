use std::time::Instant;

use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_widgets::{Entry, Icon, Measure, Size};
use vde_words::common;

use super::{Face, Holding, Meant, Over, editor::CarriedText};
use crate::{
    app::{App, Place},
    desk::Wish,
    page::{Deed, Field, Typed},
};

impl<A: App> Face<A> {
    pub(super) fn press_in_a_field(&mut self, who: u64, (x, y): (f32, f32)) {
        let extends = self.keys_held.has(Modifiers::SHIFT);
        let had_the_keys = self.focused.replace(who) == Some(who);

        if !had_the_keys && self.chooses_the_whole_number(who) {
            self.holding = None;
            return;
        }

        self.holding = if had_the_keys && !extends && self.is_chosen_in_a_field(who, x) {
            Some(Holding::Lifted { who, from: (x, y) })
        } else {
            self.put_the_cursor(who, x, had_the_keys && extends);
            Some(Holding::Letters(who))
        };
    }

    fn chooses_the_whole_number(&mut self, who: u64) -> bool {
        let Some(Deed::Type {
            key,
            typed: Typed::Number { .. },
            ..
        }) = self.deed(who)
        else {
            return false;
        };

        if let Some(Field::Plain(written)) = self.fields.get_mut(&key) {
            written.select_all();
        }

        true
    }

    pub(super) fn offer_about_a_field(&mut self, who: u64, (x, y): (f32, f32)) {
        let is_under_something = self.over.is_some() && !self.has_a_leaf();

        if is_under_something || self.app.place() == Place::Lock {
            return;
        }

        self.focused = Some(who);

        if !self.is_chosen_in_a_field(who, x) {
            self.put_the_cursor(who, x, false);
        }

        let Some(Deed::Type { key, .. }) = self.deed(who) else {
            return;
        };
        let Some(field) = self.fields.get(&key) else {
            return;
        };

        let with = |icon, text: &str, chord: Chord| Entry {
            means: Meant::ByKeysInTheField(chord),
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: vec![chord.to_string()],
            marked: None,
        };
        let entry = |icon, text: &str, letter| {
            with(
                icon,
                text,
                Chord::new(Modifiers::CONTROL, Key::Letter(letter)),
            )
        };
        let mut history = Vec::new();
        let mut clipboard = Vec::new();

        if let Field::Plain(written) = field {
            if written.can_undo() {
                history.push(entry(Icon::Undo, common::undo(), 'z'));
            }

            if written.can_redo() {
                history.push(with(
                    Icon::Redo,
                    common::redo(),
                    Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('z')),
                ));
            }

            if written.selected().is_some() {
                clipboard.extend([
                    entry(Icon::Scissors, common::cut(), 'x'),
                    entry(Icon::Copy, common::copy(), 'c'),
                ]);
            }
        }

        clipboard.push(entry(Icon::Paste, common::paste(), 'v'));

        let all = vec![entry(Icon::List, common::select_all(), 'a')];

        self.open_at(vec![history, clipboard, all], (x, y), false);
    }

    pub(super) fn does_in_the_field(&mut self, chord: Chord, now: Instant) {
        self.type_in_a_field(&KeyEvent::pressed(chord.key, chord.held), now);
        self.is_stale = true;
    }

    fn measure_of_a_field(&self, size: Size, is_bold: bool) -> Measure {
        self.measure_for_the_page().as_plain(size, is_bold)
    }

    fn is_chosen_in_a_field(&self, who: u64, x: f32) -> bool {
        let Some(Deed::Type {
            key,
            field,
            size,
            is_bold,
            ..
        }) = self.deed(who)
        else {
            return false;
        };

        match self.fields.get(&key) {
            Some(Field::Plain(written)) => {
                written.is_chosen_at(field, x, &self.measure_of_a_field(size, is_bold))
            }

            _ => false,
        }
    }

    pub(super) fn carry_from_a_field(&mut self, who: u64, from: (f32, f32), at: (f32, f32)) {
        let Some(Deed::Type { key, .. }) = self.deed(who) else {
            return;
        };
        let chosen = match self.fields.get(&key) {
            Some(Field::Plain(written)) => written
                .selected()
                .map(|range| (range.clone(), written.text[range].to_owned())),
            _ => None,
        };

        if let Some((range, text)) = chosen.filter(|_| self.is_far_enough_to_carry(from, at)) {
            self.holding = None;
            self.carried_text = Some(CarriedText { from: key, range });
            self.wish(Wish::CarryText(text));
        }
    }

    pub(super) fn let_go_in_a_field(&mut self, who: u64) {
        if let Some((x, _)) = self.pointed {
            self.put_the_cursor(who, x, false);
        }
    }

    pub(super) fn landing_in_a_field(&self, who: u64) -> Option<(String, usize)> {
        if self.is_brought_files {
            return None;
        }

        let Some(Deed::Type {
            key,
            field,
            size,
            is_bold,
            ..
        }) = self.deed(who)
        else {
            return None;
        };
        let Some(Field::Plain(written)) = self.fields.get(&key) else {
            return None;
        };
        let mut landed = written.clone();

        landed.put_the_cursor_at(
            field,
            self.pointed?.0,
            false,
            &self.measure_of_a_field(size, is_bold),
        );

        let place = landed.before_the_cursor().len();

        Some((key, place))
    }

    pub(super) fn drop_into_a_field(&mut self, who: u64, text: &str, now: Instant) {
        let landing = self.landing_in_a_field(who);
        let carried = self.carried_text.take();

        self.focused = Some(who);

        if let Some((key, place)) = landing
            && let Some(Field::Plain(written)) = self.fields.get_mut(&key)
            && carried.is_some_and(|carried| {
                carried.from == key
                    && written.selected() == Some(carried.range)
                    && written.selected_text() == Some(text)
            })
        {
            written.carry_the_chosen_to(place, self.keys_held.has(Modifiers::CONTROL));
            self.tell_what_was_typed(who, now);
            return;
        }

        if let Some((x, _)) = self.pointed {
            self.put_the_cursor(who, x, false);
        }

        self.insert(text, now);
    }

    pub(super) fn put_the_cursor(&mut self, who: u64, x: f32, keeps_the_other_end: bool) {
        if let Some(Deed::Type {
            key,
            field,
            size,
            is_bold,
            typed,
            ..
        }) = self.deed(who)
        {
            let measure = self.measure_of_a_field(size, is_bold);

            if let Some(written) = self.fields.get_mut(&key) {
                match (written, typed) {
                    (Field::Plain(written), Typed::Plain(_) | Typed::Number { .. }) => {
                        written.put_the_cursor_at(field, x, keeps_the_other_end, &measure);
                    }

                    (Field::Secret(written), Typed::Secret { is_hidden, .. }) => {
                        written.put_the_cursor_at(
                            is_hidden,
                            field,
                            x,
                            keeps_the_other_end,
                            &measure,
                        );
                    }

                    _ => {}
                }
            }
        }
    }

    pub(super) fn double_click_in_a_field(&mut self, who: u64, x: f32) {
        self.focused = Some(who);

        if let Some(Deed::Type {
            key,
            field,
            size,
            is_bold,
            ..
        }) = self.deed(who)
        {
            let measure = self.measure_of_a_field(size, is_bold);

            if let Some(written) = self.fields.get_mut(&key) {
                match written {
                    Field::Plain(written) => written.select_word_at(field, x, &measure),
                    Field::Secret(written) => written.select_all(),
                }
            }
        }

        self.mark_as_primary(who);
    }

    pub(super) fn press_what_is_sought(&mut self, (x, y): (f32, f32), at: u32) -> bool {
        let extends = self.keys_held.has(Modifiers::SHIFT);
        let Some(Over::Palette(palette)) = &mut self.over else {
            return false;
        };
        let before = palette.field.clone();

        if !palette.point_at_what_is_typed(x, y, &self.room, &self.measure) {
            return false;
        }

        if extends {
            palette.field = before;
            palette.put_the_cursor_at(x, true, &self.room, &self.measure);
        }

        self.holding = Some(Holding::Sought);

        if self.is_again(at, (x, y))
            && let Some(Over::Palette(palette)) = &mut self.over
        {
            palette.field.select_all();
            self.holding = None;
            self.mark_what_is_sought_as_primary();
        }

        true
    }

    pub(super) fn mark_what_is_sought(&mut self, x: f32) {
        if let Some(Over::Palette(palette)) = &mut self.over {
            palette.put_the_cursor_at(x, true, &self.room, &self.measure);
        }
    }

    pub(super) fn mark_what_is_sought_as_primary(&mut self) {
        let marked = match &self.over {
            Some(Over::Palette(palette)) => palette.field.selected_text().map(str::to_owned),
            _ => None,
        };

        self.offer_as_primary(marked);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_wayland::{Arrived, Pointed, PointerButton, Source};

    use super::super::{
        Face, Over,
        tests::{Sample, face, point, press},
    };
    use crate::{app::App, desk::Wish, page::Deed};

    const LETTER: f32 = 8.0;

    fn with_a_field_of(text: &str) -> Face<Sample> {
        let mut face = face(Sample::default());

        face.paste(text, Instant::now());
        face.settle(Instant::now());
        face.wishes();
        face
    }

    fn before_letter(face: &Face<Sample>, place: usize) -> (f32, f32) {
        let field = face
            .page
            .targets
            .iter()
            .find_map(|target| match target.deed {
                Deed::Type { field, .. } => Some(field),
                _ => None,
            })
            .unwrap();

        (
            field.x + LETTER * place as f32 + 1.0,
            field.y + field.height / 2.0,
        )
    }

    fn hold<A: App>(face: &mut Face<A>, at: u32) {
        let button = PointerButton::Left;

        face.point(Pointed::Pressed { button, at }, Instant::now());
        face.settle(Instant::now());
    }

    fn let_go<A: App>(face: &mut Face<A>) {
        let button = PointerButton::Left;

        face.point(Pointed::Released { button }, Instant::now());
        face.settle(Instant::now());
    }

    fn mark(face: &mut Face<Sample>, from: usize, to: usize) {
        let (from, to) = (before_letter(face, from), before_letter(face, to));

        point(face, from);
        hold(face, 0);
        point(face, to);
        let_go(face);
        face.wishes();
    }

    fn drop_before(face: &mut Face<Sample>, place: usize, text: &str) {
        let (x, y) = before_letter(face, place);
        let margins = face.extent.margins();

        let (x, y) = (x + margins.left as f32, y + margins.top as f32);

        face.is_brought_files(false);

        assert!(face.hangs(Some((x.into(), y.into())), Instant::now()));
        assert_eq!(face.lands_in_a_field.map(|(_, place)| place), Some(place));

        face.dropped(
            Arrived {
                from: Source::Dropped {
                    x: x as i32,
                    y: y as i32,
                },
                text: text.to_owned(),
                files: Vec::new(),
                are_cut: false,
            },
            Instant::now(),
        );
        face.settle(Instant::now());

        assert_eq!(face.lands_in_a_field, None);
    }

    fn pick_up(face: &mut Face<Sample>, place: usize) -> Vec<Wish> {
        let (x, y) = before_letter(face, place);

        point(face, (x, y));
        hold(face, 9000);
        point(face, (x + 40.0, y));
        face.wishes()
    }

    #[test]
    fn text_marked_in_a_field_is_carried_and_moved_to_where_it_is_let_go() {
        let mut face = with_a_field_of("one two three");

        mark(&mut face, 4, 8);

        assert_eq!(pick_up(&mut face, 5), [Wish::CarryText("two ".to_owned())]);

        drop_before(&mut face, 0, "two ");

        assert_eq!(face.app.written, "two one three");
        assert_eq!(pick_up(&mut face, 1), [Wish::CarryText("two ".to_owned())]);

        face.holds(Modifiers::CONTROL);
        drop_before(&mut face, 8, "two ");

        assert_eq!(face.app.written, "two one two three");
    }

    #[test]
    fn text_from_elsewhere_is_put_into_a_field_where_the_pointer_is() {
        let mut face = with_a_field_of("one three");

        drop_before(&mut face, 4, "two ");

        assert_eq!(face.app.written, "one two three");
    }

    #[test]
    fn a_press_on_what_is_marked_that_does_not_move_puts_the_cursor_there() {
        let mut face = with_a_field_of("one two");

        mark(&mut face, 0, 7);

        let within = before_letter(&face, 3);

        point(&mut face, within);
        hold(&mut face, 9000);
        let_go(&mut face);

        assert_eq!(face.wishes(), []);

        press(&mut face, Key::Letter('x'), Modifiers::NONE);

        assert_eq!(face.app.written, "onex two");
    }

    #[test]
    fn a_press_with_shift_marks_up_to_the_pointer() {
        let mut face = with_a_field_of("one two");

        let within = before_letter(&face, 3);

        face.holds(Modifiers::SHIFT);
        point(&mut face, within);
        hold(&mut face, 9000);
        let_go(&mut face);

        assert_eq!(face.wishes(), [Wish::CopyPrimary(" two".to_owned())]);
    }

    #[test]
    fn what_is_sought_is_written_and_marked_by_the_pointer() {
        let mut face = face(Sample::default());

        face.show_the_commands();
        face.settle(Instant::now());
        face.paste("save", Instant::now());
        face.settle(Instant::now());

        let Some(Over::Palette(palette)) = &face.over else {
            panic!("the commands are not shown");
        };
        let card = palette.card(&face.room, &face.measure);
        let y = card.y + 20.0;

        let first = (0..card.width as usize)
            .map(|step| card.x + step as f32)
            .find(|x| {
                let mut tried = palette.clone();

                tried.point_at_what_is_typed(*x, y, &face.room, &face.measure)
            })
            .unwrap();

        point(&mut face, (first + 2.0 * LETTER, y));
        hold(&mut face, 0);
        let_go(&mut face);
        press(&mut face, Key::Letter('x'), Modifiers::NONE);

        let sought = |face: &Face<Sample>| match &face.over {
            Some(Over::Palette(palette)) => palette.field.text.clone(),
            _ => String::new(),
        };

        assert_eq!(sought(&face), "saxve");

        point(&mut face, (first, y));
        hold(&mut face, 9000);
        point(&mut face, (first + 3.0 * LETTER, y));
        face.wishes();
        let_go(&mut face);

        assert_eq!(face.wishes(), [Wish::CopyPrimary("sax".to_owned())]);

        face.typed(
            &KeyEvent::pressed(Key::Backspace, Modifiers::NONE),
            Instant::now(),
        );

        assert_eq!(sought(&face), "ve");
    }

    fn right_click_at(face: &mut Face<Sample>, at: (f32, f32)) {
        let button = PointerButton::Right;

        point(face, at);
        face.point(Pointed::Pressed { button, at: 0 }, Instant::now());
        face.point(Pointed::Released { button }, Instant::now());
        face.settle(Instant::now());
    }

    fn offered(face: &Face<Sample>) -> Vec<String> {
        match &face.over {
            Some(Over::Menu(menu)) => menu.texts().map(str::to_owned).collect(),
            _ => Vec::new(),
        }
    }

    fn take(face: &mut Face<Sample>, place: usize) {
        for _ in 0..=place {
            press(face, Key::Down, Modifiers::NONE);
        }

        press(face, Key::Enter, Modifiers::NONE);
    }

    #[test]
    fn a_right_click_in_a_field_offers_what_can_be_done_with_its_text() {
        let mut face = with_a_field_of("one two");

        mark(&mut face, 0, 3);

        let inside = before_letter(&face, 1);

        right_click_at(&mut face, inside);

        assert_eq!(
            offered(&face),
            ["Undo", "Cut", "Copy", "Paste", "Select all"]
        );

        face.wishes();
        take(&mut face, 1);

        assert_eq!(face.wishes(), [Wish::Copy("one".to_owned())]);
        assert_eq!(face.app.written, " two");

        let after = before_letter(&face, 3);

        right_click_at(&mut face, after);

        assert_eq!(offered(&face), ["Undo", "Paste", "Select all"]);

        take(&mut face, 1);

        assert_eq!(face.wishes(), [Wish::Paste]);
    }

    #[test]
    fn typing_in_a_long_field_shapes_only_one_piece() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        use parking_lot::Mutex;
        use vde_core::LetterSpan;
        use vde_render::{Family, Fonts, Voice};
        use vde_theme::{Appearance, Theme, Wear};
        use vde_widgets::{
            LONGEST_PIECE, Measure, Rect, Ruler, Shape, Size, Sketch, TextField, draw_field,
        };

        struct CountedFonts {
            fonts: Mutex<Fonts>,
            shaped_letters: AtomicUsize,
        }

        impl std::fmt::Debug for CountedFonts {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("CountedFonts")
            }
        }

        impl CountedFonts {
            fn new() -> Arc<Self> {
                Arc::new(Self {
                    fonts: Mutex::new(Fonts::default()),
                    shaped_letters: AtomicUsize::new(0),
                })
            }

            fn take_shaped(&self) -> usize {
                self.shaped_letters.swap(0, Ordering::Relaxed)
            }
        }

        impl Ruler for CountedFonts {
            fn width_of(&self, text: &str, _: Size, _: bool) -> f32 {
                let voice = Voice::of(Family::Interface, 13.0);

                self.fonts.lock().line(text, &voice).width
            }

            fn letter_spans(&self, text: &str, _: Size, _: bool) -> Option<Arc<[LetterSpan]>> {
                self.shaped_letters
                    .fetch_add(text.chars().count(), Ordering::Relaxed);

                let voice = Voice::of(Family::Interface, 13.0);
                let line = self.fonts.lock().line(text, &voice);

                Some(line.letter_spans(text))
            }
        }

        let wear = Wear::of(Theme::of(Appearance::Dark));
        let rect = Rect::new(0.0, 0.0, 400.0, 32.0);
        let key = KeyEvent {
            text: "x".to_owned(),
            ..KeyEvent::pressed(Key::Letter('x'), Modifiers::NONE)
        };

        for total in [1_500usize, 100_000] {
            let chunk = "hello world ";
            let base: String = chunk.chars().cycle().take(total).collect();

            for (label, at) in [
                ("beginning", 0),
                ("middle", base.len() / 2),
                ("end", base.len()),
            ] {
                let ruler = CountedFonts::new();
                let measure = Measure {
                    ruler: Some(ruler.clone()),
                    ..Measure::like(1.0, 8.0, 17.0)
                };
                let mut field = TextField::with(&base);

                field.put_the_cursor(at, false);

                let mut warm = Sketch::new(&wear, &measure);

                draw_field(&field, rect, "", true, wear.ground, &mut warm);
                ruler.take_shaped();

                let begun = Instant::now();

                field.typed_as_seen(&key, &measure);

                let mut sketch = Sketch::new(&wear, &measure);

                draw_field(&field, rect, "", true, wear.ground, &mut sketch);

                let elapsed = begun.elapsed();
                let shaped = ruler.take_shaped();
                let drawn_letters: usize = sketch
                    .shapes
                    .iter()
                    .filter_map(|shape| match shape {
                        Shape::Text { text, .. } => Some(text.chars().count()),
                        _ => None,
                    })
                    .sum();

                println!(
                    "long-field {total:>6} {label:>9}: shaped={shaped:>6} letters, drawn={drawn_letters:>4}, took={:>8.3} ms",
                    elapsed.as_secs_f64() * 1000.0
                );

                assert!(
                    shaped <= 2 * LONGEST_PIECE + 2,
                    "shaped {shaped} letters for {total} at {label}"
                );
                assert!(
                    drawn_letters <= 3 * LONGEST_PIECE,
                    "drew {drawn_letters} letters for {total} at {label}"
                );
            }
        }
    }

    #[test]
    fn a_cut_long_field_places_every_letter_where_shaping_the_whole_line_does() {
        use std::sync::Arc;

        use parking_lot::Mutex;
        use vde_core::LetterSpan;
        use vde_render::{Family, Fonts, Voice};
        use vde_widgets::{Measure, Rect, Ruler, Size, TextField, letters_in_a_field};

        struct RealFonts(Mutex<Fonts>);

        impl std::fmt::Debug for RealFonts {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("RealFonts")
            }
        }

        impl Ruler for RealFonts {
            fn width_of(&self, text: &str, _: Size, _: bool) -> f32 {
                let voice = Voice::of(Family::Interface, 13.0);

                self.0.lock().line(text, &voice).width
            }

            fn letter_spans(&self, text: &str, _: Size, _: bool) -> Option<Arc<[LetterSpan]>> {
                let voice = Voice::of(Family::Interface, 13.0);
                let line = self.0.lock().line(text, &voice);

                Some(line.letter_spans(text))
            }
        }

        let fonts = Arc::new(RealFonts(Mutex::new(Fonts::default())));
        let measure = Measure {
            ruler: Some(fonts.clone()),
            ..Measure::like(1.0, 8.0, 17.0)
        };
        let rect = Rect::new(0.0, 0.0, 50_000.0, 32.0);
        let voice = Voice::of(Family::Interface, 13.0);

        let cases = [
            (
                "latin kerning and ligatures",
                "AV To WA fi fl ffi office waffle ".repeat(60),
            ),
            (
                "combining accents",
                "cafe\u{0301} na\u{0308}ive re\u{0301}sume\u{0301} a\u{0300}\u{0323} ".repeat(50),
            ),
            (
                "zwj emoji",
                "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466} \u{1f469}\u{200d}\u{1f52c} \u{1f3f3}\u{fe0f}\u{200d}\u{1f308} "
                    .repeat(40),
            ),
            (
                "cjk",
                "日本語のテキスト入力と漢字かな交じり文のテスト。".repeat(35),
            ),
            (
                "mixed direction",
                "hello שלום 123 مرحبا world ".repeat(50),
            ),
        ];

        for (name, text) in cases {
            let mut field = TextField::with(&text);

            field.put_the_cursor(0, false);

            let (_, cut) = letters_in_a_field(&field, rect, &measure);
            let whole = fonts.0.lock().line(&text, &voice).letter_spans(&text);

            assert_eq!(cut.len(), whole.len(), "{name}: span count mismatch");

            for (nth, (a, b)) in cut.iter().zip(whole.iter()).enumerate() {
                assert_eq!(a.start, b.start, "{name} letter {nth} start");
                assert_eq!(a.end, b.end, "{name} letter {nth} end");
                assert_eq!(
                    a.is_leftward, b.is_leftward,
                    "{name} letter {nth} direction"
                );
                assert!(
                    (a.left - b.left).abs() < 0.05,
                    "{name} letter {nth} left: cut={} whole={}",
                    a.left,
                    b.left
                );
                assert!(
                    (a.right - b.right).abs() < 0.05,
                    "{name} letter {nth} right: cut={} whole={}",
                    a.right,
                    b.right
                );
            }
        }
    }

    #[test]
    fn a_right_aligned_large_line_places_the_cursor_selects_a_word_opens_its_menu_and_scrolls() {
        use std::{rc::Rc, sync::Arc};

        use parking_lot::Mutex;
        use vde_config::Settings;
        use vde_core::LetterSpan;
        use vde_render::{Family, Fonts, Voice, Writing};
        use vde_widgets::{Letters, Measure, Ruler, Shape, Size};

        use crate::{
            desk::Desk,
            element::{Element, Tone, TypedLine, Typing},
            extent::Extent,
            page::Field,
        };

        struct Proportional(Mutex<Fonts>);

        impl std::fmt::Debug for Proportional {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("Proportional")
            }
        }

        impl Proportional {
            fn pixels(size: Size) -> f32 {
                match size {
                    Size::OfASmallPicture => 7.3,
                    Size::OfAPicture => 10.5,
                    Size::Small | Size::Code => 12.0,
                    Size::Plain | Size::Fixed => 13.0,
                    Size::Heading => 14.5,
                    Size::Title => 16.0,
                    Size::Large => 20.0,
                    Size::Welcome => 24.0,
                    Size::Emoji => 23.0,
                    Size::Huge => 72.0,
                    Size::Display => 48.0,
                    Size::Clock => 37.0,
                }
            }
        }

        impl Ruler for Proportional {
            fn width_of(&self, text: &str, size: Size, is_bold: bool) -> f32 {
                let voice = Voice::of(Family::Interface, Self::pixels(size)).bold_if(is_bold);

                self.0.lock().line(text, &voice).width
            }

            fn letter_spans(
                &self,
                text: &str,
                size: Size,
                is_bold: bool,
            ) -> Option<Arc<[LetterSpan]>> {
                let voice = Voice::of(Family::Interface, Self::pixels(size)).bold_if(is_bold);
                let line = self.0.lock().line(text, &voice);

                Some(line.letter_spans(text))
            }
        }

        #[derive(Default)]
        struct RightLine {
            written: String,
        }

        impl App for RightLine {
            type Message = String;

            fn title(&self) -> String {
                "Line".to_owned()
            }

            fn view(&self) -> Element<String> {
                Element::TypedLine(Box::new(TypedLine {
                    typing: Typing {
                        key: "line".to_owned(),
                        text: self.written.clone(),
                        unless_typed: "Enter".to_owned(),
                        icon: None,
                        takes_the_keys: true,
                        is_wide: true,
                        selects: None,
                        typed: Rc::new(|text| text),
                        entered: None,
                    },
                    size: Size::Large,
                    is_bold: false,
                    tone: Tone::Plain,
                }))
            }

            fn update(&mut self, message: String, _: &mut Desk<String>) {
                self.written = message;
            }
        }

        for share in [1.0_f32, 1.5] {
            let mut fonts = Fonts::default();

            fonts.write_with(&Writing {
                share,
                ..Writing::default()
            });

            let mut metrics = |size: Size| {
                let m = fonts.metrics(&Voice::of(Family::Interface, Proportional::pixels(size)));

                Letters {
                    width: m.width,
                    height: m.height,
                    baseline: m.baseline,
                    capital: m.capital,
                }
            };

            let measure = Measure {
                scale: 1.0,
                small: metrics(Size::Small),
                plain: metrics(Size::Plain),
                large: metrics(Size::Large),
                fixed: metrics(Size::Fixed),
                code: metrics(Size::Code),
                ruler: Some(Arc::new(Proportional(Mutex::new(fonts)))),
            };
            let settings = Settings::default();

            let mut face = Face::new(RightLine::default(), &settings, Desk::default(), measure);

            face.is_still = true;
            face.fits(
                Extent {
                    width: 320,
                    height: 200,
                    ..face.extent
                },
                None,
            );
            face.settle(Instant::now());

            let sample = "1W1W1 12345";

            face.paste(sample, Instant::now());
            face.settle(Instant::now());

            let (whole, field, size) = face
                .page
                .targets
                .iter()
                .find_map(|target| match target.deed {
                    Deed::Type { field, size, .. } => Some((target.rect, field, size)),
                    _ => None,
                })
                .unwrap();

            assert_eq!(size, Size::Large);
            assert!((field.right() - whole.right()).abs() <= 1.0);
            assert!(field.x > whole.x);

            let sized = face.measure_for_the_page().as_plain(Size::Large, false);
            let spans = sized.letter_spans(sample);
            let y = field.y + field.height / 2.0;

            assert!(spans[1].right - spans[1].left > spans[0].right - spans[0].left);

            for boundary in [1usize, 2, 4] {
                let x = field.x + spans[boundary].left;

                point(&mut face, (x, y));
                hold(&mut face, 1000 * boundary as u32);
                let_go(&mut face);

                let Some(Field::Plain(written)) = face.fields.get("line") else {
                    panic!("missing field");
                };

                assert_eq!(
                    written.before_the_cursor(),
                    &sample[..boundary],
                    "share={share} boundary={boundary}"
                );
            }

            let word_x = field.x + (spans[7].left + spans[7].right) / 2.0;

            point(&mut face, (word_x, y));
            hold(&mut face, 10_000);
            let_go(&mut face);
            hold(&mut face, 10_100);
            let_go(&mut face);

            let Some(Field::Plain(written)) = face.fields.get("line") else {
                panic!("missing field");
            };

            assert_eq!(written.selected_text(), Some("12345"), "share={share}");

            point(&mut face, (word_x, y));
            face.point(
                Pointed::Pressed {
                    button: PointerButton::Right,
                    at: 20_000,
                },
                Instant::now(),
            );
            face.point(
                Pointed::Released {
                    button: PointerButton::Right,
                },
                Instant::now(),
            );
            face.settle(Instant::now());

            let items: Vec<String> = match &face.over {
                Some(Over::Menu(menu)) => menu.texts().map(str::to_owned).collect(),
                _ => Vec::new(),
            };

            assert_eq!(
                items,
                ["Undo", "Cut", "Copy", "Paste", "Select all"],
                "share={share}"
            );

            face.over = None;

            let long = "1234567890 + 9876543210 + 1111111111 + 2222222222";

            press(&mut face, Key::Letter('a'), Modifiers::CONTROL);
            face.paste(long, Instant::now());
            face.settle(Instant::now());

            let (whole, field) = face
                .page
                .targets
                .iter()
                .find_map(|target| match target.deed {
                    Deed::Type { field, .. } => Some((target.rect, field)),
                    _ => None,
                })
                .unwrap();

            assert!((field.width - whole.width).abs() <= 1.0, "share={share}");

            let accent = face.wear.accent_ink;
            let has_caret_at_end = face.shapes.iter().any(|shape| match shape {
                Shape::Fill { rect, tint, .. } => {
                    tint.colour == accent
                        && rect.width <= 4.0
                        && rect.right() >= whole.right() - 4.0
                        && rect.right() <= whole.right() + 1.0
                        && rect.y >= whole.y - 4.0
                        && rect.bottom() <= whole.bottom() + 4.0
                }

                _ => false,
            });
            let text_shape = face.shapes.iter().find_map(|shape| match shape {
                Shape::Text { x, text, size, .. } if &**text == long => Some((*x, *size)),
                _ => None,
            });

            assert!(has_caret_at_end, "caret missing at end for share={share}");

            let (text_x, drawn_size) = text_shape.expect("drawn long text");
            let total_w = face.measure_for_the_page().width_in(Size::Large, long);

            assert_eq!(drawn_size, Size::Large);
            assert!(
                text_x < whole.x,
                "long line should scroll left for share={share}"
            );
            assert!(
                text_x + total_w >= whole.right() - 6.0 && text_x + total_w <= whole.right() + 2.0,
                "end of long line should sit at right edge for share={share}: text_x={text_x} total_w={total_w} right={}",
                whole.right()
            );
        }
    }
}
