use vde_aloud::{Amount, Node, Role, State, Urgency};
use vde_core::Rgb;
use vde_widgets::{Icon, Rect, Size, named};
use vde_words::{common, numbers};

use super::Pen;
use crate::{
    element::{Element, Many, Setting, Text, Ticked, Tone},
    heard::{Label, Piece, bounds_of},
    news::{Level, News},
    words,
};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn call(&mut self, who: u64, label: impl FnOnce() -> Label) {
        if let Some(hearing) = &mut self.hearing {
            hearing.labels.insert(who, label());
        }
    }

    pub(super) fn rename(&mut self, who: u64, name: &str) {
        if let Some(hearing) = &mut self.hearing {
            name.clone_into(&mut hearing.labels.entry(who).or_default().name);
        }
    }

    pub(super) fn speaks(&mut self, rect: Rect, who: u64, words: &str) {
        if words.is_empty() {
            return;
        }

        if let Some(Piece::Leaf(node)) = self
            .hearing
            .as_mut()
            .and_then(|hearing| hearing.pieces.last_mut())
            && node.name == words
        {
            node.speaks = Some(Urgency::Polite);
            return;
        }

        self.note(rect, || {
            let mut node =
                Node::of(named((who, "spoken")), Role::StatusBar).named(words.to_owned());

            node.speaks = Some(Urgency::Polite);
            node
        });
    }

    pub(super) fn note(&mut self, rect: Rect, node: impl FnOnce() -> Node) {
        self.place(rect, node, Piece::Leaf);
    }

    pub(super) fn open_group(&mut self, rect: Rect, node: impl FnOnce() -> Node) {
        self.place(rect, node, Piece::Open);
    }

    pub(super) fn close_group(&mut self) {
        let targets = self.targets.len();

        if let Some(hearing) = &mut self.hearing {
            hearing.catch_up(targets);
            hearing.pieces.push(Piece::Close);
        }
    }

    pub(super) fn open_an_item(
        &mut self,
        many: &Many<M>,
        (list, at): (u64, usize),
        (made, cell): (&Element<M>, Rect),
    ) {
        let chosen = many.picks.as_ref().map(|picks| &picks.chosen);
        let is_selected = chosen.is_some_and(|chosen| chosen.holds(at));
        let is_focused = self.look.focused == Some(list)
            && chosen.and_then(|chosen| chosen.stands_at()) == Some(at);

        self.open_group(cell, || {
            let role = if many.is_a_table {
                Role::TableRow
            } else {
                Role::ListItem
            };
            let mut node = Node::of(named((list, "item", at)), role);

            node.place = Some((at + 1, many.count));
            node.states = node
                .states
                .with_if(is_selected, State::Selected)
                .with_if(is_focused, State::Focused);

            if let Element::Branch(branch, _) = made {
                node.role = Role::TreeItem;

                node.name.clone_from(&branch.name);
                node.level = u8::try_from(branch.depth + 1).ok();

                if let Some((is_unfolded, _)) = &branch.unfolds {
                    node.states = node
                        .states
                        .with(State::Expandable)
                        .with_if(*is_unfolded, State::Expanded)
                        .with_if(!is_unfolded, State::Collapsed);
                }

                if let Some((ticked, _)) = &branch.tick {
                    node.states = node
                        .states
                        .with(State::Checkable)
                        .with_if(*ticked == Ticked::Yes, State::Checked)
                        .with_if(*ticked == Ticked::Partly, State::Indeterminate);
                }
            }

            node
        });
    }

    pub(super) fn call_the_control(
        &mut self,
        (name, about): (&str, &str),
        control: &Setting<M>,
        rect: Rect,
        who: u64,
    ) {
        if self.hearing.is_none() {
            return;
        }

        let label = || Label::named(name).about(about);
        let row = |text: &str| Node::of(named((who, "row")), Role::Label).named(text);

        match control {
            Setting::Switch { is_on, .. } | Setting::Turning { is_on, .. } => self
                .call(who, || {
                    Label::of(Role::Switch, name).about(about).turned(*is_on)
                }),

            Setting::Choice { options, chosen } => self.call(who, || {
                Label::named(name).about(super::chosen_of(options, *chosen))
            }),

            Setting::Colours { options, .. } => self.call(who, || {
                let colours: Vec<String> = options
                    .iter()
                    .map(|(colour, _)| name_of_a_colour(*colour))
                    .collect();

                label().of_choices(colours.iter().map(String::as_str))
            }),

            Setting::Icons { options, .. } => self.call(who, || {
                label().of_choices(options.iter().map(|(icon, _)| name_of_a_sign(*icon)))
            }),

            Setting::Slider { .. } | Setting::Offers(_) => {
                self.call(who, label);
            }

            Setting::Folds { is_open, .. } => {
                self.call(who, || label().unfolded(*is_open));
            }

            Setting::Drops { text, .. } => {
                self.call(who, || Label::named(name).about(text.as_str()));
            }

            Setting::Press { text, .. } => {
                self.call(who, || Label::named(text.as_str()).about(name));
            }

            Setting::Typed(typing) => {
                let field = named(("typing", &typing.key));
                let called = if name.is_empty() {
                    typing.unless_typed.as_str()
                } else {
                    name
                };

                self.call(field, || Label::named(called).about(about));
            }

            Setting::Chords { chords, .. } => self.call(who, || {
                let chords: Vec<String> = chords.iter().map(ToString::to_string).collect();

                Label::named(name).about(chords.join(", "))
            }),

            Setting::Told(text) => {
                self.note(rect, || row(&words::named_and_told(name, text)));
            }

            Setting::Said(said) => {
                if !name.is_empty() || !said.text.is_empty() {
                    let text = if name.is_empty() {
                        said.text.clone()
                    } else {
                        words::named_and_told(name, &said.text)
                    };

                    self.note(rect, || row(&text));
                }

                if let Some((icon, _)) = &said.beside {
                    self.call(named((who, "beside")), || {
                        Label::named(name_of_a_sign(*icon)).about(name)
                    });
                }
            }

            Setting::Several { .. } | Setting::Stepped(_) => {}
        }
    }

    fn place(&mut self, rect: Rect, node: impl FnOnce() -> Node, piece: fn(Node) -> Piece) {
        let seen = rect.shared_with(&self.view);
        let targets = self.targets.len();

        let Some(hearing) = &mut self.hearing else {
            return;
        };
        let mut node = node().lying_at(bounds_of(rect));

        if seen.width <= 0.0 || seen.height <= 0.0 {
            node.states = node.states.without(State::Showing);
        }

        hearing.catch_up(targets);
        hearing.pieces.push(piece(node));
    }

    pub(super) fn note_words(&mut self, rect: Rect, who: u64, role: Role, text: &str) {
        if !text.is_empty() {
            self.note(rect, || Node::of(who, role).named(text));
        }
    }

    pub(super) fn hears_what_is_drawn(
        &mut self,
        element: &Element<M>,
        rect: Rect,
        who: u64,
    ) -> bool {
        match element {
            Element::Text(text) => self.note_a_text(text, rect, who, Role::Label),

            Element::Words(words) => {
                let whole: Vec<&str> = [&words.name, &words.beside, &words.about]
                    .into_iter()
                    .map(String::as_str)
                    .filter(|part| !part.is_empty())
                    .collect();

                self.note_words(rect, who, Role::Label, &whole.join(", "));
            }

            Element::Prose(text) | Element::CloseProse(text) | Element::Centred(text) => {
                self.note_a_text(text, rect, who, Role::Paragraph);
            }

            Element::Progress(share) => self.note(rect, || {
                let mut bar = Node::of(who, Role::ProgressBar);

                bar.amount = Some(share_of(f64::from(*share)));
                bar
            }),

            Element::Facts(facts) => {
                for (place, (name, value)) in facts.iter().enumerate() {
                    let who = named((who, "fact", place));
                    let row = Rect {
                        height: rect.height / facts.len() as f32,
                        ..rect
                    };
                    let row = row.moved(0.0, row.height * place as f32);

                    self.note(row, || {
                        Node::of(who, Role::Label).named(words::named_and_told(name, value))
                    });
                }
            }

            Element::Hollow(_, title, about) => {
                self.note_words(rect, named((who, "title")), Role::Heading, title);
                self.speaks(rect, who, title);
                self.note_words(rect, named((who, "about")), Role::Paragraph, about);
            }

            Element::Waiting(_, text) => self.note_words(rect, who, Role::Label, text),

            Element::Caption(caption) => {
                let who = named(("caption", caption.key));

                self.note_words(rect, who, Role::Heading, &caption.name);
            }

            Element::News(news) => {
                self.open_group(rect, || node_of_news(news));
                return true;
            }

            Element::Level(level) => self.note(rect, || node_of_a_level(level)),
            _ => {}
        }

        false
    }

    fn note_a_text(&mut self, text: &Text, rect: Rect, who: u64, role: Role) {
        if text.text.is_empty() {
            return;
        }

        let level = match (text.size, text.is_bold) {
            (Size::Large, _) => Some(1),
            (Size::Small, true) => Some(3),
            (_, true) => Some(2),
            _ => None,
        };
        let role = if level.is_some() { Role::Heading } else { role };

        let is_danger = text.tone == Tone::Danger && !self.is_in_a_table && level.is_none();

        if is_danger {
            self.place(
                rect,
                || {
                    let mut node = Node::of(who, role).named(text.text.clone());

                    if role == Role::Paragraph {
                        node.speaks = Some(Urgency::Urgent);
                    }

                    node
                },
                Piece::Danger,
            );
            return;
        }

        self.note(rect, || {
            let mut node = Node::of(who, role).named(text.text.clone());

            node.level = level;
            node
        });
    }
}

fn share_of(share: f64) -> Amount {
    Amount {
        now: (share.clamp(0.0, 1.0) * 100.0).round(),
        least: 0.0,
        most: 100.0,
        step: 1.0,
        told: words::percent(numbers().whole((share.clamp(0.0, 1.0) * 100.0).round() as u64)),
    }
}

fn node_of_news<M>(news: &News<M>) -> Node {
    let about: Vec<&str> = [news.from.as_str(), news.body.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    let mut node = Node::of(named(("news", news.key)), Role::Notification)
        .named(news.title.clone())
        .described(about.join(", "));

    node.speaks = Some(if news.is_urgent {
        Urgency::Urgent
    } else {
        Urgency::Polite
    });
    node
}

fn node_of_a_level<M>(level: &Level<M>) -> Node {
    let role = if level.percent.is_some() {
        Role::ProgressBar
    } else {
        Role::Notification
    };
    let mut node = Node::of(named(("level", level.key)), role).named(&level.name);

    node.amount = level.percent.map(|percent| Amount {
        now: f64::from(percent),
        least: 0.0,
        most: 100.0,
        step: 1.0,
        told: level.told.clone(),
    });
    node.speaks = Some(Urgency::Polite);
    node
}

pub(super) fn name_of_a_sign(icon: Icon) -> &'static str {
    match icon {
        Icon::Silent | Icon::Quiet | Icon::Loud => words::volume(),
        Icon::Sun => common::brightness(),
        Icon::Microphone | Icon::MicrophoneOff => words::microphone(),
        Icon::Close => common::close(),
        Icon::Copy => common::copy(),
        Icon::Undo => common::undo(),
        Icon::Search => common::search(),
        Icon::Settings => common::settings(),
        Icon::Back => words::back(),
        Icon::Play | Icon::Playing => words::play(),
        Icon::Grid => words::grid_view(),
        Icon::List | Icon::Rows => words::list_view(),
        _ => "",
    }
}

pub(super) fn name_of_a_colour(colour: Rgb) -> String {
    let Rgb { red, green, blue } = colour;

    format!("#{red:02x}{green:02x}{blue:02x}")
}
