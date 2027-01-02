use jiff::civil::Date;
use vde_aloud::{Node, Role, State};
use vde_widgets::{Coming, Entrance, Glider, Ink, Rect, mixed, named};
use vde_words::common;

use super::{Deed, OVER_THE_MAIN_ONE, Pen};
use crate::{
    calendar::{A_WEEK, WEEKS, days_of},
    element::Calendar,
    heard::Label,
};

pub const TALL: f32 = 208.0;

const NAMES_OF_DAYS: f32 = 28.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_month(&mut self, calendar: &Calendar<M>, rect: Rect, who: u64) {
        const GLIDES_BY: f32 = 14.0;

        let wear = *self.on.wear;
        let month = calendar.month.first_of_month();
        let names = self.on.of(NAMES_OF_DAYS);
        let (wide, tall) = (
            rect.width / A_WEEK as f32,
            (rect.height - names) / WEEKS as f32,
        );

        let cell = |column: usize, row: usize| {
            Rect::new(
                rect.x + column as f32 * wide,
                rect.y + names + row as f32 * tall,
                wide,
                tall,
            )
        };
        let behind = self.behind;

        for (column, name) in calendar.dates.week().iter().enumerate() {
            let above = Rect {
                y: rect.y,
                height: names,
                ..cell(column, 0)
            };

            self.on
                .middle(above, name, Ink::of(wear.faint, behind).small());
        }

        let days: Vec<Date> = days_of(month, &calendar.dates).collect();
        let cells: Vec<Rect> = (0..days.len())
            .map(|at| cell(at % A_WEEK, at / A_WEEK))
            .collect();

        let turned_to = i32::from(month.year()) * 12 + i32::from(month.month());
        let by = self.on.of(GLIDES_BY);

        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            fades: false,
            reach: by,
            ..Coming::from(Entrance::Of(named(("days", &calendar.key))), (0.0, 0.0))
                .at((-turned_to as f32 * by, 0.0))
        });

        for (day, cell) in days.iter().zip(&cells) {
            self.draw_a_day(calendar, *day, *cell, who);
        }

        self.on.entered();

        let grid = Rect {
            y: rect.y + names,
            height: rect.height - names,
            ..rect
        };

        match &calendar.picked {
            Some(picked) => self.take_the_days(calendar, picked, (&days, &cells), grid, who),
            None => self.tell_of_the_days(calendar, (&days, &cells), grid, who),
        }

        if self.look.is_led_by_keys
            && self.look.focused == Some(who)
            && let Some(at) = days
                .iter()
                .position(|day| Some(*day) == calendar.chosen.or(Some(calendar.today)))
        {
            let round = round_within(cells[at]);

            self.on.ring(Glider::Ring, round, round.width / 2.0);
        }
    }

    fn draw_a_day(&mut self, calendar: &Calendar<M>, day: Date, cell: Rect, who: u64) {
        const POINTED: f32 = 0.07;
        const HELD: f32 = 0.13;
        const CHOSEN: f32 = 0.2;
        const AWAY: f32 = 2.0;

        let wear = *self.on.wear;
        let behind = self.behind;
        let round = round_within(cell);
        let radius = round.width / 2.0;

        let is_of_the_month = day.month() == calendar.month.month();
        let is_today = day == calendar.today;
        let is_chosen = calendar.chosen == Some(day);
        let is_pointed = calendar.picked.is_some() && self.is_pointed(cell);
        let is_held = is_pointed && self.look.held == Some(who);

        let mut ground = behind;

        if calendar.picked.is_some() {
            let over = mixed(behind, wear.text, POINTED);
            let pushed = mixed(behind, wear.text, HELD);
            let chosen = mixed(behind, wear.accent, CHOSEN);
            let key = (&calendar.key, day);

            self.on.glow(("day", key), round, over, radius, is_pointed);
            self.on
                .glow(("held day", key), round, pushed, radius, is_held);
            self.on.glow(
                ("chosen day", key),
                round,
                chosen,
                radius,
                is_chosen && !is_today,
            );

            if is_chosen {
                ground = chosen;
            } else if is_held {
                ground = pushed;
            } else if is_pointed {
                ground = over;
            }
        }

        let ink = if is_today {
            self.on.fill(round, wear.accent, radius);

            if calendar.picked.is_some() {
                let over = mixed(wear.accent, wear.on_accent, OVER_THE_MAIN_ONE);
                let touch = self.touch_of(who, cell);

                self.light_a_part((who, 0), round, (wear.accent, over), radius, touch);
            }

            if is_chosen {
                let away = self.on.of(AWAY);

                self.on.border(
                    round.inset(-away),
                    wear.accent_ink,
                    radius + away,
                    self.on.thin(),
                );
            }

            Ink::of(wear.on_accent, wear.accent).bold()
        } else if is_chosen {
            Ink::of(wear.accent_ink, ground).bold()
        } else if is_of_the_month {
            Ink::of(wear.text, ground)
        } else {
            Ink::of(wear.faint, ground)
        };

        self.on.middle(cell, &day.day().to_string(), ink);
    }

    fn take_the_days(
        &mut self,
        calendar: &Calendar<M>,
        picked: &crate::element::Turned<M, Date>,
        (days, cells): (&[Date], &[Rect]),
        grid: Rect,
        who: u64,
    ) {
        let names: Vec<String> = days
            .iter()
            .map(|day| calendar.dates.date_in_full(*day))
            .collect();

        self.call(who, || {
            Label::named(calendar.dates.month(calendar.month))
                .of_choices(names.iter().map(String::as_str))
        });
        self.target(
            who,
            grid,
            Deed::Days {
                days: days.to_vec(),
                parts: cells.to_vec(),
                chosen: calendar.chosen,
                today: calendar.today,
                picked: picked.clone(),
                entered: calendar.entered.clone(),
            },
            None,
        );
    }

    fn tell_of_the_days(
        &mut self,
        calendar: &Calendar<M>,
        (days, cells): (&[Date], &[Rect]),
        grid: Rect,
        who: u64,
    ) {
        if self.hearing.is_none() {
            return;
        }

        self.open_group(grid, || {
            Node::of(who, Role::Table).named(calendar.dates.month(calendar.month))
        });

        for (day, cell) in days.iter().zip(cells) {
            self.note(*cell, || {
                let mut node = Node::of(named((who, "day", *day)), Role::TableCell)
                    .named(calendar.dates.date_in_full(*day));

                if *day == calendar.today {
                    common::today().clone_into(&mut node.description);
                    node.states = node.states.with(State::Active);
                }

                node
            });
        }

        self.close_group();
    }
}

fn round_within(cell: Rect) -> Rect {
    let side = cell.width.min(cell.height * 14.0 / 15.0).round();

    Rect::new(
        cell.x + (cell.width - side) / 2.0,
        cell.y + (cell.height - side) / 2.0,
        side,
        side,
    )
}
