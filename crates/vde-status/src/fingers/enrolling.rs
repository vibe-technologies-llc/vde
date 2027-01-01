use std::thread;

use zbus::{Connection, block_on, message::Sequence};

use crate::fingers::{
    Finger, FingerError, Fprint, Next, Orders, Reader, Scan, Slip, THE_ONE_WHO_ASKS,
    hears_fprintd_go, is_the_end_of,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Enrolled {
    pub fingers: Vec<Finger>,
    pub scan: Scan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    Stage { done: u32, of: u32 },
    Slipped(Slip),
    All,
}

#[derive(Debug)]
pub struct Enrolment(Orders<Stop>);

#[derive(Debug)]
struct Stop;

impl Fprint {
    pub fn enrolled(&self) -> Result<Enrolled, FingerError> {
        block_on(async {
            let connection = self.connected().await?;
            let reader = self.reader(&connection).await?;

            Ok(Enrolled {
                fingers: reader.fingers().await?,
                scan: reader.scan().await,
            })
        })
    }

    pub fn forgets(&self, finger: Finger) -> Result<(), FingerError> {
        block_on(async {
            let connection = self.connected().await?;
            let reader = self.reader(&connection).await?;

            reader.asks("Claim", &THE_ONE_WHO_ASKS).await?;

            let forgotten = reader
                .asks("DeleteEnrolledFinger", &finger.told_to_fprintd())
                .await;

            let _ = reader.asks("Release", &()).await;

            forgotten.map(|_| ())
        })
    }

    pub fn enrols(
        &self,
        finger: Finger,
        told: impl Fn(Result<Taken, FingerError>) + Send + 'static,
    ) -> Enrolment {
        let orders = Orders::default();
        let (door, stops) = (self.clone(), orders.clone());

        thread::spawn(move || {
            block_on(async {
                if let Err(error) = door.enrol(finger, &stops, &told).await {
                    told(Err(error));
                }
            });
        });

        Enrolment(orders)
    }

    async fn enrol(
        &self,
        finger: Finger,
        stops: &Orders<Stop>,
        told: &impl Fn(Result<Taken, FingerError>),
    ) -> Result<(), FingerError> {
        let connection = self.connected().await?;
        let reader = self.reader(&connection).await?;

        let claimed = reader.asks("Claim", &THE_ONE_WHO_ASKS).await?;
        let since = claimed.recv_position();

        let taken = taken_in(&connection, &reader, since, finger, stops, told).await;

        let _ = reader.asks("EnrollStop", &()).await;
        let _ = reader.asks("Release", &()).await;

        if taken? {
            told(Ok(Taken::All));
        }

        Ok(())
    }
}

impl Drop for Enrolment {
    fn drop(&mut self) {
        self.0.send(Stop);
    }
}

async fn taken_in(
    connection: &Connection,
    reader: &Reader,
    since: Sequence,
    finger: Finger,
    stops: &Orders<Stop>,
    told: &impl Fn(Result<Taken, FingerError>),
) -> Result<bool, FingerError> {
    let mut heard = reader.hears("EnrollStatus").await?;
    let mut gone = hears_fprintd_go(connection).await?;
    let stages = reader
        .property("num-enroll-stages")
        .await
        .and_then(|value| i32::try_from(value).ok())
        .and_then(|stages| u32::try_from(stages).ok())
        .unwrap_or_default();

    reader
        .asks("EnrollStart", &finger.told_to_fprintd())
        .await?;

    let mut done = 0;

    told(Ok(Taken::Stage { done, of: stages }));

    loop {
        let message = match stops.next([Some(&mut heard), Some(&mut gone)]).await {
            Next::Order(Stop) => return Ok(false),
            Next::Heard(0, message) => message,

            Next::Heard(_, message) if is_the_end_of(&message, &reader.owner) => {
                return Err(FingerError::Stopped);
            }

            Next::Heard(..) => continue,
            Next::BusGone => return Err(FingerError::Stopped),
        };

        if message.recv_position() <= since {
            continue;
        }

        let Some((result, is_done)) = reader.status_in(&message, "EnrollStatus") else {
            continue;
        };
        let result = result.strip_prefix("enroll-").unwrap_or_default();

        match (result, is_done) {
            ("completed", true) => return Ok(true),

            ("stage-passed", _) => {
                done = (done + 1).min(stages);
                told(Ok(Taken::Stage { done, of: stages }));
            }

            ("duplicate", _) => return Err(FingerError::Duplicate),
            ("data-full", _) => return Err(FingerError::Full),
            ("disconnected", _) => return Err(FingerError::Unplugged),
            (_, true) => return Err(FingerError::NotTakenIn),

            (slip, false) => {
                if let Some(slip) = Slip::known_as(slip) {
                    told(Ok(Taken::Slipped(slip)));
                }
            }
        }
    }
}
