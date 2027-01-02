use std::{
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use smol::{Timer, future::or};

use super::{
    hub::{Flow, Hub, Opened},
    line::{Gone, Line, within},
};
use crate::{
    frames::{Frame, Goodbye},
    keys::PublicKey,
    sealed::LONGEST_RECORD,
    shake::Seat,
    talk::Next,
};

#[derive(Debug)]
pub(crate) enum Ended {
    Gone(Gone),
    Goodbye(Goodbye),
    Replaced,
    Here,
}

pub(crate) async fn speaks(
    hub: &Arc<Hub>,
    with: &PublicKey,
    seat: Seat,
    place: SocketAddr,
    mut line: Line,
) -> Ended {
    let Some(Opened {
        number,
        woken,
        stopped,
    }) = hub.line_opens(with, seat, place)
    else {
        return Ended::Here;
    };
    let first = line.first.take();
    let sealed = &line.sealed;
    let (mut reading, writing) = line.stream.halves();

    let hears = async {
        let mut plain = Box::new([0; LONGEST_RECORD]);

        if let Some(frame) = first
            && let Flow::Ends(why) = hub.heard(with, seat, number, &frame)
        {
            return Ended::Goodbye(why);
        }

        loop {
            while let Some(record) = reading.whole_record() {
                let flow = match sealed.lock().open(record, &mut plain) {
                    Ok(frame) => hub.heard(with, seat, number, frame),
                    Err(broken) => return Ended::Gone(broken.into()),
                };

                reading.skip_record();

                if let Flow::Ends(why) = flow {
                    return Ended::Goodbye(why);
                }
            }

            while hub.has_much_to_tell() {
                Timer::after(Duration::from_millis(2)).await;
            }

            if let Err(gone) = reading.fill().await {
                return Ended::Gone(gone);
            }
        }
    };

    let says = async {
        const AT_ONCE: usize = 32 << 10;

        let mut out = Vec::new();

        loop {
            let mut next = hub.next_of_line(with, seat, number);

            out.clear();

            while let Next::Frame(frame) = &next {
                if let Err(broken) = sealed.lock().seal(frame, &mut out) {
                    return Ended::Gone(broken.into());
                }

                if out.len() >= AT_ONCE {
                    break;
                }

                next = hub.next_of_line(with, seat, number);
            }

            if !out.is_empty()
                && let Err(gone) = writing.write(&out).await
            {
                return Ended::Gone(gone);
            }

            match next {
                Next::Frame(_) => {}
                Next::Over => return Ended::Here,
                Next::Dead => return Ended::Gone(Gone::Silent),

                Next::Nothing { until } => {
                    if until > Instant::now() {
                        or(
                            async {
                                let _ = woken.recv().await;
                            },
                            async {
                                Timer::at(until).await;
                            },
                        )
                        .await;
                    }
                }
            }
        }
    };

    let replaced = async {
        let _ = stopped.recv().await;

        Ended::Replaced
    };

    let ended = or(or(hears, says), replaced).await;

    if let Ended::Gone(gone) = &ended {
        tracing::debug!(%gone, "a line is gone");
    }

    leaves(&ended, &mut line).await;
    hub.line_closes(with, seat, number);
    ended
}

async fn leaves(ended: &Ended, line: &mut Line) {
    const PATIENCE: Duration = Duration::from_millis(300);

    match ended {
        Ended::Gone(_) | Ended::Goodbye(_) => {}
        Ended::Here => line.hangs_up(PATIENCE).await,

        Ended::Replaced => {
            let mut out = Vec::new();
            let goodbye = Frame::Goodbye(Goodbye::Replaced).written();

            if line.sealed.lock().seal(&goodbye, &mut out).is_ok()
                && within(PATIENCE, line.stream.write(&out)).await.is_ok()
            {
                line.hangs_up(PATIENCE).await;
            }
        }
    }
}
