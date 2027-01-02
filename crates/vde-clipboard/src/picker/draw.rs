use vde_core::Rgb;
use vde_emoji::Group;
use vde_toolkit::{
    theme::mixed,
    widgets::{Along, Coming, Entrance, Glider, Icon, Ink, Rect, Size, Sketch, named},
};

use super::{
    Part, Picker, Toning, choices,
    layout::{Laid, TonesLaid},
    shown::{Cell, Line, Tab},
};
use crate::{
    draw::{
        Colours, draw_a_hollow, draw_the_card, draw_the_search, measured_by, name_of_a_group_in,
    },
    layout::{AROUND, INSIDE_A_ROW, end_of, larger},
    words,
};

const ROUND: f32 = 8.0;

impl Tab {
    const fn icon(self) -> Icon {
        match self {
            Self::Recent => Icon::History,
            Self::Symbols => Icon::Function,
            Self::Letters => Icon::Font,

            Self::Emoji(group) => match group {
                Group::People => Icon::Hand,
                Group::Animals => Icon::Paw,
                Group::Food => Icon::Meal,
                Group::Travel => Icon::Globe,
                Group::Activities => Icon::Ball,
                Group::Objects => Icon::Bulb,
                Group::Symbols => Icon::Heart,
                Group::Flags => Icon::Flag,
                _ => Icon::Smiley,
            },
        }
    }
}

impl Picker {
    pub fn draw(&self, whole: Rect, on: &mut Sketch<'_>) {
        let measure = larger(on.measure, self.grows);

        measured_by(&measure, on, |on| self.draw_it_all(whole, on));
    }

    fn draw_it_all(&self, whole: Rect, on: &mut Sketch<'_>) {
        let laid = self.laid_by(whole, on.measure);
        let colours = Colours::of(on.wear);
        let thin = on.thin();

        draw_the_card(laid.card, colours, on);
        self.draw_the_field(&laid, colours, on);

        let below_the_strip = laid.view.y - thin;

        for y in [Some(below_the_strip), laid.foot.map(|foot| foot.y)]
            .into_iter()
            .flatten()
        {
            on.fill(
                Rect::new(laid.card.x, y, laid.card.width, thin),
                colours.edge,
                0.0,
            );
        }

        self.draw_the_tabs(&laid, colours, on);

        if let Some(foot) = laid.foot {
            self.draw_the_grid(&laid, colours, on);
            self.draw_the_foot(foot, colours, on);
        } else {
            draw_a_hollow(
                laid.view,
                Icon::Smiley,
                words::nothing_found(),
                &[words::try_another_word()],
                colours,
                on,
            );
        }

        if let (Some(toning), Some(tones)) = (&self.toning, &laid.tones) {
            self.draw_the_tones(toning, tones, colours, on);
        }

        on.entered();
    }

    fn draw_the_field(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        let end = end_of(laid.field, on.measure);

        draw_the_search(&self.field, laid.field, end, colours, on);

        if let Some(cross) = laid.end_of_the_field {
            let part = Some(Part::EndOfTheField);
            let ground = colours.lit(colours.raised, self.pointed == part, self.pressed == part);
            let radius = on.of(6.0);

            if ground != colours.raised {
                on.fill(cross, ground, radius);
            }

            on.icon_within(cross, 14.0, Icon::Close, colours.mute, ground);
        }
    }

    fn draw_the_tabs(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        const SIDE: f32 = 17.0;
        const INSIDE: f32 = 4.0;
        const LINE: f32 = 2.0;
        const PRESSED: f32 = 28.0;

        let now = self.tab();

        for (place, (tab, rect)) in Tab::ALL.into_iter().zip(&laid.tabs).enumerate() {
            let is_now = now == Some(place);
            let part = Some(Part::Tab(place));
            let lit = rect.centered(rect.width, on.of(PRESSED));

            let behind = colours.lit(
                colours.card,
                !is_now && self.pointed == part,
                !is_now && self.pressed == part,
            );
            let ink = if is_now {
                on.wear.accent_ink
            } else {
                colours.mute
            };
            let radius = on.of(7.0);

            if behind != colours.card {
                on.fill(lit, behind, radius);
            }

            on.icon_within(*rect, SIDE, tab.icon(), ink, behind);
        }

        if let Some(chosen) = now.and_then(|now| laid.tabs.get(now)) {
            let (inside, line) = (on.of(INSIDE), on.of(LINE));
            let accent = on.wear.accent_ink;

            on.gliding(
                Glider::Of(named("tab of the picker")),
                Along::Across,
                Rect::new(
                    chosen.x + inside,
                    laid.strip.bottom() - line,
                    chosen.width - 2.0 * inside,
                    line,
                ),
                accent,
                line / 2.0,
            );
        }
    }

    fn draw_the_grid(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        let outer = on.clip_within(laid.view);
        let shown = self.shown();
        let at = (0.0, -on.of(laid.scrolled));
        let who = named(("emoji", self.found.is_some()));

        on.come(Coming {
            at,
            fades: false,
            is_there: true,
            is_held: !self.glides,
            reach: laid.view.height,
            ..Coming::from(Entrance::Of(who), (0.0, 0.0))
        });

        for (line, rect) in &laid.headings {
            if let Line::Heading(name) = &shown.lines[*line].line {
                let within = name_of_a_group_in(*rect, on);
                let ink = Ink::of(colours.mute, colours.card).small().bold();

                on.left(within, name, ink);
            }
        }

        for (letter, rect) in &laid.letters {
            let ink = Ink::of(colours.mute, colours.card).small().bold();

            on.middle(*rect, &letter.to_string(), ink);
        }

        for (at, rect) in &laid.cells {
            self.draw_a_cell(*at, *rect, colours, on);
        }

        on.entered();

        on.clip_to(outer);

        let is_held = self.pressed == Some(Part::Lane);

        if !(self.is_scrolled_by_hand || is_held || self.pointed == Some(Part::Lane)) {
            return;
        }

        let (scrolled, most) = (on.of(laid.scrolled), on.of(laid.most));

        on.enter(Entrance::Of(named("the bar of the picker")), (0.0, 0.0));

        on.scrolled("emoji", laid.view, (scrolled, most), is_held);
        on.entered();
    }

    fn draw_a_cell(&self, at: usize, rect: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let cell = &self.shown().cells[at];
        let part = Some(Part::Cell(at));
        let radius = on.of(ROUND);

        let rest = if at == self.chosen {
            colours.chosen
        } else {
            colours.card
        };
        let behind = colours.lit(
            rest,
            self.toning.is_none() && self.pointed == part,
            self.pressed == part,
        );

        if behind != colours.card {
            on.fill(rect, behind, radius);
        }

        let ink = Ink::of(colours.ink, behind).sized(Size::Emoji);

        on.middle(rect, &cell.as_a_picture(&cell.text), ink);
    }

    fn draw_the_foot(&self, foot: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let aside = on.of(AROUND + INSIDE_A_ROW);
        let within = Rect {
            x: foot.x + aside,
            width: foot.width - 2.0 * aside,
            ..foot
        };
        let gathered: String = self
            .gathered
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();

        let told = [gathered, self.named().map(begun_large).unwrap_or_default()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("  ");

        on.left(within, &told, Ink::of(colours.ink, colours.card));
    }

    fn draw_the_tones(
        &self,
        toning: &Toning,
        laid: &TonesLaid,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let Some(cell) = self.shown().cells.get(toning.cell) else {
            return;
        };
        let (radius, inner, accent) = (on.of(10.0), on.of(ROUND), on.wear.accent);

        on.enter(Entrance::Of(named(("tones", toning.cell))), (0.0, 6.0));
        on.card(laid.card, colours.raised, radius);

        for (tone, (choice, rect)) in choices(cell.takes).iter().zip(&laid.tones).enumerate() {
            let is_chosen = tone == toning.chosen;
            let part = Some(Part::Tone(tone));

            let rest = if is_chosen {
                mixed(colours.raised, accent, 0.19)
            } else {
                colours.raised
            };
            let behind = colours.lit(rest, self.pointed == part, self.pressed == part);

            if behind != colours.raised {
                on.fill(*rect, behind, inner);
            }

            let ink = Ink::of(colours.ink, behind).sized(Size::Emoji);

            on.middle(*rect, &self.in_tones(cell, choice.tones), ink);
        }

        self.draw_the_switch(toning, laid.switch, colours, on);
        on.entered();
    }

    fn draw_the_switch(&self, toning: &Toning, rect: Rect, colours: Colours, on: &mut Sketch<'_>) {
        const WIDE: f32 = 32.0;
        const TALL: f32 = 18.0;
        const KNOB: f32 = 12.0;

        let line = Rect {
            height: on.thin(),
            ..rect
        };
        let within = Rect {
            x: rect.x + on.of(10.0),
            width: rect.width - on.of(10.0 + 6.0),
            ..rect
        };
        let track = Rect::new(
            within.right() - on.of(WIDE),
            (rect.y + (rect.height - on.of(TALL)) / 2.0).round(),
            on.of(WIDE),
            on.of(TALL),
        );
        let (ground, ink): (Rgb, Rgb) = if toning.is_for_every {
            (on.wear.accent, on.wear.on_accent)
        } else {
            (colours.lifted, colours.mute)
        };
        let aside = (track.height - on.of(KNOB)) / 2.0;

        let knob = Rect::new(
            if toning.is_for_every {
                track.right() - aside - on.of(KNOB)
            } else {
                track.x + aside
            },
            track.y + aside,
            on.of(KNOB),
            on.of(KNOB),
        );

        on.fill(line, colours.edge, 0.0);
        on.left(
            within,
            words::use_for_every_emoji(),
            Ink::of(colours.ink, colours.raised),
        );
        on.fill(track, ground, track.height / 2.0);
        on.fill(knob, ink, knob.height / 2.0);

        if toning.is_on_the_switch {
            on.ring(Glider::Ring, track, track.height / 2.0);
        }
    }
}

fn begun_large(cell: &Cell) -> String {
    let mut letters = cell.name.chars();

    let first = letters.next().into_iter().flat_map(char::to_uppercase);

    if cell.name.chars().nth(1).is_some_and(char::is_whitespace) {
        cell.name.to_owned()
    } else {
        first.chain(letters).collect()
    }
}
