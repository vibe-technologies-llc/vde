use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use vde_phones_client::DeviceKey;
use vde_tether::{
    PictureId, Text,
    words::{LARGEST_PICTURE, Notice, NoticeAnswered, NoticePress, NoticePutAway, Word},
};

use crate::{
    clean::clean_text,
    notices::{CloseReason, NoticeHandle, NoticeImage, NoticeSink, NoticeSpec},
    words,
};

pub const MOST_NOTICES_PER_DEVICE: usize = 32;
pub const NOTICE_RATE_WINDOW: Duration = Duration::from_secs(10);
pub const MOST_NOTICE_CHANGES_PER_WINDOW: usize = 20;
pub const MAX_PICTURE_SIDE: u32 = 256;
pub const MOST_CACHED_PICTURES: usize = 64;
pub const MOST_PENDING_DECODES: usize = 16;
pub const FRESH_RECONCILE_GRACE: Duration = Duration::from_secs(2);

const LONGEST_APP: usize = 64;
const LONGEST_TITLE: usize = 160;
const LONGEST_BODY: usize = 480;
const LONGEST_BUTTON: usize = 40;
const LONGEST_HINT: usize = 80;
const MOST_BUTTONS: usize = 8;

pub struct DeliveryContext<'a> {
    pub is_locked: bool,
    pub now: Instant,
    pub device_info: &'a dyn Fn(DeviceKey) -> (String, bool),
    pub next_handle: &'a mut dyn FnMut() -> NoticeHandle,
    pub notices: &'a dyn NoticeSink,
}

struct DecodeJob {
    id: PictureId,
    bytes: Arc<[u8]>,
}

enum CachedPicture {
    Decoding,
    Ready(Option<NoticeImage>),
}

#[derive(Clone, Debug)]
struct MirroredButton {
    number: u32,
    label: String,
    answer_hint: Option<String>,
}

struct MirroredNotice {
    key: String,
    app: String,
    title: String,
    body: String,
    posted_at_ms: u64,
    can_be_put_away: bool,
    is_secret: bool,
    picture: Option<PictureId>,
    app_picture: Option<PictureId>,
    buttons: Vec<MirroredButton>,
    handle: Option<NoticeHandle>,
    has_been_posted: bool,
    acted: bool,
    dirty: bool,
    alert_on_post: bool,
    order: u64,
    generation: u64,
}

#[derive(Default)]
struct DeviceNotices {
    entries: HashMap<String, MirroredNotice>,
    rate_stamps: VecDeque<Instant>,
    fresh_since: Option<(Instant, u64)>,
    generation: u64,
}

impl DeviceNotices {
    fn prune_rate(&mut self, now: Instant) {
        while self
            .rate_stamps
            .front()
            .is_some_and(|stamp| now.saturating_duration_since(*stamp) >= NOTICE_RATE_WINDOW)
        {
            self.rate_stamps.pop_front();
        }
    }

    fn take_budget(&mut self, now: Instant) -> bool {
        self.prune_rate(now);

        if self.rate_stamps.len() >= MOST_NOTICE_CHANGES_PER_WINDOW {
            return false;
        }

        self.rate_stamps.push_back(now);
        true
    }
}

pub struct PhoneNotices {
    devices: HashMap<DeviceKey, DeviceNotices>,
    by_handle: HashMap<NoticeHandle, (DeviceKey, String)>,
    pictures: HashMap<PictureId, CachedPicture>,
    picture_order: VecDeque<PictureId>,
    sequence: u64,
    decode_tx: Option<SyncSender<DecodeJob>>,
    decode_thread: Option<JoinHandle<()>>,
}

impl PhoneNotices {
    pub fn new(on_decoded: impl Fn(PictureId, Option<NoticeImage>) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::sync_channel::<DecodeJob>(MOST_PENDING_DECODES);

        let decode_thread = thread::Builder::new()
            .name("vde-phones-pictures".to_owned())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let image = decode_picture(&job.bytes);

                    on_decoded(job.id, image);
                }
            })
            .ok();

        Self {
            devices: HashMap::new(),
            by_handle: HashMap::new(),
            pictures: HashMap::new(),
            picture_order: VecDeque::new(),
            sequence: 0,
            decode_tx: decode_thread.is_some().then_some(tx),
            decode_thread,
        }
    }

    pub fn stop(&mut self) {
        self.decode_tx = None;

        if let Some(thread) = self.decode_thread.take() {
            let _ = thread.join();
        }
    }

    pub fn next_due(&self, is_locked: bool, fresh_grace: Duration) -> Option<Instant> {
        let mut earliest: Option<Instant> = None;

        for dev in self.devices.values() {
            if let Some((since, _)) = dev.fresh_since {
                let due = since + fresh_grace;

                earliest = Some(earliest.map_or(due, |current| current.min(due)));
            }

            let has_rate_held = dev
                .entries
                .values()
                .any(|entry| entry.dirty && !(entry.is_secret && is_locked));

            if has_rate_held
                && dev.rate_stamps.len() >= MOST_NOTICE_CHANGES_PER_WINDOW
                && let Some(oldest) = dev.rate_stamps.front()
            {
                let due = *oldest + NOTICE_RATE_WINDOW;

                earliest = Some(earliest.map_or(due, |current| current.min(due)));
            }
        }

        earliest
    }

    pub fn on_notice(
        &mut self,
        device: DeviceKey,
        notice: Notice,
        fetch_picture: &dyn Fn(PictureId) -> Option<Arc<[u8]>>,
        ctx: &mut DeliveryContext<'_>,
    ) {
        let key = notice.key.as_str().to_owned();

        if key.is_empty() {
            return;
        }

        let app = clean_text(notice.app.as_str(), LONGEST_APP);
        let title = clean_text(notice.title.as_str(), LONGEST_TITLE);
        let body = clean_text(notice.text.as_str(), LONGEST_BODY);
        let buttons: Vec<MirroredButton> = notice
            .buttons
            .iter()
            .take(MOST_BUTTONS)
            .map(|button| MirroredButton {
                number: button.number,
                label: clean_text(button.label.as_str(), LONGEST_BUTTON),
                answer_hint: button
                    .answer_hint
                    .as_ref()
                    .map(|hint| clean_text(hint.as_str(), LONGEST_HINT)),
            })
            .collect();

        self.sequence += 1;

        let order = self.sequence;
        let pic_id = notice.picture;
        let app_pic_id = notice.app_picture;

        let dev = self.devices.entry(device).or_default();
        let generation = dev.generation;

        if let Some(existing) = dev.entries.get_mut(&key) {
            let is_new = !notice.is_silent && notice.posted_at_ms > existing.posted_at_ms;

            existing.app = app;
            existing.title = title;
            existing.body = body;
            existing.posted_at_ms = notice.posted_at_ms;
            existing.can_be_put_away = notice.can_be_put_away;
            existing.is_secret = notice.is_secret;
            existing.picture = pic_id;
            existing.app_picture = app_pic_id;
            existing.buttons = buttons;
            existing.acted = false;
            existing.dirty = true;
            existing.alert_on_post = is_new;
            existing.order = order;
            existing.generation = generation;

            if existing.is_secret && ctx.is_locked {
                if let Some(handle) = existing.handle.take() {
                    self.by_handle.remove(&handle);
                    ctx.notices.close(handle);
                }

                return;
            }
        } else {
            if dev.entries.len() >= MOST_NOTICES_PER_DEVICE {
                let oldest = dev
                    .entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.order)
                    .map(|(old_key, _)| old_key.clone());

                if let Some(old_key) = oldest
                    && let Some(evicted) = dev.entries.remove(&old_key)
                    && let Some(handle) = evicted.handle
                {
                    self.by_handle.remove(&handle);
                    ctx.notices.close(handle);
                }
            }

            dev.entries.insert(
                key.clone(),
                MirroredNotice {
                    key,
                    app,
                    title,
                    body,
                    posted_at_ms: notice.posted_at_ms,
                    can_be_put_away: notice.can_be_put_away,
                    is_secret: notice.is_secret,
                    picture: pic_id,
                    app_picture: app_pic_id,
                    buttons,
                    handle: None,
                    has_been_posted: false,
                    acted: false,
                    dirty: true,
                    alert_on_post: !notice.is_silent,
                    order,
                    generation,
                },
            );
        }

        for wanted in [pic_id, app_pic_id].into_iter().flatten() {
            if !self.pictures.contains_key(&wanted)
                && let Some(bytes) = fetch_picture(wanted)
            {
                self.start_decode(wanted, bytes);
            }
        }

        self.flush_device(device, ctx);
    }

    pub fn on_notice_ended(&mut self, device: DeviceKey, key: &str, notices: &dyn NoticeSink) {
        let Some(dev) = self.devices.get_mut(&device) else {
            return;
        };

        if let Some(removed) = dev.entries.remove(key)
            && let Some(handle) = removed.handle
        {
            self.by_handle.remove(&handle);
            notices.close(handle);
        }
    }

    pub fn on_picture_arrived(&mut self, device: DeviceKey, picture: PictureId, bytes: Arc<[u8]>) {
        let is_wanted = self.devices.get(&device).is_some_and(|dev| {
            dev.entries
                .values()
                .any(|entry| entry.picture == Some(picture) || entry.app_picture == Some(picture))
        });

        if is_wanted && !self.pictures.contains_key(&picture) {
            self.start_decode(picture, bytes);
        }
    }

    pub fn on_picture_decoded(
        &mut self,
        picture: PictureId,
        image: Option<NoticeImage>,
        ctx: &mut DeliveryContext<'_>,
    ) {
        let has_image = image.is_some();

        self.insert_cached_picture(picture, CachedPicture::Ready(image));

        if !has_image {
            return;
        }

        let affected: Vec<DeviceKey> = self
            .devices
            .iter_mut()
            .filter_map(|(device, dev)| {
                let mut touched = false;

                for entry in dev.entries.values_mut() {
                    if (entry.picture == Some(picture) || entry.app_picture == Some(picture))
                        && entry.handle.is_some()
                    {
                        if !entry.dirty {
                            entry.dirty = true;
                            entry.alert_on_post = false;
                        }

                        touched = true;
                    }
                }

                touched.then_some(*device)
            })
            .collect();

        for device in affected {
            self.flush_device(device, ctx);
        }
    }

    pub fn on_fresh_near(&mut self, device: DeviceKey, now: Instant) {
        let Some(dev) = self.devices.get_mut(&device) else {
            return;
        };

        if dev.entries.is_empty() {
            return;
        }

        dev.generation += 1;
        dev.fresh_since = Some((now, dev.generation));
    }

    pub fn on_lock_changed(&mut self, ctx: &mut DeliveryContext<'_>) {
        let devices: Vec<DeviceKey> = self.devices.keys().copied().collect();

        for device in devices {
            if ctx.is_locked
                && let Some(dev) = self.devices.get_mut(&device)
            {
                for entry in dev.entries.values_mut() {
                    if entry.is_secret
                        && let Some(handle) = entry.handle.take()
                    {
                        self.by_handle.remove(&handle);
                        ctx.notices.close(handle);
                        entry.dirty = true;
                        entry.alert_on_post = false;
                    }
                }
            }

            if !ctx.is_locked {
                self.flush_device(device, ctx);
            }
        }
    }

    pub fn on_service_restarted(&mut self, ctx: &mut DeliveryContext<'_>) {
        let devices: Vec<DeviceKey> = self.devices.keys().copied().collect();

        for device in devices {
            if let Some(dev) = self.devices.get_mut(&device) {
                for entry in dev.entries.values_mut() {
                    if entry.handle.is_some() {
                        entry.dirty = true;
                        entry.alert_on_post = false;
                    }
                }
            }

            self.flush_device(device, ctx);
        }
    }

    pub fn on_tick(&mut self, fresh_grace: Duration, ctx: &mut DeliveryContext<'_>) {
        let devices: Vec<DeviceKey> = self.devices.keys().copied().collect();

        for device in devices {
            if let Some(dev) = self.devices.get_mut(&device)
                && let Some((since, fresh_gen)) = dev.fresh_since
                && ctx.now.saturating_duration_since(since) >= fresh_grace
            {
                dev.fresh_since = None;

                let stale: Vec<String> = dev
                    .entries
                    .iter()
                    .filter(|(_, entry)| entry.generation < fresh_gen)
                    .map(|(key, _)| key.clone())
                    .collect();

                for key in stale {
                    if let Some(removed) = dev.entries.remove(&key)
                        && let Some(handle) = removed.handle
                    {
                        self.by_handle.remove(&handle);
                        ctx.notices.close(handle);
                    }
                }
            }

            self.flush_device(device, ctx);
        }
    }

    pub fn clear_device(&mut self, device: DeviceKey, notices: &dyn NoticeSink) {
        let Some(dev) = self.devices.remove(&device) else {
            return;
        };

        for entry in dev.entries.into_values() {
            if let Some(handle) = entry.handle {
                self.by_handle.remove(&handle);
                notices.close(handle);
            }
        }
    }

    pub fn on_action(&mut self, handle: NoticeHandle, action: &str) -> Option<(DeviceKey, Word)> {
        let (device, key) = self.by_handle.get(&handle)?.clone();

        let entry = self.devices.get_mut(&device)?.entries.get_mut(&key)?;
        let wire_key = Text::new(entry.key.clone()).ok()?;

        let button = if action == "default" {
            None
        } else {
            let raw = action.strip_prefix("btn:")?;
            let number: u32 = raw.parse().ok()?;

            if !entry
                .buttons
                .iter()
                .any(|btn| btn.number == number && btn.answer_hint.is_none())
            {
                return None;
            }

            Some(number)
        };

        entry.acted = true;
        Some((
            device,
            Word::NoticePress(NoticePress {
                key: wire_key,
                button,
            }),
        ))
    }

    pub fn on_replied(&mut self, handle: NoticeHandle, text: &str) -> Option<(DeviceKey, Word)> {
        let (device, key) = self.by_handle.get(&handle)?.clone();

        let entry = self.devices.get_mut(&device)?.entries.get_mut(&key)?;
        let wire_key = Text::new(entry.key.clone()).ok()?;
        let button = entry
            .buttons
            .iter()
            .find(|btn| btn.answer_hint.is_some())?
            .number;

        entry.acted = true;
        Some((
            device,
            Word::NoticeAnswered(NoticeAnswered {
                key: wire_key,
                button,
                answer: Text::cut(text),
            }),
        ))
    }

    pub fn on_closed(
        &mut self,
        handle: NoticeHandle,
        reason: CloseReason,
    ) -> Option<(DeviceKey, Word)> {
        let (device, key) = self.by_handle.remove(&handle)?;
        let dev = self.devices.get_mut(&device)?;

        match reason {
            CloseReason::Dismissed => {
                let removed = dev.entries.remove(&key)?;

                if removed.acted || !removed.can_be_put_away {
                    return None;
                }

                let wire_key = Text::new(removed.key).ok()?;

                Some((device, Word::NoticePutAway(NoticePutAway { key: wire_key })))
            }

            CloseReason::Expired | CloseReason::Withdrawn | CloseReason::Other => {
                if let Some(entry) = dev.entries.get_mut(&key)
                    && entry.handle == Some(handle)
                {
                    entry.handle = None;
                }

                None
            }
        }
    }

    fn flush_device(&mut self, device: DeviceKey, ctx: &mut DeliveryContext<'_>) {
        let (device_name, can_act) = (ctx.device_info)(device);
        let mut candidates: Vec<(u64, String)> = {
            let Some(dev) = self.devices.get(&device) else {
                return;
            };

            dev.entries
                .iter()
                .filter(|(_, entry)| entry.dirty && !(entry.is_secret && ctx.is_locked))
                .map(|(key, entry)| (entry.order, key.clone()))
                .collect()
        };

        candidates.sort_by_key(|entry| std::cmp::Reverse(entry.0));

        for (_, key) in candidates {
            let allowed = self
                .devices
                .get_mut(&device)
                .is_some_and(|dev| dev.take_budget(ctx.now));

            if !allowed {
                break;
            }

            let image = self
                .devices
                .get(&device)
                .and_then(|dev| dev.entries.get(&key))
                .and_then(|entry| self.image_for(entry));

            let Some(dev) = self.devices.get_mut(&device) else {
                break;
            };
            let Some(entry) = dev.entries.get_mut(&key) else {
                continue;
            };

            let handle = match entry.handle {
                Some(existing) => existing,

                None => {
                    let created = (ctx.next_handle)();

                    entry.handle = Some(created);
                    self.by_handle.insert(created, (device, key.clone()));
                    created
                }
            };
            let is_replacement = entry.has_been_posted;
            let spec = build_spec(entry, &device_name, can_act, is_replacement, image);

            entry.has_been_posted = true;
            entry.dirty = false;
            entry.alert_on_post = false;
            ctx.notices.post(handle, spec);
        }
    }

    fn image_for(&self, entry: &MirroredNotice) -> Option<NoticeImage> {
        let lookup = |id: PictureId| match self.pictures.get(&id) {
            Some(CachedPicture::Ready(image)) => image.clone(),
            _ => None,
        };

        entry
            .picture
            .and_then(lookup)
            .or_else(|| entry.app_picture.and_then(lookup))
    }

    fn start_decode(&mut self, id: PictureId, bytes: Arc<[u8]>) {
        if bytes.is_empty() || bytes.len() > LARGEST_PICTURE {
            self.insert_cached_picture(id, CachedPicture::Ready(None));
            return;
        }

        let Some(tx) = &self.decode_tx else {
            return;
        };

        match tx.try_send(DecodeJob { id, bytes }) {
            Ok(()) => self.insert_cached_picture(id, CachedPicture::Decoding),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
        }
    }

    fn insert_cached_picture(&mut self, id: PictureId, entry: CachedPicture) {
        if !self.pictures.contains_key(&id) {
            while self.picture_order.len() >= MOST_CACHED_PICTURES {
                if let Some(oldest) = self.picture_order.pop_front() {
                    self.pictures.remove(&oldest);
                }
            }

            self.picture_order.push_back(id);
        }

        self.pictures.insert(id, entry);
    }
}

fn build_spec(
    entry: &MirroredNotice,
    device_name: &str,
    can_act: bool,
    is_replacement: bool,
    image: Option<NoticeImage>,
) -> NoticeSpec {
    let app_name = if entry.app.is_empty() {
        device_name.to_owned()
    } else {
        words::phone_notice_app(&entry.app, device_name)
    };
    let summary = if !entry.title.is_empty() {
        entry.title.clone()
    } else if !entry.app.is_empty() {
        entry.app.clone()
    } else {
        device_name.to_owned()
    };

    let mut actions = Vec::new();
    let mut reply_hint = None;

    if can_act {
        actions.push(("default".to_owned(), words::open().to_owned()));

        let mut added_reply = false;

        for button in &entry.buttons {
            if let Some(hint) = &button.answer_hint {
                if !added_reply {
                    let label = if button.label.is_empty() {
                        words::reply().to_owned()
                    } else {
                        button.label.clone()
                    };

                    actions.push(("inline-reply".to_owned(), label));

                    if !hint.is_empty() {
                        reply_hint = Some(hint.clone());
                    }

                    added_reply = true;
                }
            } else if !button.label.is_empty() {
                actions.push((format!("btn:{}", button.number), button.label.clone()));
            }
        }
    }

    NoticeSpec {
        app_name: Some(app_name),
        icon: "phone".to_owned(),
        summary,
        body: entry.body.clone(),
        actions,
        reply_hint,
        image,
        progress: None,
        transient: false,
        persistent: false,
        urgent: false,
        silent: !entry.alert_on_post,
        tray: is_replacement && !entry.alert_on_post,
        is_phone_notice: true,
    }
}

fn decode_picture(bytes: &[u8]) -> Option<NoticeImage> {
    if bytes.is_empty() || bytes.len() > LARGEST_PICTURE {
        return None;
    }

    let small = vde_picture::made_small(bytes, MAX_PICTURE_SIDE).ok()?;

    NoticeImage::from_pixels(&small.pixels)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;
    use vde_phones_client::DeviceKey;
    use vde_tether::{Few, PictureId, Text, words::Notice};

    use super::{
        DeliveryContext, MOST_NOTICE_CHANGES_PER_WINDOW, NOTICE_RATE_WINDOW, PhoneNotices,
    };
    use crate::notices::{CloseReason, NoticeHandle, NoticeImage, NoticeSink, NoticeSpec};

    #[derive(Default)]
    struct Sink {
        posted: Mutex<Vec<(NoticeHandle, NoticeSpec)>>,
        closed: Mutex<Vec<NoticeHandle>>,
    }

    impl NoticeSink for Sink {
        fn post(&self, handle: NoticeHandle, spec: NoticeSpec) {
            self.posted.lock().push((handle, spec));
        }

        fn close(&self, handle: NoticeHandle) {
            self.closed.lock().push(handle);
        }
    }

    fn notice(key: &str, title: &str, picture: Option<PictureId>) -> Notice {
        Notice {
            key: Text::new(key).unwrap(),
            app: Text::new("Mail").unwrap(),
            app_id: Text::new("org.example.mail").unwrap(),
            app_picture: None,
            title: Text::new(title).unwrap(),
            text: Text::new("body").unwrap(),
            posted_at_ms: 1_000,
            can_be_put_away: true,
            is_secret: false,
            is_silent: false,
            picture,
            buttons: Few::default(),
        }
    }

    fn dummy_image() -> NoticeImage {
        NoticeImage {
            width: 1,
            height: 1,
            rowstride: 4,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data: vec![255, 0, 0, 255],
        }
    }

    #[test]
    fn decoded_picture_does_not_repost_expired_entry_or_silence_rate_held_first_post() {
        let mut phone_notices = PhoneNotices::new(|_, _| {});
        let device = DeviceKey([1; 32]);
        let pic = PictureId::new([9; 16]);
        let sink = Sink::default();
        let mut next = 0_u64;
        let info = |_: DeviceKey| ("Pixel".to_owned(), true);
        let now = Instant::now();

        {
            let mut allocate = || {
                next += 1;
                NoticeHandle(next)
            };

            let mut ctx = DeliveryContext {
                is_locked: false,
                now,
                device_info: &info,
                next_handle: &mut allocate,
                notices: &sink,
            };

            phone_notices.on_notice(
                device,
                notice("expired", "Expired", Some(pic)),
                &|_| None,
                &mut ctx,
            );
        }

        let expired_handle = sink.posted.lock()[0].0;

        phone_notices.on_closed(expired_handle, CloseReason::Expired);

        {
            let mut allocate = || {
                next += 1;
                NoticeHandle(next)
            };

            let mut ctx = DeliveryContext {
                is_locked: false,
                now,
                device_info: &info,
                next_handle: &mut allocate,
                notices: &sink,
            };

            for idx in 1..MOST_NOTICE_CHANGES_PER_WINDOW {
                phone_notices.on_notice(
                    device,
                    notice(&format!("fill-{idx}"), &format!("Fill {idx}"), None),
                    &|_| None,
                    &mut ctx,
                );
            }

            phone_notices.on_notice(
                device,
                notice("held", "HeldFirst", Some(pic)),
                &|_| None,
                &mut ctx,
            );
            phone_notices.on_picture_decoded(pic, Some(dummy_image()), &mut ctx);
        }

        assert_eq!(
            sink.posted
                .lock()
                .iter()
                .filter(|(_, spec)| spec.summary == "Expired")
                .count(),
            1
        );
        assert!(
            !sink
                .posted
                .lock()
                .iter()
                .any(|(_, spec)| spec.summary == "HeldFirst")
        );

        let after_window = now + NOTICE_RATE_WINDOW + Duration::from_millis(1);

        {
            let mut allocate = || {
                next += 1;
                NoticeHandle(next)
            };

            let mut ctx = DeliveryContext {
                is_locked: false,
                now: after_window,
                device_info: &info,
                next_handle: &mut allocate,
                notices: &sink,
            };

            phone_notices.on_tick(Duration::from_secs(2), &mut ctx);
        }

        let held_spec = sink
            .posted
            .lock()
            .iter()
            .find(|(_, spec)| spec.summary == "HeldFirst")
            .unwrap()
            .1
            .clone();

        assert!(!held_spec.silent);
        assert!(held_spec.image.is_some());

        phone_notices.stop();
    }
}
