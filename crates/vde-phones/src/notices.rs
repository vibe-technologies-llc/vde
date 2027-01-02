use std::{
    collections::{HashMap, VecDeque},
    future::poll_fn,
    pin::Pin,
    sync::Arc,
    thread,
};

use futures_core::Stream;
use parking_lot::{Condvar, Mutex};
use vde_core::Pixels;
use zbus::{
    Connection, MatchRule, Message, MessageStream, Variant, block_on, fdo::DBusProxy, message::Type,
};

use crate::words;

const SERVICE: &str = "org.freedesktop.Notifications";
const SERVICE_AT: &str = "/org/freedesktop/Notifications";
const DBUS_SERVICE: &str = "org.freedesktop.DBus";
const DBUS_AT: &str = "/org/freedesktop/DBus";
const URGENCY_NORMAL: u8 = 1;
const URGENCY_CRITICAL: u8 = 2;
const MOST_QUEUED_OPS: usize = 256;
const MOST_IMAGE_SIDE: i32 = 4096;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct NoticeHandle(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeImage {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub has_alpha: bool,
    pub bits_per_sample: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

impl NoticeImage {
    pub fn from_pixels(pixels: &Pixels) -> Option<Self> {
        let width = pixels.size.width;
        let height = pixels.size.height;

        if !(1..=MOST_IMAGE_SIDE).contains(&width) || !(1..=MOST_IMAGE_SIDE).contains(&height) {
            return None;
        }

        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(Pixels::BYTES_OF_ONE)?;

        if pixels.bytes.len() < expected {
            return None;
        }

        let mut data = Vec::with_capacity(expected);

        for pixel in pixels.bytes[..expected].as_chunks::<4>().0 {
            let [b, g, r, a] = *pixel;

            if a == 0 {
                data.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == u8::MAX {
                data.extend_from_slice(&[r, g, b, u8::MAX]);
            } else {
                let unpremultiply = |channel: u8| {
                    ((u16::from(channel) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8
                };

                data.extend_from_slice(&[unpremultiply(r), unpremultiply(g), unpremultiply(b), a]);
            }
        }

        Some(Self {
            width,
            height,
            rowstride: width * 4,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeSpec {
    pub app_name: Option<String>,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub reply_hint: Option<String>,
    pub image: Option<NoticeImage>,
    pub progress: Option<u8>,
    pub transient: bool,
    pub persistent: bool,
    pub urgent: bool,
    pub silent: bool,
    pub tray: bool,
    pub is_phone_notice: bool,
}

impl Default for NoticeSpec {
    fn default() -> Self {
        Self {
            app_name: None,
            icon: "phone".to_owned(),
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            reply_hint: None,
            image: None,
            progress: None,
            transient: false,
            persistent: false,
            urgent: false,
            silent: false,
            tray: false,
            is_phone_notice: false,
        }
    }
}

impl NoticeSpec {
    const fn is_droppable(&self) -> bool {
        self.is_phone_notice && !self.persistent
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    Expired,
    Dismissed,
    Withdrawn,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeEvent {
    Action {
        handle: NoticeHandle,
        action: String,
        token: Option<String>,
    },
    Replied {
        handle: NoticeHandle,
        text: String,
    },
    Closed {
        handle: NoticeHandle,
        reason: CloseReason,
    },
    ServiceRestarted,
}

pub type OnNoticeEvent = Arc<dyn Fn(NoticeEvent) + Send + Sync>;

pub trait NoticeSink: Send + Sync {
    fn post(&self, handle: NoticeHandle, spec: NoticeSpec);

    fn close(&self, handle: NoticeHandle);
}

enum QueuedOp {
    Post(Box<NoticeSpec>),
    Close,
}

#[derive(Default)]
struct Outbox {
    order: VecDeque<NoticeHandle>,
    ops: HashMap<NoticeHandle, QueuedOp>,
    stopped: bool,
}

struct Tracked {
    handle: NoticeHandle,
    service: Option<String>,
    token: Option<String>,
}

#[derive(Default)]
struct Registry {
    by_handle: HashMap<NoticeHandle, u32>,
    by_bus: HashMap<u32, Tracked>,
    restarts: u64,
    owner: Option<String>,
}

impl Registry {
    fn belongs_to(&mut self, owner: &str) {
        self.by_handle.clear();
        self.by_bus.clear();
        self.restarts += 1;
        self.owner = (!owner.is_empty()).then(|| owner.to_owned());
    }

    fn is_answered_by_one_that_is_gone(&self, asked_at: u64, by: Option<&str>) -> bool {
        self.restarts != asked_at && (by.is_none() || by != self.owner.as_deref())
    }
}

pub struct BusNotices {
    outbox: Arc<(Mutex<Outbox>, Condvar)>,
}

impl BusNotices {
    pub fn connect(on_event: OnNoticeEvent) -> Option<Arc<Self>> {
        let bus = block_on(Connection::session()).ok()?;

        Some(Self::connect_to(bus, on_event))
    }

    pub fn connect_to(bus: Connection, on_event: OnNoticeEvent) -> Arc<Self> {
        let outbox = Arc::new((Mutex::new(Outbox::default()), Condvar::new()));
        let registry = Arc::new(Mutex::new(Registry::default()));

        let out_bus = bus.clone();
        let out_queue = Arc::clone(&outbox);
        let out_registry = Arc::clone(&registry);

        let _ = thread::Builder::new()
            .name("vde-phones-notices-out".to_owned())
            .spawn(move || {
                outbound_loop(out_bus, out_queue, out_registry);
            });

        let _ = thread::Builder::new()
            .name("vde-phones-notices-in".to_owned())
            .spawn(move || {
                let _ = block_on(listen_signals(&bus, &registry, &on_event));
            });

        Arc::new(Self { outbox })
    }
}

impl Drop for BusNotices {
    fn drop(&mut self) {
        let (lock, wake) = &*self.outbox;

        lock.lock().stopped = true;
        wake.notify_all();
    }
}

impl Outbox {
    fn enqueue_post(&mut self, handle: NoticeHandle, spec: NoticeSpec) {
        if !self.ops.contains_key(&handle) {
            while self.order.len() >= MOST_QUEUED_OPS {
                let oldest_droppable = self.order.iter().position(|queued| {
                    matches!(
                        self.ops.get(queued),
                        Some(QueuedOp::Post(existing)) if existing.is_droppable()
                    )
                });

                match oldest_droppable {
                    Some(index) => {
                        if let Some(dropped) = self.order.remove(index) {
                            self.ops.remove(&dropped);
                        }
                    }

                    None => {
                        if spec.is_droppable() {
                            return;
                        }

                        break;
                    }
                }
            }

            self.order.push_back(handle);
        }

        self.ops.insert(handle, QueuedOp::Post(Box::new(spec)));
    }

    fn enqueue_close(&mut self, handle: NoticeHandle) {
        if !self.ops.contains_key(&handle) {
            self.order.push_back(handle);
        }

        self.ops.insert(handle, QueuedOp::Close);
    }
}

impl NoticeSink for BusNotices {
    fn post(&self, handle: NoticeHandle, spec: NoticeSpec) {
        let (lock, wake) = &*self.outbox;

        lock.lock().enqueue_post(handle, spec);
        wake.notify_one();
    }

    fn close(&self, handle: NoticeHandle) {
        let (lock, wake) = &*self.outbox;

        lock.lock().enqueue_close(handle);
        wake.notify_one();
    }
}

fn outbound_loop(
    bus: Connection,
    outbox: Arc<(Mutex<Outbox>, Condvar)>,
    registry: Arc<Mutex<Registry>>,
) {
    let destination = bus.is_bus().then_some(SERVICE);

    loop {
        let next = {
            let (lock, wake) = &*outbox;
            let mut queue = lock.lock();

            while queue.order.is_empty() && !queue.stopped {
                wake.wait(&mut queue);
            }

            if queue.stopped && queue.order.is_empty() {
                return;
            }

            let Some(handle) = queue.order.pop_front() else {
                continue;
            };

            queue.ops.remove(&handle).map(|op| (handle, op))
        };

        let Some((handle, op)) = next else {
            continue;
        };

        match op {
            QueuedOp::Post(spec) => {
                send_notify(&bus, destination, &registry, handle, *spec);
            }

            QueuedOp::Close => {
                let bus_id = {
                    let mut reg = registry.lock();

                    let removed = reg.by_handle.remove(&handle);

                    if let Some(id) = removed {
                        reg.by_bus.remove(&id);
                    }

                    removed
                };

                if let Some(id) = bus_id {
                    let _ = block_on(bus.call_method(
                        destination,
                        SERVICE_AT,
                        Some(SERVICE),
                        "CloseNotification",
                        &(id,),
                    ));
                }
            }
        }
    }
}

fn send_notify(
    bus: &Connection,
    destination: Option<&str>,
    registry: &Mutex<Registry>,
    handle: NoticeHandle,
    spec: NoticeSpec,
) {
    let (replaces, asked_at) = {
        let reg = registry.lock();

        (
            reg.by_handle.get(&handle).copied().unwrap_or(0),
            reg.restarts,
        )
    };

    let actions: Vec<String> = spec
        .actions
        .into_iter()
        .flat_map(|(key, label)| [key, label])
        .collect();
    let image_tuple = spec.image.map(|img| {
        (
            img.width,
            img.height,
            img.rowstride,
            img.has_alpha,
            img.bits_per_sample,
            img.channels,
            img.data,
        )
    });
    let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();

    if let Some(percent) = spec.progress {
        hints.insert("value", Variant::from(i32::from(percent.min(100))));
    }

    if spec.transient {
        hints.insert("transient", Variant::from(true));
    }

    if spec.silent {
        hints.insert("suppress-sound", Variant::from(true));
    }

    if spec.tray {
        hints.insert("x-vde-tray", Variant::from(true));
    }

    if let Some(ref reply_hint) = spec.reply_hint {
        hints.insert(
            "x-kde-reply-placeholder-text",
            Variant::from(reply_hint.as_str()),
        );
    }

    if let Some(image) = image_tuple {
        hints.insert("image-data", Variant::from(image));
    }

    if spec.urgent {
        hints.insert("urgency", Variant::from(URGENCY_CRITICAL));
    } else {
        hints.insert("urgency", Variant::from(URGENCY_NORMAL));
    }

    let timeout = if spec.persistent { 0_i32 } else { -1_i32 };
    let app_name = spec.app_name.as_deref().unwrap_or(words::app_name());
    let body = as_plain_words(&spec.body);

    let payload = (
        app_name,
        replaces,
        spec.icon.as_str(),
        spec.summary.as_str(),
        body.as_str(),
        actions,
        hints,
        timeout,
    );

    let Ok(reply) =
        block_on(bus.call_method(destination, SERVICE_AT, Some(SERVICE), "Notify", &payload))
    else {
        return;
    };
    let Ok(id) = reply.body().deserialize::<u32>() else {
        return;
    };
    let service = reply
        .header()
        .sender()
        .map(|sender| sender.as_str().to_owned());

    let mut reg = registry.lock();

    if reg.is_answered_by_one_that_is_gone(asked_at, service.as_deref()) {
        return;
    }

    if replaces != 0 && replaces != id {
        reg.by_bus.remove(&replaces);
    }

    reg.by_handle.insert(handle, id);
    reg.by_bus.insert(
        id,
        Tracked {
            handle,
            service,
            token: None,
        },
    );
}

fn as_plain_words(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn listen_signals(
    bus: &Connection,
    registry: &Mutex<Registry>,
    on_event: &OnNoticeEvent,
) -> zbus::Result<()> {
    if bus.is_bus() {
        let proxy = DBusProxy::new(bus).await?;
        let notices_rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(SERVICE)
            .path(SERVICE_AT)
            .build()?;
        let owner_rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(DBUS_SERVICE)
            .path(DBUS_AT)
            .member("NameOwnerChanged")
            .arg(0, SERVICE)
            .build()?;

        proxy.add_match_rule(notices_rule).await?;
        proxy.add_match_rule(owner_rule).await?;
    }

    let mut stream = MessageStream::from(bus);

    while let Some(item) = poll_fn(|context| Pin::new(&mut stream).poll_next(context)).await {
        if let Ok(message) = item
            && message.message_type() == Type::Signal
        {
            handle_signal(&message, registry, on_event);
        }
    }

    Ok(())
}

fn handle_signal(message: &Message, registry: &Mutex<Registry>, on_event: &OnNoticeEvent) {
    let header = message.header();
    let interface = header.interface().map(|name| name.as_str());
    let from = header.sender().map(|sender| sender.as_str());
    let member = header.member().map_or("", |member| member.as_str());

    if interface == Some(DBUS_SERVICE) && member == "NameOwnerChanged" {
        if let Ok((name, old_owner, new_owner)) =
            message.body().deserialize::<(String, String, String)>()
            && name == SERVICE
            && old_owner != new_owner
        {
            registry.lock().belongs_to(&new_owner);

            if !new_owner.is_empty() {
                on_event(NoticeEvent::ServiceRestarted);
            }
        }

        return;
    }

    if interface != Some(SERVICE) {
        return;
    }

    match member {
        "ActivationToken" => {
            if let Ok((id, token)) = message.body().deserialize::<(u32, String)>()
                && let Some(entry) = registry
                    .lock()
                    .by_bus
                    .get_mut(&id)
                    .filter(|entry| entry.service.as_deref() == from)
            {
                entry.token = Some(token);
            }
        }

        "ActionInvoked" => {
            if let Ok((id, action)) = message.body().deserialize::<(u32, String)>() {
                let found = {
                    let mut reg = registry.lock();

                    reg.by_bus
                        .get_mut(&id)
                        .filter(|entry| entry.service.as_deref() == from)
                        .map(|entry| (entry.handle, entry.token.take()))
                };

                if let Some((handle, token)) = found {
                    on_event(NoticeEvent::Action {
                        handle,
                        action,
                        token,
                    });
                }
            }
        }

        "NotificationReplied" => {
            if let Ok((id, text)) = message.body().deserialize::<(u32, String)>() {
                let handle = registry
                    .lock()
                    .by_bus
                    .get(&id)
                    .filter(|entry| entry.service.as_deref() == from)
                    .map(|entry| entry.handle);

                if let Some(handle) = handle {
                    on_event(NoticeEvent::Replied { handle, text });
                }
            }
        }

        "NotificationClosed" => {
            if let Ok((id, reason_code)) = message.body().deserialize::<(u32, u32)>() {
                let handle = {
                    let mut reg = registry.lock();

                    if reg
                        .by_bus
                        .get(&id)
                        .is_some_and(|entry| entry.service.as_deref() == from)
                    {
                        let entry = reg.by_bus.remove(&id);

                        if let Some(entry) = entry {
                            if reg.by_handle.get(&entry.handle) == Some(&id) {
                                reg.by_handle.remove(&entry.handle);
                            }

                            Some(entry.handle)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };

                if let Some(handle) = handle {
                    let reason = match reason_code {
                        1 => CloseReason::Expired,
                        2 => CloseReason::Dismissed,
                        3 => CloseReason::Withdrawn,
                        _ => CloseReason::Other,
                    };

                    on_event(NoticeEvent::Closed { handle, reason });
                }
            }
        }

        _ => {}
    }
}

pub struct QuietNotices;

impl NoticeSink for QuietNotices {
    fn post(&self, _: NoticeHandle, _: NoticeSpec) {}

    fn close(&self, _: NoticeHandle) {}
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Size};

    use super::{
        MOST_QUEUED_OPS, NoticeHandle, NoticeImage, NoticeSpec, Outbox, QueuedOp, as_plain_words,
    };

    #[test]
    fn nothing_in_an_address_is_taken_for_markup_and_hidden() {
        assert_eq!(
            as_plain_words("https://<evil.example/>bank.example?a=1&lt;"),
            "https://&lt;evil.example/&gt;bank.example?a=1&amp;lt;"
        );
    }

    #[test]
    fn premultiplied_bgra_pixels_turn_into_straight_rgba_image_data() {
        let mut pixels = Pixels::clear(Size {
            width: 2,
            height: 1,
        });

        pixels
            .bytes
            .copy_from_slice(&[10, 20, 30, 255, 0, 64, 128, 128]);

        let image = NoticeImage::from_pixels(&pixels).unwrap();

        assert_eq!((image.width, image.height, image.rowstride), (2, 1, 8));
        assert!(image.has_alpha);
        assert_eq!((image.bits_per_sample, image.channels), (8, 4));
        assert_eq!(&image.data[0..4], &[30, 20, 10, 255]);
        assert_eq!(&image.data[4..8], &[255, 128, 0, 128]);
    }

    #[test]
    fn full_outbox_never_drops_close_or_persistent_notices_and_evicts_oldest_phone_notice() {
        let mut outbox = Outbox::default();
        let close_handle = NoticeHandle(1);
        let offer_handle = NoticeHandle(2);
        let ring_handle = NoticeHandle(3);

        outbox.enqueue_close(close_handle);
        outbox.enqueue_post(
            offer_handle,
            NoticeSpec {
                persistent: true,
                summary: "File offer".to_owned(),
                ..NoticeSpec::default()
            },
        );
        outbox.enqueue_post(
            ring_handle,
            NoticeSpec {
                persistent: true,
                urgent: true,
                summary: "Ring".to_owned(),
                ..NoticeSpec::default()
            },
        );

        let total_phone = (MOST_QUEUED_OPS + 10) as u64;

        for idx in 0..total_phone {
            outbox.enqueue_post(
                NoticeHandle(100 + idx),
                NoticeSpec {
                    is_phone_notice: true,
                    summary: format!("Phone {idx}"),
                    ..NoticeSpec::default()
                },
            );
        }

        assert!(matches!(
            outbox.ops.get(&close_handle),
            Some(QueuedOp::Close)
        ));
        assert!(matches!(
            outbox.ops.get(&offer_handle),
            Some(QueuedOp::Post(spec)) if spec.summary == "File offer"
        ));
        assert!(matches!(
            outbox.ops.get(&ring_handle),
            Some(QueuedOp::Post(spec)) if spec.summary == "Ring"
        ));
        assert!(!outbox.ops.contains_key(&NoticeHandle(100)));
        assert!(
            outbox
                .ops
                .contains_key(&NoticeHandle(100 + total_phone - 1))
        );
    }
}
