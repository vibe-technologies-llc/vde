use std::{rc::Rc, time::Instant};

use jiff::civil::{Date, date};
use vde_aloud::{Node, Role, State};
use vde_core::{Key, Modifiers};
use vde_dates::Dates;
use vde_wayland::{Pointed, PointerButton};

use super::{face, found, point, press};
use crate::{
    app::App,
    desk::Desk,
    element::{Calendar, Element},
    face::Face,
    page::Deed,
};

struct Diary {
    month: Date,
    chosen: Date,
    entered: u8,
    is_picking: bool,
}

#[derive(Clone)]
enum Message {
    Turned(i32),
    Picked(Date),
    Entered,
}

impl App for Diary {
    type Message = Message;

    fn title(&self) -> String {
        "Diary".to_owned()
    }

    fn view(&self) -> Element<Message> {
        let picked = self
            .is_picking
            .then(|| Rc::new(Message::Picked) as Rc<dyn Fn(Date) -> Message>);

        Element::calendar(Calendar {
            key: "diary".to_owned(),
            month: self.month,
            today: date(2027, 1, 1),
            chosen: self.is_picking.then_some(self.chosen),
            dates: Dates::default(),
            turned: Rc::new(Message::Turned),
            picked,
            entered: Some(Message::Entered),
        })
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Turned(months) => {
                use jiff::ToSpan;

                self.month = self.month.checked_add(months.months()).unwrap();
            }

            Message::Picked(day) => {
                self.chosen = day;
                self.month = day.first_of_month();
            }

            Message::Entered => self.entered += 1,
        }
    }
}

fn diary() -> Face<Diary> {
    face(Diary {
        month: date(2027, 1, 1),
        chosen: date(2027, 1, 14),
        entered: 0,
        is_picking: true,
    })
}

fn reach_the_days(face: &mut Face<Diary>) {
    let days = face
        .page
        .targets
        .iter()
        .find(|target| matches!(target.deed, Deed::Days { .. }))
        .map(|target| target.who);

    for _ in 0..8 {
        if face.focused == days {
            return;
        }

        press(face, Key::Tab, Modifiers::NONE);
    }

    panic!("the days are not reached by Tab");
}

#[test]
fn the_keys_go_by_days_weeks_months_and_to_the_ends_of_a_week() {
    let mut face = diary();

    reach_the_days(&mut face);

    let after = |face: &mut Face<Diary>, key, held| {
        press(face, key, held);
        face.app.chosen
    };

    assert_eq!(
        after(&mut face, Key::Right, Modifiers::NONE),
        date(2027, 1, 15)
    );
    assert_eq!(
        after(&mut face, Key::Down, Modifiers::NONE),
        date(2027, 1, 22)
    );
    assert_eq!(
        after(&mut face, Key::Left, Modifiers::NONE),
        date(2027, 1, 21)
    );
    assert_eq!(
        after(&mut face, Key::Up, Modifiers::NONE),
        date(2027, 1, 14)
    );
    assert_eq!(
        after(&mut face, Key::Home, Modifiers::NONE),
        date(2027, 1, 11)
    );
    assert_eq!(
        after(&mut face, Key::End, Modifiers::NONE),
        date(2027, 1, 17)
    );
    assert_eq!(
        after(&mut face, Key::PageDown, Modifiers::NONE),
        date(2027, 2, 17)
    );
    assert_eq!(face.app.month, date(2027, 2, 1));
    assert_eq!(
        after(&mut face, Key::PageUp, Modifiers::SHIFT),
        date(2026, 2, 17)
    );

    press(&mut face, Key::Enter, Modifiers::NONE);

    assert_eq!(face.app.entered, 1);
}

#[test]
fn a_press_on_a_day_of_the_month_beside_chooses_it_and_shows_that_month() {
    let mut face = diary();

    let (parts, days) = face
        .page
        .targets
        .iter()
        .find_map(|target| match &target.deed {
            Deed::Days { parts, days, .. } => Some((parts.clone(), days.clone())),
            _ => None,
        })
        .unwrap();

    let last = parts[days.len() - 1];

    point(
        &mut face,
        (last.x + last.width / 2.0, last.y + last.height / 2.0),
    );
    face.point(
        Pointed::Pressed {
            button: PointerButton::Left,
            at: 0,
        },
        Instant::now(),
    );
    face.point(
        Pointed::Released {
            button: PointerButton::Left,
        },
        Instant::now(),
    );
    face.settle(Instant::now());

    assert_eq!(face.app.chosen, days[41]);
    assert_eq!(face.app.month, date(2027, 2, 1));
    assert_eq!(face.app.entered, 1);
}

#[test]
fn every_day_is_told_by_its_whole_date_whether_it_can_be_chosen_or_not() {
    for is_picking in [true, false] {
        let mut face = face(Diary {
            month: date(2027, 1, 1),
            chosen: date(2027, 1, 14),
            entered: 0,
            is_picking,
        });

        let days = found(&mut face, |node: &Node| node.role == Role::TableCell);
        let chosen: Vec<&Node> = days
            .iter()
            .filter(|node| node.states.has(State::Selected))
            .collect();

        assert_eq!(days.len(), 42);
        assert!(days[4].name.contains("January"), "{}", days[4].name);
        assert_eq!(days[4].description, "Today");
        assert_eq!(chosen.len(), usize::from(is_picking));
    }
}
