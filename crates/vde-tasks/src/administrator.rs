use std::thread;

use vde_toolkit::Post;
use vde_work::{Reached, Signal, SystemDone, SystemErrand, SystemTrouble, Target, Verb};

use crate::{
    acting::{Ended, Victim},
    app::Message,
    services::{self, Order, Whose},
    words,
};

impl Order {
    pub const fn verb(self) -> Verb {
        match self {
            Self::Start => Verb::Start,
            Self::Stop => Verb::Stop,
            Self::Restart => Verb::Restart,
            Self::BeginWithTheSession(true) => Verb::Enable,
            Self::BeginWithTheSession(false) => Verb::Disable,
        }
    }
}

pub fn ends(victim: Victim, post: Post<Message>) {
    thread::spawn(move || {
        let done = does(errand(Signal::End, &victim));

        match done {
            Err(trouble) => tell_of(trouble, victim.name, &post),

            Ok(done) => {
                post.send(Message::Ended(ended(&done, victim)));
            }
        }
    });
}

pub fn signals(signal: Signal, victim: Victim, post: Post<Message>) {
    reaches(errand(signal, &victim), victim, post);
}

pub fn prioritises(nice: i32, victim: Victim, post: Post<Message>) {
    let errand = SystemErrand::Prioritise(nice, targets_of(&victim));

    reaches(errand, victim, post);
}

fn reaches(errand: SystemErrand, victim: Victim, post: Post<Message>) {
    thread::spawn(move || {
        let done = does(errand);

        match done {
            Err(trouble) => tell_of(trouble, victim.name, &post),

            Ok(done) if was_done(&done) => {}

            Ok(_) => {
                post.send(Message::Failed(words::not_allowed(victim.name)));
            }
        }
    });
}

pub fn turns(unit: String, name: String, order: Order, attempt: Option<u64>, post: Post<Message>) {
    thread::spawn(move || {
        let is_done = match does(SystemErrand::Turn(order.verb(), unit.clone())) {
            Ok(_) => true,

            Err(trouble) => {
                tell_of(trouble, name, &post);
                false
            }
        };

        services::are_asked_for(Whose::TheSystems, post.clone());
        services::awaits((Whose::TheSystems, unit), attempt, is_done, &post);
    });
}

pub fn turns_anothers(person: u32, unit: String, order: Order, post: Post<Message>) {
    thread::spawn(move || {
        let name = services::named_by_its_unit(&unit).to_owned();
        let turned = does(SystemErrand::TurnOf {
            person,
            verb: order.verb(),
            unit: unit.clone(),
        });

        match turned {
            Err(trouble) => tell_of(trouble, name, &post),

            Ok(_) => {
                post.send(Message::TurnedAnothers(person, unit, order));
            }
        }
    });
}

fn does(errand: SystemErrand) -> Result<SystemDone, SystemTrouble> {
    if cfg!(test) {
        return Err(SystemTrouble::NoHelper);
    }

    vde_work::system_does(errand)
}

fn errand(signal: Signal, victim: &Victim) -> SystemErrand {
    SystemErrand::Signal(signal, targets_of(victim))
}

fn targets_of(victim: &Victim) -> Vec<Target> {
    victim
        .processes
        .iter()
        .map(|who| Target::from(*who))
        .collect()
}

fn was_done(done: &SystemDone) -> bool {
    match done {
        SystemDone::Turned => true,
        SystemDone::Reached(all) => all
            .iter()
            .all(|reached| matches!(reached, Reached::Done | Reached::Gone)),
    }
}

fn ended(done: &SystemDone, victim: Victim) -> Ended {
    let Victim { name, memory, .. } = victim;
    let is_still_there = matches!(
        done,
        SystemDone::Reached(all)
            if all.iter().all(|reached| !matches!(reached, Reached::Refused | Reached::Guarded))
    );

    if was_done(done) {
        Ended::Wholly { name, memory }
    } else if is_still_there {
        Ended::NotYet { name }
    } else {
        Ended::NotAllowed { name }
    }
}

fn told_of(trouble: SystemTrouble, name: String) -> Option<String> {
    Some(match trouble {
        SystemTrouble::Dismissed => return None,
        SystemTrouble::NotAllowed => words::password_did_not_allow().to_owned(),
        SystemTrouble::NoHelper => words::no_helper().to_owned(),
        SystemTrouble::TooMany => words::too_many_at_once(name),
        SystemTrouble::NotAService | SystemTrouble::IsNeeded => words::is_needed(name),
        SystemTrouble::NotAPriority { .. } => words::not_allowed(name),
        SystemTrouble::NotSignedIn { .. } => words::is_signed_out().to_owned(),
        SystemTrouble::NoSystemctl | SystemTrouble::NotTurned { .. } => words::not_turned(name),
    })
}

fn tell_of(trouble: SystemTrouble, name: String, post: &Post<Message>) {
    if let Some(told) = told_of(trouble, name) {
        post.send(Message::Failed(told));
    }
}

#[cfg(test)]
mod tests {
    use vde_load::Who;
    use vde_work::{Reached, Signal, SystemDone, SystemErrand, SystemTrouble, Target, Verb};

    use super::{ended, errand, told_of};
    use crate::{
        acting::{Ended, Victim},
        services::Order,
    };

    fn victim() -> Victim {
        Victim {
            name: "Stand-in".to_owned(),
            processes: vec![Who { pid: 41, began: 7 }, Who { pid: 42, began: 9 }],
            memory: 5,
            is_of_others: true,
        }
    }

    #[test]
    fn the_helper_is_asked_for_each_process_by_its_number_and_when_it_began() {
        assert_eq!(
            errand(Signal::End, &victim()),
            SystemErrand::Signal(
                Signal::End,
                vec![Target { pid: 41, began: 7 }, Target { pid: 42, began: 9 }]
            )
        );
        assert_eq!(Order::Stop.verb(), Verb::Stop);
        assert_eq!(Order::BeginWithTheSession(false).verb(), Verb::Disable);
    }

    #[test]
    fn what_the_helper_reached_is_told_as_ended_refused_or_not_yet() {
        let of = |reached: [Reached; 2]| ended(&SystemDone::Reached(reached.to_vec()), victim());

        assert!(matches!(
            of([Reached::Done, Reached::Gone]),
            Ended::Wholly { memory: 5, .. }
        ));
        assert!(matches!(
            of([Reached::Done, Reached::StillThere]),
            Ended::NotYet { .. }
        ));
        assert!(matches!(
            of([Reached::StillThere, Reached::Refused]),
            Ended::NotAllowed { .. }
        ));
    }

    #[test]
    fn a_password_that_was_not_given_is_not_complained_of() {
        assert_eq!(told_of(SystemTrouble::Dismissed, "x".to_owned()), None);
        assert!(told_of(SystemTrouble::NotAllowed, "x".to_owned()).is_some());
    }
}
