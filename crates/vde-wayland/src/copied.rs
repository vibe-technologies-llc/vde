use std::{
    collections::HashMap,
    os::fd::{AsFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use vde_protocol::client::{
    vde_copies_v1::{self, VdeCopiesV1},
    vde_shell_v1::{self, VdeShellV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::ObjectId,
    delegate_noop, event_created_child,
    protocol::{
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use crate::{
    Error, Result, Wire, given,
    hearing::{Globals, Offers, Queue},
    transfer,
};

const OURS: &str = "application/x-vde-kept";
const GIVEN_BACK: &str = "application/x-vde-given-back";
const IS_FROM_X11: &str = "application/x-vde-from-x11";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub kinds: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pasting {
    Usual,
    AsInATerminal,
}

#[derive(Clone, Debug)]
pub enum News {
    Copied(Arc<Copied>),
    NotToBeKept,
    Gone,
}

type Told = Arc<dyn Fn(News, Option<String>) + Send + Sync>;

pub struct Copies {
    queue: Queue<Heard>,
    giver: Giver,
    heard: Heard,
}

#[derive(Clone, Debug)]
pub struct Giver {
    shell: Option<VdeShellV1>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    handle: QueueHandle<Heard>,
    connection: Connection,
}

struct Heard {
    told: Told,
    offers: HashMap<ObjectId, (ExtDataControlOfferV1, Vec<String>)>,
    is_over: bool,
    number: Arc<AtomicU64>,
    made_in: Option<String>,
}

impl From<Pasting> for vde_shell_v1::Pasting {
    fn from(pasting: Pasting) -> Self {
        match pasting {
            Pasting::Usual => Self::Usual,
            Pasting::AsInATerminal => Self::AsInATerminal,
        }
    }
}

impl Copied {
    pub fn of(&self, kind: &str) -> Option<&[u8]> {
        self.kinds
            .iter()
            .find(|(known, _)| known == kind)
            .map(|(_, bytes)| bytes.as_slice())
    }

    pub fn size(&self) -> usize {
        self.kinds.iter().map(|(_, bytes)| bytes.len()).sum()
    }

    fn is_cut(&self) -> bool {
        self.of(given::ARE_CUT) == Some(b"1")
            || self
                .of(given::FILES_AND_WHY)
                .is_some_and(|said| said.starts_with(b"cut"))
    }
}

impl Copies {
    pub fn heard(
        wire: &Wire,
        told: impl Fn(News, Option<String>) + Send + Sync + 'static,
    ) -> Result<Self> {
        let (globals, queue) = Globals::offered::<Heard>(&wire.connection)
            .map_err(|source| Error::NoRegistry { source })?;
        let handle = queue.handle();

        let manager: ExtDataControlManagerV1 =
            globals
                .bind(&handle, 1..=1, ())
                .map_err(|_| Error::NotOffered {
                    interface: ExtDataControlManagerV1::interface().name,
                })?;
        let seat: WlSeat = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| Error::NotOffered {
                interface: WlSeat::interface().name,
            })?;

        let shell: Option<VdeShellV1> = globals.bind(&handle, 1..=1, ()).ok();

        if let Some(shell) = &shell {
            shell.get_copies(&handle, ());
        }

        Ok(Self {
            giver: Giver {
                shell,
                device: manager.get_data_device(&seat, &handle, ()),
                manager,
                handle,
                connection: wire.connection.clone(),
            },
            queue,
            heard: Heard {
                told: Arc::new(told),
                offers: HashMap::new(),
                is_over: false,
                number: Arc::default(),
                made_in: None,
            },
        })
    }

    pub fn giver(&self) -> Giver {
        self.giver.clone()
    }

    pub fn go_on(mut self) -> Result<()> {
        while !self.heard.is_over {
            self.queue
                .hear(&mut self.heard)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(())
    }
}

impl Giver {
    pub fn give(&self, copied: &Arc<Copied>) {
        self.gives(copied, &[OURS]);
    }

    pub fn give_back_unless_another_is_there(&self, copied: &Arc<Copied>) {
        self.gives(copied, &[OURS, GIVEN_BACK]);
    }

    fn gives(&self, copied: &Arc<Copied>, marks: &[&str]) {
        let source = self
            .manager
            .create_data_source(&self.handle, Arc::clone(copied));

        for (kind, _) in copied.kinds.iter().filter(|(kind, _)| kind != IS_FROM_X11) {
            source.offer(kind.clone());
        }

        for mark in marks {
            source.offer((*mark).to_owned());
        }

        self.device.set_selection(Some(&source));

        let _ = self.connection.flush();
    }

    pub fn give_nothing(&self) {
        self.device.set_selection(None);

        let _ = self.connection.flush();
    }

    pub fn insert(&self, text: &str, pasting: Pasting) {
        if let Some(shell) = &self.shell {
            shell.insert(text.to_owned(), pasting.into());

            let _ = self.connection.flush();
        }
    }

    pub fn paste(&self, pasting: Pasting) {
        if let Some(shell) = &self.shell {
            shell.paste(pasting.into());

            let _ = self.connection.flush();
        }
    }
}

struct Entry {
    copied: Arc<Copied>,
    at: usize,
}

impl transfer::Bytes for Entry {
    fn as_bytes(&self) -> &[u8] {
        &self.copied.kinds[self.at].1
    }
}

impl Heard {
    fn tells_that_it_is_gone_unless_another_comes(&self) {
        const UNTIL_ANOTHER_COMES: Duration = Duration::from_millis(150);

        let number = self.number.fetch_add(1, Ordering::Relaxed) + 1;
        let (told, last) = (Arc::clone(&self.told), Arc::clone(&self.number));

        thread::spawn(move || {
            thread::sleep(UNTIL_ANOTHER_COMES);

            if last.load(Ordering::Relaxed) == number {
                told(News::Gone, None);
            }
        });
    }

    fn read(&mut self, offer: &ExtDataControlOfferV1, offered: &[String], connection: &Connection) {
        let made_in = self.made_in.take();
        let number = self.number.fetch_add(1, Ordering::Relaxed) + 1;

        if offered.iter().any(|kind| kind == OURS) {
            return;
        }

        if offered.iter().any(|kind| kind == given::SECRET) {
            (self.told)(News::NotToBeKept, None);
            return;
        }

        let asked = worth_keeping(offered);
        let pipes: Vec<_> = asked
            .iter()
            .filter_map(|kind| {
                let (from, into) = transfer::pipe()?;

                offer.receive(kind.clone(), into.as_fd());
                Some((kind.clone(), from))
            })
            .collect();
        let _ = connection.flush();
        let (told, last) = (Arc::clone(&self.told), Arc::clone(&self.number));

        thread::spawn(move || {
            let arrived = transfer::all(pipes, || last.load(Ordering::Relaxed) == number);

            if last.load(Ordering::Relaxed) == number {
                told(news_of(&asked, arrived), made_in);
            }
        });
    }
}

fn news_of(asked: &[String], arrived: Vec<(String, Vec<u8>)>) -> News {
    let copied = Copied { kinds: arrived };
    let missed_a_cut_mark = [given::ARE_CUT, given::FILES_AND_WHY]
        .into_iter()
        .any(|mark| asked.iter().any(|kind| kind == mark) && copied.of(mark).is_none());

    if copied.size() == 0 || copied.is_cut() || missed_a_cut_mark {
        News::NotToBeKept
    } else {
        News::Copied(Arc::new(copied))
    }
}

fn give_within(
    copied: &Arc<Copied>,
    kind: &str,
    into: OwnedFd,
    bounds: transfer::Bounds,
) -> Option<JoinHandle<()>> {
    let at = copied.kinds.iter().position(|(known, _)| known == kind)?;

    Some(transfer::send_within(
        Entry {
            copied: Arc::clone(copied),
            at,
        },
        into,
        bounds,
    ))
}

fn is_of_x11(kind: &str) -> bool {
    matches!(
        kind,
        "TARGETS" | "TIMESTAMP" | "MULTIPLE" | "SAVE_TARGETS" | "DELETE" | IS_FROM_X11
    )
}

pub(crate) fn is_for_the_desktop_alone(kind: &str) -> bool {
    kind == OURS || kind == GIVEN_BACK || is_of_x11(kind)
}

fn worth_keeping(offered: &[String]) -> Vec<String> {
    const MOST: usize = 16;
    const PICTURES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

    let is_a_picture = |kind: &str| kind.starts_with("image/");
    let picture = PICTURES
        .into_iter()
        .find_map(|kind| offered.iter().find(|offered| *offered == kind))
        .or_else(|| offered.iter().find(|kind| is_a_picture(kind)));

    offered
        .iter()
        .filter(|kind| !is_a_picture(kind) && !is_of_x11(kind))
        .take(MOST)
        .chain(picture)
        .cloned()
        .collect()
}

impl Dispatch<WlRegistry, Offers> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                heard.offers.insert(id.id(), (id, Vec::new()));
            }

            ext_data_control_device_v1::Event::Selection { id: Some(id) } => {
                if let Some((offer, kinds)) = heard.offers.remove(&id.id()) {
                    heard.read(&offer, &kinds, connection);
                    offer.destroy();
                }
            }

            ext_data_control_device_v1::Event::Selection { id: None } => {
                heard.tells_that_it_is_gone_unless_another_comes();
            }

            ext_data_control_device_v1::Event::PrimarySelection { id: Some(id) } => {
                if let Some((offer, _)) = heard.offers.remove(&id.id()) {
                    offer.destroy();
                }
            }

            ext_data_control_device_v1::Event::Finished => heard.is_over = true,
            _ => {}
        }
    }

    event_created_child!(Heard, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some((_, kinds)) = heard.offers.get_mut(&offer.id())
        {
            kinds.push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, Arc<Copied>> for Heard {
    fn event(
        _: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        copied: &Arc<Copied>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                give_within(copied, &mime_type, fd, transfer::Bounds::default());
            }

            ext_data_control_source_v1::Event::Cancelled => source.destroy(),
            _ => {}
        }
    }
}

impl Dispatch<VdeCopiesV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeCopiesV1,
        event: vde_copies_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_copies_v1::Event::MadeIn { app_id } = event {
            heard.made_in = Some(app_id);
        }
    }
}

delegate_noop!(Heard: VdeShellV1);
delegate_noop!(Heard: ExtDataControlManagerV1);
delegate_noop!(Heard: ignore WlSeat);

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::Read,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use super::{Copied, News, give_within, news_of, worth_keeping};
    use crate::{given, transfer};

    const SHORT: transfer::Bounds = transfer::Bounds {
        most_bytes: 128,
        longest_silence: Duration::from_millis(50),
    };

    #[test]
    fn one_picture_is_kept_and_everything_else_that_says_something() {
        let offered = [
            "TARGETS",
            "application/x-vde-from-x11",
            "image/bmp",
            "image/png",
            "text/html",
            "image/jpeg",
            "UTF8_STRING",
        ]
        .map(str::to_owned);

        assert_eq!(
            worth_keeping(&offered),
            ["text/html", "UTF8_STRING", "image/png"]
        );
        assert_eq!(worth_keeping(&offered[..3]), ["image/bmp"]);
    }

    #[test]
    fn files_that_were_cut_are_told_from_those_copied() {
        let copied = |kind: &str, said: &str| Copied {
            kinds: vec![(kind.to_owned(), said.as_bytes().to_vec())],
        };

        assert!(copied("application/x-kde-cutselection", "1").is_cut());
        assert!(copied("x-special/gnome-copied-files", "cut\nfile:///a").is_cut());
        assert!(!copied("x-special/gnome-copied-files", "copy\nfile:///a").is_cut());
    }

    #[test]
    fn a_missing_cut_mark_makes_the_copy_not_to_be_kept() {
        let files = (given::FILES.to_owned(), b"file:///a\r\n".to_vec());

        let missing_kde = news_of(
            &[given::FILES.to_owned(), given::ARE_CUT.to_owned()],
            vec![files.clone()],
        );
        let missing_gnome = news_of(
            &[given::FILES.to_owned(), given::FILES_AND_WHY.to_owned()],
            vec![files.clone()],
        );
        let kept_kde = news_of(
            &[given::FILES.to_owned(), given::ARE_CUT.to_owned()],
            vec![files.clone(), (given::ARE_CUT.to_owned(), b"0".to_vec())],
        );
        let kept_gnome = news_of(
            &[given::FILES.to_owned(), given::FILES_AND_WHY.to_owned()],
            vec![
                files,
                (given::FILES_AND_WHY.to_owned(), b"copy\nfile:///a".to_vec()),
            ],
        );

        assert!(matches!(missing_kde, News::NotToBeKept));
        assert!(matches!(missing_gnome, News::NotToBeKept));
        assert!(matches!(kept_kde, News::Copied(_)));
        assert!(matches!(kept_gnome, News::Copied(_)));
    }

    #[test]
    fn giving_a_kind_that_is_not_there_starts_no_thread() {
        let copied = Arc::new(Copied {
            kinds: vec![("text/plain".to_owned(), b"hi".to_vec())],
        });
        let (_from, into) = transfer::pipe().unwrap();

        assert!(give_within(&copied, "image/png", into, SHORT).is_none());
    }

    #[test]
    fn giving_to_a_reader_that_never_reads_gives_up_after_the_silence() {
        let copied = Arc::new(Copied {
            kinds: vec![("text/plain".to_owned(), vec![b'x'; 256 << 10])],
        });
        let (from, into) = transfer::pipe().unwrap();
        let started = Instant::now();

        let worker = give_within(&copied, "text/plain", into, SHORT).unwrap();

        worker.join().unwrap();
        drop(from);

        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn giving_to_a_reader_that_reads_slowly_delivers_all_bytes() {
        const PATIENT: transfer::Bounds = transfer::Bounds {
            longest_silence: Duration::from_secs(2),
            ..SHORT
        };

        let payload = vec![b'z'; 256 << 10];
        let copied = Arc::new(Copied {
            kinds: vec![("text/plain".to_owned(), payload.clone())],
        });
        let (from, into) = transfer::pipe().unwrap();

        let worker = give_within(&copied, "text/plain", into, PATIENT).unwrap();
        let mut reader = File::from(from);
        let mut received = Vec::new();
        let mut piece = [0_u8; 16 << 10];

        loop {
            match reader.read(&mut piece).unwrap() {
                0 => break,
                length => received.extend_from_slice(&piece[..length]),
            }

            thread::sleep(Duration::from_millis(5));
        }

        worker.join().unwrap();

        assert_eq!(received, payload);
    }
}
