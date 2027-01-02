use std::time::{Duration, UNIX_EPOCH};

use vde_printing::{Error, Hold, JobState, Whose};

use crate::world::{
    CANCEL_JOB, Cups, FINE, GET_JOBS, HOLD_JOB, RELEASE_JOB, RESTART_JOB, Step, recorded,
};

const ALL: &str = "
[job]
job-id integer 1
job-printer-uri uri ipp://localhost/printers/%C5%81azienka
job-originating-user-name name person
job-name name Letter
job-state enum 5
job-state-reasons keyword job-printing
job-impressions integer 12
job-impressions-completed integer 3
job-media-progress integer 40
job-k-octets integer 210
job-printer-state-message text Printing page 4.
time-at-creation integer 1798849560
time-at-processing integer 1798849570
time-at-completed no-value
[job]
job-id integer 2
job-state enum 3
[job]
job-id integer 3
job-state enum 4
job-state-reasons keyword cups-held-for-authentication
[job]
job-id integer 4
job-state enum 4
job-hold-until keyword auth-info-required
[job]
job-id integer 5
job-state enum 4
job-hold-until keyword night
[job]
job-id integer 6
job-state enum 4
job-hold-until keyword indefinite
job-state-reasons keyword job-hold-until-specified
[job]
job-id integer 7
job-state enum 4
job-state-reasons keyword job-incoming
[job]
job-id integer 8
job-state enum 6
[job]
job-id integer 9
job-state enum 7
[job]
job-id integer 10
job-state enum 8
[job]
job-id integer 11
job-state enum 9
job-preserved boolean true
[job]
job-uri uri ipp://localhost/jobs/12
job-printer-uri uri ipp://localhost/printers/Office
[job]
job-name name Without a number
";

fn playing(recording: &'static str) -> Cups {
    Cups::raw(move |asked| vec![Step::Send(recorded(asked, recording)), Step::Hang])
}

#[test]
fn a_job_tells_whose_it_is_what_it_is_and_how_far_it_has_come() {
    let cups = Cups::answering(|_| (FINE, ALL.to_owned()));
    let all = cups.printing().jobs().unwrap();
    let first = &all[0];

    assert_eq!(first.printer, "Łazienka");
    assert_eq!(first.whose, Whose::Mine);
    assert_eq!(first.document.as_deref(), Some("Letter"));
    assert_eq!((first.pages_printed, first.pages), (3, Some(12)));
    assert_eq!(first.part_of_this_page, Some(40));
    assert_eq!(first.kilobytes, Some(210));
    assert_eq!(first.said.as_deref(), Some("Printing page 4."));
    assert_eq!(
        first.sent,
        Some(UNIX_EPOCH + Duration::from_secs(1_798_849_560))
    );
    assert_eq!(
        first.began,
        Some(UNIX_EPOCH + Duration::from_secs(1_798_849_570))
    );
    assert_eq!(first.ended, None);

    let states: Vec<_> = all.iter().map(|job| job.state.clone()).collect();

    assert_eq!(
        states,
        [
            JobState::Printing,
            JobState::Waiting,
            JobState::Held(Hold::UntilSignedIn),
            JobState::Held(Hold::UntilSignedIn),
            JobState::Held(Hold::Until("night".to_owned())),
            JobState::Held(Hold::UntilReleased),
            JobState::Waiting,
            JobState::Stopped,
            JobState::Cancelled,
            JobState::Failed,
            JobState::Done,
            JobState::Waiting,
        ]
    );
    assert!(all[10].can_be_tried_again && !all[9].can_be_tried_again);

    let hidden = &all[11];

    assert_eq!(hidden.number, 12);
    assert_eq!(hidden.printer, "Office");
    assert_eq!((&hidden.whose, &hidden.document), (&Whose::Hidden, &None));
}

#[test]
fn jobs_are_read_from_the_bytes_cups_sends() {
    let waiting = playing("jobs-waiting").printing_jobs();

    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].printer, "Study");
    assert_eq!(waiting[0].document.as_deref(), Some("Letter to Ola"));
    assert_eq!(waiting[0].state, JobState::Held(Hold::UntilReleased));
    assert_eq!(waiting[1].state, JobState::Waiting);

    let printing = playing("jobs-printing").printing_jobs();

    assert_eq!(printing[0].state, JobState::Printing);
    assert_eq!(printing[0].pages_printed, 2);
    assert_eq!(printing[0].whose, Whose::Mine);
}

#[test]
fn the_job_of_another_person_is_told_without_what_cups_hides() {
    let all = playing("jobs-of-another").printing_jobs();

    assert_eq!(all[1].number, 3);
    assert_eq!(all[1].printer, "Study");
    assert_eq!(all[1].whose, Whose::Hidden);
    assert_eq!(all[1].document, None);

    let cups = Cups::answering(|_| {
        (
            FINE,
            "[job]\njob-id integer 1\njob-originating-user-name name anna\njob-name name Hers"
                .to_owned(),
        )
    });

    assert_eq!(
        cups.printing().jobs().unwrap()[0].whose,
        Whose::Other("anna".to_owned())
    );
}

#[test]
fn what_was_done_of_late_is_asked_for_by_number() {
    let cups = playing("jobs-done");
    let done = cups.printing().jobs_done_of_late(5).unwrap();

    assert_eq!(done[0].state, JobState::Done);
    assert!(done[0].can_be_tried_again);
    assert_eq!(
        done[0].ended,
        Some(UNIX_EPOCH + Duration::from_secs(1_798_849_582))
    );

    let asked = cups.last(GET_JOBS);

    assert_eq!(asked.one("which-jobs"), "completed");
    assert_eq!(asked.one("limit"), "5");
    assert_eq!(cups.printing().jobs_done_of_late(0).unwrap(), []);
    assert_eq!(cups.asked.lock().len(), 1);
}

#[test]
fn the_last_one_done_is_told_first() {
    let cups = Cups::answering(|_| {
        (
            FINE,
            "[job]\njob-id integer 1\ntime-at-completed integer 50\n\
             [job]\njob-id integer 2\ntime-at-completed integer 90\n\
             [job]\njob-id integer 3\ntime-at-completed integer 50"
                .to_owned(),
        )
    });
    let numbers: Vec<u32> = cups
        .printing()
        .jobs_done_of_late(9)
        .unwrap()
        .iter()
        .map(|job| job.number)
        .collect();

    assert_eq!(numbers, [2, 3, 1]);
}

#[test]
fn a_job_is_cancelled_held_released_and_tried_again() {
    let cups = Cups::answering(|_| (FINE, String::new()));
    let printing = cups.printing();

    printing.cancel(4).unwrap();
    printing.hold(5).unwrap();
    printing.release(6).unwrap();
    printing.try_again(7).unwrap();

    for (operation, job) in [
        (CANCEL_JOB, 4),
        (HOLD_JOB, 5),
        (RELEASE_JOB, 6),
        (RESTART_JOB, 7),
    ] {
        let asked = cups.last(operation);

        assert!(asked.is_signed());
        assert_eq!(asked.one("job-uri"), format!("ipp://localhost/jobs/{job}"));
    }
}

#[test]
fn a_job_that_may_not_or_cannot_be_dealt_with_says_why() {
    let refused = playing("job-of-another-refused").printing().cancel(3);

    assert!(matches!(refused, Err(Error::SignInNeeded)));

    for (status, expected) in [
        (0x0406, "NoSuchJob { number: 3 }"),
        (0x0404, "NotPossible { said: \"Already done.\" }"),
    ] {
        let cups =
            Cups::answering(move |_| (status, "status-message text Already done.".to_owned()));

        assert_eq!(
            format!("{:?}", cups.printing().cancel(3).unwrap_err()),
            expected
        );
    }
}

impl Cups {
    fn printing_jobs(&self) -> Vec<vde_printing::Job> {
        self.printing().jobs().unwrap()
    }
}
