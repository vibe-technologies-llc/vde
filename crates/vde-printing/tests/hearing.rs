use std::{
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
    time::Duration,
};

use parking_lot::Mutex;
use vde_printing::{Error, News, Printing, Told};

use crate::world::{
    Cups, FINE, GET_NOTIFICATIONS, GET_PRINTERS, RENEW, SUBSCRIBE, Step, UNSUBSCRIBE, fine, heard,
    message, next, recorded, until,
};

const SUBSCRIBED: &str = "[subscription]\nnotify-subscription-id integer 7";

type Events = Arc<Mutex<Vec<(i32, &'static str)>>>;

fn telling(events: &Events) -> Cups {
    let events = Arc::clone(events);

    Cups::answering(move |asked| {
        if asked.operation != GET_NOTIFICATIONS {
            return (FINE, SUBSCRIBED.to_owned());
        }

        let from: i32 = asked.one("notify-sequence-numbers").parse().unwrap();
        let text = events
            .lock()
            .iter()
            .filter(|(number, _)| *number >= from)
            .map(|(number, event)| {
                format!(
                    "[event]\nnotify-sequence-number integer {number}\n\
                     notify-subscribed-event keyword {event}\n"
                )
            })
            .collect();

        (FINE, text)
    })
}

fn changed(told: Told<News>) -> (bool, bool) {
    match told {
        Told::Now(News::Changed { printers, jobs }) => (printers, jobs),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_changed_is_told_once_and_apart() {
    let events = Events::default();
    let cups = telling(&events);
    let printing = cups.printing();
    let (listening, told) = heard(|told| printing.news(told));

    assert_eq!(changed(next(&told)), (true, true));

    for (number, event, expected) in [
        (1, "printer-state-changed", (true, false)),
        (2, "job-progress", (false, true)),
        (3, "job-created", (true, true)),
        (4, "printer-deleted", (true, false)),
        (5, "server-restarted", (true, true)),
    ] {
        events.lock().push((number, event));

        assert_eq!(changed(next(&told)), expected, "{event}");
    }

    assert!(told.recv_timeout(Duration::from_millis(350)).is_err());

    drop(listening);
    until(|| cups.was_asked(UNSUBSCRIBE));

    assert_eq!(cups.last(UNSUBSCRIBE).one("notify-subscription-id"), "7");
    assert_eq!(cups.last(SUBSCRIBE).one("notify-pull-method"), "ippget");
    assert!(told.recv().is_err());
}

#[test]
fn news_are_read_from_the_bytes_cups_sends() {
    let was_told = Arc::new(AtomicI32::new(0));
    let cups = Cups::raw({
        let was_told = Arc::clone(&was_told);

        move |asked| {
            let recording = match asked.operation {
                SUBSCRIBE => "subscribed",

                GET_NOTIFICATIONS => {
                    was_told.store(
                        asked.one("notify-sequence-numbers").parse().unwrap(),
                        Ordering::SeqCst,
                    );

                    "news"
                }

                _ => "subscription-gone",
            };

            vec![Step::Send(recorded(asked, recording)), Step::Hang]
        }
    });
    let printing = cups.printing();
    let (_listening, told) = heard(|told| printing.news(told));

    assert_eq!(changed(next(&told)), (true, true));
    assert_eq!(changed(next(&told)), (true, true));

    until(|| was_told.load(Ordering::SeqCst) == 35);

    assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn a_subscription_cups_has_forgotten_is_made_again() {
    let cups = Cups::raw(|asked| {
        vec![Step::Send(if asked.operation == SUBSCRIBE {
            fine(&message(asked, FINE, SUBSCRIBED))
        } else {
            recorded(asked, "subscription-gone")
        })]
    });
    let printing = cups.printing();
    let (_listening, told) = heard(|told| printing.news(told));

    assert_eq!(changed(next(&told)), (true, true));
    assert_eq!(changed(next(&told)), (true, true));
    assert!(
        cups.asked
            .lock()
            .iter()
            .filter(|asked| asked.operation == SUBSCRIBE)
            .count()
            >= 2
    );
}

#[test]
fn a_subscription_is_renewed_before_it_runs_out() {
    let cups = telling(&Events::default());
    let mut place = cups.folder.place();

    place.lease_of_news = Duration::from_secs(2);

    let (_listening, told) = heard(|told| Printing::at(place).news(told));

    assert_eq!(changed(next(&told)), (true, true));

    until(|| cups.was_asked(RENEW));

    let asked = cups.last(RENEW);

    assert_eq!(asked.one("notify-subscription-id"), "7");
    assert_eq!(asked.in_group(6), ["notify-lease-duration=2"]);
    assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn events_that_were_lost_mean_that_anything_may_have_changed() {
    let events = Events::default();
    let cups = telling(&events);
    let printing = cups.printing();
    let (_listening, told) = heard(|told| printing.news(told));

    assert_eq!(changed(next(&told)), (true, true));

    events.lock().push((5, "job-progress"));

    assert_eq!(changed(next(&told)), (false, true));

    *events.lock() = vec![(200, "job-progress")];

    assert_eq!(changed(next(&told)), (true, true));
    assert!(told.recv_timeout(Duration::from_millis(350)).is_err());

    events.lock().clear();

    assert_eq!(changed(next(&told)), (true, true));
    assert!(told.recv_timeout(Duration::from_millis(350)).is_err());

    events.lock().push((1, "job-progress"));

    assert_eq!(changed(next(&told)), (false, true));
}

#[test]
fn a_choice_written_by_another_program_is_news_too() {
    let cups = telling(&Events::default());
    let printing = cups.printing();
    let (_listening, told) = heard(|told| printing.news(told));

    assert_eq!(changed(next(&told)), (true, true));

    cups.folder
        .write("home/.cups/lpoptions", "Default Office\n");

    assert_eq!(changed(next(&told)), (true, false));
}

#[test]
fn one_who_may_not_listen_is_told_so_and_it_ends() {
    let cups = Cups::raw(|asked| vec![Step::Send(recorded(asked, "forbidden"))]);
    let printing = cups.printing();
    let (_listening, told) = heard(|told| printing.news(told));

    assert!(matches!(next(&told), Told::Ended(Err(Error::SignInNeeded))));
    assert!(told.recv().is_err());
}

#[test]
fn news_nobody_wants_any_more_are_not_asked_for() {
    let cups = telling(&Events::default());
    let printing = cups.printing();
    let _listening = printing.news(|_| false);

    until(|| cups.was_asked(UNSUBSCRIBE));

    let asked = cups.asked.lock().len();

    std::thread::sleep(Duration::from_millis(300));

    assert_eq!(cups.asked.lock().len(), asked);
    assert!(!cups.was_asked(GET_PRINTERS));
}
