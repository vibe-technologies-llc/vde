use std::{
    collections::HashSet,
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::Duration,
};

use smol::{
    Async, Task, Timer,
    channel::{Receiver, Sender, unbounded},
    future::or,
    net::resolve,
};

use super::{
    hub::Hub,
    line::{Carries, Gone, Line, Stream, within},
};
use crate::{
    keys::{OneTimeSecret, PublicKey, TransferId},
    shake::{Calling, ComputerProven, Introduction, Purpose, Speaks},
};

const ONE_BY_ONE: Duration = Duration::from_millis(60);
const CONNECTS_WITHIN: Duration = Duration::from_secs(5);
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);
const MOST_AT_ONCE: usize = 32;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Spot {
    At(SocketAddr),
    Named(String),
}

pub(crate) struct Proven {
    stream: Stream,
    computer: ComputerProven,
    pub(crate) place: SocketAddr,
}

pub(crate) struct Dialing<'a> {
    pub(crate) hub: &'a Arc<Hub>,
    pub(crate) computer: PublicKey,
    pub(crate) secret: Option<OneTimeSecret>,
    pub(crate) poked: &'a Receiver<()>,
    pub(crate) tries_again_every: Option<Duration>,
}

impl Proven {
    pub(crate) fn gate(&self) -> Option<crate::shake::Gate> {
        self.computer.gate()
    }

    pub(crate) async fn proceed(
        self,
        purpose: Purpose,
        introduction: Option<Introduction>,
    ) -> Result<Line, Gone> {
        let (third, called) = self.computer.proceed(purpose, introduction)?;
        let carries = match purpose {
            Purpose::Words(_) => Carries::Words,
            Purpose::Files(_) => Carries::Files,
            Purpose::Browse(_) => Carries::Browse,
        };

        within(ANSWERS_WITHIN, self.stream.write(&third)).await?;
        Ok(Line::new(self.stream, called.sealed, carries))
    }
}

impl Dialing<'_> {
    pub(crate) async fn first_that_proves_its_key(
        &self,
        spots: impl Fn() -> Vec<Spot>,
    ) -> Result<Proven, Gone> {
        let (answer, answers) = unbounded();
        let mut calls: Vec<Task<()>> = Vec::new();
        let mut waiting = 0;
        let mut last = Gone::HungUp;

        self.call_all(&spots(), &answer, &mut calls, &mut waiting);

        while waiting > 0 {
            let again = async {
                let poked = async {
                    if self.poked.recv().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                };

                match self.tries_again_every {
                    Some(every) => {
                        or(poked, async {
                            Timer::after(every).await;
                        })
                        .await;
                    }

                    None => poked.await,
                }

                None
            };
            let answered = async { Some(answers.recv().await.unwrap_or(Err(Gone::HungUp))) };

            match or(answered, again).await {
                Some(Ok(proven)) => return Ok(proven),

                Some(Err(gone)) => {
                    waiting -= 1;
                    last = the_one_that_says_more(last, gone);
                }

                None => {
                    if waiting < MOST_AT_ONCE {
                        self.call_all(&spots(), &answer, &mut calls, &mut waiting);
                    }
                }
            }
        }

        Err(last)
    }

    fn call_all(
        &self,
        spots: &[Spot],
        answer: &Sender<Result<Proven, Gone>>,
        calls: &mut Vec<Task<()>>,
        waiting: &mut usize,
    ) {
        let mut called = HashSet::new();

        calls.retain(|call| !call.is_finished());

        for spot in spots {
            if *waiting >= MOST_AT_ONCE || !called.insert(spot) {
                continue;
            }

            let after = ONE_BY_ONE * (called.len() as u32 - 1);
            let hub = Arc::clone(self.hub);
            let answer = answer.clone();
            let (spot, computer, secret) = (spot.clone(), self.computer, self.secret.clone());

            let call = self.hub.task(async move {
                Timer::after(after).await;

                let answered = call_one(&hub, &spot, &computer, secret.as_ref()).await;
                let _ = answer.send(answered).await;
            });

            if let Some(call) = call {
                calls.push(call);
                *waiting += 1;
            }
        }
    }
}

pub(crate) async fn for_a_file(
    hub: &Hub,
    computer: &PublicKey,
    place: SocketAddr,
    transfer: TransferId,
) -> Result<Line, Gone> {
    call(hub, place, computer, None)
        .await?
        .proceed(Purpose::Files(transfer), None)
        .await
}

#[cfg(unix)]
pub(crate) async fn for_browse(
    hub: &Hub,
    computer: &PublicKey,
    place: SocketAddr,
    session: u64,
) -> Result<Line, Gone> {
    call(hub, place, computer, None)
        .await?
        .proceed(Purpose::Browse(session), None)
        .await
}

async fn call_one(
    hub: &Hub,
    spot: &Spot,
    computer: &PublicKey,
    secret: Option<&OneTimeSecret>,
) -> Result<Proven, Gone> {
    match spot {
        Spot::At(place) => call(hub, *place, computer, secret).await,

        Spot::Named(name) => {
            let places = within(CONNECTS_WITHIN, async { Ok(resolve(name).await?) }).await?;
            let mut last = Gone::HungUp;

            for place in places {
                match call(hub, place, computer, secret).await {
                    Ok(proven) => return Ok(proven),
                    Err(gone) => last = the_one_that_says_more(last, gone),
                }
            }

            Err(last)
        }
    }
}

async fn call(
    hub: &Hub,
    place: SocketAddr,
    computer: &PublicKey,
    secret: Option<&OneTimeSecret>,
) -> Result<Proven, Gone> {
    let tcp = within(CONNECTS_WITHIN, async {
        Ok(Async::<TcpStream>::connect(place).await?)
    })
    .await?;

    within(ANSWERS_WITHIN, async {
        let mut stream = Stream::new(tcp);
        let (calling, knock) = Calling::begin(&hub.identity, computer, secret, Speaks::HERE)?;

        stream.write(&knock).await?;

        let second = stream.message().await?;

        Ok(Proven {
            computer: calling.answered(&second)?,
            stream,
            place,
        })
    })
    .await
}

fn the_one_that_says_more(one: Gone, other: Gone) -> Gone {
    const fn says(gone: &Gone) -> u8 {
        match gone {
            Gone::Mishap(_) => 2,
            Gone::HungUp => 1,
            _ => 0,
        }
    }

    if says(&other) >= says(&one) {
        other
    } else {
        one
    }
}
