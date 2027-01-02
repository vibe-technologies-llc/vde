use std::time::Instant;

use vde_aloud::{Act, Acts, Node, Relation, RelationKind, Role, State, Urgency, Written};
use vde_document::{Action, Selection};
use vde_widgets::{
    Around, Form, Measure, Menu, Palette, Part, Question, Reach, TabId, Told, named,
};
use vde_words::common;

use super::{Face, Meant, Over, dialog::who_closes_the_dialog, title_word, titlebar};
use crate::{
    app::{App, Place, TabAsked, Voiced},
    desk::Wish,
    heard::{
        Built, Does, Heard, Hearing, Piece, Surroundings, amount_of, bounds_of, built,
        seen_in_a_field, shrunk,
    },
    page::{Deed, Field, Typed},
    picking::Pick,
    words,
};

impl<A: App> Face<A> {
    pub(crate) fn heard(&self, has_keys: bool) -> Heard {
        let place = self.app.place();
        let role = match place {
            Place::Window | Place::Lock | Place::NoneYet => Role::Window,
            Place::Overlay => Role::Dialog,
            Place::Panel { .. }
            | Place::Notices
            | Place::Level
            | Place::List
            | Place::Keyboard { .. }
            | Place::Wallpaper
            | Place::Cover => Role::Panel,
        };
        let factor = self.extent.factor();
        let bounds = shrunk(bounds_of(self.room.window), factor);

        let mut window = Node::of(0, role).named(self.app.title()).lying_at(bounds);

        window.states = window
            .states
            .with_if(has_keys, State::Active)
            .with_if(place == Place::Overlay, State::Modal);

        let on_the_window = |mut built: Built| {
            built.is_shrunk_by(factor);
            built
        };
        let of_what_is_over = self.factor_in_use();

        let mut children: Vec<Built> = self
            .heard_title_bar()
            .into_iter()
            .chain(self.heard_book())
            .map(on_the_window)
            .collect();

        children.extend(self.heard_page());
        children.extend(self.heard_as_voiced().map(on_the_window));
        children.extend(self.heard_what_is_over().map(|mut built| {
            built.is_shrunk_by(of_what_is_over);
            built
        }));
        children.extend(self.heard_message().map(on_the_window));

        let mut heard = Heard::of(window, children);
        let width = (self.room.window.width / factor).round() as i32;
        let is_worked = self.is_worked_by_screen_readers();
        let has_a_secret = holds_a_secret(&heard.window);

        settled(&mut heard.window, &|node| {
            if !place.shows_cards() && node.role == Role::Notification {
                node.speaks = None;
            }

            let bounds = &mut node.bounds;

            if crate::mirror::is_leftward_now() {
                bounds.x = width - bounds.x - bounds.width;
            }

            if has_a_secret && node.role == Role::Button {
                node.states = node.states.with(State::Enabled).with(State::Sensitive);
            }

            if !is_worked {
                node.acts = Acts::default();
            }
        });

        if !is_worked {
            heard.does.clear();
        }

        heard
    }

    pub(crate) fn is_worked_by_screen_readers(&self) -> bool {
        self.app.place() != Place::Lock && self.app.is_worked_by_screen_readers()
    }

    fn heard_targets(&self, hearing: Hearing, measure: &Measure) -> Vec<Built> {
        let around = Surroundings {
            focused: self.focused,
            fields: &self.fields,
            measure,
        };

        built(hearing, &self.page.targets, around, |target| {
            self.page.visible_of(target.who).is_some()
        })
    }

    fn heard_sheet(&self, mut hearing: Hearing, measure: &Measure, factor: f32) -> Vec<Built> {
        let of_the_title_bar = self.who_is_on_the_title_bar();

        hearing.pieces.retain(|piece| match piece {
            Piece::Target(place) => self
                .page
                .targets
                .get(*place)
                .is_some_and(|target| !of_the_title_bar.contains(&target.who)),
            _ => true,
        });

        let mut all = self.heard_targets(hearing, measure);

        all.iter_mut().for_each(|built| built.is_shrunk_by(factor));
        all
    }

    fn heard_page(&self) -> Vec<Built> {
        let Some(mut hearing) = self.page.heard.clone() else {
            return Vec::new();
        };

        hearing.catch_up(self.page.targets.len());

        let of_the_window = self.extent.factor();

        let mut all = hearing.below.take().map_or_else(Vec::new, |below| {
            self.heard_sheet(*below, &self.measure, of_the_window)
        });

        all.extend(self.heard_sheet(
            hearing,
            self.measure_for_the_page(),
            self.factor_of_the_page(),
        ));

        if matches!(
            self.over,
            Some(Over::Menu(_) | Over::Question(_) | Over::Palette(_))
        ) || self.has_a_menu_on_the_leaf()
        {
            all.iter_mut().for_each(Built::is_made_inert);
        }

        if let Some(title) = self.dialog_title() {
            let closer = who_closes_the_dialog();

            all.iter_mut()
                .for_each(|built| built.is_named_if_it_is(closer, common::close()));

            let mut dialog = Node::of(named("the dialog"), Role::Dialog).named(title);

            if let Some(about) = self.dialog_about() {
                dialog = dialog.described(about);
            }

            dialog.states = dialog.states.with(State::Modal);
            dialog.bounds = self
                .dialog_card
                .map(|card| shrunk(bounds_of(card), of_the_window))
                .unwrap_or_default();

            if let Some(heading) = all.iter().find_map(|built| {
                built.find_id(&|node| node.role == Role::Heading && !node.name.is_empty())
            }) {
                dialog.relations.push(Relation {
                    kind: RelationKind::LabelledBy,
                    target: heading,
                });
            }

            if let Some(about) = all.iter().find_map(|built| {
                built.find_id(&|node| node.role == Role::Paragraph && !node.name.is_empty())
            }) {
                dialog.relations.push(Relation {
                    kind: RelationKind::DescribedBy,
                    target: about,
                });
            }

            return vec![Built::group(dialog, all)];
        }

        if let Some(Over::Leaf(open)) = &self.over
            && !self.keeps_what_is_below()
        {
            let called = open.called.as_deref().unwrap_or_else(|| words::popup());
            let leaf = Node::of(named("the leaf"), Role::Dialog).named(called);

            return vec![Built::group(leaf, all)];
        }

        all
    }

    fn heard_as_voiced(&self) -> Option<Built> {
        let voiced = self.app.voiced(self.room.window, &self.measure);

        if voiced.is_empty() {
            return None;
        }

        let mut entries: Vec<Built> = voiced
            .into_iter()
            .enumerate()
            .map(|(number, voiced)| match voiced {
                Voiced::Field {
                    rect,
                    name,
                    text,
                    anchor,
                    caret,
                } => {
                    let mut node = Node::of(named(("voiced field", &name)), Role::Entry)
                        .named(name)
                        .lying_at(bounds_of(rect));

                    node.written = Some(Written::of(text, anchor, caret));
                    node.states = node
                        .states
                        .with(State::Editable)
                        .with(State::SingleLine)
                        .with(State::Focusable);

                    Built::leaf(node, 0)
                }

                Voiced::Item {
                    rect,
                    name,
                    about,
                    place,
                    is_chosen,
                    ..
                } => {
                    let mut node = Node::of(
                        named(("voiced item", &name, &about, place.0)),
                        Role::ListItem,
                    )
                    .named(name)
                    .described(about)
                    .lying_at(bounds_of(rect));

                    node.place = Some((place.0 + 1, place.1));
                    node.acts.press = true;
                    node.states = node
                        .states
                        .with(State::Focusable)
                        .with(State::Selectable)
                        .with_if(is_chosen, State::Focused)
                        .with_if(is_chosen, State::Selected);

                    Built::doing(node, Does::Voiced(number))
                }

                Voiced::Words { rect, words } => {
                    let mut node = Node::of(named(("voiced words", number)), Role::StatusBar)
                        .named(words)
                        .lying_at(bounds_of(rect));

                    node.speaks = Some(Urgency::Polite);

                    Built::leaf(node, 0)
                }
            })
            .collect();

        if self.over.is_some() {
            entries.iter_mut().for_each(Built::is_made_inert);
        }

        let list = Node::of(named("voiced"), Role::List).named(self.app.title());

        Some(Built::group(list, entries))
    }

    fn who_is_on_the_title_bar(&self) -> Vec<u64> {
        if self.chrome.is_none() {
            return Vec::new();
        }

        (0..self.title_buttons.len())
            .map(titlebar::who_of_a_button)
            .chain([titlebar::who_of_the_icon(), title_word::who_of_the_word()])
            .collect()
    }

    fn heard_title_bar(&self) -> Option<Built> {
        let chrome = self.chrome.as_ref()?;
        let part_button = |part: Part, name: &str| {
            chrome.part_rect(part).map(|rect| {
                let mut node = Node::of(named((name, "part of the title bar")), Role::Button)
                    .named(name)
                    .lying_at(bounds_of(rect));

                node.acts.press = true;

                Built::doing(node, Does::Part(part))
            })
        };

        let places = self.who_is_on_the_title_bar();
        let pieces = self
            .page
            .targets
            .iter()
            .enumerate()
            .filter(|(_, target)| places.contains(&target.who))
            .map(|(place, _)| Piece::Target(place))
            .collect();

        let mut all = self.heard_targets(Hearing::of(pieces), &self.measure);

        all.iter_mut()
            .for_each(|built| built.is_pressed_if_it_is(titlebar::who_of_the_icon()));

        if let Some(tabs) = self.strip_tabs() {
            let focused = tabs.focused().id;
            let open = tabs.open();

            let entries = open
                .iter()
                .enumerate()
                .map(|(place, tab)| self.heard_tab(tab.id, tab.title(), place, open.len(), focused))
                .collect();

            let list = Node::of(named("the tabs"), Role::TabList).named(words::tabs());

            all.push(Built::group(list, entries));
        } else if let Some(beside) = self.app.title_beside() {
            let label = Node::of(named("beside the title"), Role::Label).named(beside);

            all.push(Built::leaf(label, 0));
        }

        let is_maximized = self.extent.states.is_maximized;
        let maximize = if is_maximized {
            words::restore_the_window()
        } else {
            words::maximize()
        };

        let mut new_tab = part_button(Part::OpenTab, words::new_tab());

        if let Some(built) = &mut new_tab {
            built.offers_a_menu(!self.app.menu_of_new_tab().is_empty());
        }

        all.extend(
            [
                new_tab,
                part_button(Part::AllTabs, words::all_tabs()),
                part_button(Part::Settings, common::settings()),
                part_button(Part::SettingsTab, common::settings()),
                part_button(Part::LeaveSettings, words::close_the_tab()),
                part_button(Part::Minimize, words::minimize()),
                part_button(Part::Maximize, maximize),
                part_button(Part::Close, common::close()),
            ]
            .into_iter()
            .flatten(),
        );

        if self.is_covered() {
            all.iter_mut().for_each(Built::is_made_inert);
        }

        let mut bar = Node::of(named("the title bar"), Role::ToolBar).named(words::title_bar());

        bar.bounds = bounds_of(chrome.whole);

        Some(Built::group(bar, all))
    }

    fn heard_tab(&self, id: TabId, title: &str, place: usize, of: usize, focused: TabId) -> Built {
        let rect = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.tab_rect(id))
            .unwrap_or_default();
        let mut node = Node::of(named(("tab", id)), Role::Tab)
            .named(title)
            .lying_at(bounds_of(rect));

        node.place = Some((place, of));
        node.acts.press = true;
        node.acts.menu = !self.menu_about_a_tab(id).is_empty();
        node.states = node
            .states
            .with(State::Selectable)
            .with_if(id == focused, State::Selected);

        let closing = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.part_rect(Part::CloseTab(id)))
            .map(|rect| {
                let mut button = Node::of(named(("close the tab", id)), Role::Button)
                    .named(words::close_the_tab())
                    .lying_at(bounds_of(rect));

                button.acts.press = true;

                Built::doing(button, Does::Part(Part::CloseTab(id)))
            });

        Built::doing(node, Does::Tab(id)).holding(closing)
    }

    fn heard_book(&self) -> Vec<Built> {
        let (Some(book), Some(panel)) = (self.app.book(), self.panel.as_ref()) else {
            return Vec::new();
        };
        let is_typing_here = self.is_typing_into_the_panel();

        let mut all: Vec<Built> = panel
            .told(&Around {
                room: self.room,
                book,
                measure: &self.measure,
            })
            .iter()
            .map(|told| heard_of_a_setting(told, is_typing_here))
            .collect();

        if self.over.is_some() {
            all.iter_mut().for_each(Built::is_made_inert);
        }

        all
    }

    fn heard_what_is_over(&self) -> Option<Built> {
        match &self.over {
            Some(Over::Menu(menu)) => Some(self.heard_menu(0, menu)),
            Some(Over::Leaf(open)) => open.menu().map(|menu| self.heard_menu(0, menu)),
            Some(Over::Question(question)) => Some(self.heard_question(question)),
            Some(Over::Palette(palette)) => Some(self.heard_palette(palette)),
            None => None,
        }
    }

    fn heard_menu(&self, level: usize, menu: &Menu<Meant<A::Message>>) -> Built {
        let room = self.room_at(level).unwrap_or_else(|| self.room_for_menus());
        let measure = self.measure_for_what_is_raised();
        let takes_the_keys =
            self.is_the_front_menu(level) && (self.menu_takes_the_keys || !self.raises_menus);

        let entries = menu
            .rows(room, measure)
            .into_iter()
            .enumerate()
            .map(|(number, row)| {
                let role = if row.is_ticked.is_some() {
                    Role::CheckMenuItem
                } else {
                    Role::MenuItem
                };
                let submenu = self.submenu_of(level, row.place);
                let leads_on = menu.leads_on(row.place);
                let mut node = Node::of(named(("menu line", level, row.place)), role)
                    .named(row.name)
                    .described(row.about)
                    .lying_at(bounds_of(row.rect));

                node.keys = row.keys;
                node.place = Some((number, row.of));
                node.acts.press = true;
                node.states = node
                    .states
                    .with(State::Focusable)
                    .with(State::Selectable)
                    .with_if(row.is_chosen && takes_the_keys, State::Focused)
                    .with_if(row.is_chosen, State::Selected)
                    .with_if(row.is_ticked.is_some(), State::Checkable)
                    .with_if(row.is_ticked == Some(true), State::Checked)
                    .with_if(leads_on, State::HasPopup)
                    .with_if(leads_on, State::Expandable)
                    .with_if(submenu.is_some(), State::Expanded);

                Built::doing(node, Does::Line(level, row.place))
                    .holding(submenu.map(|submenu| self.heard_menu(level + 1, submenu)))
            })
            .collect();

        let node = Node::of(named(("the menu", level)), Role::Menu)
            .named(menu.aloud().within)
            .lying_at(bounds_of(menu.card(room, measure)));

        Built::group(node, entries)
    }

    fn heard_question(&self, question: &Question<A::Message>) -> Built {
        let about: Vec<&str> = std::iter::once(question.about.as_str())
            .chain(question.lines().iter().map(String::as_str))
            .filter(|line| !line.is_empty())
            .collect();

        let answers = question
            .answers(&self.room, &self.measure)
            .into_iter()
            .map(|(answer, name, rect, is_chosen)| {
                let mut node = Node::of(named(("answer", name)), Role::Button)
                    .named(name)
                    .lying_at(bounds_of(rect));

                node.acts.press = true;
                node.states = node
                    .states
                    .with(State::Focusable)
                    .with_if(is_chosen, State::Focused);

                Built::doing(node, Does::Answer(answer))
            })
            .collect();

        let mut node = Node::of(named(("question", &question.asked)), Role::Alert)
            .named(question.asked.clone())
            .described(about.join(", "))
            .lying_at(bounds_of(question.card(&self.room, &self.measure)));

        node.states = node.states.with(State::Modal);

        Built::group(node, answers)
    }

    fn heard_palette(&self, palette: &Palette<Meant<A::Message>>) -> Built {
        let aloud = palette.aloud();
        let field = &palette.field;
        let rows = palette.rows(&self.room, &self.measure);

        let mut sought = Node::of(named("sought"), Role::Entry)
            .named(aloud.within.clone())
            .lying_at(bounds_of(palette.sought_in(&self.room, &self.measure)));

        let within = palette.sought_in(&self.room, &self.measure);
        let mut written = Written::of(field.text.as_str(), field.marked_from(), field.cursor());

        written.seen = vec![seen_in_a_field(field, within, (within, 0.0), &self.measure)];
        sought.written = Some(written);
        sought.states = sought
            .states
            .with(State::Editable)
            .with(State::SingleLine)
            .with(State::Focusable)
            .with_if(rows.is_empty(), State::Focused);

        let mut children = vec![Built::leaf(sought, 0)];

        if rows.is_empty() {
            let mut nothing = Node::of(named("nothing found"), Role::StatusBar).named(aloud.name);

            nothing.speaks = Some(Urgency::Polite);
            children.push(Built::leaf(nothing, 0));
        } else {
            let entries = rows
                .into_iter()
                .map(|row| {
                    let mut node =
                        Node::of(named(("found", &row.name, &row.about)), Role::ListItem)
                            .named(row.name)
                            .described(row.about)
                            .lying_at(bounds_of(row.rect));

                    node.keys = row.keys;
                    node.place = Some((row.place, row.of));
                    node.acts.press = true;
                    node.states = node
                        .states
                        .with(State::Focusable)
                        .with(State::Selectable)
                        .with_if(row.is_chosen, State::Focused)
                        .with_if(row.is_chosen, State::Selected);

                    Built::doing(node, Does::Row(row.place))
                })
                .collect();

            let list = Node::of(named("what was found"), Role::List).named(aloud.within.clone());

            children.push(Built::group(list, entries));
        }

        let mut node = Node::of(named("the commands"), Role::Dialog)
            .named(aloud.within)
            .lying_at(bounds_of(palette.card(&self.room, &self.measure)));

        node.states = node.states.with(State::Modal);

        Built::group(node, children)
    }

    fn heard_message(&self) -> Option<Built> {
        let message = self.message.as_ref()?;
        let card = message.card_above_the_foot(&self.room_for_messages(), &self.measure);

        let mut node = Node::of(named(("said", &message.text)), Role::StatusBar)
            .named(message.text.clone())
            .lying_at(bounds_of(card));

        node.speaks = Some(Urgency::Polite);

        Some(Built::leaf(node, 0))
    }

    pub(crate) fn does(&mut self, does: Does, act: Act, now: Instant) {
        if !self.is_worked_by_screen_readers() {
            return;
        }

        self.settle(now);
        self.rests();
        self.hint = None;
        self.striking = None;
        self.is_stale = true;

        match does {
            Does::Deed(who) => self.does_on_a_target(who, act, now),
            Does::Choice(who, place) => self.does_on_a_choice(who, place, &act, now),
            Does::Item(list, at) => self.does_on_an_item(list, at, &act, now),

            Does::Booked(reach) if matches!(act, Act::Press | Act::Focus) => {
                self.does_on_the_book(reach, act == Act::Press, now);
            }

            Does::Part(part) if act == Act::Press && !self.is_covered() => {
                self.does_on_a_part(part, now);
            }

            Does::Tab(tab) if act == Act::Press && !self.is_covered() => {
                self.ask_for_a_tab(TabAsked::Focus(tab), now);
            }

            Does::Tab(tab) if act == Act::Menu && !self.is_covered() => {
                self.open_the_menu_of_a_tab_by_keys(tab);
            }

            Does::Part(Part::OpenTab) if act == Act::Menu && !self.is_covered() => {
                if let Some(rect) = self
                    .chrome
                    .as_ref()
                    .and_then(|chrome| chrome.part_rect(Part::OpenTab))
                {
                    self.offer_about_a_new_tab((rect.x, rect.bottom()), true);
                }
            }

            Does::Line(level, place) if act == Act::Press => {
                self.takes_the_line((level, place), now);
            }

            Does::Row(row) if act == Act::Press => {
                if let Some(Over::Palette(palette)) = &mut self.over {
                    let picked = palette.take_the_row(row);

                    self.take(picked, now);
                }
            }

            Does::Answer(answer) if act == Act::Press => self.take_the_answer(Some(answer), now),

            Does::Voiced(number) if act == Act::Press && self.over.is_none() => {
                let voiced = self.app.voiced(self.room.window, &self.measure);

                if let Some(Voiced::Item { means, .. }) = voiced.into_iter().nth(number) {
                    self.say(means, now);
                }
            }

            Does::Booked(_)
            | Does::Part(_)
            | Does::Tab(_)
            | Does::Line(..)
            | Does::Row(_)
            | Does::Answer(_)
            | Does::Voiced(_) => {}
        }
    }

    fn does_on_the_book(&mut self, reach: Reach, is_pressed: bool, now: Instant) {
        if self.is_covered() {
            return;
        }

        self.focused = None;

        let asked = self.with_the_panel(|panel, around| panel.reaches(reach, is_pressed, around));

        self.do_what_is_asked(asked, now);
    }

    fn does_on_a_part(&mut self, part: Part, now: Instant) {
        match part {
            Part::Close => self.asks_to_close(now),
            Part::Minimize => self.wish(Wish::Minimize),
            Part::Maximize => self.wish(Wish::Maximize),

            Part::Settings | Part::SettingsTab => {
                self.ask_for_a_tab(TabAsked::OpenTheSettings, now);
            }

            Part::LeaveSettings => self.ask_for_a_tab(TabAsked::LeaveTheSettings, now),
            Part::OpenTab => self.ask_for_a_tab(TabAsked::Open, now),
            Part::AllTabs => self.open_the_list_of_tabs(),
            Part::CloseTab(tab) => self.ask_for_a_tab(TabAsked::Close(tab), now),
            Part::Tab(_) | Part::Icon | Part::Empty | Part::Own(_) => {}
        }
    }

    fn takes_the_keys_to(&mut self, who: u64, now: Instant) {
        self.focused = Some(who);
        self.enter_the_cells(who, now);
        self.goes_on_by_keys(now);
    }

    fn does_on_a_target(&mut self, who: u64, act: Act, now: Instant) {
        let is_covered = self.is_covered();
        let Some(deed) = self.deed(who).filter(|_| !is_covered) else {
            return;
        };

        match act {
            Act::Press | Act::Open => match deed {
                Deed::Type { .. } | Deed::Edit { .. } | Deed::Cells => {
                    self.takes_the_keys_to(who, now);
                }

                _ if who == titlebar::who_of_the_icon() => self.open_the_menu_of_the_program(),
                _ => self.do_the_deed(who, now),
            },

            Act::Focus => self.takes_the_keys_to(who, now),
            Act::Show => self.brings_into_view = Some(who),
            Act::Menu => self.open_a_menu_at(who, now),

            Act::Set(wanted) => {
                if let Deed::Widen(widening) = &deed {
                    self.set_the_edge(widening, widening.at_a_share(wanted as f32), now);
                }

                if let Deed::Type {
                    typed: Typed::Number { number, said },
                    ..
                } = &deed
                {
                    let next =
                        number.at_a_share((wanted - number.least) / (number.most - number.least));

                    if let Some(next) = next {
                        self.say(said(next.value), now);
                    }
                }

                if let Deed::Stroke {
                    said,
                    pad: Some(pad),
                    ..
                } = &deed
                {
                    let across = (wanted / 100.0).clamp(0.0, 1.0) as f32;
                    let down = pad.at.1;

                    self.say(said(crate::element::Stroke::Goes { across, down }), now);
                    self.say(said(crate::element::Stroke::Ends), now);
                }

                if let Deed::Slide { number, slid, .. } = deed {
                    let share = (wanted - number.least) / (number.most - number.least);

                    if let Some(next) = number.at_a_share(share.clamp(0.0, 1.0))
                        && next.value != number.value
                    {
                        self.say(slid(next.value), now);
                    }
                }
            }

            Act::Mark { anchor, caret } => match deed {
                Deed::Type {
                    key,
                    typed: Typed::Plain(_) | Typed::Number { .. },
                    ..
                } => {
                    self.takes_the_keys_to(who, now);

                    if let Some(Field::Plain(field)) = self.fields.get_mut(&key) {
                        field.put_the_cursor(anchor, false);
                        field.put_the_cursor(caret, anchor != caret);
                    }
                }

                Deed::Edit { .. } => {
                    self.takes_the_keys_to(who, now);
                    self.type_into_the_editor(who, selecting(anchor, caret), now);
                }

                _ => {}
            },

            Act::Write { over, text } => match deed {
                Deed::Type {
                    key,
                    typed: Typed::Plain(_) | Typed::Number { .. },
                    ..
                } => {
                    self.takes_the_keys_to(who, now);

                    if let Some(Field::Plain(field)) = self.fields.get_mut(&key) {
                        field.put_the_cursor(over.start, false);
                        field.put_the_cursor(over.end, true);
                        field.delete_selected();

                        if !text.is_empty() {
                            field.insert(&text);
                        }
                    }

                    self.tell_what_was_typed(who, now);
                }

                Deed::Edit { .. } => {
                    self.takes_the_keys_to(who, now);

                    let is_over_something = !over.is_empty();

                    self.type_into_the_editor(who, selecting(over.start, over.end), now);

                    if !text.is_empty() {
                        self.type_into_the_editor(who, Action::Paste(text), now);
                    } else if is_over_something {
                        self.type_into_the_editor(who, Action::Delete { by_word: false }, now);
                    }
                }

                _ => {}
            },

            Act::ScrollToRow(row) => {
                if let Deed::Picks(listed) = deed {
                    self.scroll_to_a_row(who, &listed, row);
                }
            }

            Act::SelectRow(row) => {
                if let Deed::Picks(listed) = deed {
                    self.focused = Some(who);
                    self.is_led_by_keys = true;
                    self.scroll_to_a_row(who, &listed, row);
                    self.say((listed.picks.said)(Pick::Only(row)), now);
                }
            }

            Act::AddRowSelection(row) => {
                if let Deed::Picks(listed) = deed
                    && row < listed.count
                    && !listed.picks.chosen.holds(row)
                {
                    self.focused = Some(who);
                    self.is_led_by_keys = true;
                    self.scroll_to_a_row(who, &listed, row);
                    self.say((listed.picks.said)(Pick::Also(row)), now);
                }
            }

            Act::RemoveRowSelection(row) => {
                if let Deed::Picks(listed) = deed
                    && row < listed.count
                    && listed.picks.chosen.holds(row)
                {
                    self.say((listed.picks.said)(Pick::Also(row)), now);
                }
            }
        }
    }

    fn scroll_to_a_row(
        &mut self,
        list: u64,
        listed: &crate::picking::Listed<A::Message>,
        row: usize,
    ) {
        if row >= listed.count {
            return;
        }

        let target = listed.rect_of(row);

        if let Some(region) = self.page.region_of(list) {
            let offset = (target.y - region.view.y + region.scrolled).clamp(0.0, region.most);

            self.regions.insert(region.key.clone(), offset);
        } else {
            let offset = (target.y - self.page.view.y + self.scrolled).clamp(0.0, self.page.most);

            self.scrolled = offset;
        }
    }

    fn does_on_a_choice(&mut self, who: u64, place: usize, act: &Act, now: Instant) {
        if self.is_covered() {
            return;
        }

        match (act, self.deed(who)) {
            (Act::Press, Some(Deed::Choose { means, chosen, .. })) if chosen != Some(place) => {
                if let Some(means) = means.get(place) {
                    self.say(means.clone(), now);
                }
            }

            (Act::Press, Some(Deed::Days { days, picked, .. })) => {
                if let Some(day) = days.get(place) {
                    self.say(picked(*day), now);
                }
            }

            (Act::Focus | Act::Show, Some(_)) => self.takes_the_keys_to(who, now),
            _ => {}
        }
    }

    fn does_on_an_item(&mut self, list: u64, at: usize, act: &Act, now: Instant) {
        if self.is_covered() {
            return;
        }

        let Some(Deed::Picks(listed)) = self.deed(list) else {
            return;
        };

        self.focused = Some(list);
        self.is_led_by_keys = true;

        match act {
            Act::Press | Act::Focus => self.say((listed.picks.said)(Pick::Only(at)), now),
            Act::Open => self.say((listed.picks.said)(Pick::Open(at)), now),

            Act::Menu => {
                if !listed.picks.chosen.holds(at) {
                    self.say((listed.picks.said)(Pick::Only(at)), now);
                    self.settle(now);
                }

                let item = self
                    .page
                    .targets
                    .iter()
                    .find(|target| {
                        matches!(target.deed, Deed::Pick { list: of, at: place, .. }
                            if of == list && place == at)
                    })
                    .map(|target| target.who);

                if let Some(item) = item {
                    self.open_a_menu_at(item, now);
                }
            }

            Act::Show
            | Act::Set(_)
            | Act::Mark { .. }
            | Act::Write { .. }
            | Act::ScrollToRow(_)
            | Act::SelectRow(_)
            | Act::AddRowSelection(_)
            | Act::RemoveRowSelection(_) => {}
        }
    }

    pub(crate) fn shows_cells(&self) -> bool {
        !self.page.grids.is_empty()
    }

    pub(crate) fn is_told_of_the_screen_reader(&mut self, is_heard: bool) {
        if self.is_heard != is_heard {
            self.is_heard = is_heard;
            self.is_stale = true;
        }
    }
}

fn heard_of_a_setting(told: &Told, is_typing_here: bool) -> Built {
    let role = match told.form {
        Form::List => Role::List,
        Form::Heading => Role::Heading,
        Form::Words => Role::Label,
        Form::Entry(_) => Role::Entry,
        Form::Switch { .. } => Role::Switch,
        Form::Tick { .. } => Role::CheckBox,
        Form::Button => Role::Button,
        Form::Choice => Role::ComboBox,
        Form::Number(_) => Role::SpinButton,
        Form::Item => Role::ListItem,
    };
    let does = told.reach.filter(|_| told.form != Form::List);
    let has_the_keys = is_typing_here && told.has_the_keys;

    let mut node = Node::of(named(("booked", &told.key, told.reach)), role)
        .named(told.name.clone())
        .described(told.about.clone())
        .lying_at(bounds_of(told.rect));

    node.place = told.place;
    node.acts.press = does.is_some();
    node.acts.focus = does.is_some();
    node.states = node
        .states
        .with_if(does.is_some(), State::Focusable)
        .with_if(has_the_keys, State::Focused)
        .with_if(told.form == Form::Item, State::Selectable)
        .with_if(told.is_chosen, State::Selected);

    if !told.is_seen {
        node.states = node.states.without(State::Showing);
    }

    if has_the_keys && told.form != Form::Item {
        node.speaks = Some(Urgency::Polite);
    }

    match &told.form {
        Form::Switch { is_on } | Form::Tick { is_on } => {
            node.states = node
                .states
                .with(State::Checkable)
                .with_if(*is_on, State::Checked);
        }

        Form::Entry(text) => {
            node.written = Some(Written::of(text.clone(), text.len(), text.len()));
            node.states = node.states.with(State::Editable).with(State::SingleLine);
        }

        Form::Number(number) => node.amount = Some(amount_of(*number)),
        _ => {}
    }

    let parts: Vec<Built> = told
        .parts
        .iter()
        .map(|part| heard_of_a_setting(part, is_typing_here))
        .collect();

    match does {
        Some(reach) => parts
            .into_iter()
            .fold(Built::doing(node, Does::Booked(reach)), |built, part| {
                built.holding(Some(part))
            }),

        None if parts.is_empty() => Built::leaf(node, 0),
        None => Built::group(node, parts),
    }
}

fn selecting(anchor: usize, head: usize) -> Action {
    Action::Select {
        selection: Selection { anchor, head },
        follows: true,
    }
}

fn holds_a_secret(node: &Node) -> bool {
    node.role == Role::SecretEntry || node.children.iter().any(holds_a_secret)
}

fn settled(node: &mut Node, settle: &impl Fn(&mut Node)) {
    settle(node);

    for child in &mut node.children {
        settled(child, settle);
    }
}

#[cfg(test)]
mod tests;
