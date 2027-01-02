use std::{collections::HashMap, future::poll_fn, pin::Pin, sync::Arc, thread};

use futures_core::Stream;
use parking_lot::Mutex;
use zbus::{Connection, MatchRule, Message, MessageStream, Variant, block_on, message::Type};

use crate::words;

const SERVICE: &str = "org.freedesktop.Notifications";
const SERVICE_AT: &str = "/org/freedesktop/Notifications";
const URGENCY_NORMAL: u8 = 1;
const URGENCY_CRITICAL: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeSpec {
    pub replaces: u32,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub progress: Option<u8>,
    pub transient: bool,
    pub persistent: bool,
    pub urgent: bool,
    pub silent: bool,
}

impl Default for NoticeSpec {
    fn default() -> Self {
        Self {
            replaces: 0,
            icon: "phone".to_owned(),
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            progress: None,
            transient: false,
            persistent: false,
            urgent: false,
            silent: false,
        }
    }
}

pub type OnNoticeAction = Arc<dyn Fn(u32, String, Option<String>) + Send + Sync>;

pub trait NoticeSink: Send + Sync {
    fn post(&self, spec: NoticeSpec) -> Option<u32>;

    fn close(&self, id: u32);
}

struct Tracked {
    service: Option<String>,
    token: Option<String>,
}

pub struct BusNotices {
    bus: Connection,
    tracked: Arc<Mutex<HashMap<u32, Tracked>>>,
}

impl BusNotices {
    pub fn connect(on_action: OnNoticeAction) -> Option<Arc<Self>> {
        let bus = block_on(Connection::session()).ok()?;
        let tracked = Arc::new(Mutex::new(HashMap::new()));

        let notices = Arc::new(Self {
            bus: bus.clone(),
            tracked: Arc::clone(&tracked),
        });

        let listen_bus = bus;
        let _ = thread::Builder::new()
            .name("vde-phones-notices".to_owned())
            .spawn(move || {
                let _ = block_on(listen_signals(&listen_bus, &tracked, &on_action));
            });

        Some(notices)
    }
}

impl NoticeSink for BusNotices {
    fn post(&self, spec: NoticeSpec) -> Option<u32> {
        let actions: Vec<String> = spec
            .actions
            .into_iter()
            .flat_map(|(key, label)| [key, label])
            .collect();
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

        if spec.urgent {
            hints.insert("urgency", Variant::from(URGENCY_CRITICAL));
        } else {
            hints.insert("urgency", Variant::from(URGENCY_NORMAL));
        }

        let timeout = if spec.persistent { 0_i32 } else { -1_i32 };
        let payload = (
            words::app_name(),
            spec.replaces,
            spec.icon.as_str(),
            spec.summary.as_str(),
            as_plain_words(&spec.body),
            actions,
            hints,
            timeout,
        );

        let reply = block_on(self.bus.call_method(
            Some(SERVICE),
            SERVICE_AT,
            Some(SERVICE),
            "Notify",
            &payload,
        ))
        .ok()?;
        let id: u32 = reply.body().deserialize().ok()?;
        let service = reply
            .header()
            .sender()
            .map(|sender| sender.as_str().to_owned());

        self.tracked.lock().insert(
            id,
            Tracked {
                service,
                token: None,
            },
        );
        Some(id)
    }

    fn close(&self, id: u32) {
        self.tracked.lock().remove(&id);

        let _ = block_on(self.bus.call_method(
            Some(SERVICE),
            SERVICE_AT,
            Some(SERVICE),
            "CloseNotification",
            &(id,),
        ));
    }
}

fn as_plain_words(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn listen_signals(
    bus: &Connection,
    tracked: &Mutex<HashMap<u32, Tracked>>,
    on_action: &OnNoticeAction,
) -> zbus::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVICE)
        .path(SERVICE_AT)
        .build()?;
    let mut stream = MessageStream::for_match_rule(rule, bus, None).await?;

    while let Some(item) = poll_fn(|context| Pin::new(&mut stream).poll_next(context)).await {
        if let Ok(message) = item {
            handle_signal(&message, tracked, on_action);
        }
    }

    Ok(())
}

fn handle_signal(
    message: &Message,
    tracked: &Mutex<HashMap<u32, Tracked>>,
    on_action: &OnNoticeAction,
) {
    let header = message.header();
    let from = header.sender().map(|sender| sender.as_str());
    let member = header.member().map_or("", |member| member.as_str());

    match member {
        "ActivationToken" => {
            if let Ok((id, token)) = message.body().deserialize::<(u32, String)>()
                && let Some(entry) = tracked
                    .lock()
                    .get_mut(&id)
                    .filter(|entry| entry.service.as_deref() == from)
            {
                entry.token = Some(token);
            }
        }

        "ActionInvoked" => {
            if let Ok((id, action)) = message.body().deserialize::<(u32, String)>() {
                let token = {
                    let mut map = tracked.lock();

                    let Some(entry) = map
                        .get_mut(&id)
                        .filter(|entry| entry.service.as_deref() == from)
                    else {
                        return;
                    };

                    entry.token.take()
                };

                on_action(id, action, token);
            }
        }

        "NotificationClosed" => {
            if let Ok((id, _reason)) = message.body().deserialize::<(u32, u32)>() {
                let mut map = tracked.lock();

                if map
                    .get(&id)
                    .is_some_and(|entry| entry.service.as_deref() == from)
                {
                    map.remove(&id);
                }
            }
        }

        _ => {}
    }
}

pub struct QuietNotices;

impl NoticeSink for QuietNotices {
    fn post(&self, _: NoticeSpec) -> Option<u32> {
        None
    }

    fn close(&self, _: u32) {}
}

#[cfg(test)]
mod tests {
    use super::as_plain_words;

    #[test]
    fn nothing_in_an_address_is_taken_for_markup_and_hidden() {
        assert_eq!(
            as_plain_words("https://<evil.example/>bank.example?a=1&lt;"),
            "https://&lt;evil.example/&gt;bank.example?a=1&amp;lt;"
        );
    }
}
