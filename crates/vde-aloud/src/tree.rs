use std::collections::{HashMap, HashSet};

use crate::{
    event::{Any, Event, Kind, Target},
    node::{Node, State, Urgency},
    text::{changes as changes_of_a_text, slice},
};

pub const WINDOW_ITSELF: u64 = 0;

#[derive(Debug)]
pub struct Held {
    pub node: Node,
    pub parent: Option<u64>,
    pub children: Vec<u64>,
}

#[derive(Debug)]
pub struct Shown {
    pub held: HashMap<u64, Held>,
}

impl Shown {
    pub fn of(mut root: Node) -> Self {
        let mut held = HashMap::new();

        root.id = WINDOW_ITSELF;
        hold(&mut held, root, None);

        Self { held }
    }

    pub fn index_in_parent(&self, id: u64) -> Option<usize> {
        let parent = self.held.get(&id)?.parent?;

        self.held
            .get(&parent)?
            .children
            .iter()
            .position(|child| *child == id)
    }

    fn in_order(&self) -> Vec<u64> {
        let mut order = Vec::with_capacity(self.held.len());
        let mut ahead = vec![WINDOW_ITSELF];

        while let Some(id) = ahead.pop() {
            if let Some(held) = self.held.get(&id) {
                order.push(id);
                ahead.extend(held.children.iter().rev());
            }
        }

        order
    }
}

fn hold(held: &mut HashMap<u64, Held>, mut node: Node, parent: Option<u64>) {
    let id = node.id;
    let children = std::mem::take(&mut node.children);
    let mut kept = Vec::with_capacity(children.len());

    held.insert(
        id,
        Held {
            node,
            parent,
            children: Vec::new(),
        },
    );

    for child in children {
        if !held.contains_key(&child.id) {
            kept.push(child.id);
            hold(held, child, Some(id));
        }
    }

    if let Some(held) = held.get_mut(&id) {
        held.children = kept;
    }
}

pub fn changes(window: u32, before: Option<&Shown>, after: &Shown) -> Vec<Event> {
    let mut events = Vec::new();

    if let Some(before) = before {
        children_changed(window, before, after, &mut events);
    }

    let mut states = Vec::new();
    let mut said = Vec::new();

    for id in after.in_order() {
        let Some(new) = after.held.get(&id) else {
            continue;
        };
        let old = before.and_then(|before| before.held.get(&id));
        let at = Target::Node(window, id);

        match old {
            Some(old) => {
                properties_changed(at, &old.node, &new.node, &mut events);
                text_changed(at, &old.node, &new.node, &mut events);
                states_changed(at, &old.node, &new.node, &mut states);
            }

            None if new.node.states.has(State::Focused) => {
                states.push((true, state_changed(at, State::Focused, true)));
            }

            None => {}
        }

        if let Some(urgency) = new.node.speaks {
            let words = spoken(&new.node);

            if old.is_none_or(|old| spoken(&old.node) != words) && !words.is_empty() {
                said.push(Event::announcement(window, words, urgency));
            }
        }
    }

    states.sort_by_key(|(is_gained, _)| *is_gained);
    events.extend(states.into_iter().map(|(_, event)| event));

    let is_active = |shown: &Shown| {
        shown
            .held
            .get(&WINDOW_ITSELF)
            .is_some_and(|held| held.node.states.has(State::Active))
    };
    let was_active = before.is_some_and(is_active);

    if is_active(after) != was_active {
        let name = after
            .held
            .get(&WINDOW_ITSELF)
            .map_or_else(String::new, |held| held.node.name.clone());

        events.push(Event {
            at: Target::Node(window, WINDOW_ITSELF),
            kind: Kind::Window(if was_active { "Deactivate" } else { "Activate" }),
            detail: String::new(),
            first: 0,
            second: 0,
            any: Any::Text(name),
        });
    }

    events.extend(said);
    events
}

pub fn spoken(node: &Node) -> String {
    let told = node
        .amount
        .as_ref()
        .map_or("", |amount| amount.told.as_str());

    [node.name.as_str(), node.description.as_str(), told]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn state_changed(at: Target, state: State, is_on: bool) -> Event {
    Event::object(
        at,
        "StateChanged",
        state.name(),
        (i32::from(is_on), 0),
        Any::Nothing,
    )
}

fn states_changed(at: Target, old: &Node, new: &Node, states: &mut Vec<(bool, Event)>) {
    for state in State::ALL {
        let is_on = new.states.has(state);

        if old.states.has(state) != is_on {
            states.push((is_on, state_changed(at, state, is_on)));
        }
    }
}

fn properties_changed(at: Target, old: &Node, new: &Node, events: &mut Vec<Event>) {
    let mut changed = |detail, any| {
        events.push(Event::object(at, "PropertyChange", detail, (0, 0), any));
    };

    if old.name != new.name {
        changed("accessible-name", Any::Text(new.name.clone()));
    }

    if old.description != new.description {
        changed("accessible-description", Any::Text(new.description.clone()));
    }

    let now = |node: &Node| node.amount.as_ref().map(|amount| amount.now);

    if let Some(value) = now(new).filter(|_| now(old) != now(new)) {
        changed("accessible-value", Any::Number(value));
    }
}

fn counted(number: usize) -> i32 {
    i32::try_from(number).unwrap_or(i32::MAX)
}

fn text_changed(at: Target, old: &Node, new: &Node, events: &mut Vec<Event>) {
    let (Some(old), Some(new)) = (&old.written, &new.written) else {
        return;
    };

    let (before, after) = (&*old.pages, &*new.pages);

    let changed = changes_of_a_text(before, after);

    for changed in &changed {
        let start = after.letters_before(changed.at);

        for (detail, pages, range) in [
            ("delete", before, &changed.gone),
            ("insert", after, &changed.come),
        ] {
            if !range.is_empty() {
                let text = slice(pages, range.clone());

                events.push(Event::object(
                    at,
                    "TextChanged",
                    detail,
                    (counted(start), counted(text.chars().count())),
                    Any::Text(text),
                ));
            }
        }
    }

    if !changed.is_empty() || old.caret != new.caret {
        let caret = counted(after.letters_before(new.caret));

        events.push(Event::object(
            at,
            "TextCaretMoved",
            "",
            (caret, 0),
            Any::Nothing,
        ));
    }

    let had_marked = old.anchor != old.caret;
    let has_marked = new.anchor != new.caret;

    if (had_marked || has_marked) && (old.selected() != new.selected() || had_marked != has_marked)
    {
        events.push(Event::object(
            at,
            "TextSelectionChanged",
            "",
            (0, 0),
            Any::Nothing,
        ));
    }
}

fn kept_in_order(old: &[u64], new: &[u64]) -> HashSet<u64> {
    let places: HashMap<u64, usize> = new.iter().copied().zip(0..).collect();
    let still: Vec<(u64, usize)> = old
        .iter()
        .filter_map(|id| Some((*id, *places.get(id)?)))
        .collect();
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(still.len());

    for (at, (_, place)) in still.iter().enumerate() {
        let length = ends.partition_point(|end| still[*end].1 < *place);

        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));

        if length == ends.len() {
            ends.push(at);
        } else {
            ends[length] = at;
        }
    }

    std::iter::successors(ends.last().copied(), |at| before[*at])
        .map(|at| still[at].0)
        .collect()
}

fn children_changed(window: u32, before: &Shown, after: &Shown, events: &mut Vec<Event>) {
    for id in after.in_order() {
        let (Some(old), Some(new)) = (before.held.get(&id), after.held.get(&id)) else {
            continue;
        };

        if old.children == new.children {
            continue;
        }

        let kept = kept_in_order(&old.children, &new.children);
        let at = Target::Node(window, id);
        let changed = |detail, place, child| {
            Event::object(
                at,
                "ChildrenChanged",
                detail,
                (counted(place), 0),
                Any::Object(Target::Node(window, child)),
            )
        };

        for (place, child) in old.children.iter().enumerate().rev() {
            if !kept.contains(child) {
                events.push(changed("remove", place, *child));
            }
        }

        for (place, child) in new.children.iter().enumerate() {
            if !kept.contains(child) {
                events.push(changed("add", place, *child));
            }
        }
    }
}

pub fn urgency_number(urgency: Urgency) -> i32 {
    match urgency {
        Urgency::Polite => 1,
        Urgency::Urgent => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::{Shown, changes, kept_in_order};
    use crate::{
        event::{Any, Event, Kind},
        node::{Node, Role, State, Urgency, Written},
    };

    fn told(events: &[Event]) -> Vec<String> {
        events
            .iter()
            .map(|event| {
                let member = match event.kind {
                    Kind::Object(member) | Kind::Window(member) => member,
                };
                let any = match &event.any {
                    Any::Text(text) => text.clone(),
                    _ => String::new(),
                };

                format!("{member} {} {} {any}", event.detail, event.first)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    }

    fn list(rows: std::ops::Range<u64>) -> Node {
        Node::of(0, Role::Window).holding(vec![
            Node::of(1, Role::List).holding(
                rows.map(|row| Node::of(100 + row, Role::ListItem).named(format!("{row}")))
                    .collect(),
            ),
        ])
    }

    #[test]
    fn a_list_scrolled_by_a_row_tells_only_of_the_row_that_left_and_the_one_that_came() {
        let before = Shown::of(list(0..20));
        let after = Shown::of(list(1..21));

        assert_eq!(
            told(&changes(1, Some(&before), &after)),
            ["ChildrenChanged remove 0", "ChildrenChanged add 19"]
        );
        assert_eq!(
            told(&changes(1, Some(&after), &after)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rows_that_change_places_are_taken_out_and_put_in_again_and_the_others_stay() {
        assert_eq!(kept_in_order(&[1, 2, 3, 4], &[2, 3, 4, 1]).len(), 3);
        assert_eq!(kept_in_order(&[1, 2, 3], &[3, 2, 1]).len(), 1);
        assert!(kept_in_order(&[1, 2], &[3, 4]).is_empty());
    }

    #[test]
    fn the_keys_are_told_to_have_left_one_thing_before_they_reach_the_next() {
        let window = |focused: u64| {
            let button = |id| {
                let button = Node::of(id, Role::Button);

                if id == focused {
                    button.in_state(State::Focused)
                } else {
                    button
                }
            };

            Shown::of(Node::of(0, Role::Window).holding(vec![button(1), button(2)]))
        };

        assert_eq!(
            told(&changes(1, Some(&window(2)), &window(1))),
            ["StateChanged focused 0", "StateChanged focused 1"]
        );
    }

    #[test]
    fn what_is_typed_is_told_as_it_comes_with_the_place_of_the_cursor() {
        let field = |text: &str, caret| {
            let mut entry = Node::of(1, Role::Entry);

            entry.written = Some(Written::of(text, caret, caret));
            Shown::of(Node::of(0, Role::Window).holding(vec![entry]))
        };

        assert_eq!(
            told(&changes(1, Some(&field("zał", 4)), &field("zała", 5))),
            ["TextChanged insert 3 a", "TextCaretMoved 4"]
        );
        assert_eq!(
            told(&changes(1, Some(&field("ab", 2)), &field("a", 1))),
            ["TextChanged delete 1 b", "TextCaretMoved 1"]
        );
    }

    #[test]
    fn what_speaks_is_said_when_it_comes_and_again_only_when_it_says_something_else() {
        let window = |said: Option<&str>| {
            let children = said
                .map(|said| {
                    let mut notice = Node::of(1, Role::Notification).named(said);

                    notice.speaks = Some(Urgency::Polite);
                    notice
                })
                .into_iter()
                .collect();

            Shown::of(Node::of(0, Role::Window).holding(children))
        };
        let announced = |before: Option<&str>, after: Option<&str>| {
            told(&changes(1, Some(&window(before)), &window(after)))
                .into_iter()
                .filter(|event| event.starts_with("Announcement"))
                .collect::<Vec<_>>()
        };

        assert_eq!(announced(None, Some("Mail")), ["Announcement 1 Mail"]);
        assert_eq!(announced(Some("Mail"), Some("Mail")), Vec::<String>::new());
        assert_eq!(
            announced(Some("Mail"), Some("Call")),
            ["Announcement 1 Call"]
        );
        assert_eq!(announced(Some("Mail"), None), Vec::<String>::new());
    }
}
