use std::{sync::Arc, thread, time::Duration};

use vde_config::{OwnText, Settings};
use vde_core::{Chord, Key, Modifiers};
use vde_render::Fonts;
use vde_widgets::{Icon, Size, Tabs};
use vde_words::common;

use crate::{
    app::{Command, SettingsTab, TabAsked, own_name},
    desk::{Desk, Post},
    element::{Drops, Element, Leaf, READ_WITH_EASE, Setting, Text, Tone},
    page_head::PageHead,
    resting::Resting,
    sheet::{Change, Group, POINTS, Reach, Row, Sheet, ticked, to_choose_from},
    words,
};

const FONT: &str = "own font";
const FIXED_FONT: &str = "own fixed font";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    font: String,
    fixed_font: String,
    fonts: Vec<String>,
    fixed_fonts: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum OwnAsked {
    Open,
    Leave,
    Seek(String),
    Change(Change),
    Take(Change),
    Installed(Box<Installed>),
    Kept(usize),
    NotKept(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbour {
    Next,
    Previous,
}

#[derive(Clone, Debug, Default)]
pub struct OwnSettings {
    program: String,
    settings: Settings,
    on_their_way: Vec<Change>,
    keeper: Option<Arc<Resting<Change>>>,
    installed: Option<Installed>,
    sought: String,
    tab: SettingsTab,
}

pub struct Rows<'a, M> {
    own: &'a OwnSettings,
    pub sheet: Sheet<M>,
}

impl From<Change> for OwnAsked {
    fn from(change: Change) -> Self {
        Self::Change(change)
    }
}

impl Installed {
    fn here() -> Self {
        let fonts = Fonts::default();
        let (font, fixed_font) = fonts.usual_families();

        Self {
            font: font.to_owned(),
            fixed_font: fixed_font.to_owned(),
            fonts: fonts.families(),
            fixed_fonts: fonts.fixed_families(),
        }
    }
}

impl OwnSettings {
    pub fn new() -> Self {
        Self {
            program: own_name(),
            ..Self::default()
        }
    }

    pub const fn now(&self) -> &Settings {
        &self.settings
    }

    pub const fn tab(&self) -> SettingsTab {
        self.tab
    }

    pub fn is_in_front(&self) -> bool {
        self.tab == SettingsTab::InFront
    }

    pub fn come_to_the_front(&mut self) {
        if self.tab == SettingsTab::Behind {
            self.tab = SettingsTab::InFront;
        }
    }

    pub fn step_back(&mut self) {
        if self.tab == SettingsTab::InFront {
            self.tab = SettingsTab::Behind;
        }
    }

    pub fn leave(&mut self) {
        self.tab = SettingsTab::Closed;
    }

    pub fn turn(&mut self, tabs: &mut Tabs, neighbour: Neighbour) {
        let several = tabs.open().len();
        let places = several + usize::from(self.tab != SettingsTab::Closed);
        let place = if self.is_in_front() {
            several
        } else {
            tabs.focused_place()
        };

        let next = match neighbour {
            Neighbour::Next => (place + 1) % places,
            Neighbour::Previous => (place + places - 1) % places,
        };

        if next == several {
            self.come_to_the_front();
        } else {
            self.step_back();
            tabs.focus_at(next);
        }
    }

    pub fn tab_asked<M>(&mut self, asked: TabAsked, desk: &Desk<M>)
    where
        M: From<OwnAsked> + Send + 'static,
    {
        match asked {
            TabAsked::Open | TabAsked::Focus(_) => self.step_back(),
            TabAsked::OpenTheSettings => self.open(&desk.post()),
            TabAsked::LeaveTheSettings => self.leave(),
            TabAsked::Close(_) | TabAsked::Move(..) => {}
        }
    }

    pub fn share_of_the_text(&self) -> f64 {
        self.settings.text_of(&self.program).share()
    }

    pub fn settled(&mut self, settings: &Settings) {
        self.settings = settings.clone();

        for change in &self.on_their_way {
            change.make(&mut self.settings);
        }
    }

    pub fn update<M>(&mut self, asked: OwnAsked, desk: &mut Desk<M>)
    where
        M: From<OwnAsked> + Send + 'static,
    {
        match asked {
            OwnAsked::Open => {
                self.open(&desk.post());
                desk.leave_the_leaf();
            }

            OwnAsked::Leave => self.leave(),
            OwnAsked::Seek(sought) => self.sought = sought,
            OwnAsked::Change(change) => self.change(change, &desk.post()),

            OwnAsked::Take(change) => {
                self.sought.clear();
                self.change(change, &desk.post());
                desk.leave_the_leaf();
            }

            OwnAsked::Installed(installed) => self.installed = Some(*installed),

            OwnAsked::Kept(changes) => {
                self.on_their_way
                    .drain(..changes.min(self.on_their_way.len()));
            }

            OwnAsked::NotKept(why) => desk.say(why),
        }
    }

    fn open<M: From<OwnAsked> + Send + 'static>(&mut self, post: &Post<M>) {
        self.tab = SettingsTab::InFront;

        if self.installed.is_none() {
            let post = post.clone();

            thread::spawn(move || {
                post.send(OwnAsked::Installed(Box::new(Installed::here())).into())
            });
        }
    }

    fn change<M: From<OwnAsked> + Send + 'static>(&mut self, change: Change, post: &Post<M>) {
        change.make(&mut self.settings);

        let keeper = self
            .keeper
            .get_or_insert_with(|| Arc::new(kept_by(post.clone())));

        keeper.keep(change.clone());
        self.on_their_way.push(change);
    }

    pub fn rows<M>(&self) -> Rows<'_, M>
    where
        M: From<Change> + Clone + 'static,
    {
        Rows {
            own: self,
            sheet: Sheet::of(&self.settings),
        }
    }

    pub fn page<M>(&self, fill: impl FnOnce(&mut Rows<'_, M>)) -> Element<M>
    where
        M: From<OwnAsked> + From<Change> + Clone + 'static,
    {
        const TO_THE_NAME: f32 = 47.0;
        const DOWN: f32 = 4.0;

        let mut rows = self.rows();

        fill(&mut rows);

        let head = PageHead {
            before: vec![
                Element::icon(Icon::Back, Some(OwnAsked::Leave.into())).told(words::back()),
            ],
            ..PageHead::of(common::settings(), Vec::new())
        };
        let groups = rows.sheet.groups.into_iter().map(Group::view).collect();

        Element::stacked(vec![
            Element::page_as_wide_as(READ_WITH_EASE, head.element()),
            Element::scrolled(
                "own settings",
                Element::around(
                    TO_THE_NAME,
                    DOWN,
                    Element::page_as_wide_as(
                        READ_WITH_EASE - 2.0 * TO_THE_NAME,
                        Element::column(groups),
                    ),
                ),
            ),
        ])
    }

    pub fn view<M>(&self, name: &str, fill: impl FnOnce(&mut Rows<'_, M>)) -> Element<M>
    where
        M: From<OwnAsked> + From<Change> + Clone + 'static,
    {
        let mut rows = self.rows();

        fill(&mut rows);

        let head = Element::Text(Text {
            text: words::settings_of(name),
            size: Size::Large,
            is_bold: true,
            tone: Tone::Plain,
        });

        Self::laid("own settings", head, rows.sheet.groups)
    }

    pub fn laid<M: Clone + 'static>(
        key: &str,
        head: Element<M>,
        groups: Vec<Group<M>>,
    ) -> Element<M> {
        const WIDE: f32 = 640.0;
        const ACROSS: f32 = 40.0;
        const DOWN: f32 = 34.0;
        const BELOW_THE_HEAD: f32 = 8.0;

        let head = if groups.first().is_some_and(|group| group.name.is_empty()) {
            Element::stacked(vec![head, Element::gap(BELOW_THE_HEAD)])
        } else {
            head
        };
        let groups = groups.into_iter().map(Group::view);

        let page = Element::column([head].into_iter().chain(groups).collect());

        Element::stacked(vec![Element::scrolled(
            key,
            Element::around(
                ACROSS,
                DOWN,
                Element::row(vec![
                    Element::Spread,
                    Element::at_most(WIDE, page),
                    Element::Spread,
                ]),
            ),
        )])
    }

    pub fn leaf<M>(&self, name: &str) -> Option<Leaf<M>>
    where
        M: From<OwnAsked> + 'static,
    {
        const FEW: usize = 10;

        let installed = self.installed.as_ref()?;
        let own = self.settings.programs.get(&self.program);
        let is_fixed = match name {
            FONT => false,
            FIXED_FONT => true,
            _ => return None,
        };

        let (chosen, fonts) = if is_fixed {
            (
                own.and_then(|own| own.fixed_font.as_ref()),
                &installed.fixed_fonts,
            )
        } else {
            (own.and_then(|own| own.font.as_ref()), &installed.fonts)
        };
        let as_the_desktop = words::as_the_desktop();

        let options = [(as_the_desktop.to_owned(), None)]
            .into_iter()
            .chain(fonts.iter().map(|font| (font.clone(), Some(font.clone()))))
            .map(|(text, font)| {
                let change = self.of_the_text(move |own| {
                    if is_fixed {
                        own.fixed_font.clone_from(&font);
                    } else {
                        own.font.clone_from(&font);
                    }
                });

                (text, OwnAsked::Take(change).into())
            })
            .collect();

        Some(to_choose_from(
            options,
            &self.sought,
            (fonts.len() > FEW).then_some(|typed| OwnAsked::Seek(typed).into()),
            |text, means| {
                let is_chosen = chosen.map_or(as_the_desktop, String::as_str) == text;

                ticked(text, is_chosen, means)
            },
        ))
    }

    pub fn commands<M: From<OwnAsked>>(&self) -> Vec<Command<M>> {
        if self.is_in_front() {
            vec![
                Command::new(
                    Icon::Close,
                    words::leave_the_settings(),
                    OwnAsked::Leave.into(),
                )
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
            ]
        } else {
            vec![
                Command::new(Icon::Settings, common::settings(), OwnAsked::Open.into())
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter(','))),
            ]
        }
    }

    pub fn leaf_turned(&mut self) {
        self.sought.clear();
    }

    fn of_the_text(&self, change: impl Fn(&mut OwnText) + Send + Sync + 'static) -> Change {
        in_the_text_of(self.program.clone(), change)
    }

    fn own(&self) -> OwnText {
        self.settings
            .programs
            .get(&self.program)
            .cloned()
            .unwrap_or_default()
    }
}

impl<M: From<OwnAsked> + From<Change> + Clone + 'static> Rows<'_, M> {
    pub fn font(&self) -> Row<M> {
        let own = self.own.own();
        let text = &self.own.settings.text;

        let shown = own
            .font
            .as_ref()
            .or(text.font.as_ref())
            .or_else(|| Some(&self.own.installed.as_ref()?.font));

        self.of_a_font(words::font(), FONT, shown, own.font.is_some(), |own| {
            own.font = None
        })
    }

    pub fn fixed_font(&self, name: &str) -> Row<M> {
        let own = self.own.own();
        let text = &self.own.settings.text;

        let shown = own
            .fixed_font
            .as_ref()
            .or(text.fixed_font.as_ref())
            .or_else(|| Some(&self.own.installed.as_ref()?.fixed_font));

        self.of_a_font(name, FIXED_FONT, shown, own.fixed_font.is_some(), |own| {
            own.fixed_font = None;
        })
    }

    pub fn text_size(&self) -> Row<M> {
        let share = self.own.settings.text_of(&self.own.program).share();

        self.of_a_size(words::text_size(), share, |own| &mut own.text_size)
    }

    pub fn fixed_text_size(&self) -> Row<M> {
        let share = self.own.settings.text_of(&self.own.program).fixed_share();

        self.of_a_size(words::fixed_text_size(), share, |own| {
            &mut own.fixed_text_size
        })
    }

    fn of_a_size(
        &self,
        name: &str,
        share: f64,
        size: fn(&mut OwnText) -> &mut Option<f64>,
    ) -> Row<M> {
        let own = self.own;
        let undo = size(&mut own.own()).map(|_| own.of_the_text(move |own| *size(own) = None));
        let program = own.program.clone();

        Sheet::slid(
            (name, as_or_unlike_the_desktop(undo.is_some())),
            (share * POINTS, Reach::OF_LETTERS),
            undo,
            move |points| {
                in_the_text_of(program.clone(), move |own| {
                    *size(own) = Some(points / POINTS);
                })
            },
        )
    }

    fn of_a_font(
        &self,
        name: &str,
        leaf: &'static str,
        shown: Option<&String>,
        is_its_own: bool,
        as_the_desktop: impl Fn(&mut OwnText) + Send + Sync + 'static,
    ) -> Row<M> {
        let about = as_or_unlike_the_desktop(is_its_own);
        let undo = is_its_own.then(|| self.own.of_the_text(as_the_desktop).into());
        let control = Setting::Drops {
            text: shown.cloned().unwrap_or_default(),
            drops: Drops::Leaf(leaf),
        };

        Row::of(name, about, Element::setting(name, about, control, undo))
    }
}

fn in_the_text_of(
    program: String,
    change: impl Fn(&mut OwnText) + Send + Sync + 'static,
) -> Change {
    Change::by(move |settings| {
        let own = settings.programs.entry(program.clone()).or_default();

        change(own);

        if own.is_empty() {
            settings.programs.remove(&program);
        }
    })
}

fn as_or_unlike_the_desktop(is_its_own: bool) -> &'static str {
    if is_its_own {
        words::for_this_program_alone()
    } else {
        words::as_the_desktop()
    }
}

fn kept_by<M: From<OwnAsked> + Send + 'static>(post: Post<M>) -> Resting<Change> {
    const PACE: Duration = Duration::from_millis(30);

    Resting::paced(PACE, move |all: Vec<Change>| {
        let kept = Settings::change(|settings| {
            for change in &all {
                change.make(settings);
            }
        });

        if let Err(error) = kept {
            post.send(OwnAsked::NotKept(words::not_saved(vde_words::reason(&error))).into());
        }

        post.send(OwnAsked::Kept(all.len()).into());
    })
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::OwnSettings;

    fn of(program: &str) -> OwnSettings {
        OwnSettings {
            program: program.to_owned(),
            ..OwnSettings::default()
        }
    }

    #[test]
    fn a_program_writes_as_the_desktop_until_it_has_letters_of_its_own() {
        let own = of("vde-editor");

        let mut settings = Settings::default();

        settings.text.font = Some("Inter".to_owned());
        settings.text.size = 1.1;
        own.of_the_text(|own| own.text_size = Some(1.5))
            .make(&mut settings);

        let text = settings.text_of("vde-editor");

        assert_eq!((text.font.as_deref(), text.size), (Some("Inter"), 1.5));
        assert_eq!(settings.text_of("vde-files"), settings.text);

        own.of_the_text(|own| own.text_size = None)
            .make(&mut settings);

        assert_eq!(settings.text_of("vde-editor"), settings.text);
        assert!(settings.programs.is_empty());
    }

    #[test]
    fn what_is_on_its_way_to_the_file_is_not_undone_by_what_was_in_it() {
        let mut own = of("vde-editor");

        let change = own.of_the_text(|own| own.text_size = Some(1.5));

        own.on_their_way.push(change);
        own.settled(&Settings::default());

        assert_eq!(own.own().text_size, Some(1.5));
    }
}
