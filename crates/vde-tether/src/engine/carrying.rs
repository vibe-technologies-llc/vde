use std::{
    cell::{Cell, RefCell},
    future::pending,
    io,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use smol::{
    Timer, block_on,
    channel::Receiver,
    future::{or, yield_now},
};

use super::{
    dial,
    hub::{Attention, Hub},
    line::{Gone, Line},
    transfers::{Machine, Run, Standing},
};
use crate::{
    backoff::{Backoff, Looked},
    carry::{CarryFrame, Fault, Given, Giving, HeardGiving, Taking, Took},
    keys::{PublicKey, TransferId, by_chance},
    sealed::LONGEST_RECORD,
    words::StopReason,
};

const STILL_EVERY: Duration = Duration::from_secs(1);
const SILENT_AFTER: Duration = Duration::from_secs(20);
const SILENT_AFTER_A_POKE: Duration = Duration::from_secs(3);
const KEPT_EVERY: Duration = Duration::from_millis(100);
const BATCH: usize = 256 << 10;

#[derive(Debug)]
enum Outcome {
    AllSent,
    AllArrived(Vec<String>),
    StoppedByThem(StopReason),
}

enum Broken {
    Line(Gone),
    Fault(Fault),
}

impl From<Gone> for Broken {
    fn from(gone: Gone) -> Self {
        Self::Line(gone)
    }
}

impl From<Fault> for Broken {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<crate::sealed::Broken> for Broken {
    fn from(broken: crate::sealed::Broken) -> Self {
        Self::Line(broken.into())
    }
}

pub(crate) fn carrier(hub: Arc<Hub>, transfer: TransferId) -> io::Result<()> {
    thread::Builder::new()
        .name("vde-tether-file".to_owned())
        .spawn(move || block_on(carries(&hub, transfer)))
        .map(|_| ())
}

pub(crate) fn answers(
    hub: Arc<Hub>,
    with: PublicKey,
    transfer: TransferId,
    line: Line,
    done: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("vde-tether-file".to_owned())
        .spawn(move || {
            if let Err(gone) = block_on(runs(&hub, &with, transfer, line)) {
                tracing::debug!(%gone, "a line for a file is gone");
            }

            done();
        })
        .map(|_| ())
}

async fn carries(hub: &Arc<Hub>, transfer: TransferId) {
    const LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(30);

    let at_once = Arc::clone(&hub.files_at_once);
    let _one_of_few = at_once.acquire().await;
    let mut backoff = Backoff::default();
    let mut before = None;

    while let Some(dialed) = hub.dialed(transfer) {
        let Some(place) = dialed.place else {
            waits(&dialed.poked, LOOKS_AGAIN_AFTER).await;
            continue;
        };

        let went = async {
            let line = dial::for_a_file(hub, &dialed.with, place, transfer).await?;

            runs(hub, &dialed.with, transfer, line).await
        };

        match went.await {
            Ok(()) => {}
            Err(gone) => tracing::debug!(%gone, "a line for a file is gone"),
        }

        if before.replace(dialed.reached) != Some(dialed.reached) {
            backoff.begin_anew();
        }

        let looked = match hub.state().attention {
            Attention::Front => Looked::At,
            Attention::Behind | Attention::Resting => Looked::Away,
        };
        let chance = by_chance::<1>().map_or(0, |[chance]| chance);

        waits(&dialed.poked, backoff.next(looked, chance)).await;
    }
}

async fn waits(poked: &Receiver<()>, time: Duration) {
    or(
        async {
            let _ = poked.recv().await;
        },
        async {
            Timer::after(time).await;
        },
    )
    .await;
}

async fn runs(
    hub: &Arc<Hub>,
    with: &PublicKey,
    transfer: TransferId,
    mut line: Line,
) -> Result<(), Gone> {
    let run = match hub.standing(with, transfer) {
        Standing::Goes(run) => run,
        Standing::Finished => return says_last(&mut line, &CarryFrame::AllKept).await,

        Standing::Unknown => {
            return says_last(&mut line, &CarryFrame::Stop(StopReason::Forgotten)).await;
        }
    };
    let Run {
        machine,
        stopped,
        poked,
    } = run;

    let went = or(
        async {
            let mut machine = machine.lock().await;

            match &mut *machine {
                Machine::Giving(giving) => gives(hub, transfer, giving, &mut line, &poked).await,
                Machine::Taking(taking) => takes(hub, transfer, taking, &mut line, &poked).await,
            }
        },
        async {
            let _ = stopped.recv().await;
            Err(Broken::Line(Gone::HungUp))
        },
    )
    .await;

    match went {
        Ok(Outcome::AllSent) => hub.all_sent(transfer),

        Ok(Outcome::AllArrived(names)) => {
            hub.all_arrived(transfer, names);
            return says_last(&mut line, &CarryFrame::AllKept).await;
        }

        Ok(Outcome::StoppedByThem(StopReason::Forgotten)) => return Err(Gone::HungUp),
        Ok(Outcome::StoppedByThem(why)) => hub.stopped_over_its_line(transfer, why),

        Err(Broken::Fault(fault)) => {
            tracing::warn!(%fault, "a file could not be carried");
            hub.fails(transfer, fault.reason());
            return says_last(&mut line, &CarryFrame::Stop(fault.reason())).await;
        }

        Err(Broken::Line(gone)) => return Err(gone),
    }

    Ok(())
}

async fn says_last(line: &mut Line, frame: &CarryFrame<'_>) -> Result<(), Gone> {
    const PATIENCE: Duration = Duration::from_secs(2);

    says(line, &frame.written()).await?;
    line.hangs_up(PATIENCE).await;
    Ok(())
}

async fn says(line: &Line, frame: &[u8]) -> Result<(), Gone> {
    let mut out = Vec::new();

    line.sealed.lock().seal(frame, &mut out)?;
    line.stream.write(&out).await
}

async fn gives(
    hub: &Hub,
    transfer: TransferId,
    giving: &mut Giving,
    line: &mut Line,
    poked: &Receiver<()>,
) -> Result<Outcome, Broken> {
    let (goes, going) = smol::channel::bounded::<()>(1);
    let heard_at = Cell::new(Instant::now());

    giving.line_is_gone();

    let giving = RefCell::new(giving);
    let sealed = &line.sealed;
    let (mut reading, writing) = line.stream.halves();

    let hears = async {
        let mut plain = Box::new([0; LONGEST_RECORD]);

        loop {
            while let Some(record) = reading.whole_record() {
                let heard = {
                    let mut sealed = sealed.lock();

                    let frame = sealed.open(record, &mut plain)?;

                    giving.borrow_mut().heard(frame)?
                };

                reading.skip_record();

                match heard {
                    HeardGiving::Nothing => {}

                    HeardGiving::Kept { bytes } => {
                        let _ = goes.try_send(());

                        hub.told_bytes(transfer, bytes, false);
                    }

                    HeardGiving::AllKept => {
                        hub.told_bytes(transfer, giving.borrow().bytes(), true);
                        return Ok(Outcome::AllSent);
                    }

                    HeardGiving::Stopped(why) => return Ok(Outcome::StoppedByThem(why)),
                }
            }

            reading.fill().await?;
            heard_at.set(Instant::now());
        }
    };

    let says = async {
        let mut frame = Vec::with_capacity(LONGEST_RECORD);
        let mut out = Vec::with_capacity(BATCH + 2 * LONGEST_RECORD);

        loop {
            out.clear();

            while out.len() < BATCH {
                if giving.borrow_mut().next(&mut frame)? == Given::Nothing {
                    break;
                }

                sealed.lock().seal(&frame, &mut out)?;
            }

            if out.is_empty() {
                waits(&going, STILL_EVERY).await;

                if going.is_empty() {
                    sealed.lock().seal(&CarryFrame::Still.written(), &mut out)?;
                }
            }

            writing.write(&out).await?;
            yield_now().await;
        }
    };

    or(or(hears, says), silence(&heard_at, poked)).await
}

async fn takes(
    hub: &Hub,
    transfer: TransferId,
    taking: &mut Taking,
    line: &mut Line,
    poked: &Receiver<()>,
) -> Result<Outcome, Broken> {
    let begins = taking.begin()?;

    says(line, &begins).await?;

    let heard_at = Cell::new(Instant::now());
    let sealed = &line.sealed;
    let (mut reading, writing) = line.stream.halves();

    let hears = async {
        let mut plain = Box::new([0; LONGEST_RECORD]);
        let mut out = Vec::new();
        let mut said_at = Instant::now();

        loop {
            while let Some(record) = reading.whole_record() {
                let took = taking.heard(sealed.lock().open(record, &mut plain)?)?;

                reading.skip_record();

                match took {
                    Took::Nothing | Took::Piece => {}
                    Took::Again(frame) => sealed.lock().seal(&frame, &mut out)?,
                    Took::Stopped(why) => return Ok(Outcome::StoppedByThem(why)),

                    Took::All { names } => {
                        hub.told_bytes(transfer, taking.bytes(), true);
                        return Ok(Outcome::AllArrived(names));
                    }
                }
            }

            if said_at.elapsed() >= KEPT_EVERY {
                said_at = Instant::now();
                hub.told_bytes(transfer, taking.kept(), false);
                sealed.lock().seal(&taking.kept_frame(), &mut out)?;
            }

            if !out.is_empty() {
                writing.write(&out).await?;
                out.clear();
            }

            let has_come = or(async { reading.fill().await.map(|()| true) }, async {
                Timer::after(STILL_EVERY).await;
                Ok(false)
            })
            .await?;

            if has_come {
                heard_at.set(Instant::now());
            }
        }
    };

    or(hears, silence(&heard_at, poked)).await
}

async fn silence(heard_at: &Cell<Instant>, poked: &Receiver<()>) -> Result<Outcome, Broken> {
    let mut patience = SILENT_AFTER;

    loop {
        let heard = heard_at.get();
        let silent_at = heard + patience;
        let now = Instant::now();

        if now >= silent_at {
            return Err(Broken::Line(Gone::Silent));
        }

        let was_poked = or(
            async {
                if poked.recv().await.is_err() {
                    pending::<()>().await;
                }

                true
            },
            async {
                Timer::at(silent_at).await;
                false
            },
        )
        .await;

        if was_poked {
            patience = SILENT_AFTER_A_POKE;
        } else if heard_at.get() > heard {
            patience = SILENT_AFTER;
        }
    }
}
