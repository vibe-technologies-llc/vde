use std::rc::Rc;

use vde_faces::{BrokenReason, Candidate, CandidateStatus, ConflictChoice, InstallPlan};
use vde_toolkit::{
    Area, Button, Choice, Dialog, Drawn, DropDown, Element, Ground, Heading, Offer, Offers, Text,
    Tone, Way, Wide,
    widgets::{Icon, Rect, Size},
};
use vde_words::common;

use crate::{
    app::Message,
    filter::{MAX_DISPLAY_CHARS, sanitize_text},
    words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstallScope {
    #[default]
    OnlyMe,
    Everyone,
}

#[derive(Clone, Debug)]
pub struct InstallDialog {
    pub plan: InstallPlan,
    pub choices: Vec<ConflictChoice>,
    pub scope: InstallScope,
    pub is_installing: bool,
}

impl InstallDialog {
    pub fn from_plan(plan: InstallPlan) -> Self {
        let choices = plan
            .candidates
            .iter()
            .map(|candidate| match &candidate.status {
                CandidateStatus::AlreadyInstalledOtherVersion { .. } => ConflictChoice::Replace,
                CandidateStatus::AlreadyInstalledSameVersion { .. }
                | CandidateStatus::New { .. }
                | CandidateStatus::Broken { .. } => ConflictChoice::Skip,
            })
            .collect();

        Self {
            plan,
            choices,
            scope: InstallScope::OnlyMe,
            is_installing: false,
        }
    }

    pub fn install_count(&self) -> usize {
        self.plan
            .candidates
            .iter()
            .enumerate()
            .filter(|(index, candidate)| match &candidate.status {
                CandidateStatus::New { .. } => true,
                CandidateStatus::AlreadyInstalledSameVersion { .. }
                | CandidateStatus::AlreadyInstalledOtherVersion { .. } => !matches!(
                    self.choices.get(*index).copied(),
                    None | Some(ConflictChoice::Skip)
                ),
                CandidateStatus::Broken { .. } => false,
            })
            .count()
    }

    pub fn heading(&self) -> Heading {
        Heading {
            picture: None,
            about: words::install_from(sanitize_text(&self.plan.source_name, MAX_DISPLAY_CHARS)),
        }
    }

    pub fn to_dialog(&self) -> Dialog<Message> {
        let count = self.plan.candidates.len() as u64;
        let to_install = self.install_count() as u64;
        let mut rows = Vec::with_capacity(self.plan.candidates.len());

        for (index, candidate) in self.plan.candidates.iter().enumerate() {
            rows.push(candidate_row(index, candidate, self.choices[index]));
        }

        let card = Element::from(Area {
            key: "install-candidates".to_owned(),
            ground: Ground::Card,
            wide: Wide::Stretched,
            least: 0.0,
            around: (4.0, 4.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::Several(Way::Flush, rows),
        });
        let scope_section = Element::Several(
            Way::Flush,
            vec![
                Element::label(words::install_for()),
                Element::gap(6.0),
                Element::Tiles(
                    vec![
                        Choice {
                            text: words::only_me().to_owned(),
                            tone: Tone::Plain,
                            means: Message::SetInstallScope(InstallScope::OnlyMe),
                        },
                        Choice {
                            text: words::everyone().to_owned(),
                            tone: Tone::Plain,
                            means: Message::SetInstallScope(InstallScope::Everyone),
                        },
                    ],
                    Some(match self.scope {
                        InstallScope::OnlyMe => 0,
                        InstallScope::Everyone => 1,
                    }),
                ),
            ],
        );
        let install_button = if to_install > 0 && !self.is_installing {
            Element::main_button(words::install_action(to_install), Message::ConfirmInstall)
        } else {
            Element::Button(Button {
                text: words::install_action(to_install),
                icon: None,
                is_main: true,
                means: None,
            })
        };
        let answers = Element::answers(vec![
            Element::button(common::cancel(), Message::CloseInstall),
            install_button,
        ]);

        let body = Element::around(
            16.0,
            12.0,
            Element::Several(Way::Down, vec![card, scope_section, answers]),
        );
        let tall = (212.0 + self.plan.candidates.len() as f32 * 48.0).min(560.0);

        Dialog {
            title: words::install_title(count),
            icon: Icon::Font,
            view: body,
            wide: 460.0,
            tall,
            closed: Message::CloseInstall,
        }
    }
}

fn candidate_row(index: usize, candidate: &Candidate, choice: ConflictChoice) -> Element<Message> {
    let display_name = candidate_display_name(candidate);
    let (icon, icon_tone, subtitle, subtitle_tone, control) = match &candidate.status {
        CandidateStatus::New { .. } => (
            Icon::Check,
            Tone::Success,
            words::install_new().to_owned(),
            Tone::Faint,
            None,
        ),

        CandidateStatus::AlreadyInstalledSameVersion {
            installed_version, ..
        } => {
            let note = if installed_version.is_empty() {
                words::install_already_installed().to_owned()
            } else {
                words::install_same_version(sanitize_text(installed_version, 40))
            };

            (
                Icon::Restart,
                Tone::Faint,
                note,
                Tone::Faint,
                Some(conflict_dropdown(index, choice)),
            )
        }

        CandidateStatus::AlreadyInstalledOtherVersion {
            installed_version,
            incoming_version,
            ..
        } => {
            let note = if installed_version.is_empty() || incoming_version.is_empty() {
                words::install_already_installed().to_owned()
            } else {
                words::install_other_version(
                    sanitize_text(incoming_version, 40),
                    sanitize_text(installed_version, 40),
                )
            };

            (
                Icon::Restart,
                Tone::Faint,
                note,
                Tone::Faint,
                Some(conflict_dropdown(index, choice)),
            )
        }

        CandidateStatus::Broken { reason } => (
            Icon::Warning,
            Tone::Danger,
            broken_label(reason).to_owned(),
            Tone::Danger,
            None,
        ),
    };

    let sign = Element::from(Area {
        key: format!("install-sign-{index}"),
        ground: Ground::Clear,
        wide: Wide::Fixed(20.0),
        least: 48.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Drawn(Drawn {
            wide: Some(20.0),
            tall: 48.0,
            draw: Rc::new(move |rect, on| {
                let colour = match icon_tone {
                    Tone::Success => on.wear.success,
                    Tone::Danger => on.wear.danger,
                    Tone::Warning => on.wear.warning,
                    Tone::Accent => on.wear.accent_ink,
                    Tone::Plain => on.wear.text,
                    Tone::Faint => on.wear.faint,
                };
                let side = on.of(16.0);
                let icon_rect = Rect::new(
                    rect.x + (rect.width - side) / 2.0,
                    rect.y + (rect.height - side) / 2.0,
                    side,
                    side,
                );

                on.icon(icon_rect, icon, colour, on.wear.raised);
            }),
        }),
    });

    let words_column = Element::from(Area {
        key: format!("install-words-{index}"),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 48.0,
        around: (0.0, 4.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(
            Way::Flush,
            vec![
                Element::Text(Text {
                    text: display_name,
                    size: Size::Plain,
                    tone: Tone::Plain,
                    is_bold: false,
                }),
                Element::Text(Text {
                    text: subtitle,
                    size: Size::Small,
                    tone: subtitle_tone,
                    is_bold: false,
                }),
            ],
        ),
    });

    let mut parts = vec![sign, Element::blank(10.0, 1.0), words_column];

    if let Some(dropdown) = control {
        parts.push(Element::blank(8.0, 1.0));
        parts.push(dropdown);
    }

    Element::from(Area {
        key: format!("install-candidate-{index}"),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 48.0,
        around: (10.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Joined, parts),
    })
}

fn conflict_dropdown(index: usize, choice: ConflictChoice) -> Element<Message> {
    let chosen = match choice {
        ConflictChoice::Replace => Some(0),
        ConflictChoice::KeepBoth => Some(1),
        ConflictChoice::Skip => Some(2),
    };

    Element::DropDown(DropDown {
        name: format!("install-choice-{index}"),
        wide: 104.0,
        offers: Offers {
            all: vec![
                Offer {
                    text: words::install_replace().to_owned(),
                    picture: None,
                    means: Message::SetInstallChoice(index, ConflictChoice::Replace),
                },
                Offer {
                    text: words::install_keep_both().to_owned(),
                    picture: None,
                    means: Message::SetInstallChoice(index, ConflictChoice::KeepBoth),
                },
                Offer {
                    text: words::install_skip().to_owned(),
                    picture: None,
                    means: Message::SetInstallChoice(index, ConflictChoice::Skip),
                },
            ],
            chosen,
            unless_chosen: words::install_skip().to_owned(),
        },
    })
}

fn candidate_display_name(candidate: &Candidate) -> String {
    let raw = match &candidate.status {
        CandidateStatus::New { faces }
        | CandidateStatus::AlreadyInstalledSameVersion { faces, .. }
        | CandidateStatus::AlreadyInstalledOtherVersion { faces, .. } => faces
            .first()
            .map(|face| {
                if face.full_name.is_empty() {
                    face.family.as_str()
                } else {
                    face.full_name.as_str()
                }
            })
            .unwrap_or(&candidate.file_name),
        CandidateStatus::Broken { .. } => &candidate.file_name,
    };

    sanitize_text(raw, MAX_DISPLAY_CHARS)
}

fn broken_label(reason: &BrokenReason) -> &'static str {
    match reason {
        BrokenReason::UnsupportedFormat(_) => words::install_unsupported(),
        BrokenReason::FileTooLarge { .. } => words::install_too_large(),
        BrokenReason::OverlappingTables
        | BrokenReason::TooManyFaces { .. }
        | BrokenReason::NoFamilyName
        | BrokenReason::NotAFont => words::install_broken(),
    }
}
