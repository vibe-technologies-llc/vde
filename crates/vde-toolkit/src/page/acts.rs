use vde_aloud::{Node, Role};
use vde_core::Rgb;
use vde_widgets::{Icon, Ink, Measure, Rect, Size, mixed, named};

use super::{Deed, OVER_THE_MAIN_ONE, Pen, RADIUS, pressed};
use crate::{
    element::{Tool, Tools},
    heard::Label,
    words,
};

const SIGN: f32 = 14.0;
const SIGN_ALONE: f32 = 16.0;
const CHEVRON: f32 = 12.0;
const SQUARE: f32 = 28.0;
const AFTER_THE_SIGN: f32 = 7.0;
const BESIDE_THE_MAIN_ONE: f32 = 12.0;
const BESIDE_THE_CHEVRON: f32 = 7.0;
const BESIDE_A_TOOL: f32 = 9.0;
const BETWEEN: f32 = 4.0;
const AFTER_THE_MAIN_ONE: f32 = 14.0;
const BETWEEN_GROUPS: f32 = 10.0;
const DIVIDER: f32 = 18.0;
const LEFT_WHEN_OFF: f32 = 0.45;

struct Worn {
    rest: Rgb,
    over: Rgb,
    ink: Rgb,
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_tools(&mut self, tools: &Tools<M>, rect: Rect, who: u64) {
        let between = self.on.of(BETWEEN);
        let square = self.on.of(SQUARE).round();
        let has_words = wide_of_the_tools(tools, self.on.measure) <= rect.width;
        let mut left = rect.x;

        if self.hearing.is_some() {
            self.open_group(rect, || Node::of(named((who, "toolbar")), Role::ToolBar));
        }

        if let Some(main) = &tools.main {
            left = self.draw_the_main_tool(main, Rect { x: left, ..rect }, named((who, "main")));
            left += self.on.of(AFTER_THE_MAIN_ONE);
        }

        for (place, group) in tools.groups.iter().enumerate() {
            if place > 0 {
                left += self.on.of(BETWEEN_GROUPS) - between;
                self.draw_what_parts_the_groups(Rect { x: left, ..rect });
                left += self.on.thin() + self.on.of(BETWEEN_GROUPS);
            }

            for (within, tool) in group.iter().enumerate() {
                let width = if has_words {
                    wide_of_a_tool(tool, self.on.measure)
                } else {
                    square
                };
                let at = Rect {
                    x: left.round(),
                    width,
                    ..rect
                };

                self.draw_a_tool(tool, at, has_words, named((who, place, within)));
                left += width + between;
            }
        }

        let taken = (square + between) * tools.at_the_end.len() as f32 - between;
        let mut left = rect.right() - taken;

        for (place, tool) in tools.at_the_end.iter().enumerate() {
            let at = Rect {
                x: left.round(),
                width: square,
                ..rect
            };

            self.draw_a_tool(tool, at, false, named((who, "end", place)));
            left += square + between;
        }

        if self.hearing.is_some() {
            self.close_group();
        }
    }

    fn draw_what_parts_the_groups(&mut self, rect: Rect) {
        let line = Rect {
            x: rect.x.round(),
            width: self.on.thin(),
            ..rect
        };
        let tall = self.on.of(DIVIDER).round();

        self.on
            .fill(line.centered(line.width, tall), self.on.wear.line, 0.0);
    }

    fn draw_the_main_tool(&mut self, tool: &Tool<M>, rect: Rect, who: u64) -> f32 {
        let wear = *self.on.wear;
        let worn = if tool.means.is_some() {
            Worn {
                rest: wear.accent,
                over: mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE),
                ink: wear.on_accent,
            }
        } else {
            let off = mixed(self.behind, wear.accent, LEFT_WHEN_OFF);

            Worn {
                rest: off,
                over: off,
                ink: mixed(self.behind, wear.on_accent, LEFT_WHEN_OFF),
            }
        };
        let gap = self.on.thin();
        let (act, menu) = widths_of_the_main_tool(tool, self.on.measure);
        let first = Rect { width: act, ..rect };

        let second = Rect {
            x: first.right() + gap,
            width: menu,
            ..rect
        };
        let whole = Rect {
            width: if menu > 0.0 { act + gap + menu } else { act },
            ..rect
        };
        let of_the_menu = named((who, "menu"));

        if menu > 0.0 {
            let (deed, menu) = match tool.means {
                Some(_) => (Deed::OpenTheMenu, tool.menu.clone()),
                None => (Deed::Nothing, None),
            };

            self.call(of_the_menu, || Label::named(words::more()));
            self.target(of_the_menu, self.above_its_menu(whole), deed, menu);
        }

        for (who, part) in [(who, first), (of_the_menu, second)] {
            if part.width > 0.0 {
                self.draw_half_of_the_main_tool((&worn, tool.means.is_some()), part, whole, who);
            }
        }

        let sign = Rect {
            x: first.x + self.on.of(BESIDE_THE_MAIN_ONE),
            width: self.on.of(SIGN),
            ..first
        };
        let words_from = sign.right() + self.on.of(AFTER_THE_SIGN);
        let name = Rect {
            x: words_from,
            width: (first.right() - words_from).max(0.0),
            ..first
        };
        let written = Ink::of(worn.ink, worn.rest).bold();

        self.on
            .icon_within(sign, SIGN, tool.icon, worn.ink, worn.rest);
        self.on.left(name, &tool.text, written);

        if menu > 0.0 {
            self.on
                .icon_within(second, CHEVRON, Icon::Down, worn.ink, worn.rest);
            self.ring(of_the_menu, second);
        }

        self.call(who, || Label::named(tool.text.as_str()));
        self.target(
            who,
            first,
            tool.means.clone().map_or(Deed::Nothing, Deed::Say),
            tool.menu.clone().filter(|_| tool.means.is_some()),
        );
        self.tell_of_a_tool(tool, true);
        self.ring(who, first);
        whole.right()
    }

    fn draw_half_of_the_main_tool(
        &mut self,
        (worn, can_be_pressed): (&Worn, bool),
        part: Rect,
        whole: Rect,
        who: u64,
    ) {
        let radius = self.on.of(RADIUS);
        let is_pointed = can_be_pressed && self.is_pointed(part);
        let is_held = is_pointed && self.look.held == Some(who);
        let outer = self.on.clip_within(part);

        self.on.fill(whole, worn.rest, radius);
        self.on
            .glow(("tool", who), whole, worn.over, radius, is_pointed);
        self.press(who, whole, (worn.rest, worn.over), radius, is_held);
        self.on.clip_to(outer);
    }

    fn draw_a_tool(&mut self, tool: &Tool<M>, rect: Rect, has_words: bool, who: u64) {
        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let deed = deed_of_a_tool(tool);
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let is_pointed = can_be_pressed && self.is_pointed(rect);
        let is_held = is_pointed && self.look.held == Some(who);

        let rest = if has_words { wear.text } else { wear.faint };
        let ink = match (can_be_pressed, is_pointed) {
            (true, true) => wear.text,
            (true, false) => rest,
            (false, _) => wear.off,
        };
        let behind = if is_held {
            pressed(wear.raised, &wear)
        } else if is_pointed {
            wear.raised
        } else {
            self.behind
        };

        self.on
            .glow(("tool", who), rect, wear.raised, radius, is_pointed);
        self.press(who, rect, (wear.raised, wear.raised), radius, is_held);

        let is_cut = if has_words {
            let sign = Rect {
                x: rect.x + self.on.of(BESIDE_A_TOOL),
                width: self.on.of(SIGN),
                ..rect
            };
            let from = sign.right() + self.on.of(AFTER_THE_SIGN);
            let name = Rect {
                x: from,
                width: (rect.right() - from).max(0.0),
                ..rect
            };

            self.draw_a_sign_that_answers(who, sign, (tool.icon, SIGN), (ink, behind), is_held);
            self.on.left(name, &tool.text, Ink::of(ink, behind));
            self.on.measure.width_of(&tool.text) > name.width
        } else {
            self.draw_a_sign_that_answers(
                who,
                rect,
                (tool.icon, SIGN_ALONE),
                (ink, behind),
                is_held,
            );
            false
        };

        self.ring(who, rect);
        self.call(who, || Label::named(tool.text.as_str()));

        let owned = if matches!(deed, Deed::OpenTheMenu) {
            self.above_its_menu(rect)
        } else {
            rect
        };

        self.target(who, owned, deed, tool.menu.clone());
        self.tell_of_a_tool(tool, has_words && !is_cut);
    }

    fn above_its_menu(&self, rect: Rect) -> Rect {
        const BEFORE_THE_MENU: f32 = 4.0;

        Rect {
            height: rect.height + self.on.of(BEFORE_THE_MENU),
            ..rect
        }
    }

    fn tell_of_a_tool(&mut self, tool: &Tool<M>, has_words: bool) {
        let told = match (tool.told.is_empty(), has_words) {
            (false, _) => Some(tool.told.clone()),
            (true, false) => Some(tool.text.clone()),
            (true, true) => None,
        };

        if let Some(target) = self.targets.last_mut() {
            target.told = told;
        }
    }
}

fn deed_of_a_tool<M: Clone + 'static>(tool: &Tool<M>) -> Deed<M> {
    match (&tool.means, &tool.menu) {
        (Some(means), _) => Deed::Say(means.clone()),
        (None, Some(_)) => Deed::OpenTheMenu,
        (None, None) => Deed::Nothing,
    }
}

fn widths_of_the_main_tool<M>(tool: &Tool<M>, measure: &Measure) -> (f32, f32) {
    let words = measure.width_as(Size::Plain, true, &tool.text).ceil();
    let around = measure.of(2.0 * BESIDE_THE_MAIN_ONE + SIGN + AFTER_THE_SIGN);
    let menu = match tool.menu {
        Some(_) => measure.of(2.0 * BESIDE_THE_CHEVRON + CHEVRON).round(),
        None => 0.0,
    };

    ((words + around).round(), menu)
}

fn wide_of_a_tool<M>(tool: &Tool<M>, measure: &Measure) -> f32 {
    let around = measure.of(2.0 * BESIDE_A_TOOL + SIGN + AFTER_THE_SIGN);

    (measure.width_of(&tool.text).ceil() + around).round()
}

fn wide_of_the_tools<M>(tools: &Tools<M>, measure: &Measure) -> f32 {
    let main = tools.main.as_ref().map_or(0.0, |tool| {
        let (act, menu) = widths_of_the_main_tool(tool, measure);

        act + menu + measure.of(AFTER_THE_MAIN_ONE)
    });
    let named: f32 = tools
        .groups
        .iter()
        .flatten()
        .map(|tool| wide_of_a_tool(tool, measure) + measure.of(BETWEEN))
        .sum();
    let parted = tools.groups.len().saturating_sub(1) as f32 * measure.of(2.0 * BETWEEN_GROUPS);
    let ends = tools.at_the_end.len() as f32 * measure.of(SQUARE + BETWEEN);

    main + named + parted + ends
}
