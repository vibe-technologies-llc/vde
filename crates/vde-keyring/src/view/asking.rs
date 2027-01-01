use std::rc::Rc;

use vde_core::Secret;
use vde_toolkit::{
    Dialog, Drops, Element, Menus, SecretTyping, Setting, Tone, Typing,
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
    parts::{View, button, dangerous, gap, main_button, prose},
    words,
};

const WIDE: f32 = 360.0;

fn dialog_of(title: &str, icon: Icon, view: Vec<View>) -> Dialog<Message> {
    Dialog {
        title: title.to_owned(),
        icon,
        view: Element::column(view),
        wide: WIDE,
        tall: 0.0,
        closed: Message::ClosesTheDialog,
    }
}

fn secret_field(
    key: &str,
    text: Secret,
    unless_typed: &str,
    takes_the_keys: bool,
    typed: fn(Secret) -> Message,
    entered: Option<Message>,
) -> View {
    Element::Secret(SecretTyping {
        key: key.to_owned(),
        text,
        unless_typed: unless_typed.to_owned(),
        icon: Some(Icon::Lock),
        takes_the_keys,
        is_wide: true,
        is_hidden: true,
        typed: Rc::new(typed),
        entered,
    })
}

fn said(text: impl Into<String>) -> View {
    prose(text, Size::Small, Tone::Faint)
}

fn cancel() -> View {
    button(vde_words::common::cancel(), Some(Message::ClosesTheDialog))
}

pub fn dialog(app: &Keyring) -> Option<Dialog<Message>> {
    let asking = app.asking.as_ref()?;

    Some(match asking {
        Asks::NewKeyring { name } => {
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

            dialog_of(
                words::new_keyring(),
                Icon::Key,
                vec![
                    field,
                    said(words::new_keyring_about()),
                    Element::answers(vec![
                        cancel(),
                        main_button(
                            words::make_keyring(),
                            can_be_made.then_some(Message::MakesTheRing),
                        ),
                    ]),
                ],
            )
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

            dialog_of(
                words::remove_keyring_title(),
                Icon::Trash,
                vec![
                    prose(
                        words::remove_the_keyring(app.called_ring(ring)),
                        Size::Plain,
                        Tone::Plain,
                    ),
                    said(about),
                    gap(2.0),
                    Element::answers(vec![
                        dangerous(
                            "remove-for-good",
                            Icon::Trash,
                            words::remove_for_good(),
                            Message::RemovesTheRing,
                        ),
                        main_button(words::keep_it(), Some(Message::ClosesTheDialog)),
                    ]),
                ],
            )
        }

        Asks::SaveACopy {
            first,
            second,
            do_differ,
        } => {
            let can_be_saved = !first.is_empty() && !second.is_empty();
            let mut all = vec![
                said(words::save_a_copy_about()),
                secret_field(
                    COPY_PASSWORD,
                    first.clone(),
                    words::copy_password(),
                    true,
                    Message::TypedTheFirst,
                    Some(Message::SavesTheCopy),
                ),
                secret_field(
                    COPY_PASSWORD_AGAIN,
                    second.clone(),
                    words::once_more(),
                    false,
                    Message::TypedTheSecond,
                    Some(Message::SavesTheCopy),
                ),
            ];

            if *do_differ {
                all.push(prose(
                    words::the_passwords_differ(),
                    Size::Small,
                    Tone::Danger,
                ));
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
                secret_field(
                    COPY_PASSWORD,
                    password.clone(),
                    words::copy_password(),
                    true,
                    Message::TypedTheCopyPassword,
                    Some(Message::BringsTheCopyBack),
                ),
            ];

            if let Some(login) = login {
                all.push(secret_field(
                    LOGIN_PASSWORD,
                    login.clone(),
                    words::login_password(),
                    false,
                    Message::TypedTheLoginPassword,
                    Some(Message::BringsTheCopyBack),
                ));
                all.push(said(words::bring_back_over_about()));
            }

            if let Some(problem) = problem {
                all.push(prose(problem.to_string(), Size::Small, Tone::Danger));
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

        Asks::ForgetTheOwn { program } => dialog_of(
            words::forget_the_own_title(),
            Icon::Trash,
            vec![
                prose(
                    words::forget_the_own(app.faces.called(program)),
                    Size::Plain,
                    Tone::Plain,
                ),
                said(words::forget_the_own_about()),
                gap(2.0),
                Element::answers(vec![
                    dangerous(
                        "forget-the-own",
                        Icon::Trash,
                        words::remove_for_good(),
                        Message::ForgetsTheOwn,
                    ),
                    main_button(words::keep_it(), Some(Message::ClosesTheDialog)),
                ]),
            ],
        ),

        Asks::MoveTheProgram { program, to } => dialog_of(
            words::move_the_app_title(),
            Icon::Exchange,
            vec![
                prose(
                    words::move_the_app(app.faces.called(program), app.faces.called(to)),
                    Size::Plain,
                    Tone::Plain,
                ),
                said(words::was_at(place_of(program))),
                said(words::is_now_at(place_of(to))),
                gap(2.0),
                Element::answers(vec![
                    cancel(),
                    main_button(words::move_it(), Some(Message::MovesTheProgram)),
                ]),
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

            dialog_of(&words::bring_over_from(name_of(wallet.of)), Icon::Key, all)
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
        all.push(secret_field(
            COPY_PASSWORD,
            password.clone(),
            words::password(),
            true,
            Message::TypedTheWalletPassword,
            Some(Message::OpensTheWallet),
        ));
    }

    if let BroughtOver::Refused(why) = stage {
        all.push(prose(why.to_string(), Size::Small, Tone::Danger));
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
    let mut all = vec![prose(
        words::found_in_the_wallet(many as u64),
        Size::Plain,
        Tone::Plain,
    )];

    if there > 0 {
        all.push(said(words::there_already(there as u64)));
    }

    if missing > 0 {
        all.push(said(words::would_come_over(missing as u64)));

        if app.settings.asks {
            all.push(said(words::asked_when_a_program_reads_them()));
        }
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
