use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
#[cfg(unix)]
use std::{os::unix::net::UnixStream, sync::mpsc, thread, time::Duration};

use smol::channel::Sender;
#[cfg(unix)]
use smol::{
    Async, block_on,
    channel::{Receiver, bounded},
    future::or,
    io::{AsyncReadExt as _, AsyncWriteExt as _},
};

use super::hub::Hub;
#[cfg(unix)]
use super::{
    dial,
    events::Refused,
    line::{Gone, Line},
};
use crate::{keys::PublicKey, sftp::BrowseProvider, shake::Seat, words::BrowseRefused};
#[cfg(unix)]
use crate::{
    powers::Power,
    sealed::{LONGEST_RECORD, MOST_IN_A_RECORD},
    sftp::{
        BrowseRoot, SftpServer,
        wire::{MAX_IN_FLIGHT, PacketFramer},
    },
    words::BrowseWanted,
};

#[cfg(unix)]
const MOST_PER_PEER: usize = 4;
#[cfg(unix)]
const MOST_TOTAL: usize = 16;
#[cfg(unix)]
const BATCH: usize = 256 << 10;

#[derive(Default)]
pub(crate) struct BrowseState {
    provider: Option<Arc<dyn BrowseProvider>>,
    #[cfg(unix)]
    waiting: HashMap<(PublicKey, u64), mpsc::Sender<Result<UnixStream, Refused>>>,
    active: HashMap<(PublicKey, u64), Sender<()>>,
}

#[cfg(unix)]
pub struct PendingBrowse {
    hub: Weak<Hub>,
    phone: PublicKey,
    session: u64,
    rx: mpsc::Receiver<Result<UnixStream, Refused>>,
}

#[cfg(unix)]
impl PendingBrowse {
    pub fn wait(self, timeout: Duration) -> Result<UnixStream, Refused> {
        match self.rx.recv_timeout(timeout) {
            Ok(outcome) => outcome,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(Refused::Away),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(Refused::Away),
        }
    }
}

#[cfg(unix)]
impl Drop for PendingBrowse {
    fn drop(&mut self) {
        if let Some(hub) = self.hub.upgrade() {
            hub.state()
                .browse
                .waiting
                .remove(&(self.phone, self.session));
        }
    }
}

impl BrowseState {
    pub(crate) fn set_provider(&mut self, provider: Option<Arc<dyn BrowseProvider>>) {
        self.provider = provider;
    }

    pub(crate) fn cancel_for(&mut self, peer: &PublicKey) {
        self.active.retain(|(key, _), _| key != peer);

        #[cfg(unix)]
        self.waiting.retain(|(key, _), _| key != peer);
    }

    pub(crate) fn cancel_all(&mut self) {
        self.active.clear();

        #[cfg(unix)]
        self.waiting.clear();
    }

    #[cfg(unix)]
    fn can_add_active(&self, peer: &PublicKey) -> bool {
        let of_peer = self.active.keys().filter(|(key, _)| key == peer).count();

        of_peer < MOST_PER_PEER && self.active.len() < MOST_TOTAL
    }
}

impl Hub {
    pub(crate) fn set_browse_provider(&self, provider: Option<Arc<dyn BrowseProvider>>) {
        let mut state = self.state();

        if provider.is_none() {
            state.browse.cancel_all();
        }

        state.browse.set_provider(provider);
    }

    #[cfg(unix)]
    pub(crate) fn start_open_files(
        self: &Arc<Self>,
        phone: &PublicKey,
    ) -> Result<PendingBrowse, Refused> {
        let session = super::hub::number()
            .map(|value| value.max(1))
            .map_err(|_| Refused::NoChance)?;
        let mut state = self.state();

        if state.is_over {
            return Err(Refused::Stopped);
        }

        let known = state.known(phone).ok_or(Refused::Unknown)?;

        if !known.allows.has(Power::BrowseFiles) {
            return Err(Refused::NotAllowed {
                power: Power::BrowseFiles,
            });
        }

        let is_near = state
            .ends
            .get(&(*phone, self.seat))
            .is_some_and(|end| end.is_near);

        if !is_near {
            return Err(Refused::Away);
        }

        if !state.browse.can_add_active(phone) {
            return Err(Refused::TooMuchWaits);
        }

        let (tx, rx) = mpsc::channel();

        state.browse.waiting.insert((*phone, session), tx);
        self.tell_end(
            &mut state,
            phone,
            self.seat,
            BrowseWanted { session }.into(),
        );

        Ok(PendingBrowse {
            hub: Arc::downgrade(self),
            phone: *phone,
            session,
            rx,
        })
    }

    pub(crate) fn browse_refused(
        &self,
        state: &mut super::hub::State,
        with: &PublicKey,
        session: u64,
    ) {
        #[cfg(unix)]
        if let Some(waiter) = state.browse.waiting.remove(&(*with, session)) {
            let _ = waiter.send(Err(Refused::NotAllowed {
                power: Power::BrowseFiles,
            }));
        }

        #[cfg(not(unix))]
        let _ = (state, with, session);
    }

    pub(crate) fn browse_wanted(
        self: &Arc<Self>,
        state: &mut super::hub::State,
        with: &PublicKey,
        seat: Seat,
        session: u64,
    ) {
        #[cfg(unix)]
        {
            let allowed = state
                .known(with)
                .is_some_and(|known| known.may.has(Power::BrowseFiles));
            let provider = state.browse.provider.clone();
            let place = state.place_of(with, seat);

            if !allowed || !state.browse.can_add_active(with) {
                self.tell_end(state, with, seat, BrowseRefused { session }.into());
                return;
            }

            let Some(provider) = provider else {
                self.tell_end(state, with, seat, BrowseRefused { session }.into());
                return;
            };
            let roots = provider.roots();

            if roots.is_empty() {
                self.tell_end(state, with, seat, BrowseRefused { session }.into());
                return;
            }

            let Some(place) = place else {
                return;
            };

            let (stop_tx, stop_rx) = bounded(1);

            state.browse.active.insert((*with, session), stop_tx);

            let hub = Arc::clone(self);
            let computer = *with;

            let spawned = thread::Builder::new()
                .name("vde-tether-browse".to_owned())
                .spawn(move || {
                    block_on(serve_phone_browse(
                        &hub, &computer, place, session, roots, provider, stop_rx,
                    ));
                    hub.state().browse.active.remove(&(computer, session));
                });

            if let Err(error) = spawned {
                tracing::warn!(%error, "no thread for browsing files");
                state.browse.active.remove(&(*with, session));
                self.tell_end(state, with, seat, BrowseRefused { session }.into());
            }
        }

        #[cfg(not(unix))]
        {
            self.tell_end(state, with, seat, BrowseRefused { session }.into());
        }
    }

    #[cfg(unix)]
    pub(crate) fn browse_arrived(
        self: &Arc<Self>,
        phone: PublicKey,
        session: u64,
        line: Line,
        done: impl FnOnce() + Send + 'static,
    ) {
        let mut state = self.state();

        let allowed = state
            .known(&phone)
            .is_some_and(|known| known.allows.has(Power::BrowseFiles));
        let waiter = state.browse.waiting.remove(&(phone, session));

        let Some(waiter) = waiter.filter(|_| allowed && state.browse.can_add_active(&phone)) else {
            drop(state);
            drop(done);
            return;
        };

        let Ok((bridge_end, client_end)) = UnixStream::pair() else {
            drop(state);
            drop(done);
            return;
        };

        let (stop_tx, stop_rx) = bounded(1);

        state.browse.active.insert((phone, session), stop_tx);
        drop(state);

        let hub = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("vde-tether-browse".to_owned())
            .spawn(move || {
                block_on(bridge_computer_browse(bridge_end, line, stop_rx));
                hub.state().browse.active.remove(&(phone, session));
                done();
            });

        match spawned {
            Ok(_) => {
                if waiter.send(Ok(client_end)).is_err() {
                    self.state().browse.active.remove(&(phone, session));
                }
            }

            Err(error) => {
                tracing::warn!(%error, "no thread for browsing files");
                self.state().browse.active.remove(&(phone, session));
            }
        }
    }
}

#[cfg(unix)]
async fn serve_phone_browse(
    hub: &Hub,
    computer: &PublicKey,
    place: std::net::SocketAddr,
    session: u64,
    roots: Vec<BrowseRoot>,
    provider: Arc<dyn BrowseProvider>,
    stop: Receiver<()>,
) {
    let mut line = match or(
        async { dial::for_browse(hub, computer, place, session).await },
        async {
            let _ = stop.recv().await;
            Err(Gone::HungUp)
        },
    )
    .await
    {
        Ok(line) => line,

        Err(gone) => {
            tracing::debug!(%gone, "browse line could not be opened");
            return;
        }
    };

    let notify = Arc::clone(&provider);
    let mut server = SftpServer::new(&roots, Some(Arc::new(move |path| notify.changed(path))));
    let (req_tx, req_rx) = bounded::<(u8, Vec<u8>)>(MAX_IN_FLIGHT);
    let sealed = &line.sealed;
    let (mut reading, writing) = line.stream.halves();

    let reads = async {
        let mut plain = Box::new([0_u8; LONGEST_RECORD]);
        let mut framer = PacketFramer::default();

        loop {
            while let Some(record) = reading.whole_record() {
                let opened = sealed.lock().open(record, &mut plain);

                match opened {
                    Ok(chunk) => framer.push(chunk),
                    Err(_) => return,
                }

                reading.skip_record();

                loop {
                    match framer.next() {
                        Ok(Some(packet)) => {
                            if req_tx.send(packet).await.is_err() {
                                return;
                            }
                        }

                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
            }

            if reading.fill().await.is_err() {
                return;
            }
        }
    };

    let responds = async {
        let mut plain_out = Vec::with_capacity(BATCH);
        let mut wire_out = Vec::with_capacity(BATCH + 2 * LONGEST_RECORD);

        loop {
            let Ok((kind, body)) = req_rx.recv().await else {
                return;
            };

            plain_out.clear();

            if server.handle_packet(kind, &body, &mut plain_out).is_err() {
                return;
            }

            while plain_out.len() < BATCH {
                let Ok((next_kind, next_body)) = req_rx.try_recv() else {
                    break;
                };

                if server
                    .handle_packet(next_kind, &next_body, &mut plain_out)
                    .is_err()
                {
                    return;
                }
            }

            wire_out.clear();

            for chunk in plain_out.chunks(MOST_IN_A_RECORD) {
                if sealed.lock().seal(chunk, &mut wire_out).is_err() {
                    return;
                }
            }

            if writing.write(&wire_out).await.is_err() {
                return;
            }
        }
    };

    let cancelled = async {
        let _ = stop.recv().await;
    };

    or(or(reads, responds), cancelled).await;
}

#[cfg(unix)]
async fn bridge_computer_browse(unix: UnixStream, mut line: Line, stop: Receiver<()>) {
    let Ok(unix) = Async::new(unix) else {
        return;
    };
    let sealed = &line.sealed;
    let (mut reading, writing) = line.stream.halves();

    let to_tcp = async {
        let mut buf = vec![0_u8; MOST_IN_A_RECORD];
        let mut out = Vec::with_capacity(LONGEST_RECORD + 16);
        let mut reader = &unix;

        loop {
            let Ok(read @ 1..) = reader.read(&mut buf).await else {
                return;
            };

            out.clear();

            if sealed.lock().seal(&buf[..read], &mut out).is_err() {
                return;
            }

            if writing.write(&out).await.is_err() {
                return;
            }
        }
    };

    let to_unix = async {
        let mut plain = Box::new([0_u8; LONGEST_RECORD]);
        let mut batch = Vec::with_capacity(BATCH);
        let mut writer = &unix;

        loop {
            batch.clear();

            while let Some(record) = reading.whole_record() {
                let Ok(chunk) = sealed.lock().open(record, &mut plain) else {
                    return;
                };

                batch.extend_from_slice(chunk);
                reading.skip_record();

                if batch.len() >= BATCH {
                    break;
                }
            }

            if !batch.is_empty() {
                if writer.write_all(&batch).await.is_err() {
                    return;
                }

                continue;
            }

            if reading.fill().await.is_err() {
                return;
            }
        }
    };

    let cancelled = async {
        let _ = stop.recv().await;
    };

    or(or(to_tcp, to_unix), cancelled).await;

    let _ = unix.get_ref().shutdown(std::net::Shutdown::Both);
}
