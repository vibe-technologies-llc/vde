use std::{rc::Rc, sync::Arc};

use vde_faces::{BrokenReason, Candidate, CandidateStatus, ConflictChoice};
use vde_toolkit::{
    Answer, Answered, Area, Dialog, Drawn, Element, Ground, Offer, Offers, OnTheFoot,
    Room as Padding, Setting, Text, Ticked, Tone, Way, Wide, in_a_card,
    widgets::{Icon, Ink, Sample, Shape, SharedText, Size, Tint, mixed},
};
use vde_words::common;

use super::View;
use crate::{
    app::{FontsApp, Message},
    filter::{MAX_DISPLAY_CHARS, sanitize_text},
    install::{InstallDialog, InstallScope},
    words,
};

const DIALOG_WIDE: f32 = 620.0;
const ROW_TALL: f32 = 46.0;

pub fn dialog(app: &FontsApp, install: &InstallDialog) -> Dialog<Message> {
    let total = install.plan.candidates.len() as u64;
    let to_install = install.install_count() as u64;

    let emblem = Element::Drawn(Drawn {
        wide: Some(32.0),
        tall: 32.0,
        draw: Rc::new(|rect, on| {
            let ground = mixed(on.wear.ground, on.wear.accent, 0.16);

            on.fill(rect, ground, on.of(8.0));
            on.icon_within(rect, 18.0, Icon::Font, on.wear.accent_ink, ground);
        }),
    });
    let source_header = Element::with_room(
        Padding {
            below: 12.0,
            ..Padding::default()
        },
        Element::apart(
            14,
            vec![
                emblem,
                Element::Several(
                    Way::Flush,
                    vec![
                        Element::Text(Text {
                            text: sanitize_text(&install.plan.source_name, MAX_DISPLAY_CHARS),
                            size: Size::Plain,
                            tone: Tone::Plain,
                            is_bold: true,
                        }),
                        Element::Text(Text {
                            text: words::install_summary(to_install, total),
                            size: Size::Plain,
                            tone: Tone::Faint,
                            is_bold: false,
                        }),
                    ],
                ),
            ],
        ),
    );

    let mut rows = Vec::with_capacity(install.plan.candidates.len());

    for (index, candidate) in install.plan.candidates.iter().enumerate() {
        rows.push(candidate_row(app, install, index, candidate));
    }

    let list_inner = in_a_card::card("install-candidates", rows);
    let candidates = if install.plan.candidates.len() > 7 {
        Element::no_taller_than(340.0, "install-candidates-scroll", list_inner)
    } else {
        list_inner
    };

    let body = Element::Several(Way::Flush, vec![source_header, candidates]);
    let scope_offers = Offers {
        all: vec![
            Offer {
                text: words::install_for_only_me().to_owned(),
                picture: None,
                means: Message::SetInstallScope(InstallScope::OnlyMe),
            },
            Offer {
                text: words::install_for_everyone().to_owned(),
                picture: None,
                means: Message::SetInstallScope(InstallScope::Everyone),
            },
        ],
        chosen: Some(match install.scope {
            InstallScope::OnlyMe => 0,
            InstallScope::Everyone => 1,
        }),
        unless_chosen: words::install_for_only_me().to_owned(),
    };
    let answers = vec![
        Answer::quiet(common::cancel(), Message::CloseInstall),
        Answer::main(
            words::install_action(to_install),
            (to_install > 0 && !install.is_installing).then_some(Message::ConfirmInstall),
        )
        .busy_if(install.is_installing),
    ];

    let view: View = Answered::by(body, answers)
        .with_aside(Some(OnTheFoot::Offers(scope_offers)))
        .into();

    let rows_tall = (install.plan.candidates.len().min(7) as f32) * ROW_TALL;
    let tall = (184.0 + rows_tall).min(560.0);

    Dialog {
        title: words::install_dialog_title().to_owned(),
        icon: Icon::Font,
        view,
        wide: DIALOG_WIDE,
        tall,
        closed: Message::CloseInstall,
    }
}

fn candidate_row(
    app: &FontsApp,
    install: &InstallDialog,
    index: usize,
    candidate: &Candidate,
) -> View {
    let is_ticked = install.is_ticked(index);
    let choice = install
        .choices
        .get(index)
        .copied()
        .unwrap_or(ConflictChoice::Skip);
    let is_broken = matches!(candidate.status, CandidateStatus::Broken { .. });
    let display_name = candidate_display_name(candidate);
    let sample_family = candidate_family_name(candidate);
    let sample_file = install.previews.file(index).cloned();

    let can_draw = !is_broken
        && (sample_file.is_some()
            || sample_family
                .as_deref()
                .is_some_and(|name| app.can_draw_family_name(name)));

    let lead: View = if is_broken {
        Element::Drawn(Drawn {
            wide: Some(24.0),
            tall: 24.0,
            draw: Rc::new(|rect, on| {
                on.icon_within(rect, 16.0, Icon::Warning, on.wear.warning, on.wear.raised);
            }),
        })
    } else {
        Element::tick(
            "",
            if is_ticked { Ticked::Yes } else { Ticked::No },
            Message::ToggleInstallCandidate(index),
        )
        .called(display_name.clone())
    };

    let (status_text, status_tone, show_choice) = match &candidate.status {
        CandidateStatus::New { .. } => (words::install_new().to_owned(), Tone::Faint, false),

        CandidateStatus::AlreadyInstalledOtherVersion {
            installed_version,
            incoming_version,
            ..
        } => {
            let note = if installed_version.is_empty() || incoming_version.is_empty() {
                words::install_already_installed().to_owned()
            } else {
                words::install_replaces(
                    sanitize_text(incoming_version, 40),
                    sanitize_text(installed_version, 40),
                )
            };

            (note, Tone::Plain, true)
        }

        CandidateStatus::AlreadyInstalledSameVersion { .. } => (
            words::install_already_installed().to_owned(),
            Tone::Faint,
            is_ticked,
        ),

        CandidateStatus::Broken { reason } => {
            (broken_label(reason).to_owned(), Tone::Warning, false)
        }
    };

    let dimmed = !is_ticked;
    let family_arc: Arc<str> = Arc::from(sample_family.as_deref().unwrap_or(display_name.as_str()));
    let name_shared = SharedText::from(display_name.clone());

    let name_view = Element::Drawn(Drawn {
        wide: None,
        tall: 32.0,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.raised;
            let ink = if dimmed {
                mixed(behind, on.wear.text, 0.55)
            } else {
                on.wear.text
            };

            if can_draw {
                let outer = on.clip;
                let clipped = outer.map_or(rect, |clip| clip.shared_with(&rect));

                on.clip_to(Some(clipped));
                on.shapes.push(Shape::Sample(Box::new(Sample {
                    rect,
                    text: name_shared.clone(),
                    family: Arc::clone(&family_arc),
                    pixels: 22.0,
                    weight: 400,
                    is_slanted: false,
                    axes: Arc::default(),
                    features: Arc::default(),
                    file: sample_file.clone(),
                    tint: Tint::solid(ink),
                    behind,
                    centred: false,
                })));
                on.clip_to(outer);
            } else {
                on.left(rect, &display_name, Ink::of(ink, behind));
            }
        }),
    });

    let mut parts = vec![
        lead,
        Area {
            key: format!("install-name-{index}"),
            wide: Wide::Stretched,
            least: 32.0,
            ..Area::of(format!("install-name-{index}"), name_view)
        }
        .into(),
        Element::Text(Text {
            text: status_text,
            size: Size::Small,
            tone: status_tone,
            is_bold: false,
        }),
    ];

    if show_choice {
        let chosen = match choice {
            ConflictChoice::Replace => Some(0),
            ConflictChoice::KeepBoth => Some(1),
            ConflictChoice::Skip => Some(2),
        };
        let menu = Area {
            key: format!("install-choice-{index}"),
            wide: Wide::Snug,
            least: 28.0,
            ..Area::of(
                format!("install-choice-{index}"),
                Element::setting(
                    "",
                    "",
                    Setting::Choice {
                        options: vec![
                            (
                                words::install_replace().to_owned(),
                                Message::SetInstallChoice(index, ConflictChoice::Replace),
                            ),
                            (
                                words::install_keep_both().to_owned(),
                                Message::SetInstallChoice(index, ConflictChoice::KeepBoth),
                            ),
                            (
                                words::install_skip().to_owned(),
                                Message::SetInstallChoice(index, ConflictChoice::Skip),
                            ),
                        ],
                        chosen,
                    },
                    None,
                ),
            )
        };

        parts.push(menu.into());
    }

    Area {
        key: format!("install-candidate-{index}"),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: ROW_TALL,
        around: (12.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::apart(12, parts),
    }
    .into()
}

fn candidate_family_name(candidate: &Candidate) -> Option<String> {
    match &candidate.status {
        CandidateStatus::New { faces }
        | CandidateStatus::AlreadyInstalledSameVersion { faces, .. }
        | CandidateStatus::AlreadyInstalledOtherVersion { faces, .. } => {
            faces.first().map(|face| face.family.clone())
        }

        CandidateStatus::Broken { .. } => None,
    }
}

fn candidate_display_name(candidate: &Candidate) -> String {
    let raw = match &candidate.status {
        CandidateStatus::New { faces }
        | CandidateStatus::AlreadyInstalledSameVersion { faces, .. }
        | CandidateStatus::AlreadyInstalledOtherVersion { faces, .. } => faces
            .first()
            .map(|face| {
                if face.family.is_empty() {
                    face.full_name.as_str()
                } else {
                    face.family.as_str()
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
        | BrokenReason::NotAFont => words::install_damaged(),
    }
}
