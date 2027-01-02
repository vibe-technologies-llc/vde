use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
};

use jiff::{ZonedDateTime, civil};
use rustix::process::getuid;
use vde_core::Picture;
use vde_programs::FOLDER;
use vde_toolkit::{
    Choice, Desk, Dialog, Drawn, Element, Offer, Offers, Said, Setting, Text, Tone,
    widgets::{Icon, Question, Rect, Size, Sketch},
};
use vde_words::{common, mid_sentence, sized};
use vde_work::{Allowed, May, One, Space, UNKNOWN, Whose, can_be_run, spelled, title_of};

use crate::{
    checksum::{self, Sum, Sums},
    doing::Deed,
    facts::Facts,
    files::{Files, Message},
    origin::From,
    pictures::Wanted,
    plugged,
    previews::Source,
    telling::dated,
    words,
};

const WIDE: f32 = 460.0;
const FINER: u32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Permissions,
    Details,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Show(Tab),
    Unfold,
    Close,
    Read(u64, Box<Facts>),
    ApplyInside,
    OpenAlways(String, String),
    RunOnDoubleClick(bool),
    Sum(Sum),
}

#[derive(Debug, Default)]
pub struct Properties {
    pub tab: Tab,
    pub is_advanced: bool,
    pub kinds: Vec<String>,
    pub facts: Facts,
    pub sums: Sums,
}

struct Told<'a> {
    files: &'a Files,
    shown: &'a Properties,
    now: ZonedDateTime,
}

impl Properties {
    fn kind(&self) -> Option<&str> {
        let first = self.kinds.first()?;

        self.kinds
            .iter()
            .all(|kind| kind == first)
            .then_some(first.as_str())
    }
}

impl Files {
    pub fn tell_the_facts(&self, desk: &mut Desk<Message>, number: u64) {
        let (post, all) = (desk.post(), self.doing.about.all.clone());
        let mimes = Arc::clone(&self.mimes);
        let runs = self.double_click_runs();
        let kinds = self
            .doing
            .properties
            .as_ref()
            .map(|shown| shown.kinds.clone())
            .unwrap_or_default();

        thread::spawn(move || {
            let facts = Box::new(Facts::read(&all, &kinds, &mimes, runs.as_ref()));

            post.send(Message::Do(Deed::Properties(Asked::Read(number, facts))))
        });
    }

    pub fn show_in_the_properties(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        match asked {
            Asked::Show(tab) => {
                if let Some(shown) = &mut self.doing.properties {
                    shown.tab = tab;
                }
            }

            Asked::Unfold => {
                if let Some(shown) = &mut self.doing.properties {
                    shown.is_advanced = !shown.is_advanced;
                }
            }

            Asked::Close => {
                self.doing.properties = None;
                self.stop_counting();
            }

            Asked::Read(number, facts) => {
                if self.doing.about.number == number
                    && let Some(shown) = &mut self.doing.properties
                {
                    shown.facts = *facts;
                }
            }

            Asked::RunOnDoubleClick(is_run) => self.run_on_double_click(is_run, desk),

            Asked::ApplyInside => desk.ask(
                Question::new(
                    words::properties_apply_title().to_owned(),
                    words::properties_apply_title_about().to_owned(),
                    words::properties_apply(),
                    Message::Do(Deed::AllowInside),
                )
                .or(common::not_now()),
            ),

            Asked::Sum(sum) => self.work_with_the_sums(sum, desk),
            Asked::OpenAlways(kind, program) => self.make_usual(&kind, &program, desk),
        }
    }
}

pub fn dialog(files: &Files) -> Option<Dialog<Message>> {
    let shown = files.doing.properties.as_ref()?;
    let told = Told {
        files,
        shown,
        now: ZonedDateTime::now(),
    };

    let tabs = [
        (words::properties_tab_general(), Tab::General),
        (words::properties_tab_permissions(), Tab::Permissions),
        (words::properties_tab_details(), Tab::Details),
    ];
    let chosen = tabs.iter().position(|(_, tab)| *tab == shown.tab);

    let switcher = Element::Switcher(
        tabs.iter()
            .map(|(text, tab)| Choice {
                text: (*text).to_owned(),
                tone: Tone::Plain,
                means: Message::Do(Deed::Properties(Asked::Show(*tab))),
            })
            .collect(),
        chosen,
    );
    let parts = match shown.tab {
        Tab::General => told.general(),
        Tab::Permissions => told.permissions(),
        Tab::Details => told.details(),
    };
    let key = format!("properties {} {:?}", files.doing.about.number, shown.tab);

    Some(Dialog {
        title: words::menu_properties().to_owned(),
        icon: Icon::Info,
        view: Element::close(vec![
            told.head(),
            Element::gap(10.0),
            switcher,
            Element::gap(10.0),
            Element::tab_of(
                format!("properties {}", files.doing.about.number),
                (chosen.unwrap_or_default(), key.clone()),
                Element::scrolled(key, Element::close(parts)),
            ),
        ]),
        wide: WIDE,
        tall: 0.0,
        closed: Message::Do(Deed::Properties(Asked::Close)),
    })
}

impl Told<'_> {
    fn all(&self) -> &[One] {
        &self.files.doing.about.all
    }

    fn only(&self) -> Option<&One> {
        match self.all() {
            [one] => Some(one),
            _ => None,
        }
    }

    fn are_folders(&self) -> bool {
        self.all().iter().all(|one| one.is_folder)
    }

    fn holds_folders(&self) -> bool {
        self.all().iter().any(|one| one.is_folder)
    }

    fn is_a_picture(&self) -> bool {
        self.only().is_some_and(|one| !one.is_folder)
            && self
                .shown
                .kind()
                .is_some_and(|kind| kind.starts_with("image/"))
    }

    fn is_a_drive(&self) -> bool {
        self.only().is_some_and(|one| {
            one.is_folder
                && one.points_to.is_none()
                && (one.path == Path::new(plugged::THIS_COMPUTER)
                    || self.drive_at(&one.path).is_some())
        })
    }

    fn drive_at(&self, path: &Path) -> Option<String> {
        self.files
            .plugged
            .drives
            .iter()
            .find(|drive| drive.at.as_deref() == Some(path))
            .map(|drive| drive.called())
    }

    fn drive_of(&self, path: &Path) -> String {
        let drives = self
            .files
            .plugged
            .drives
            .iter()
            .filter_map(|drive| Some((drive.at.as_deref()?, drive.called())));
        let shares = self.files.shares.joined.iter().map(|joined| {
            (
                joined.at(),
                self.files.shares.short_name_of(joined).to_owned(),
            )
        });

        drives
            .chain(shares)
            .filter(|(at, _)| path.starts_with(at))
            .max_by_key(|(at, _)| at.as_os_str().len())
            .map_or_else(|| words::place_this_computer().to_owned(), |(_, name)| name)
    }

    fn title(&self) -> String {
        match self.only() {
            Some(one) => self
                .drive_at(&one.path)
                .unwrap_or_else(|| title_of(&one.path)),
            None => words::properties_things(self.all().len() as u64),
        }
    }

    fn kind_in_words(&self) -> String {
        let named = self.shown.facts.kind_name.clone();

        if let Some(one) = self.only() {
            if self.is_a_drive() {
                return words::drive_label().to_owned();
            }

            return match (named, &one.points_to) {
                (Some(named), Some(_)) => words::kind_link_to(mid_sentence(&named)),
                (named, _) => named.unwrap_or_default(),
            };
        }

        let folders = self.all().iter().filter(|one| one.is_folder).count() as u64;
        let files = self.all().len() as u64 - folders;

        let counted = match (folders, files) {
            (0, files) => words::properties_files_count(files),
            (folders, 0) => words::properties_folders_count(folders),
            (folders, files) => words::properties_folders_and_files(files, folders),
        };

        match named {
            Some(_) if self.are_folders() => counted,
            Some(named) => words::properties_of_kind(named, counted),
            None if self.shown.kind().is_some() => counted,
            None => words::properties_of_several_kinds(counted),
        }
    }

    fn icon_of(&self, one: &One, place: usize, side: u32) -> Option<Picture> {
        let of_its_own = one
            .is_folder
            .then(|| self.files.places.icon_of(&one.path))
            .flatten();
        let of_the_drive = self.is_a_drive().then_some("drive-harddisk");
        let kind = self.shown.kinds.get(place).map_or(UNKNOWN, String::as_str);

        self.files.pictures.of(Wanted::Icon {
            name: of_the_drive.or(of_its_own).unwrap_or(kind).to_owned(),
            side: side * FINER,
        })
    }

    fn preview(&self, one: &One, side: u32) -> Option<Picture> {
        self.files.pictures.of(Wanted::Preview {
            path: one.path.clone(),
            changed: one.changed,
            side,
            from: Source::Itself,
        })
    }

    fn head(&self) -> Element<Message> {
        let title = Element::Text(Text {
            text: self.title(),
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        });
        let size = self
            .only()
            .filter(|one| !one.is_folder)
            .map(|_| self.size());
        let kind = Element::Text(Text {
            text: [Some(self.kind_in_words()), size]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        });

        let named = Element::close(vec![title, kind]);

        Element::row(vec![self.sign(), named])
    }

    fn size(&self) -> String {
        let about = &self.files.doing.about;

        match about.weight.bytes {
            0 if !about.is_counted => words::properties_counting().to_owned(),
            bytes => so_far(sized(bytes), about.is_counted),
        }
    }

    fn sign(&self) -> Element<Message> {
        const ICON: u32 = 40;
        const SMALL: u32 = 18;
        const APART: f32 = 4.0;
        const PREVIEW: (f32, f32) = (64.0, 42.0);
        const SHARPNESS: u32 = 256;
        const ROUND: f32 = 5.0;

        let preview = self
            .only()
            .filter(|_| self.is_a_picture())
            .and_then(|one| self.preview(one, SHARPNESS));

        if let Some(preview) = preview {
            let (wide, tall) = PREVIEW;

            let fitted = fitted(Rect::new(0.0, 0.0, wide, tall), &preview);

            return Element::Drawn(Drawn {
                wide: Some(fitted.width),
                tall,
                draw: Rc::new(move |rect, on| {
                    let at = rect.centered(rect.width, on.of(fitted.height));

                    on.picture(at, &preview);
                    round(at, on.of(ROUND), on.wear.ground, on);
                }),
            });
        }

        if let Some(one) = self.only() {
            let shown = self.icon_of(one, 0, ICON);

            return Element::Drawn(Drawn {
                wide: Some(ICON as f32),
                tall: ICON as f32,
                draw: Rc::new(move |rect, on| {
                    if let Some(picture) = &shown {
                        on.picture(fitted(rect, picture), picture);
                    }
                }),
            });
        }

        let shown: Vec<Picture> = self
            .all()
            .iter()
            .take(4)
            .enumerate()
            .filter_map(|(place, one)| self.icon_of(one, place, SMALL))
            .collect();

        Element::Drawn(Drawn {
            wide: Some(ICON as f32),
            tall: ICON as f32,
            draw: Rc::new(move |rect, on| {
                let (side, apart) = (on.of(SMALL as f32), on.of(APART));

                for (place, picture) in shown.iter().enumerate() {
                    let at = Rect::new(
                        rect.x + (side + apart) * (place % 2) as f32,
                        rect.y + (side + apart) * (place / 2) as f32,
                        side,
                        side,
                    );

                    on.picture(at, picture);
                }
            }),
        })
    }

    fn general(&self) -> Vec<Element<Message>> {
        let about = &self.files.doing.about;
        let kind = self.kind_in_words();
        let mut rows = Vec::new();

        if !kind.is_empty() && self.only().is_some() {
            rows.push(said(words::sort_kind(), kind));
        }

        if let Some(folder) = about.shared(|one| one.path.parent().map(Path::to_path_buf)) {
            rows.extend(folder.map(|folder| copied(words::properties_where(), folder)));
        } else {
            rows.push(said(
                words::properties_where(),
                words::properties_several_places(),
            ));
        }

        if self.holds_folders() {
            rows.push(self.holds());
        }

        rows.push(said(words::sort_size(), self.size()));

        if let Some(one) = self.only() {
            rows.push(said(words::sort_changed(), self.dated(one.changed)));
            rows.extend(
                one.made
                    .map(|made| said(words::sort_created(), self.dated(made))),
            );
        }

        rows.extend(self.opens_with());
        rows.extend(self.runs_on_double_click());

        vec![Element::Properties(rows)]
    }

    fn holds(&self) -> Element<Message> {
        let about = &self.files.doing.about;
        let themselves = self.all().iter().filter(|one| one.is_folder).count() as u64;

        let folders = about.weight.folders.saturating_sub(themselves);
        let text = words::properties_holds_summary(
            words::properties_files_count(about.weight.files),
            words::properties_folders_count(folders),
        );
        let still = if about.is_counted {
            ""
        } else {
            words::properties_still_counting()
        };

        Element::setting(
            words::properties_holds(),
            still,
            Setting::Said(Said {
                is_working: !about.is_counted,
                ..Said::of(text)
            }),
            None,
        )
    }

    fn opens_with(&self) -> Option<Element<Message>> {
        const SIDE: u32 = 18;

        let kind = self.shown.kind().filter(|kind| *kind != FOLDER)?;

        if self.holds_folders() {
            return None;
        }

        let programs = self.files.openers.of(kind, &self.files.mimes);
        let chosen = (!programs.is_empty()).then_some(0);
        let mut all: Vec<Offer<Message>> = programs
            .into_iter()
            .map(|program| Offer {
                text: program.name.clone(),
                picture: program.icon.as_deref().and_then(|name| {
                    self.files.pictures.of(Wanted::Icon {
                        name: name.to_owned(),
                        side: SIDE * FINER,
                    })
                }),
                means: Message::Do(Deed::Properties(Asked::OpenAlways(
                    kind.to_owned(),
                    program.id.clone(),
                ))),
            })
            .collect();

        all.push(Offer {
            text: words::properties_another_program().to_owned(),
            picture: None,
            means: Message::ChooseAProgram(self.files.doing.about.paths()),
        });

        Some(Element::setting(
            words::properties_opens_with(),
            "",
            Setting::Offers(Offers {
                all,
                chosen,
                unless_chosen: words::properties_nothing_yet().to_owned(),
            }),
            None,
        ))
    }

    fn runs_on_double_click(&self) -> Option<Element<Message>> {
        let is_run = self.shown.facts.is_run_by_double_click?;
        let turned = Message::Do(Deed::Properties(Asked::RunOnDoubleClick(!is_run)));

        Some(Element::setting(
            words::properties_run_on_double_click(),
            words::properties_run_on_double_click_about(),
            Setting::Switch {
                is_on: is_run,
                turned,
            },
            None,
        ))
    }

    fn may_change(&self) -> bool {
        self.files.doing.about.are_theirs() || self.files.admin.helper().is_some()
    }

    fn owner_in_words(&self, owner: Option<u32>) -> String {
        let Some(owner) = owner else {
            return words::properties_several_people().to_owned();
        };
        let name = self.files.doing.about.people.of(owner);

        if owner == getuid().as_raw() {
            words::properties_owner_you(name)
        } else {
            name
        }
    }

    fn group_in_words(&self, group: Option<u32>) -> String {
        group.map_or_else(
            || words::properties_several_groups().to_owned(),
            |group| self.files.doing.about.groups.of(group),
        )
    }

    fn may_of(&self, whose: Whose) -> Option<Option<May>> {
        self.files
            .doing
            .about
            .shared(|one| May::of(one.mode, whose))
    }

    fn may_in_words(&self, whose: Whose) -> &'static str {
        match self.may_of(whose) {
            Some(Some(may)) => may.name(),
            Some(None) => words::properties_something_else(),
            None => words::properties_differs(),
        }
    }

    fn may_offers(&self, whose: Whose) -> Setting<Message> {
        let may = self.may_of(whose).flatten();

        Setting::Offers(Offers {
            chosen: may.and_then(|may| May::ALL.iter().position(|known| *known == may)),
            unless_chosen: self.may_in_words(whose).to_owned(),
            all: May::ALL
                .into_iter()
                .map(|may| allowing(may.name().to_owned(), Allowed::To(whose, may)))
                .collect(),
        })
    }

    fn owner_row(&self, owner: Option<u32>) -> Element<Message> {
        let control = self.may_offers(Whose::Owner);

        if self.files.admin.helper().is_none() {
            return Element::setting(
                words::detail_owner(),
                self.owner_in_words(owner),
                control,
                None,
            );
        }

        let people = self.files.doing.about.people_to_choose();

        Element::Offering {
            name: words::detail_owner().to_owned(),
            about: Offers {
                chosen: people.iter().position(|(_, number)| owner == Some(*number)),
                unless_chosen: self.owner_in_words(owner),
                all: people
                    .into_iter()
                    .map(|(name, number)| allowing(name, Allowed::Owner(number)))
                    .collect(),
            },
            control,
        }
    }

    fn group_row(&self, group: Option<u32>) -> Element<Message> {
        let groups = self.files.doing.about.groups_to_choose();

        Element::Offering {
            name: words::properties_group().to_owned(),
            about: Offers {
                chosen: groups.iter().position(|(_, number)| group == Some(*number)),
                unless_chosen: self.group_in_words(group),
                all: groups
                    .into_iter()
                    .map(|(name, number)| allowing(name, Allowed::Group(number)))
                    .collect(),
            },
            control: self.may_offers(Whose::Group),
        }
    }

    fn permissions(&self) -> Vec<Element<Message>> {
        let about = &self.files.doing.about;
        let owner = about.shared(|one| one.owner);
        let group = about.shared(|one| one.group);
        let mode = about.shared(|one| one.mode);
        let numbers = Setting::Said(Said {
            is_code: true,
            ..Said::of(mode.map_or_else(|| words::properties_differs().to_owned(), numbers_of))
        });
        let numbers = Element::setting(words::properties_in_numbers(), "", numbers, None);

        if !self.may_change() {
            let others = [
                (
                    words::detail_owner(),
                    self.owner_in_words(owner),
                    Whose::Owner,
                ),
                (
                    words::properties_group(),
                    self.group_in_words(group),
                    Whose::Group,
                ),
                (
                    words::properties_everyone_else(),
                    String::new(),
                    Whose::Others,
                ),
            ];
            let mut rows: Vec<Element<Message>> = others
                .into_iter()
                .map(|(name, who, whose)| {
                    let may = Setting::Said(Said::of(self.may_in_words(whose)));

                    Element::setting(name, who, may, None)
                })
                .collect();

            rows.push(numbers);
            return vec![Element::Properties(rows)];
        }

        let mut rows = vec![
            self.owner_row(owner),
            self.group_row(group),
            Element::setting(
                words::properties_everyone_else(),
                "",
                self.may_offers(Whose::Others),
                None,
            ),
        ];

        if self.are_folders() {
            let apply = mode.map(|_| Message::Do(Deed::Properties(Asked::ApplyInside)));

            rows.push(Element::setting(
                words::properties_apply_inside(),
                words::properties_apply_inside_about(),
                Setting::Press {
                    text: words::properties_apply_more().to_owned(),
                    means: apply,
                },
                None,
            ));
        }

        rows.push(Element::setting(
            words::properties_advanced(),
            "",
            Setting::Folds {
                is_open: self.shown.is_advanced,
                turned: Message::Do(Deed::Properties(Asked::Unfold)),
            },
            None,
        ));

        if self.shown.is_advanced {
            if !self.holds_folders() {
                let is_run = about.shared(|one| can_be_run(one.mode));
                let turned = Message::Do(Deed::Allow(Allowed::ToBeRun(is_run != Some(true))));
                let differs = if is_run.is_none() {
                    words::properties_differs()
                } else {
                    ""
                };

                rows.push(Element::setting(
                    words::properties_run_as_program(),
                    differs,
                    Setting::Switch {
                        is_on: is_run == Some(true),
                        turned,
                    },
                    None,
                ));
            }

            rows.push(numbers);
        }

        let mut parts = vec![Element::Properties(rows)];

        if self.only().is_none() {
            parts.push(Element::gap(4.0));
            parts.push(Element::Text(Text {
                text: words::properties_changed_for_all(self.all().len() as u64),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }));
        }

        parts
    }

    fn details(&self) -> Vec<Element<Message>> {
        let mut parts = Vec::new();

        if let Some(to) = self.only().and_then(|one| one.points_to.clone()) {
            parts.push(Element::Properties(vec![copied(
                words::properties_points_to(),
                to,
            )]));
        }

        if self.is_a_drive() {
            parts.push(self.how_full());
        }

        let (heading, of_its_kind) = self.of_its_kind();

        if !of_its_kind.is_empty() {
            parts.push(headed(heading));
            parts.push(Element::Properties(of_its_kind));
        }

        if self.is_a_drive() {
            return parts;
        }

        if !parts.is_empty() {
            parts.push(Element::gap(6.0));
        }

        if !heading.is_empty() {
            parts.push(headed(words::properties_file()));
        }

        parts.push(Element::Properties(self.of_the_file()));

        if self.only().is_some_and(|one| !one.is_folder) {
            parts.push(Element::gap(6.0));
            parts.push(checksum::rows(&self.shown.sums));
        }

        parts
    }

    fn how_full(&self) -> Element<Message> {
        let mut rows: Vec<Element<Message>> = self
            .shown
            .facts
            .space
            .and_then(how_full)
            .into_iter()
            .collect();

        rows.extend(
            self.shown
                .facts
                .formatted_as
                .as_ref()
                .map(|formatted| said(words::drive_formatted_as(), formatted)),
        );
        Element::Properties(rows)
    }

    fn of_its_kind(&self) -> (&'static str, Vec<Element<Message>>) {
        let facts = &self.shown.facts;
        let mut rows = Vec::new();

        if let Some(shot) = &facts.shot {
            let exposure = shot.exposed(in_tenths);
            let taken = shot.taken.and_then(|taken| {
                let day = civil::Date::new(
                    i16::try_from(taken.year).ok()?,
                    i8::try_from(taken.month).ok()?,
                    i8::try_from(taken.day).ok()?,
                )
                .ok()?;
                let time = civil::Time::new(
                    i8::try_from(taken.hour).ok()?,
                    i8::try_from(taken.minute).ok()?,
                    0,
                    0,
                )
                .ok()?;

                Some(words::date_at(
                    self.files.dates.date_in_full(day),
                    self.files.dates.time(time),
                ))
            });

            let told = [
                (words::properties_dimensions(), shot.size.map(dimensions)),
                (words::properties_camera(), shot.camera()),
                (words::properties_lens(), shot.lens.clone()),
                (words::properties_exposure(), exposure),
                (words::properties_taken(), taken),
            ];

            rows.extend(
                told.into_iter()
                    .filter_map(|(name, text)| Some(said(name, text?))),
            );
            return (words::properties_picture(), rows);
        }

        if let Some(media) = &facts.media {
            let is_a_film = self
                .shown
                .kind()
                .is_some_and(|kind| kind.starts_with("video/"));
            let sound = (!media.sound.is_empty()).then(|| media.sound.join(", "));
            let told = [
                (words::properties_artist(), media.artist.clone()),
                (words::properties_album(), media.album.clone()),
                (
                    words::properties_length(),
                    media.length.map(|length| lasting(length.as_secs())),
                ),
                (words::properties_dimensions(), media.size.map(dimensions)),
                (common::sound(), sound),
            ];

            rows.extend(
                told.into_iter()
                    .filter_map(|(name, text)| Some(said(name, text?))),
            );
            return (
                if is_a_film {
                    words::properties_film()
                } else {
                    words::properties_music()
                },
                rows,
            );
        }

        if let Some(program) = &facts.program {
            let from = match &program.from {
                From::Package(name) => words::properties_from_package(name),
                From::Flatpak(Some(remote)) => words::properties_from_flatpak(remote),
                From::Flatpak(None) => words::properties_flatpak().to_owned(),
                From::Snap => words::properties_snap().to_owned(),
                From::AppImage => words::properties_appimage().to_owned(),
            };

            rows.extend(
                program
                    .version
                    .as_ref()
                    .map(|version| said(words::properties_version(), version)),
            );
            rows.push(said(words::properties_comes_from(), from));
            return (words::properties_program(), rows);
        }

        ("", rows)
    }

    fn of_the_file(&self) -> Vec<Element<Message>> {
        let about = &self.files.doing.about;
        let is_a_picture = self.is_a_picture();
        let mut rows = Vec::new();

        if let Some(one) = self.only() {
            rows.push(said(words::properties_last_opened(), self.dated(one.read)));
        }

        let on_the_drive = match about.weight.on_the_drive {
            0 if !about.is_counted => words::properties_counting().to_owned(),
            bytes => so_far(sized(bytes), about.is_counted),
        };

        rows.push(said(words::properties_size_on_drive(), on_the_drive));

        if is_a_picture {
            return rows;
        }

        if let Some(first) = self.all().first() {
            rows.push(said(words::drive_label(), self.drive_of(&first.path)));
        }

        rows.extend(
            self.shown
                .facts
                .space
                .map(|space| said(words::properties_free_on_it(), sized(space.free))),
        );
        rows
    }

    fn dated(&self, second: i64) -> String {
        dated(second, &self.now, &self.files.dates)
    }
}

pub fn said(name: &str, text: impl Into<String>) -> Element<Message> {
    Element::setting(name, "", Setting::Said(Said::of(text)), None)
}

pub fn how_full(space: Space) -> Option<Element<Message>> {
    (space.whole > 0).then_some(())?;

    let used = words::status_used_of(
        sized(space.whole.saturating_sub(space.free)),
        sized(space.whole),
    );
    let free = words::status_free(sized(space.free));

    Some(Element::close(vec![
        Element::setting(
            words::properties_used(),
            free,
            Setting::Said(Said::of(used)),
            None,
        ),
        Element::Progress(space.full()),
    ]))
}

fn copied(name: &str, path: PathBuf) -> Element<Message> {
    let text = path.display().to_string();
    let copies = (Icon::Copy, Message::CopyThePaths(vec![path]));

    Element::setting(
        name,
        "",
        Setting::Said(Said {
            beside: Some(copies),
            ..Said::of(text)
        }),
        None,
    )
}

fn allowing(text: String, allowed: Allowed) -> Offer<Message> {
    Offer {
        text,
        picture: None,
        means: Message::Do(Deed::Allow(allowed)),
    }
}

fn headed(heading: &str) -> Element<Message> {
    Element::close(vec![Element::label(heading), Element::gap(2.0)])
}

fn fitted(within: Rect, picture: &Picture) -> Rect {
    let (width, height) = (
        picture.size.width.max(1) as f32,
        picture.size.height.max(1) as f32,
    );

    let scale = (within.width / width).min(within.height / height);

    within.centered((width * scale).round(), (height * scale).round())
}

fn round(rect: Rect, radius: f32, behind: vde_core::Rgb, on: &mut Sketch<'_>) {
    on.border(rect.inset(-radius), behind, 2.0 * radius, radius);
}

fn so_far(size: String, is_counted: bool) -> String {
    if is_counted {
        size
    } else {
        words::properties_size_so_far(size)
    }
}

fn numbers_of(mode: u32) -> String {
    let letters = spelled(mode);
    let letters = letters
        .split_once(',')
        .map_or(letters.as_str(), |(letters, _)| letters);

    format!("{mode:03o} · {letters}")
}

fn dimensions((across, down): (u32, u32)) -> String {
    format!("{across} × {down}")
}

fn in_tenths(number: f64) -> String {
    let tenths = (number * 10.0).round() / 10.0;

    vde_words::numbers().shortest(tenths, 1)
}

fn lasting(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);

    match (hours, minutes) {
        (0, 0) => words::properties_lasting_seconds(seconds),
        (0, _) => words::properties_lasting_minutes_seconds(minutes, seconds),
        _ => words::properties_lasting_hours_minutes(hours, minutes),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use rustix::process::{getgid, getgroups, getuid};
    use vde_programs::{Entry, Group, Kind, Openers};
    use vde_toolkit::{App, Desk, Element, Offers, Setting, Wish};
    use vde_work::{About, Algorithm, Allowed, Folder, Weight};

    use super::{Asked, Facts, Tab};
    use crate::{
        checksum::Sum,
        doing::Deed,
        files::{Files, Message},
    };

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-properties-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn file(&self, name: &str, holds: impl AsRef<[u8]>, mode: u32) -> PathBuf {
            let path = self.at(name);

            fs::write(&path, holds).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }

        fn folder(&self, name: &str, mode: u32) -> PathBuf {
            let path = self.at(name);

            fs::create_dir_all(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn send(files: &mut Files, message: Message) {
        files.update(message, &mut Desk::default());
    }

    fn ask(files: &mut Files, asked: Asked) {
        send(files, Message::Do(Deed::Properties(asked)));
    }

    fn tell_about(files: &mut Files, paths: &[PathBuf]) {
        let mut desk = Desk::default();

        files.update(Message::Do(Deed::TellAbout(paths.to_vec())), &mut desk);

        let found = desk
            .next_posted(Duration::from_secs(10))
            .expect("what was found");

        assert!(matches!(found, Message::Do(Deed::Found(..))));

        files.update(found, &mut desk);
    }

    fn told_about(folder: &Path, paths: &[PathBuf], kinds: &[&str]) -> Files {
        let mut files = Files::new(folder.to_path_buf());

        tell_about(&mut files, paths);

        let runs = files.double_click_runs();

        let shown = files.doing.properties.as_mut().unwrap();

        shown.kinds = kinds.iter().map(|kind| (*kind).to_owned()).collect();

        let facts = Facts::read(
            &files.doing.about.all,
            &shown.kinds,
            &files.mimes,
            runs.as_ref(),
        );

        let number = files.doing.about.number;

        ask(&mut files, Asked::Read(number, Box::new(facts)));
        files
    }

    fn counted(files: &mut Files, weight: Weight, is_counted: bool) {
        let number = files.doing.about.number;

        send(files, Message::Do(Deed::Weighs(number, weight, is_counted)));
    }

    fn control_words(control: &Setting<Message>) -> String {
        match control {
            Setting::Said(said) => {
                let working = if said.is_working { "◌ " } else { "" };
                let beside = if said.beside.is_some() { " ⧉" } else { "" };

                format!("{working}{}{beside}", said.text)
            }

            Setting::Offers(offers) => format!("{} ▾", offers.text()),

            Setting::Press { text, means } => {
                let off = if means.is_none() { " (off)" } else { "" };

                format!("{text}{off}")
            }

            Setting::Switch { is_on, .. } => (if *is_on { "on" } else { "off" }).to_owned(),
            Setting::Folds { is_open, .. } => (if *is_open { "v" } else { ">" }).to_owned(),
            _ => String::new(),
        }
    }

    fn words(element: &Element<Message>, into: &mut Vec<String>) {
        match element {
            Element::Several(_, all) | Element::Properties(all) => {
                all.iter().for_each(|element| words(element, into));
            }

            Element::Scrolled(_, inner) => words(inner, into),
            Element::Paged(paged) => words(&paged.inner, into),
            Element::Text(text) => into.push(text.text.clone()),

            Element::Setting {
                name,
                about,
                control,
                ..
            } => {
                let about = if about.is_empty() {
                    String::new()
                } else {
                    format!(" ({about})")
                };

                into.push(format!("{name}{about}: {}", control_words(control)));
            }

            Element::Offering {
                name,
                about,
                control,
            } => into.push(format!(
                "{name} ({} ▾): {}",
                about.text(),
                control_words(control)
            )),

            Element::Progress(_) => into.push("bar".to_owned()),
            _ => {}
        }
    }

    fn shown(files: &Files) -> Vec<String> {
        let mut into = Vec::new();

        words(&files.dialog().unwrap().view, &mut into);
        into
    }

    fn tab(files: &mut Files, tab: Tab) -> Vec<String> {
        ask(files, Asked::Show(tab));
        shown(files)
    }

    fn offers_of<'a>(element: &'a Element<Message>, row: &str) -> Option<&'a Offers<Message>> {
        match element {
            Element::Several(_, all) | Element::Properties(all) => {
                all.iter().find_map(|element| offers_of(element, row))
            }

            Element::Scrolled(_, inner) => offers_of(inner, row),
            Element::Paged(paged) => offers_of(&paged.inner, row),

            Element::Setting {
                name,
                control: Setting::Offers(offers),
                ..
            } if name == row => Some(offers),

            Element::Offering {
                name,
                control: Setting::Offers(offers),
                ..
            } if name == row => Some(offers),

            _ => None,
        }
    }

    fn choose(files: &mut Files, row: &str, wanted: &str) {
        let view = files.dialog().unwrap().view;
        let offers = offers_of(&view, row).unwrap();
        let offer = offers.all.iter().find(|offer| offer.text == wanted);

        send(files, offer.unwrap().means.clone());
    }

    fn mode_of(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    fn wait_until(is_so: impl Fn() -> bool) {
        let started = Instant::now();

        while !is_so() {
            assert!(started.elapsed() < Duration::from_secs(10));

            thread::sleep(Duration::from_millis(5));
        }
    }

    fn row<'a>(rows: &'a [String], start: &str) -> Option<&'a str> {
        rows.iter()
            .find(|row| row.starts_with(start))
            .map(String::as_str)
    }

    fn openers() -> Openers {
        let program = |name: &str| Entry {
            id: format!("{name}.desktop"),
            name: name.to_owned(),
            about: String::new(),
            kind: Kind::Other,
            group: Group::Tools,
            icon: None,
            window: None,
            command: "true".to_owned(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: vec!["text/plain".to_owned()],
            actions: Vec::new(),
        };

        Openers::with(vec![program("First"), program("Second")], &[])
    }

    #[test]
    fn every_tab_of_a_folder_says_what_it_is_and_who_may_change_it() {
        let scratch = Scratch::new("folder");
        let folder = scratch.folder("kept", 0o755);

        scratch.file("kept/one", "12345", 0o644);

        let mut files = told_about(&scratch.0, &[folder], &["inode/directory"]);

        let general = shown(&files);

        assert_eq!(general[0], "kept");
        assert_eq!(
            row(&general, "Location"),
            Some(format!("Location: {} ⧉", scratch.0.display()).as_str())
        );
        assert_eq!(
            row(&general, "Contents"),
            Some("Contents (Still calculating): ◌ 0 files, 0 folders")
        );
        assert!(row(&general, "Modified").is_some());
        assert_eq!(row(&general, "Opens with"), None);

        let permissions = tab(&mut files, Tab::Permissions);

        assert!(
            row(&permissions, "Owner (")
                .unwrap()
                .ends_with("(you)): Can view and change ▾")
        );
        assert!(
            row(&permissions, "Group (")
                .unwrap()
                .ends_with("▾): Can view ▾")
        );
        assert_eq!(row(&permissions, "Others"), Some("Others: Can view ▾"));
        assert_eq!(
            row(&permissions, "Apply to contents"),
            Some(
                "Apply to contents (Give all files and folders inside the same permissions): Apply…"
            )
        );
        assert_eq!(row(&permissions, "Advanced"), Some("Advanced: >"));
        assert_eq!(row(&permissions, "Octal"), None);

        ask(&mut files, Asked::Unfold);

        let unfolded = shown(&files);

        assert_eq!(row(&unfolded, "Octal"), Some("Octal: 755 · rwxr-xr-x"));
        assert_eq!(row(&unfolded, "Allow running as a program"), None);

        let details = tab(&mut files, Tab::Details);

        assert!(row(&details, "Last opened").is_some());
        assert!(row(&details, "Size on disk").is_some());
        assert_eq!(row(&details, "Drive"), Some("Drive: This computer"));
        assert!(row(&details, "Free space").is_some());
    }

    #[test]
    fn checksums_are_worked_out_only_once_they_are_asked_for() {
        let scratch = Scratch::new("checksum");
        let file = scratch.file("abc.iso", "abc", 0o644);

        let mut files = told_about(&scratch.0, &[file], &["application/x-iso9660-image"]);
        let mut desk = Desk::default();

        let details = tab(&mut files, Tab::Details);

        assert_eq!(
            row(&details, "Checksums"),
            Some("Checksums (MD5, SHA-256 and more): Calculate")
        );
        assert!(files.doing.summing.is_none());

        files.update(
            Message::Do(Deed::Properties(Asked::Sum(Sum::Work))),
            &mut desk,
        );

        assert!(row(&shown(&files), "Checksums").unwrap().contains('◌'));

        while row(&shown(&files), "MD5").is_none() {
            let posted = desk.next_posted(Duration::from_secs(10)).unwrap();

            files.update(posted, &mut desk);
        }

        assert_eq!(
            row(&shown(&files), "MD5"),
            Some("MD5: 900150983cd24fb0d6963f7d28e17f72 ⧉")
        );
        assert_eq!(row(&shown(&files), "Checksums"), None);

        files.update(
            Message::Do(Deed::Properties(Asked::Sum(Sum::Copy(Algorithm::Crc32)))),
            &mut desk,
        );

        assert!(desk.wishes().contains(&Wish::Copy("352441c2".to_owned())));
    }

    #[test]
    fn a_picture_shows_what_the_camera_wrote_and_what_opens_it() {
        let scratch = Scratch::new("picture");
        let header = [64_u32.to_be_bytes(), 48_u32.to_be_bytes()].concat();
        let exif = [
            &b"MM\0\x2a\0\0\0\x08\0\x01"[..],
            &[0x01, 0x10, 0, 2, 0, 0, 0, 4],
            b"Box\0",
            &[0; 4],
        ]
        .concat();
        let chunk = |kind: &[u8], body: &[u8]| {
            let length = (body.len() as u32).to_be_bytes();

            [&length[..], kind, body, &[0; 4]].concat()
        };

        let png = [
            b"\x89PNG\r\n\x1a\n".to_vec(),
            chunk(b"IHDR", &header),
            chunk(b"eXIf", &exif),
            chunk(b"IEND", &[]),
        ]
        .concat();
        let picture = scratch.file("small.png", png, 0o644);
        let mut files = told_about(&scratch.0, &[picture], &["image/png"]);

        let general = shown(&files);

        assert_eq!(
            row(&general, "Opens with"),
            Some("Opens with: Nothing yet ▾")
        );
        assert_eq!(row(&general, "Contents"), None);
        assert!(row(&general, "Created").is_some());

        let permissions = tab(&mut files, Tab::Permissions);

        assert_eq!(row(&permissions, "Apply to contents"), None);

        let details = tab(&mut files, Tab::Details);

        assert!(details.contains(&"Image".to_owned()));
        assert_eq!(row(&details, "Dimensions"), Some("Dimensions: 64 × 48"));
        assert_eq!(row(&details, "Camera"), Some("Camera: Box"));
        assert_eq!(row(&details, "Lens"), None);
        assert!(details.contains(&"File".to_owned()));
        assert_eq!(row(&details, "Drive:"), None);
    }

    #[test]
    fn the_entry_of_a_snap_says_that_it_comes_from_snap() {
        let scratch = Scratch::new("snap");
        let entry = scratch.file(
            "draw.desktop",
            "[Desktop Entry]\nType=Application\nExec=x\nX-SnapInstanceName=vde-test-draw\n",
            0o644,
        );

        let mut files = told_about(&scratch.0, &[entry], &["application/x-desktop"]);

        let details = tab(&mut files, Tab::Details);

        assert_eq!(row(&details, "Source"), Some("Source: Snap"));
        assert_eq!(row(&details, "Version"), None);
    }

    #[test]
    fn a_type_2_app_image_shows_its_source_and_version_in_properties() {
        let scratch = Scratch::new("appimage");
        let with_version = scratch.file(
            "Draw.AppImage",
            crate::squashfs::tests::Builder::new(crate::squashfs::tests::Kind::Gzip)
                .file_in_fragment(
                    "draw.desktop",
                    "[Desktop Entry]\nType=Application\nName=Draw\nX-AppImage-Version=4.2.1\n",
                )
                .build(),
            0o755,
        );
        let without_version = scratch.file(
            "Plain.AppImage",
            crate::squashfs::tests::Builder::new(crate::squashfs::tests::Kind::Zstd)
                .file_in_fragment(
                    "draw.desktop",
                    "[Desktop Entry]\nType=Application\nVersion=1.5\nName=Draw\n",
                )
                .build(),
            0o755,
        );

        let mut files = told_about(&scratch.0, &[with_version], &["application/x-executable"]);

        let details = tab(&mut files, Tab::Details);

        assert_eq!(row(&details, "Source"), Some("Source: AppImage"));
        assert_eq!(row(&details, "Version"), Some("Version: 4.2.1"));

        let mut files = told_about(
            &scratch.0,
            &[without_version],
            &["application/x-executable"],
        );

        let details = tab(&mut files, Tab::Details);

        assert_eq!(row(&details, "Source"), Some("Source: AppImage"));
        assert_eq!(row(&details, "Version"), None);
    }

    #[test]
    fn a_link_says_where_it_points() {
        let scratch = Scratch::new("link");
        let file = scratch.file("real", "", 0o644);
        let link = scratch.at("seen");

        std::os::unix::fs::symlink(&file, &link).unwrap();

        let mut files = told_about(&scratch.0, &[link], &["text/plain"]);

        let details = tab(&mut files, Tab::Details);

        assert_eq!(
            row(&details, "Link target"),
            Some(format!("Link target: {} ⧉", file.display()).as_str())
        );
    }

    #[test]
    fn somebody_elses_file_is_told_without_anything_to_change() {
        let scratch = Scratch::new("theirs");
        let file = scratch.file("kept", "", 0o640);

        let mut files = told_about(&scratch.0, std::slice::from_ref(&file), &["text/plain"]);

        if getuid().is_root() {
            return;
        }

        files.doing.about = About::of(&[file], files.doing.about.number);
        files.doing.about.all[0].owner = getuid().as_raw() + 1;

        let permissions = tab(&mut files, Tab::Permissions);

        assert!(
            row(&permissions, "Owner (")
                .unwrap()
                .ends_with("): Can view and change")
        );
        assert!(
            row(&permissions, "Group (")
                .unwrap()
                .ends_with("): Can view")
        );
        assert_eq!(row(&permissions, "Others"), Some("Others: No access"));
        assert_eq!(row(&permissions, "Octal"), Some("Octal: 640 · rw-r-----"));
        assert_eq!(row(&permissions, "Advanced"), None);
        assert!(!permissions.iter().any(|row| row.contains('▾')));
    }

    #[test]
    fn several_things_are_told_together_and_differ_where_they_do() {
        let scratch = Scratch::new("several");
        let all = [
            scratch.folder("folder", 0o755),
            scratch.file("open", "1", 0o644),
            scratch.file("closed", "22", 0o600),
            scratch.file("run", "333", 0o755),
        ];
        let kinds = ["inode/directory", "text/plain", "text/plain", "text/plain"];

        let mut files = told_about(&scratch.0, &all, &kinds);

        counted(
            &mut files,
            Weight {
                files: 3,
                folders: 1,
                bytes: 6,
                on_the_drive: 4096,
            },
            true,
        );

        let general = shown(&files);

        assert_eq!(
            general[..2],
            ["4 items", "1 folder and 3 files, different types"]
        );
        assert_eq!(
            row(&general, "Contents"),
            Some("Contents: 3 files, 0 folders")
        );
        assert_eq!(row(&general, "Size"), Some("Size: 6 B"));
        assert_eq!(row(&general, "Modified"), None);
        assert_eq!(row(&general, "Opens with"), None);

        ask(&mut files, Asked::Unfold);

        let permissions = tab(&mut files, Tab::Permissions);

        assert!(
            row(&permissions, "Owner (")
                .unwrap()
                .ends_with("(you)): Can view and change ▾")
        );
        assert_eq!(row(&permissions, "Others"), Some("Others: Mixed ▾"));
        assert_eq!(row(&permissions, "Octal"), Some("Octal: Mixed"));
        assert_eq!(row(&permissions, "Allow running as a program"), None);
        assert_eq!(row(&permissions, "Apply to contents"), None);
        assert_eq!(permissions.last().unwrap(), "Changes apply to all 4 items.");

        let details = tab(&mut files, Tab::Details);

        assert_eq!(row(&details, "Last opened"), None);
        assert_eq!(row(&details, "Size on disk"), Some("Size on disk: 4.1 kB"));
    }

    #[test]
    fn what_is_chosen_for_who_may_is_done_to_all_of_them() {
        let scratch = Scratch::new("allow");
        let all = [
            scratch.file("one", "", 0o644),
            scratch.file("two", "", 0o600),
        ];

        let mut files = told_about(&scratch.0, &all, &["text/plain", "text/plain"]);

        ask(&mut files, Asked::Show(Tab::Permissions));
        choose(&mut files, "Others", "Can view and change");

        wait_until(|| mode_of(&all[0]) == 0o646 && mode_of(&all[1]) == 0o606);

        let run = Message::Do(Deed::Allow(Allowed::ToBeRun(true)));

        send(&mut files, run);
        wait_until(|| mode_of(&all[0]) == 0o757);
    }

    #[test]
    fn a_group_of_the_person_is_given_by_choosing_it() {
        let scratch = Scratch::new("group");
        let file = scratch.file("one", "", 0o644);
        let other = getgroups()
            .unwrap()
            .into_iter()
            .find(|group| *group != getgid());
        let Some(other) = other else {
            return;
        };

        let mut files = told_about(&scratch.0, std::slice::from_ref(&file), &["text/plain"]);

        let name = files.doing.about.groups.of(other.as_raw());

        ask(&mut files, Asked::Show(Tab::Permissions));

        let view = files.dialog().unwrap().view;
        let chosen = group_list(&view)
            .and_then(|offers| offers.all.iter().find(|offer| offer.text == name))
            .unwrap();

        send(&mut files, chosen.means.clone());
        wait_until(|| {
            std::os::unix::fs::MetadataExt::gid(&fs::metadata(&file).unwrap()) == other.as_raw()
        });
    }

    fn group_list(element: &Element<Message>) -> Option<&Offers<Message>> {
        match element {
            Element::Several(_, all) | Element::Properties(all) => all.iter().find_map(group_list),
            Element::Scrolled(_, inner) => group_list(inner),
            Element::Paged(paged) => group_list(&paged.inner),
            Element::Offering { name, about, .. } if name == "Group" => Some(about),
            _ => None,
        }
    }

    #[test]
    fn what_is_inside_is_given_the_same_only_once_it_is_said_yes_to() {
        let scratch = Scratch::new("inside");
        let folder = scratch.folder("kept", 0o700);
        let inside = scratch.file("kept/one", "", 0o644);

        let mut files = told_about(&scratch.0, &[folder], &["inode/directory"]);

        ask(&mut files, Asked::ApplyInside);
        thread::sleep(Duration::from_millis(50));

        assert_eq!(mode_of(&inside), 0o644);

        send(&mut files, Message::Do(Deed::AllowInside));
        wait_until(|| mode_of(&inside) == 0o600);
    }

    #[test]
    fn a_program_chosen_to_open_a_kind_is_kept_as_the_usual_one() {
        let scratch = Scratch::new("opens");
        let file = scratch.file("note.txt", "", 0o644);
        let list = scratch.at("mimeapps.list");

        let mut files = told_about(&scratch.0, &[file], &["text/plain"]);

        files.openers = Arc::new(openers());
        files.usual_kept_in = Some(list.clone());

        assert_eq!(
            row(&shown(&files), "Opens with"),
            Some("Opens with: First ▾")
        );

        let view = files.dialog().unwrap().view;
        let offered: Vec<&str> = offers_of(&view, "Opens with")
            .unwrap()
            .all
            .iter()
            .map(|offer| offer.text.as_str())
            .collect();

        assert_eq!(offered, ["First", "Second", "Other app…"]);

        choose(&mut files, "Opens with", "Second");

        wait_until(|| {
            fs::read_to_string(&list).is_ok_and(|text| text.contains("text/plain=Second.desktop"))
        });

        assert_eq!(
            row(&shown(&files), "Opens with"),
            Some("Opens with: Second ▾")
        );
    }

    #[test]
    fn the_count_goes_on_while_it_is_open_and_is_said_to_be_done() {
        let scratch = Scratch::new("count");
        let folder = scratch.folder("kept", 0o755);

        let mut files = told_about(&scratch.0, &[folder], &["inode/directory"]);
        let so_far = Weight {
            files: 1284,
            folders: 38,
            bytes: 4_600_000_000,
            on_the_drive: 4_700_000_000,
        };

        counted(&mut files, so_far, false);

        let going = shown(&files);

        assert_eq!(
            row(&going, "Contents"),
            Some("Contents (Still calculating): ◌ 1,284 files, 37 folders")
        );
        assert_eq!(row(&going, "Size"), Some("Size: 4.6 GB so far"));

        counted(&mut files, so_far, true);

        let done = shown(&files);

        assert_eq!(
            row(&done, "Contents"),
            Some("Contents: 1,284 files, 37 folders")
        );
        assert_eq!(row(&done, "Size"), Some("Size: 4.6 GB"));

        ask(&mut files, Asked::Close);

        assert!(files.dialog().is_none());

        counted(&mut files, so_far, true);

        assert!(files.dialog().is_none());
    }

    #[test]
    fn what_is_there_no_more_is_not_told_about() {
        let scratch = Scratch::new("gone");
        let mut files = Files::new(scratch.0.clone());

        tell_about(&mut files, &[scratch.at("never")]);

        assert!(files.dialog().is_none());
    }

    #[test]
    fn the_switch_of_a_program_file_allows_that_file_and_takes_it_back() {
        let folder = Scratch::new("double-click");
        let script = folder.file("tidy.sh", "#!/bin/sh\n", 0o755);

        let mut files = told_about(
            &folder.0,
            std::slice::from_ref(&script),
            &["application/x-shellscript"],
        );

        files.runs_kept_in = Some(folder.at("double-click-runs"));

        assert!(row(&shown(&files), "Run on double click").is_some());

        let runs = files.double_click_runs().unwrap();
        let is_kept = |wanted: bool| {
            let began = Instant::now();

            while runs.holds(&script) != wanted && began.elapsed() < Duration::from_secs(10) {
                thread::sleep(Duration::from_millis(10));
            }

            runs.holds(&script) == wanted
        };

        ask(&mut files, Asked::RunOnDoubleClick(true));

        assert!(is_kept(true));

        ask(&mut files, Asked::RunOnDoubleClick(false));

        assert!(is_kept(false));
    }

    #[test]
    fn a_folder_that_is_a_drive_shows_how_full_it_is() {
        let folder = Path::new("/");

        if Folder::read(folder.to_path_buf(), &vde_programs::Mimes::load()).is_err() {
            return;
        }

        let mut files = told_about(folder, &[folder.to_path_buf()], &["inode/directory"]);

        assert_eq!(shown(&files)[..2], ["This computer", "Drive"]);

        let details = tab(&mut files, Tab::Details);

        assert!(row(&details, "Used (").is_some());
        assert!(details.contains(&"bar".to_owned()));
        assert_eq!(row(&details, "Size on disk"), None);
    }
}
