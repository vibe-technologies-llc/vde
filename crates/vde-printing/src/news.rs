use std::{
    fs,
    path::Path,
    time::{Instant, SystemTime},
};

use crate::{
    client::Printing,
    error::{About, Error, Garbled},
    ipp::{Group, Named, Operation, Said},
    listening::{Ear, Listening, Told},
};

const EVENTS: [&str; 11] = [
    "job-completed",
    "job-config-changed",
    "job-created",
    "job-progress",
    "job-state-changed",
    "printer-added",
    "printer-config-changed",
    "printer-deleted",
    "printer-modified",
    "printer-state-changed",
    "server-restarted",
];

#[derive(Debug)]
pub enum News {
    Changed { printers: bool, jobs: bool },
    Silent(Error),
    Back,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Changed {
    printers: bool,
    jobs: bool,
}

struct Subscription {
    number: i32,
    last: i32,
    renewed: Instant,
}

type Stamp = Option<(Option<SystemTime>, u64)>;

impl Changed {
    const ALL: Self = Self {
        printers: true,
        jobs: true,
    };

    fn is_any(self) -> bool {
        self.printers || self.jobs
    }

    fn add(&mut self, event: &str) {
        self.jobs |= event.starts_with("job-") || event.starts_with("server-");
        self.printers |= event != "job-progress";
    }
}

fn stamp(path: Option<&Path>) -> Stamp {
    let known = fs::metadata(path?).ok()?;

    Some((known.modified().ok(), known.len()))
}

impl Printing {
    pub fn news(&self, told: impl FnMut(Told<News>) -> bool + Send + 'static) -> Listening {
        let printing = self.clone();

        Listening::telling(told, move |ear, told| printing.listen(ear, told))
    }

    fn listen(&self, ear: &Ear, told: &mut dyn FnMut(News) -> bool) -> Result<(), Error> {
        let longest_pause = self.place.pause_at_rest;
        let first_pause = longest_pause / 10;

        let mut is_silent = false;
        let mut pause = first_pause;

        while !ear.is_stopped() {
            let error = match self.subscribed() {
                Ok(subscription) => {
                    if std::mem::take(&mut is_silent) && !told(News::Back) {
                        break;
                    }

                    pause = first_pause;

                    match self.follow(subscription, ear, told) {
                        Ok(()) => continue,
                        Err(error) => error,
                    }
                }

                Err(error) => error,
            };

            if matches!(error, Error::SignInNeeded) {
                return Err(error);
            }

            if !is_silent && !told(News::Silent(error)) {
                break;
            }

            is_silent = true;
            ear.pause(pause);
            pause = (pause * 2).min(longest_pause);
        }

        Ok(())
    }

    fn follow(
        &self,
        mut subscription: Subscription,
        ear: &Ear,
        told: &mut dyn FnMut(News) -> bool,
    ) -> Result<(), Error> {
        let own_options = self.place.own_options.as_deref();
        let at_rest = self.place.pause_at_rest;
        let while_things_happen = at_rest * 2 / 5;
        let longer_each_time = at_rest / 5;

        let mut changed = Changed::ALL;
        let mut kept = stamp(own_options);
        let mut pause = while_things_happen;

        loop {
            let Changed { printers, jobs } = changed;

            let is_wanted = !changed.is_any() || told(News::Changed { printers, jobs });

            pause = if changed.is_any() {
                while_things_happen
            } else {
                (pause + longer_each_time).min(at_rest)
            };

            if is_wanted {
                ear.pause(pause);
            }

            if ear.is_stopped() {
                let _ = self.ask(
                    self.about_the_service(Operation::CancelSubscription)
                        .with("notify-subscription-id", Said::Integer(subscription.number)),
                    About::Nothing,
                );

                return Ok(());
            }

            changed = match self.asked_after(&mut subscription)? {
                Some(changed) => changed,
                None => return Ok(()),
            };

            let now = stamp(own_options);

            changed.printers |= now != kept;
            kept = now;
        }
    }

    fn lease(&self) -> i32 {
        i32::try_from(self.place.lease_of_news.as_secs().max(1)).unwrap_or(i32::MAX)
    }

    fn subscribed(&self) -> Result<Subscription, Error> {
        let seconds = self.lease();
        let request = self
            .about_the_service(Operation::CreatePrinterSubscriptions)
            .begin(Group::Subscription)
            .with_all("notify-events", EVENTS.map(Said::Keyword))
            .with("notify-pull-method", Said::Keyword("ippget"))
            .with("notify-lease-duration", Said::Integer(seconds));

        let number = self
            .ask(request, About::Nothing)?
            .first(Group::Subscription)
            .integer("notify-subscription-id")
            .ok_or(Error::NotUnderstood(Garbled::Shape))?;

        Ok(Subscription {
            number,
            last: 0,
            renewed: Instant::now(),
        })
    }

    fn asked_after(&self, subscription: &mut Subscription) -> Result<Option<Changed>, Error> {
        if subscription.renewed.elapsed() > self.place.lease_of_news / 2 {
            let seconds = self.lease();
            let request = self
                .about_the_service(Operation::RenewSubscription)
                .with("notify-subscription-id", Said::Integer(subscription.number))
                .begin(Group::Subscription)
                .with("notify-lease-duration", Said::Integer(seconds));

            if self.ask_for_many(request)?.is_none() {
                return Ok(None);
            }

            subscription.renewed = Instant::now();
        }

        let request = self
            .about_the_service(Operation::GetNotifications)
            .with(
                "notify-subscription-ids",
                Said::Integer(subscription.number),
            )
            .with(
                "notify-sequence-numbers",
                Said::Integer(subscription.last.max(1)),
            );

        let Some(answer) = self.ask_for_many(request)? else {
            return Ok(None);
        };

        let mut changed = Changed::default();
        let mut has_the_last = subscription.last == 0;
        let mut newest = subscription.last;

        for event in answer.each(Group::Event) {
            let Some(number) = event.integer("notify-sequence-number") else {
                continue;
            };

            has_the_last |= number == subscription.last;
            newest = newest.max(number);

            if number > subscription.last {
                changed.add(&event.text("notify-subscribed-event").unwrap_or_default());
            }
        }

        if !has_the_last {
            changed = Changed::ALL;
            newest = answer
                .each(Group::Event)
                .filter_map(|event| event.integer("notify-sequence-number"))
                .max()
                .unwrap_or_default();
        }

        subscription.last = newest;

        Ok(Some(changed))
    }
}
