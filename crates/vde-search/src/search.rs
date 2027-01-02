use std::{path::PathBuf, sync::Arc, thread};

use vde_programs::Entry;
use vde_status::{Leaving, SigningIn};
use vde_sums::{Answer, DecimalMark, Grouping, Precision, Ways, looks_like_a_sum, reckoned};
use vde_toolkit::{config::Page, widgets::Icon};
use vde_words::{Language, common, numbers, spoken};
use vde_work::OneSetting;

use crate::{
    ending::{Ending, is_called},
    files::{OwnFile, Seeker},
    sought::{away_from, begins_a_word, words_of},
    typed::Typed,
    words,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Copies(String),
    Locks,
    SwitchesPerson,
    PicksAColor,
    Ends(Ending),
    Begins(Box<Entry>),
    OpensAPage(Page),
    ShowsASetting(OneSetting),
    OpensAFile(PathBuf),
    Runs(Typed),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub icon: Icon,
    pub text: String,
    pub about: String,
    pub does: Does,
}

#[derive(Clone, Debug)]
pub enum Learned {
    Ends(Vec<Leaving>),
    MaySwitchPerson(bool),
    OthersAreIn(bool),
    Settings(Arc<Vec<OneSetting>>),
    Files(Vec<OwnFile>),
}

#[derive(Debug, Default)]
pub struct Search {
    typed: String,
    sought: Vec<String>,
    sum: Option<Answer>,
    command: Option<Typed>,
    files: Vec<OwnFile>,
    seeker: Seeker,
    ends: Vec<Leaving>,
    may_switch_person: bool,
    are_others_in: bool,
    settings: Arc<Vec<OneSetting>>,
    settings_are_said_in: Option<Language>,
}

impl Search {
    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn sought(&self) -> &[String] {
        &self.sought
    }

    pub const fn is_going_on(&self) -> bool {
        !self.sought.is_empty()
    }

    pub fn clear(&mut self) {
        self.typed.clear();
        self.sought.clear();
        self.sum = None;
        self.command = None;
        self.files.clear();
        self.seeker.stop();
    }

    pub fn begin(&mut self, told: impl Fn(Learned) + Clone + Send + 'static) {
        let (of_ends, language) = (told.clone(), spoken());

        self.clear();
        Leaving::possible(move |ends| of_ends(Learned::Ends(ends)));

        let (of_the_others, of_switching) = (told.clone(), told.clone());

        Leaving::are_others_signed_in(move |are_in| of_the_others(Learned::OthersAreIn(are_in)));
        thread::spawn(move || {
            of_switching(Learned::MaySwitchPerson(
                SigningIn::of_the_system().offers_another(),
            ));
        });

        if self.settings_are_said_in.replace(language) == Some(language) {
            return;
        }

        thread::spawn(move || match OneSetting::all() {
            Ok(settings) => told(Learned::Settings(Arc::new(settings))),
            Err(error) => eprintln!("the single settings are not found: {error}"),
        });
    }

    pub fn seek(&mut self, typed: String, told: impl FnOnce(Learned) + Send + 'static) {
        self.sought = words_of(&typed);
        self.sum = answer_to(&typed);
        self.command = Typed::understood(&typed);
        self.typed = typed;
        self.seeker
            .seek(self.typed.clone(), move |files| told(Learned::Files(files)));
    }

    pub fn learn(&mut self, learned: Learned) {
        match learned {
            Learned::Ends(ends) => self.ends = ends,
            Learned::MaySwitchPerson(may) => self.may_switch_person = may,
            Learned::OthersAreIn(are_in) => self.are_others_in = are_in,
            Learned::Settings(settings) => self.settings = settings,
            Learned::Files(files) => self.files = files,
        }
    }

    pub fn ends(&self) -> &[Leaving] {
        &self.ends
    }

    pub const fn may_switch_person(&self) -> bool {
        self.may_switch_person
    }

    pub const fn are_others_in(&self) -> bool {
        self.are_others_in
    }

    pub fn sum(&self) -> Option<Finding> {
        let answer = self.sum.as_ref()?;
        let sign = match answer.precision {
            Precision::Exact => "",
            Precision::Rounded | Precision::Approximate => "≈ ",
        };

        Some(Finding {
            icon: Icon::Equals,
            text: format!("{sign}{}", answer.shown),
            about: words::enter_copies_it().to_owned(),
            does: Does::Copies(answer.copied.clone()),
        })
    }

    pub fn found(&self, programs: &[Entry]) -> Vec<Finding> {
        if !self.is_going_on() {
            return Vec::new();
        }

        let mut found = self.found_ends();

        found.extend(self.asked_of_programs(programs));
        found.extend(self.found_settings());
        found.extend(self.files_called_so());
        found.extend(self.commands(programs));
        found
    }

    fn found_ends(&self) -> Vec<Finding> {
        let machine = self.ends.iter().copied().map(Ending::Machine);
        let ends = std::iter::once(Ending::LogOut).chain(machine);
        let lock = is_called([common::lock(), words::lock_also()], &self.sought).then(|| Finding {
            icon: Icon::Lock,
            text: common::lock().to_owned(),
            about: String::new(),
            does: Does::Locks,
        });
        let switches = (self.may_switch_person
            && is_called(
                [common::switch_person(), words::switch_person_also()],
                &self.sought,
            ))
        .then(|| Finding {
            icon: Icon::Person,
            text: common::switch_person().to_owned(),
            about: String::new(),
            does: Does::SwitchesPerson,
        });

        let picks = is_called(
            [words::color_picker(), words::color_picker_also()],
            &self.sought,
        )
        .then(|| Finding {
            icon: Icon::Palette,
            text: words::color_picker().to_owned(),
            about: String::new(),
            does: Does::PicksAColor,
        });

        lock.into_iter()
            .chain(switches)
            .chain(picks)
            .chain(
                ends.filter(|ending| {
                    is_called([ending.name(), ending.also_called()], &self.sought)
                })
                .map(|ending| Finding {
                    icon: ending.icon(),
                    text: ending.name().to_owned(),
                    about: String::new(),
                    does: Does::Ends(ending),
                }),
            )
            .collect()
    }

    fn asked_of_programs(&self, programs: &[Entry]) -> impl Iterator<Item = Finding> {
        const MOST: usize = 4;

        let mut found: Vec<(u32, Finding)> = programs
            .iter()
            .flat_map(|program| program.actions.iter().map(move |action| (program, action)))
            .filter_map(|(program, action)| {
                let away = away_from((&action.name, &program.name, ""), &self.sought)?;
                let is_meant = self
                    .sought
                    .iter()
                    .any(|word| begins_a_word(&action.name.to_lowercase(), word));

                is_meant.then(|| {
                    let finding = Finding {
                        icon: Icon::Plus,
                        text: action.name.clone(),
                        about: program.name.clone(),
                        does: Does::Begins(Box::new(program.doing(action))),
                    };

                    (away, finding)
                })
            })
            .collect();

        found.sort_by_key(|(away, _)| *away);
        found.into_iter().take(MOST).map(|(_, finding)| finding)
    }

    fn found_settings(&self) -> Vec<Finding> {
        const MOST: usize = 6;

        let away = |name: &str, about: &str| away_from((name, about, ""), &self.sought);
        let pages = Page::all().filter_map(|page| {
            let finding = Finding {
                icon: Icon::Settings,
                text: page.name().to_owned(),
                about: common::settings().to_owned(),
                does: Does::OpensAPage(page),
            };

            Some((away(page.name(), page.about())?, finding))
        });
        let single = self.settings.iter().filter_map(|setting| {
            let page = Page::named(&setting.page)?;
            let finding = Finding {
                icon: Icon::Sliders,
                text: setting.name.clone(),
                about: if setting.group.is_empty() {
                    page.name().to_owned()
                } else {
                    format!("{} · {}", page.name(), setting.group)
                },
                does: Does::ShowsASetting(setting.clone()),
            };

            let about = format!("{} {}", setting.group, setting.about);

            Some((away(&setting.name, &about)?, finding))
        });

        let mut found: Vec<(u32, Finding)> = pages.chain(single).collect();

        found.sort_by_key(|(away, _)| *away);
        found
            .into_iter()
            .take(MOST)
            .map(|(_, finding)| finding)
            .collect()
    }

    fn files_called_so(&self) -> impl Iterator<Item = Finding> {
        self.files
            .iter()
            .filter(|file| file.is_called(&self.sought))
            .map(|file| Finding {
                icon: Icon::File,
                text: file.name.clone(),
                about: file.place.clone(),
                does: Does::OpensAFile(file.path.clone()),
            })
    }

    fn commands(&self, programs: &[Entry]) -> impl Iterator<Item = Finding> {
        let ways = self.command.as_ref().map(|typed| typed.both_ways(programs));

        ways.into_iter().flatten().map(|typed| Finding {
            icon: Icon::Terminal,
            text: words::run(&typed.command),
            about: if typed.is_in_a_terminal {
                words::in_a_terminal().to_owned()
            } else {
                words::without_a_terminal().to_owned()
            },
            does: Does::Runs(typed),
        })
    }
}

fn answer_to(typed: &str) -> Option<Answer> {
    const LONGEST: usize = 200;

    if typed.len() > LONGEST || !looks_like_a_sum(typed) {
        return None;
    }

    let ways = Ways {
        decimal_mark: if numbers().decimal_mark() == "," {
            DecimalMark::Comma
        } else {
            DecimalMark::Point
        },
        grouping: Some(Grouping {
            between: numbers().between_groups(),
            sizes: numbers().groups(),
        }),
        ..Ways::default()
    };

    reckoned(typed, &ways).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_programs::{Action, Entry};
    use vde_status::Leaving;
    use vde_toolkit::config::Page;
    use vde_work::OneSetting;

    use super::{Does, Learned, Search};
    use crate::{Ending, OwnFile};

    fn setting(page: &str, name: &str, about: &str) -> OneSetting {
        OneSetting {
            page: page.to_owned(),
            group: String::new(),
            name: name.to_owned(),
            about: about.to_owned(),
        }
    }

    fn search(typed: &str) -> Search {
        let mut search = Search::default();

        search.learn(Learned::Ends(Leaving::ALL.to_vec()));
        search.learn(Learned::Settings(Arc::new(vec![
            setting(
                "Panel",
                "Hide automatically",
                "Move the pointer to the screen edge to show it",
            ),
            setting("Mouse and touchpad", "Speed", "How far the pointer goes"),
        ])));
        search.seek(typed.to_owned(), |_| {});
        search
    }

    fn done_by(typed: &str) -> Vec<Does> {
        search(typed)
            .found(&[])
            .into_iter()
            .map(|finding| finding.does)
            .collect()
    }

    #[test]
    fn another_person_is_switched_to_only_where_that_is_offered() {
        let found = |search: &mut Search, typed: &str| {
            search.seek(typed.to_owned(), |_| {});
            search
                .found(&[])
                .iter()
                .any(|finding| finding.does == Does::SwitchesPerson)
        };
        let mut search = Search::default();

        assert!(!found(&mut search, "switch"));

        search.learn(Learned::MaySwitchPerson(true));

        for typed in ["switch", "change user", "switch user"] {
            assert!(found(&mut search, typed), "{typed}");
        }
    }

    #[test]
    fn a_color_is_picked_by_any_of_the_usual_names() {
        for typed in ["color", "pick col", "colour picker", "eyedropper"] {
            assert!(done_by(typed).contains(&Does::PicksAColor), "{typed}");
        }

        assert!(!done_by("co").contains(&Does::PicksAColor));
    }

    #[test]
    fn the_computer_is_locked_and_left_by_any_of_the_usual_names() {
        for (typed, does) in [
            ("lock", Does::Locks),
            ("log out", Does::Ends(Ending::LogOut)),
            ("sign out", Does::Ends(Ending::LogOut)),
            ("sleep", Does::Ends(Ending::Machine(Leaving::Sleep))),
            ("suspend", Does::Ends(Ending::Machine(Leaving::Sleep))),
            ("reboot", Does::Ends(Ending::Machine(Leaving::Restart))),
            ("shut", Does::Ends(Ending::Machine(Leaving::TurnOff))),
            ("power off", Does::Ends(Ending::Machine(Leaving::TurnOff))),
        ] {
            assert_eq!(done_by(typed).first(), Some(&does), "{typed}");
        }

        assert!(
            !done_by("re")
                .iter()
                .any(|does| matches!(does, Does::Ends(_)))
        );
        assert!(
            !done_by("log sleep")
                .iter()
                .any(|does| matches!(does, Does::Ends(_)))
        );
    }

    #[test]
    fn what_this_computer_cannot_do_is_not_offered() {
        let mut search = search("sleep");

        search.learn(Learned::Ends(vec![Leaving::TurnOff]));

        assert!(
            !search
                .found(&[])
                .iter()
                .any(|finding| matches!(finding.does, Does::Ends(_)))
        );
    }

    #[test]
    fn a_single_setting_is_found_beside_the_pages() {
        let found = done_by("hide automatically");

        assert!(matches!(&found[..], [Does::ShowsASetting(setting)] if setting.page == "Panel"));
        assert!(done_by("bluetooth").contains(&Does::OpensAPage(Page::Bluetooth)));
    }

    #[test]
    fn what_a_program_can_be_asked_for_is_found_by_its_own_words_and_not_by_the_program_alone() {
        let browser = Entry {
            name: "Firefox".to_owned(),
            actions: vec![
                Action {
                    name: "New Window".to_owned(),
                    command: "firefox --new-window".to_owned(),
                },
                Action {
                    name: "New Private Window".to_owned(),
                    command: "firefox --private-window".to_owned(),
                },
            ],
            ..Entry::of_a_command("firefox".to_owned(), "firefox".to_owned())
        };
        let asked = |typed: &str| -> Vec<String> {
            search(typed)
                .found(std::slice::from_ref(&browser))
                .into_iter()
                .filter_map(|finding| match finding.does {
                    Does::Begins(entry) => Some(entry.command),
                    _ => None,
                })
                .collect()
        };

        assert_eq!(asked("private"), ["firefox --private-window"]);
        assert_eq!(asked("firefox priv"), ["firefox --private-window"]);
        assert_eq!(asked("new win").len(), 2);
        assert!(asked("firefox").is_empty());
    }

    #[test]
    fn files_of_an_earlier_word_are_shown_only_while_they_are_called_so() {
        let mut search = search("firewood");

        search.learn(Learned::Files(vec![OwnFile {
            name: "firewood.ods".to_owned(),
            place: "Documents".to_owned(),
            path: "/home/alex/Documents/firewood.ods".into(),
        }]));

        assert_eq!(search.found(&[]).len(), 1);

        search.seek("firewood list".to_owned(), |_| {});

        assert!(search.found(&[]).is_empty());
    }

    #[test]
    fn a_command_is_offered_last_in_a_terminal_and_without() {
        let found = done_by("ls -la");
        let ways: Vec<bool> = found
            .iter()
            .filter_map(|does| match does {
                Does::Runs(typed) => Some(typed.is_in_a_terminal),
                _ => None,
            })
            .collect();

        assert_eq!(ways, [true, false]);
        assert!(matches!(found.last(), Some(Does::Runs(_))));
    }

    #[test]
    fn a_sum_is_reckoned_and_its_number_is_copied() {
        let sum = |typed: &str| search(typed).sum().map(|sum| (sum.text, sum.does));

        assert_eq!(
            sum("1200 * 1.19"),
            Some(("1,428".to_owned(), Does::Copies("1428".to_owned())))
        );
        assert_eq!(
            sum("5 km in miles").map(|(text, _)| text.starts_with('≈')),
            Some(true)
        );

        for typed in ["firefox", "2026", "12:30", "7zip", "1/0", ""] {
            assert_eq!(sum(typed), None, "{typed}");
        }
    }

    #[test]
    fn nothing_is_found_where_nothing_is_typed() {
        assert!(done_by("  ").is_empty());
    }
}
