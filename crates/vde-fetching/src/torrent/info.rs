use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use smol::{Timer, future::FutureExt};

use super::{
    bencode::Value,
    crowd::Crowd,
    metainfo::{Identity, Metainfo, Name, NotATorrent},
    pipe::{Met, connect, meet},
    words::{self, INFO_PART, OUR_INFO, PIECE_HEAD, Ways, Word},
};
use crate::http::Crew;

const LARGEST_INFO: usize = 32 * 1024 * 1024;
const AT_ONCE: usize = 24;
const TO_MEET: Duration = Duration::from_secs(8);
const TO_TELL: Duration = Duration::from_secs(30);
const LOOKS_AGAIN: Duration = Duration::from_millis(300);

pub(crate) async fn reach(address: SocketAddr, names: &[Name], own_id: &[u8; 20]) -> Option<Met> {
    for encrypted in [true, false] {
        for name in names {
            let socket = soon(connect(address)).await?;

            if let Some(met) = soon(meet(socket, name, own_id, encrypted)).await {
                return (met.their_id != *own_id).then_some(met);
            }
        }
    }

    None
}

async fn soon<T>(attempt: impl Future<Output = io::Result<T>>) -> Option<T> {
    async { attempt.await.ok() }
        .or(async {
            Timer::after(TO_MEET).await;

            None
        })
        .await
}

pub(crate) async fn ask_around(
    crew: &Crew,
    crowd: &Arc<Crowd>,
    identity: Identity,
    own_id: [u8; 20],
) -> Result<Metainfo, NotATorrent> {
    let (told, heard) = smol::channel::unbounded();
    let mut asking = Vec::new();
    let mut useful = Vec::new();

    loop {
        while asking.len() < AT_ONCE
            && let Some(address) = crowd.next(Instant::now())
        {
            let told = told.clone();
            let task = crew.spawn(async move {
                let answer = ask(address, identity, own_id)
                    .or(async {
                        Timer::after(TO_TELL).await;

                        None
                    })
                    .await;
                let _ = told.send((address, answer)).await;
            });

            asking.push((address, task));
        }

        let answer = async { heard.recv().await.ok() }
            .or(async {
                Timer::after(LOOKS_AGAIN).await;

                None
            })
            .await;

        if let Some((address, metainfo)) = answer {
            asking.retain(|(asked, _)| *asked != address);

            if let Some(metainfo) = metainfo {
                useful.push(address);
                useful.extend(asking.iter().map(|(address, _)| *address));
                crowd.meet_again(useful);

                return metainfo;
            }

            crowd.left(address, false);
        }
    }
}

async fn ask(
    address: SocketAddr,
    identity: Identity,
    own_id: [u8; 20],
) -> Option<Result<Metainfo, NotATorrent>> {
    let mut met = reach(address, &identity.names(), &own_id).await?;

    if !met.speaks_extensions {
        return None;
    }

    met.writer
        .write(&mut Ways::ours(None, None, false))
        .await
        .ok()?;

    let mut parts: Vec<Option<Vec<u8>>> = Vec::new();
    let mut size = 0;

    loop {
        match Word::hear(&mut met.reader).await.ok()? {
            Word::Extended(0, body) if parts.is_empty() => {
                let ways = Ways::read(&body)?;
                let way = ways.info?;

                size = ways
                    .info_size
                    .filter(|size| (1..=LARGEST_INFO).contains(size))?;
                parts = vec![None; size.div_ceil(INFO_PART)];

                for part in 0..parts.len() {
                    met.writer
                        .write(&mut words::info_message(way, 0, part, None))
                        .await
                        .ok()?;
                }
            }

            Word::Extended(OUR_INFO, body) => {
                let (value, used) = Value::read_first(&body)?;

                match value.get("msg_type").and_then(Value::number)? {
                    1 => {
                        let part = usize::try_from(value.get("piece")?.amount()?).ok()?;
                        let start = part.checked_mul(INFO_PART).filter(|start| *start < size)?;

                        if body.len() - used != (size - start).min(INFO_PART) {
                            return None;
                        }

                        *parts.get_mut(part)? = Some(body[used..].to_vec());
                    }

                    2 => return None,
                    _ => {}
                }

                if !parts.is_empty() && parts.iter().all(Option::is_some) {
                    let info: Vec<u8> = parts.into_iter().flatten().flatten().collect();

                    return identity.is_of(&info).then(|| {
                        Metainfo::from_info(&info).and_then(|metainfo| {
                            metainfo
                                .identity
                                .covers(&identity)
                                .then_some(metainfo)
                                .ok_or(NotATorrent::Unreadable)
                        })
                    });
                }
            }

            Word::Piece(_, length) => met.reader.used(PIECE_HEAD + length),
            _ => {}
        }
    }
}
