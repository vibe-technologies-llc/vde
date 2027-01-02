use std::rc::Rc;

use vde_core::Secret;
use vde_toolkit::{
    Answer, Answered, Dialog, Drops, Element, Emblem, Menus, Password, Quick, SecretTyping,
    Setting, Text, Tone, Typing,
    widgets::{Icon, Size},
};
use vde_wallets::Wallet;

use crate::{
    app::{
        Asks, BroughtOver, COPY_PASSWORD, COPY_PASSWORD_AGAIN, Keyring, LOGIN_PASSWORD, Message,
        NEW_RING, name_of,
    },
    keeper::InTheWallet,
    looking::place_of,
    parts::{View, button, gap, main_button, prose, stacked},
    words,
};

const WIDE: f32 = 460.0;
const WIDE_WITH_ONE_FIELD: f32 = 420.0;
const WIDE_OF_A_QUESTION: f32 = 440.0;

fn dialog_of(title: &str, icon: Icon, view: Vec<View>) -> Dialog<Message> {
    Dialog {
        title: title.to_owned(),
        icon,
        view: laid(view),
        wide: WIDE,
        tall: 0.0,
        closed: Message::ClosesTheDialog,
    }
}

fn laid(mut view: Vec<View>) -> View {
    let answers = view.pop();

    Element::column([stacked(view)].into_iter().chain(answers).collect())
}

fn question_of(
    (title, icon): (&str, Icon),
    asked: View,
    answers: Vec<Answer<Message>>,
) -> Dialog<Message> {
    Dialog {
        view: Answered::asking(asked, answers).into(),
        wide: WIDE_OF_A_QUESTION,
        ..dialog_of(title, icon, Vec::new())
    }
}

fn secret_field(
    app: &Keyring,
    (key, unless_typed): (&str, &str),
    text: Secret,
    (takes_the_keys, is_wrong): (bool, bool),
    typed: fn(Secret) -> Message,
    entered: Option<Message>,
) -> View {
    Element::Quick(Box::new(Quick::Password(Password {
        typing: SecretTyping {
            key: key.to_owned(),
            text,
            unless_typed: unless_typed.to_owned(),
            icon: None,
            takes_the_keys,
            is_wide: true,
            is_hidden: !app.shows_what_is_typed,
            typed: Rc::new(typed),
            entered,
        },
        is_wrong,
        is_busy: false,
        show: Some(Message::ShowsWhatIsTyped),
    })))
}

fn said(text: impl Into<String>) -> View {
    Element::CloseProse(Text {
        text: text.into(),
        tone: Tone::Faint,
        ..Text::default()
    })
}

fn noted(text: impl Into<String>) -> View {
    prose(text, Size::Small, Tone::Faint)
}

fn stays() -> Answer<Message> {
    Answer::quiet(vde_words::common::cancel(), Message::ClosesTheDialog)
}

fn cancel() -> View {
    button(vde_words::common::cancel(), Some(Message::ClosesTheDialog))
}

pub fn dialog(app: &Keyring) -> Option<Dialog<Message>> {
    let asking = app.asking.as_ref()?;

    Some(match asking {
        Asks::NewKeyring { name, .. } => {
            let can_be_made = !name.trim().is_empty();
            let field = Element::Typing(Typing {
                key: NEW_RING.to_owned(),
                text: name.clone(),
                unless_typed: words::keyring_name().to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: true,
                selects: None,
                typed: Rc::new(Message::NamedTheNewRing),
                entered: Some(Message::MakesTheRing),
            });

            let asked = dialog_of(
                words::new_keyring(),
                Icon::Key,
                vec![
                    field,
                    gap(7.0),
                    noted(words::new_keyring_about()),
                    Element::answers(vec![
                        cancel(),
                        main_button(
                            words::make_keyring(),
                            can_be_made.then_some(Message::MakesTheRing),
                        ),
                    ]),
                ],
            );

            Dialog {
                wide: WIDE_WITH_ONE_FIELD,
                ..asked
            }
        }

        Asks::RemoveKeyring { ring } => {
            let many = app
                .listed
                .rings
                .iter()
                .find(|known| known.id == *ring)
                .map_or(0, |known| known.items.len()) as u64;
            let about = if many == 0 {
                words::remove_the_empty_keyring_about().to_owned()
            } else {
                words::remove_the_keyring_about(many)
            };

            question_of(
                (words::remove_keyring_title(), Icon::Trash),
                Element::asked(
                    Emblem::Danger(Icon::Trash),
                    words::remove_the_keyring(app.called_ring(ring)),
                    vec![about],
                ),
                vec![
                    stays(),
                    Answer::deletes(words::remove_for_good(), Message::RemovesTheRing),
                ],
            )
        }

        Asks::SaveACopy {
            first,
            second,
            do_differ,
        } => {
            let can_be_saved = !first.is_empty() && !second.is_empty() && !do_differ;
            let mut all = vec![
                said(words::save_a_copy_about()),
                gap(12.0),
                secret_field(
                    app,
                    (COPY_PASSWORD, words::copy_password()),
                    first.clone(),
                    (true, false),
                    Message::TypedTheFirst,
                    Some(Message::SavesTheCopy),
                ),
                gap(8.0),
                secret_field(
                    app,
                    (COPY_PASSWORD_AGAIN, words::once_more()),
                    second.clone(),
                    (false, *do_differ),
                    Message::TypedTheSecond,
                    Some(Message::SavesTheCopy),
                ),
            ];

            if *do_differ {
                all.push(gap(8.0));
                all.push(Element::went_wrong(words::the_passwords_differ()));
            }

            all.push(Element::answers(vec![
                cancel(),
                main_button(
                    words::save_ellipsis(),
                    can_be_saved.then_some(Message::SavesTheCopy),
                ),
            ]));
            dialog_of(words::save_a_copy_title(), Icon::Save, all)
        }

        Asks::BringBack {
            from,
            password,
            login,
            problem,
            is_working,
        } => {
            let file = from
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let is_typed = login.as_ref().is_none_or(|login| !login.is_empty());
            let can_be_brought = !password.is_empty() && is_typed && !is_working;
            let mut all = vec![
                said(words::bring_back_about(file)),
                gap(12.0),
                secret_field(
                    app,
                    (COPY_PASSWORD, words::copy_password()),
                    password.clone(),
                    (true, problem.is_some()),
                    Message::TypedTheCopyPassword,
                    Some(Message::BringsTheCopyBack),
                ),
            ];

            if let Some(login) = login {
                all.push(gap(8.0));
                all.push(secret_field(
                    app,
                    (LOGIN_PASSWORD, words::login_password()),
                    login.clone(),
                    (false, false),
                    Message::TypedTheLoginPassword,
                    Some(Message::BringsTheCopyBack),
                ));
                all.push(gap(7.0));
                all.push(noted(words::bring_back_over_about()));
            }

            if let Some(problem) = problem {
                all.push(gap(8.0));
                all.push(Element::went_wrong(problem.to_string()));
            }

            all.push(Element::answers(vec![
                cancel(),
                main_button(
                    words::bring_back(),
                    can_be_brought.then_some(Message::BringsTheCopyBack),
                ),
            ]));
            dialog_of(words::bring_back_title(), Icon::Upload, all)
        }

        Asks::ForgetTheOwn { program } => question_of(
            (words::forget_the_own_title(), Icon::Trash),
            Element::asked(
                Emblem::Danger(Icon::Trash),
                words::forget_the_own(app.faces.called(program)),
                vec![words::forget_the_own_about().to_owned()],
            ),
            vec![
                stays(),
                Answer::deletes(words::remove_for_good(), Message::ForgetsTheOwn),
            ],
        ),

        Asks::MoveTheProgram { program, to } => question_of(
            (words::move_the_app_title(), Icon::Exchange),
            Element::asked(
                Emblem::Sign(Icon::Exchange),
                words::move_the_app(app.faces.called(program), app.faces.called(to)),
                vec![
                    words::was_at(place_of(program)),
                    words::is_now_at(place_of(to)),
                ],
            ),
            vec![
                stays(),
                Answer::main(words::move_it(), Some(Message::MovesTheProgram)),
            ],
        ),

        Asks::BringOver {
            wallet,
            password,
            stage,
        } => {
            let all = match stage {
                BroughtOver::Opened(found) => what_was_found(app, *found),
                BroughtOver::ComesOver => vec![
                    said(words::comes_over()),
                    Element::answers(vec![main_button(words::bring_over(), None)]),
                ],

                BroughtOver::Asked | BroughtOver::Opens | BroughtOver::Refused(_) => {
                    asks_for_the_wallet(app, wallet, password, stage)
                }
            };

            dialog_of(
                &words::bring_over_from(name_of(wallet.of)),
                Icon::Fetch,
                all,
            )
        }
    })
}

fn asks_for_the_wallet(
    app: &Keyring,
    wallet: &Wallet,
    password: &Secret,
    stage: &BroughtOver,
) -> Vec<View> {
    let desktop = name_of(wallet.of);
    let mut all = vec![said(if wallet.is_open_to_all {
        words::bring_over_without_a_password(desktop)
    } else {
        words::bring_over_from_about(desktop)
    })];

    if app.wallets_of(wallet.of).count() > 1 {
        let menu = app.wallets_menu(wallet);
        let drops: Menus<Message> = Rc::new(move || menu.clone());

        all.push(gap(8.0));
        all.push(Element::setting(
            words::wallet(),
            "",
            Setting::Drops {
                text: wallet.name.clone(),
                drops: Drops::Menu(drops),
            },
            None,
        ));
    }

    if !wallet.is_open_to_all {
        all.push(gap(12.0));
        all.push(secret_field(
            app,
            (COPY_PASSWORD, words::password()),
            password.clone(),
            (true, matches!(stage, BroughtOver::Refused(_))),
            Message::TypedTheWalletPassword,
            Some(Message::OpensTheWallet),
        ));
    }

    if let BroughtOver::Refused(why) = stage {
        all.push(gap(8.0));
        all.push(Element::went_wrong(why.to_string()));
    }

    all.push(Element::answers(vec![
        cancel(),
        main_button(
            vde_words::common::open(),
            (*stage != BroughtOver::Opens).then_some(Message::OpensTheWallet),
        ),
    ]));
    all
}

fn what_was_found(app: &Keyring, InTheWallet { many, missing }: InTheWallet) -> Vec<View> {
    let there = many - missing;
    let first = if missing > 0 {
        words::would_come_over(missing as u64)
    } else {
        words::found_in_the_wallet(many as u64)
    };
    let mut all = vec![prose(first, Size::Plain, Tone::Plain)];

    if there > 0 || missing > 0 && app.listed.asks {
        all.push(gap(10.0));
    }

    if there > 0 {
        all.push(said(words::there_already(there as u64)));
    }

    if missing > 0 && app.listed.asks {
        all.push(said(words::asked_when_a_program_reads_them()));
    }

    all.push(Element::answers(if missing > 0 {
        vec![
            cancel(),
            main_button(words::bring_over(), Some(Message::TakesTheWalletIn)),
        ]
    } else {
        vec![main_button(
            vde_words::common::close(),
            Some(Message::ClosesTheDialog),
        )]
    }));
    all
}
