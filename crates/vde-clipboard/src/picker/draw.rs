use vde_core::Rgb;
use vde_emoji::Group;
use vde_toolkit::{
    theme::mixed,
    widgets::{
        Along, Coming, Entrance, Glider, Icon, Ink, Moving, Rect, Size, Sketch, Tint, draw_field,
        named,
    },
};
use vde_words::common;

use super::{
    Part, Picker, Toning, choices,
    layout::{Laid, TonesLaid},
    shown::{Cell, Line, Tab},
};
use crate::{
    draw::Colours,
    words,
};

const HEADING_INSIDE: f32 = 8.0;

impl Tab {
    const fn icon(self) -> Option<Icon> {
        match self {
            Self::Emoji(group) => Some(match group {
                Group::People => Icon::Hand,
                Group::Animals => Icon::Paw,
                Group::Food => Icon::Meal,
                Group::Travel => Icon::Airplane,
                Group::Activities => Icon::Ball,
                Group::Objects => Icon::Bulb,
                Group::Symbols => Icon::Heart,
                Group::Flags => Icon::Flag,
                _ => Icon::Smiley,
            }),
            Self::Symbols | Self::Letters => None,
        }
    }
}

impl Picker {
    pub fn draw(&self, whole: Rect, on: &mut Sketch<'_>) {
        let laid = self.laid(whole, on.measure);
        let colours = Colours::of(on.wear);
        let radius = on.of(12.0);
        let thin = on.thin();
        let reach = on.of(30.0);

        on.come(Coming {
            is_there: true,
            ..Coming::from(Entrance::Palette, (0.0, 0.0))
        });
        on.moving(Moving::Card {
            who: Glider::Palette,
            along: Along::Down,
            rect: laid.card,
            tint: Tint::solid(colours.card),
            edge: colours.edge,
            radius,
            width: thin,
            reach,
        });
        on.moving(Moving::ClipTo(Glider::Palette));

        self.draw_the_field(&laid, colours, on);
        self.draw_the_tabs(&laid, colours, on);

        for y in [laid.view.y - thin, laid.foot.y] {
            on.fill(
                Rect::new(laid.card.x, y, laid.card.width, thin),
                colours.edge,
                0.0,
            );
        }

        if self.shown().cells.is_empty() {
            draw_nothing_found(laid.view, colours, on);
        } else {
            self.draw_the_grid(&laid, colours, on);
        }

        self.draw_the_foot(&laid, colours, on);

        if let (Some(toning), Some(tones)) = (&self.toning, &laid.tones) {
            self.draw_the_tones(toning, tones, colours, on);
        }

        on.entered();
    }

    fn draw_the_field(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        let (accent, radius, thin) = (on.wear.accent, on.of(8.0), on.thin());
        let field = laid.field;
        let sign = Rect::new(field.x + on.of(9.0), field.y, on.of(15.0), field.height);
        let typed = Rect {
            x: field.x + on.of(34.0),
            width: field.width - on.of(34.0 + 9.0),
            ..field
        };

        on.fill(field, colours.raised, radius);
        on.border(field, accent, radius, thin);
        on.icon_within(sign, 15.0, Icon::Search, colours.mute, colours.raised);
        draw_field(
            &self.field,
            typed,
            words::type_to_search(),
            true,
            colours.raised,
            on,
        );
    }

    fn draw_the_tabs(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        let radius = on.of(7.0);
        let now = self.tab();

        on.fill(laid.parting, colours.edge, 0.0);

        if let Some(chosen) = now.and_then(|now| laid.tabs.get(now)) {
            on.gliding(
                Glider::Of(named("tab of the picker")),
                Along::Across,
                *chosen,
                colours.chosen,
                radius,
            );
        }

        for (place, (tab, rect)) in Tab::ALL.into_iter().zip(&laid.tabs).enumerate() {
            let is_now = now == Some(place);
            let is_pointed = self.pointed == Some(Part::Tab(place));

            let behind = if is_now {
                colours.chosen
            } else if is_pointed {
                colours.lifted
            } else {
                colours.card
            };
            let ink = if is_now {
                on.wear.accent_ink
            } else if is_pointed {
                colours.ink
            } else {
                colours.mute
            };

            if is_pointed && !is_now {
                on.fill(*rect, behind, radius);
            }

            match tab.icon() {
                Some(icon) => on.icon_within(*rect, 16.0, icon, ink, behind),
                None if tab == Tab::Symbols => on.middle(*rect, "Ω", Ink::of(ink, behind)),
                None => on.middle(*rect, "é", Ink::of(ink, behind)),
            }
        }
    }

    fn draw_the_grid(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        let outer = on.clip_within(laid.view);
        let shown = self.shown();
        let at = (0.0, -on.of(laid.scrolled * self.grows));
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
                let within = Rect {
                    x: rect.x + on.of(HEADING_INSIDE),
                    y: rect.y + on.of(3.0),
                    width: rect.width - on.of(2.0 * HEADING_INSIDE),
                    ..*rect
                };
                let ink = Ink::of(colours.mute, colours.card).small().bold();

                on.left(within, name, ink);
            }
        }

        for (letter, rect) in &laid.letters {
            let ink = Ink::of(colours.mute, colours.card).small().bold();

            on.middle(*rect, &letter.to_string(), ink);
        }

        for (at, rect) in &laid.cells {
            let numbered = laid
                .is_numbered
                .filter(|end| at < end)
                .map(|_| (at + 1).to_string());

            self.draw_a_cell(*at, *rect, numbered.as_deref(), colours, on);
        }

        on.entered();

        let (scrolled, most) = (
            on.of(laid.scrolled * self.grows),
            on.of(laid.most * self.grows),
        );

        on.scrolled(
            "emoji",
            laid.view,
            (scrolled, most),
            self.pressed == Some(Part::Lane),
        );
        on.clip_to(outer);
    }

    fn draw_a_cell(
        &self,
        at: usize,
        rect: Rect,
        numbered: Option<&str>,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        const TALL_OF_A_NUMBER: f32 = 14.0;

        let cell = &self.shown().cells[at];
        let radius = on.of(8.0);
        let is_pointed = self.toning.is_none() && self.pointed == Some(Part::Cell(at));
        let behind = if at == self.chosen {
            colours.chosen
        } else if is_pointed {
            colours.lifted
        } else {
            colours.card
        };

        if behind != colours.card {
            on.fill(rect, behind, radius);
        }

        let below = numbered.map_or(0.0, |_| on.of(TALL_OF_A_NUMBER * self.grows));
        let glyph = Rect {
            height: rect.height - below,
            ..rect
        };

        on.middle(
            glyph,
            &cell.text,
            Ink::of(colours.ink, behind).sized(Size::Large),
        );

        if let Some(number) = numbered {
            let place = Rect {
                y: glyph.bottom() - on.of(2.0),
                height: below,
                ..rect
            };

            on.middle(
                place,
                number,
                Ink::of(colours.mute, behind).sized(Size::Code),
            );
        }
    }

    fn draw_the_foot(&self, laid: &Laid, colours: Colours, on: &mut Sketch<'_>) {
        const AT_THE_SIDES: f32 = 16.0;
        const BETWEEN: f32 = 5.0;

        let within = Rect {
            x: laid.foot.x + on.of(AT_THE_SIDES),
            width: laid.foot.width - on.of(AT_THE_SIDES + 10.0),
            ..laid.foot
        };
        let named = self.named();
        let (keys, does): (&[&str], &str) = match named {
            None => (&["Esc"], common::close()),
            Some(cell) if cell.capital.is_some() => (&["Shift", "Enter"], words::capital()),
            Some(_) if self.pastes.is_none() => (&["Enter"], common::copy()),
            Some(_) => (&["Enter"], words::insert()),
        };
        let small = Ink::of(colours.mute, colours.card).small();
        let said = on.measure.width_in(Size::Small, does).ceil();

        let wide: f32 = keys
            .iter()
            .map(|key| key_wide(key, on) + on.of(BETWEEN))
            .sum::<f32>()
            + said;
        let mut left = within.right() - wide;

        let name = Rect {
            width: (left - within.x - on.of(8.0)).max(0.0),
            ..within
        };

        for key in keys {
            left = draw_a_key(key, (left, within), colours, on) + on.of(BETWEEN);
        }

        on.right(within, does, small);

        if let Some(cell) = named {
            let gathered: String = self
                .gathered
                .iter()
                .map(|(text, _)| text.as_str())
                .collect();
            let told = [gathered, begun_large(cell)]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("  ");

            on.left(name, &told, Ink::of(colours.ink, colours.card).bold());
        }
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
        let (radius, inner, accent) = (on.of(10.0), on.of(8.0), on.wear.accent);

        on.enter(Entrance::Of(named(("tones", toning.cell))), (0.0, 6.0));
        on.card(laid.card, colours.raised, radius);

        for (tone, (choice, rect)) in choices(cell.takes).iter().zip(&laid.tones).enumerate() {
            let is_chosen = tone == toning.chosen;
            let is_pointed = self.pointed == Some(Part::Tone(tone));

            let behind = if is_chosen {
                mixed(colours.raised, accent, 0.22)
            } else if is_pointed {
                mixed(colours.raised, colours.ink, 0.08)
            } else {
                colours.raised
            };

            if behind != colours.raised {
                on.fill(*rect, behind, inner);
            }

            let ink = Ink::of(colours.ink, behind).sized(Size::Large);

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
            y: rect.y - on.thin(),
            height: on.thin(),
            ..rect
        };
        let within = Rect {
            x: rect.x + on.of(12.0),
            width: rect.width - on.of(24.0),
            ..rect
        };
        let track = Rect::new(
            within.right() - on.of(WIDE),
            (rect.y + (rect.height - on.of(TALL)) / 2.0).round(),
            on.of(WIDE),
            on.of(TALL),
        );
        let ground: Rgb = if toning.is_for_every {
            on.wear.accent
        } else {
            on.wear.off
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
        on.fill(knob, colours.raised, knob.height / 2.0);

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

fn draw_nothing_found(view: Rect, colours: Colours, on: &mut Sketch<'_>) {
    const SIGN: f32 = 28.0;
    const MOST_LINES: usize = 3;

    let middle = view.y + view.height / 2.0;
    let line = |top: f32, tall: f32| Rect {
        y: middle + top,
        height: tall,
        ..view
    };
    let across = view.width - on.of(80.0);
    let tall = on.measure.small.height;
    let told = on
        .measure
        .wrapped(Size::Small, words::try_another_word(), across, MOST_LINES);

    on.icon_within(
        line(-on.of(58.0), on.of(32.0)),
        SIGN,
        Icon::Search,
        colours.mute,
        colours.card,
    );
    on.middle(
        line(-on.of(16.0), on.of(20.0)),
        words::nothing_found(),
        Ink::of(colours.ink, colours.card).bold(),
    );

    for (place, said) in told.iter().enumerate() {
        on.middle(
            line(on.of(10.0) + tall * place as f32, tall),
            said,
            Ink::of(colours.mute, colours.card).small(),
        );
    }
}

fn key_wide(key: &str, on: &Sketch<'_>) -> f32 {
    (on.measure.width_in(Size::Code, key).ceil() + on.of(8.0)).max(on.of(18.0))
}

fn draw_a_key(
    key: &str,
    (x, within): (f32, Rect),
    colours: Colours,
    on: &mut Sketch<'_>,
) -> f32 {
    let wide = key_wide(key, on);
    let tall = on.of(18.0);

    let cap = Rect::new(
        x.round(),
        (within.y + (within.height - tall) / 2.0).round(),
        wide,
        tall,
    );
    let radius = on.of(5.0);

    on.fill(cap, colours.lifted, radius);
    on.middle(
        cap,
        key,
        Ink::of(colours.mute, colours.lifted).sized(Size::Code),
    );
    cap.right()
}
