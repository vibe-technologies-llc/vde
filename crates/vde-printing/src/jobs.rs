use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{
    client::Printing,
    error::{About, Error},
    ipp::{Attribute, Group, Named, Operation, Request, Said},
    text,
};

const ASKED: [&str; 17] = [
    "job-hold-until",
    "job-id",
    "job-impressions",
    "job-impressions-completed",
    "job-k-octets",
    "job-media-progress",
    "job-name",
    "job-originating-user-name",
    "job-preserved",
    "job-printer-state-message",
    "job-printer-uri",
    "job-state",
    "job-state-reasons",
    "job-uri",
    "time-at-completed",
    "time-at-creation",
    "time-at-processing",
];

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Whose {
    Mine,
    Other(String),
    Hidden,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Hold {
    UntilReleased,
    UntilSignedIn,
    Until(String),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum JobState {
    Waiting,
    Held(Hold),
    Printing,
    Stopped,
    Done,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub number: u32,
    pub printer: String,
    pub whose: Whose,
    pub document: Option<String>,
    pub state: JobState,
    pub pages_printed: u32,
    pub pages: Option<u32>,
    pub part_of_this_page: Option<u8>,
    pub kilobytes: Option<u32>,
    pub said: Option<String>,
    pub sent: Option<SystemTime>,
    pub began: Option<SystemTime>,
    pub ended: Option<SystemTime>,
    pub can_be_tried_again: bool,
}

fn at(job: &[Attribute], name: &str) -> Option<SystemTime> {
    let seconds = job.count(name).filter(|seconds| *seconds > 0)?;

    UNIX_EPOCH.checked_add(Duration::from_secs(seconds.into()))
}

fn end_of(address: &str) -> Option<String> {
    let (_, end) = address.rsplit_once('/')?;

    Some(text::decoded(end)).filter(|end| !end.is_empty())
}

impl JobState {
    fn read(job: &[Attribute]) -> Self {
        let reasons = job.texts("job-state-reasons");
        let has = |reason: &str| reasons.iter().any(|one| one == reason);
        let until = job.text("job-hold-until").unwrap_or_default();

        match job.integer("job-state") {
            Some(4) if has("cups-held-for-authentication") || until == "auth-info-required" => {
                Self::Held(Hold::UntilSignedIn)
            }

            Some(4) if has("job-incoming") || has("job-data-insufficient") => Self::Waiting,

            Some(4) => Self::Held(match until.as_str() {
                "" | "no-hold" | "indefinite" => Hold::UntilReleased,
                _ => Hold::Until(until),
            }),

            Some(5) => Self::Printing,
            Some(6) => Self::Stopped,
            Some(7) => Self::Cancelled,
            Some(8) => Self::Failed,
            Some(9) => Self::Done,
            _ => Self::Waiting,
        }
    }
}

impl Job {
    fn read(job: &[Attribute], person: Option<&str>) -> Option<Self> {
        let number = job
            .count("job-id")
            .or_else(|| end_of(&job.text("job-uri")?)?.parse().ok())?;

        let whose = match job.text("job-originating-user-name") {
            Some(name) if person == Some(name.as_str()) => Whose::Mine,
            Some(name) => Whose::Other(name),
            None => Whose::Hidden,
        };

        Some(Self {
            number,
            printer: job
                .text("job-printer-uri")
                .and_then(|address| end_of(&address))
                .unwrap_or_default(),
            whose,
            document: job.text("job-name"),
            state: JobState::read(job),
            pages_printed: job.count("job-impressions-completed").unwrap_or_default(),
            pages: job.count("job-impressions").filter(|pages| *pages > 0),
            part_of_this_page: job
                .count("job-media-progress")
                .and_then(|percent| u8::try_from(percent).ok())
                .filter(|percent| (1..=100).contains(percent)),
            kilobytes: job.count("job-k-octets"),
            said: job.text("job-printer-state-message"),
            sent: at(job, "time-at-creation"),
            began: at(job, "time-at-processing"),
            ended: at(job, "time-at-completed"),
            can_be_tried_again: job.is_so("job-preserved").unwrap_or(false),
        })
    }
}

impl Printing {
    pub fn jobs(&self) -> Result<Vec<Job>, Error> {
        self.jobs_that_are("not-completed", None)
    }

    pub fn jobs_done_of_late(&self, most: u32) -> Result<Vec<Job>, Error> {
        if most == 0 {
            return Ok(Vec::new());
        }

        let mut all = self.jobs_that_are("completed", i32::try_from(most).ok())?;

        all.sort_by_key(|job| std::cmp::Reverse((job.ended, job.number)));

        Ok(all)
    }

    fn jobs_that_are(&self, state: &str, most: Option<i32>) -> Result<Vec<Job>, Error> {
        let request = self
            .about_the_service(Operation::GetJobs)
            .with("which-jobs", Said::Keyword(state))
            .asking_for(&ASKED);
        let request = match most {
            Some(most) => request.with("limit", Said::Integer(most)),
            None => request,
        };

        let answer = match self.ask_for_many(request) {
            Err(error) if error.tells_of_an_absent_service() => None,
            told => told?,
        };

        Ok(answer
            .iter()
            .flat_map(|answer| answer.each(Group::Job))
            .filter_map(|job| Job::read(job, self.place.person.as_deref()))
            .collect())
    }

    pub fn cancel(&self, job: u32) -> Result<(), Error> {
        self.deal_with(Operation::CancelJob, job)
    }

    pub fn hold(&self, job: u32) -> Result<(), Error> {
        self.deal_with(Operation::HoldJob, job)
    }

    pub fn release(&self, job: u32) -> Result<(), Error> {
        self.deal_with(Operation::ReleaseJob, job)
    }

    pub fn try_again(&self, job: u32) -> Result<(), Error> {
        self.deal_with(Operation::RestartJob, job)
    }

    fn deal_with(&self, operation: Operation, job: u32) -> Result<(), Error> {
        self.ask(self.about_job(operation, job), About::Job(job))
            .map(drop)
    }

    fn about_job(&self, operation: Operation, job: u32) -> Request {
        let address = format!("ipp://localhost/jobs/{job}");

        self.request(operation, Some(("job-uri", &address)))
    }
}
