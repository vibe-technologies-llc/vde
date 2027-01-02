use vde_core::Secret;

use crate::message::{Refusal, Reply, Request};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Ask { prompt: String, is_hidden: bool },
    Granted,
    Refused(Refusal),
    Change { said: Vec<String>, prompt: String },
    Changed { said: Vec<String> },
    Unchanged { said: Vec<String> },
}

pub trait Authenticator {
    fn begin(&mut self, user: &str) -> Step;

    fn answer(&mut self, secret: &Secret) -> Step;

    fn cancel(&mut self);

    fn challenge(&mut self, _: &str) -> Reply {
        Reply::Refused(Refusal::NotOffered)
    }

    fn signed(&mut self, _: usize, _: (Vec<u8>, Vec<u8>)) -> Step {
        Step::Refused(Refusal::NotOffered)
    }

    fn reads_fingers(&mut self, _: &str) -> Reply {
        Reply::Refused(Refusal::NotOffered)
    }

    fn leaves_fingers(&mut self) {}

    fn was_the_finger(&mut self) -> Step {
        Step::Refused(Refusal::NotOffered)
    }
}

impl<A: Authenticator> Authenticator for &mut A {
    fn begin(&mut self, user: &str) -> Step {
        (**self).begin(user)
    }

    fn answer(&mut self, secret: &Secret) -> Step {
        (**self).answer(secret)
    }

    fn cancel(&mut self) {
        (**self).cancel();
    }

    fn challenge(&mut self, user: &str) -> Reply {
        (**self).challenge(user)
    }

    fn signed(&mut self, which: usize, signed: (Vec<u8>, Vec<u8>)) -> Step {
        (**self).signed(which, signed)
    }

    fn reads_fingers(&mut self, user: &str) -> Reply {
        (**self).reads_fingers(user)
    }

    fn leaves_fingers(&mut self) {
        (**self).leaves_fingers();
    }

    fn was_the_finger(&mut self) -> Step {
        (**self).was_the_finger()
    }
}

pub trait Launcher {
    fn start(&mut self, user: &str, desktop: &str) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Asking {
        user: String,
    },
    Granted {
        user: String,
    },
}

pub struct Login<A, L> {
    authenticator: A,
    launcher: L,
    state: State,
}

impl<A: Authenticator, L: Launcher> Login<A, L> {
    pub fn new(authenticator: A, launcher: L) -> Self {
        Self {
            authenticator,
            launcher,
            state: State::Idle,
        }
    }

    pub const fn authenticator(&mut self) -> &mut A {
        &mut self.authenticator
    }

    pub fn told(&mut self, request: Request) -> Reply {
        match (std::mem::take(&mut self.state), request) {
            (State::Idle, Request::Begin { user }) => {
                let step = self.authenticator.begin(&user);

                self.stepped(user, step)
            }

            (State::Asking { user }, Request::Answer(secret)) => {
                let step = self.authenticator.answer(&secret);

                self.stepped(user, step)
            }

            (State::Granted { user }, Request::Start { desktop }) => {
                if self.launcher.start(&user, &desktop) {
                    return Reply::Starting;
                }

                self.state = State::Granted { user };

                Reply::NoSuchDesktop
            }

            (State::Idle, Request::AsksForAChallenge { user }) => {
                self.authenticator.challenge(&user)
            }

            (
                State::Idle,
                Request::Signed {
                    which,
                    data,
                    signature,
                },
            ) => {
                let step = self.authenticator.signed(which, (data, signature));

                self.proved(step)
            }

            (State::Idle, Request::ReadsFingers { user }) => {
                self.authenticator.reads_fingers(&user)
            }

            (State::Idle, Request::WasTheFinger) => {
                let step = self.authenticator.was_the_finger();

                self.proved(step)
            }

            (state, Request::LeavesFingers) => {
                self.authenticator.leaves_fingers();
                self.state = state;

                Reply::Cancelled
            }

            (State::Idle, Request::Cancel) => Reply::Cancelled,

            (_, Request::Cancel) => {
                self.authenticator.cancel();

                Reply::Cancelled
            }

            (State::Idle, _) => Reply::OutOfTurn,

            _ => {
                self.authenticator.cancel();

                Reply::OutOfTurn
            }
        }
    }

    fn proved(&mut self, step: Step) -> Reply {
        match step {
            Step::Granted | Step::Refused(_) => self.stepped(String::new(), step),
            _ => Reply::OutOfTurn,
        }
    }

    fn stepped(&mut self, user: String, step: Step) -> Reply {
        match step {
            Step::Ask { prompt, is_hidden } => {
                self.state = State::Asking { user };

                Reply::Ask { prompt, is_hidden }
            }

            Step::Granted => {
                self.state = State::Granted { user };

                Reply::Granted
            }

            Step::Refused(why) => Reply::Refused(why),

            Step::Change { said, prompt } => {
                self.state = State::Asking { user };

                Reply::Change { said, prompt }
            }

            Step::Changed { said } => Reply::Changed { said },
            Step::Unchanged { said } => Reply::Unchanged { said },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_core::Secret;

    use super::{Authenticator, Launcher, Login, Step};
    use crate::message::{Refusal, Reply, Request};

    struct OnePassword;

    impl Authenticator for OnePassword {
        fn begin(&mut self, _: &str) -> Step {
            Step::Ask {
                prompt: "Password".to_owned(),
                is_hidden: true,
            }
        }

        fn answer(&mut self, secret: &Secret) -> Step {
            if secret.reveal() == "right" {
                Step::Granted
            } else {
                Step::Refused(Refusal::Wrong {
                    again_in: Duration::ZERO,
                })
            }
        }

        fn cancel(&mut self) {}
    }

    #[derive(Default)]
    struct Started(Vec<(String, String)>);

    impl Launcher for Started {
        fn start(&mut self, user: &str, desktop: &str) -> bool {
            let is_known = desktop == "vde";

            if is_known {
                self.0.push((user.to_owned(), desktop.to_owned()));
            }

            is_known
        }
    }

    fn login() -> Login<OnePassword, Started> {
        Login::new(OnePassword, Started::default())
    }

    fn begin() -> Request {
        Request::Begin {
            user: "ada".to_owned(),
        }
    }

    fn answer(typed: &str) -> Request {
        Request::Answer(Secret::new(typed.to_owned()))
    }

    fn start() -> Request {
        Request::Start {
            desktop: "vde".to_owned(),
        }
    }

    #[test]
    fn the_right_password_starts_the_session_of_who_typed_it() {
        let mut login = login();

        login.told(begin());

        assert_eq!(login.told(answer("right")), Reply::Granted);
        assert_eq!(login.told(start()), Reply::Starting);
        assert_eq!(login.launcher.0, [("ada".to_owned(), "vde".to_owned())]);
    }

    #[test]
    fn no_session_starts_before_a_password_was_granted() {
        let ways_there: [&[Request]; 5] = [
            &[],
            &[begin()],
            &[begin(), answer("wrong")],
            &[begin(), answer("right"), Request::Cancel],
            &[begin(), answer("right"), begin()],
        ];

        for way in ways_there {
            let mut login = login();

            for request in way {
                login.told(request.clone());
            }

            assert_eq!(login.told(start()), Reply::OutOfTurn, "{way:?}");
            assert!(login.launcher.0.is_empty(), "{way:?}");
        }
    }

    struct HasRunOut(Vec<Step>);

    impl Authenticator for HasRunOut {
        fn begin(&mut self, _: &str) -> Step {
            Step::Ask {
                prompt: "Password".to_owned(),
                is_hidden: true,
            }
        }

        fn answer(&mut self, _: &Secret) -> Step {
            self.0.remove(0)
        }

        fn cancel(&mut self) {
            self.0.clear();
        }
    }

    #[test]
    fn a_password_that_is_being_changed_starts_no_session_whatever_becomes_of_it() {
        let asks = || Step::Change {
            said: Vec::new(),
            prompt: "New password:".to_owned(),
        };
        let ends = [
            Step::Changed { said: Vec::new() },
            Step::Unchanged { said: Vec::new() },
        ];

        for end in ends {
            let mut login = Login::new(HasRunOut(vec![asks(), asks(), end]), Started::default());

            login.told(begin());

            for typed in ["old", "new"] {
                assert!(matches!(login.told(answer(typed)), Reply::Change { .. }));
            }

            assert!(matches!(
                login.told(answer("new")),
                Reply::Changed { .. } | Reply::Unchanged { .. }
            ));
            assert_eq!(login.told(start()), Reply::OutOfTurn);
            assert!(login.launcher.0.is_empty());
        }

        let mut login = Login::new(HasRunOut(vec![asks()]), Started::default());

        login.told(begin());
        login.told(answer("old"));

        assert_eq!(login.told(start()), Reply::OutOfTurn);
        assert!(login.authenticator.0.is_empty());
    }

    struct OneKey {
        has_asked: bool,
    }

    impl Authenticator for OneKey {
        fn begin(&mut self, _: &str) -> Step {
            Step::Ask {
                prompt: "Password".to_owned(),
                is_hidden: true,
            }
        }

        fn answer(&mut self, _: &Secret) -> Step {
            Step::Refused(Refusal::Wrong {
                again_in: Duration::ZERO,
            })
        }

        fn cancel(&mut self) {
            self.has_asked = false;
        }

        fn challenge(&mut self, _: &str) -> Reply {
            self.has_asked = true;

            Reply::Challenge {
                challenge: [1; 32],
                keys: Vec::new(),
            }
        }

        fn signed(&mut self, which: usize, _: (Vec<u8>, Vec<u8>)) -> Step {
            if std::mem::take(&mut self.has_asked) && which == 0 {
                Step::Granted
            } else {
                Step::Refused(Refusal::NotProven)
            }
        }
    }

    #[test]
    fn a_key_lets_in_only_by_an_answer_to_a_challenge_and_only_when_it_is_its_turn() {
        let asks = || Request::AsksForAChallenge {
            user: "ada".to_owned(),
        };
        let signed = |which| Request::Signed {
            which,
            data: Vec::new(),
            signature: Vec::new(),
        };

        let ways_there: [&[Request]; 6] = [
            &[signed(0)],
            &[asks()],
            &[asks(), signed(1)],
            &[asks(), signed(1), signed(0)],
            &[asks(), begin(), signed(0)],
            &[asks(), signed(0), Request::Cancel],
        ];

        for way in ways_there {
            let mut login = Login::new(OneKey { has_asked: false }, Started::default());

            for request in way {
                login.told(request.clone());
            }

            assert_eq!(login.told(start()), Reply::OutOfTurn, "{way:?}");
            assert!(login.launcher.0.is_empty(), "{way:?}");
        }

        let mut login = Login::new(OneKey { has_asked: false }, Started::default());

        login.told(asks());

        assert_eq!(login.told(signed(0)), Reply::Granted);
        assert_eq!(login.told(start()), Reply::Starting);
        assert_eq!(login.told(start()), Reply::OutOfTurn);
        assert_eq!(login.launcher.0.len(), 1);
    }

    #[test]
    fn who_offers_neither_a_key_nor_a_finger_lets_nobody_in_by_them() {
        for request in [
            Request::AsksForAChallenge {
                user: "ada".to_owned(),
            },
            Request::Signed {
                which: 0,
                data: Vec::new(),
                signature: Vec::new(),
            },
            Request::ReadsFingers {
                user: "ada".to_owned(),
            },
            Request::WasTheFinger,
        ] {
            let mut login = login();

            assert_eq!(login.told(request), Reply::Refused(Refusal::NotOffered));
            assert_eq!(login.told(start()), Reply::OutOfTurn);
        }
    }

    #[test]
    fn one_grant_starts_one_session() {
        let mut login = login();

        for request in [begin(), answer("right"), start()] {
            login.told(request);
        }

        assert_eq!(login.told(start()), Reply::OutOfTurn);
        assert_eq!(login.launcher.0.len(), 1);
    }

    #[test]
    fn a_desktop_that_is_not_there_leaves_the_choice_open() {
        let mut login = login();
        let elsewhere = Request::Start {
            desktop: "../../etc".to_owned(),
        };

        login.told(begin());
        login.told(answer("right"));

        assert_eq!(login.told(elsewhere), Reply::NoSuchDesktop);
        assert!(login.launcher.0.is_empty());
        assert_eq!(login.told(start()), Reply::Starting);
    }
}
