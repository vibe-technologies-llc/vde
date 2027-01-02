use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use bytes::Bytes;
use parking_lot::Mutex;
use smol::{
    Executor, Timer,
    channel::{Receiver, Sender, bounded},
    future::FutureExt,
};
use thiserror::Error;

use crate::{
    Address, Proxies, Reason, Secret, Trust,
    http::{AGENT, Ask, Client, Crew, Field, Halt, Load, Manners, ProxyTable},
};

#[derive(Clone, Debug)]
pub struct Stop {
    inner: Arc<StopInner>,
}

#[derive(Debug)]
struct StopInner {
    stopped: AtomicBool,
    sender: Mutex<Option<Sender<()>>>,
    receiver: Receiver<()>,
}

impl Default for Stop {
    fn default() -> Self {
        Self::new()
    }
}

impl Stop {
    pub fn new() -> Self {
        let (sender, receiver) = bounded(1);

        Self {
            inner: Arc::new(StopInner {
                stopped: AtomicBool::new(false),
                sender: Mutex::new(Some(sender)),
                receiver,
            }),
        }
    }

    pub fn stop(&self) {
        self.inner.stopped.store(true, Ordering::Release);
        self.inner.sender.lock().take();
    }

    pub fn is_stopped(&self) -> bool {
        self.inner.stopped.load(Ordering::Acquire)
    }

    async fn wait(&self) {
        if self.is_stopped() {
            return;
        }

        let _ = self.inner.receiver.recv().await;
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub address: Address,
    pub agent: Option<String>,
    pub max_bytes: usize,
    pub timeout: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<Duration>,
    pub final_address: Address,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub method: Method,
    pub address: Address,
    pub fields: Vec<(String, Secret)>,
    pub body: Option<Arc<[u8]>>,
    pub max_bytes: usize,
    pub timeout: Duration,
    pub sent: Arc<AtomicU64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub fields: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum AskError {
    #[error("{0}")]
    Failed(#[source] Box<Reason>),
    #[error("the answer is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("no answer came within {} ms", after.as_millis())]
    TimedOut { after: Duration },
    #[error("the request was stopped")]
    Stopped,
    #[error("{server} asks to sign in ({realm})")]
    NeedsSignIn { server: Address, realm: String },
}

impl Method {
    pub const ALL: [Self; 5] = [Self::Get, Self::Post, Self::Put, Self::Patch, Self::Delete];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

impl Call {
    pub fn to(method: Method, address: Address) -> Self {
        Self {
            method,
            address,
            fields: Vec::new(),
            body: None,
            max_bytes: 4 * 1024 * 1024,
            timeout: Duration::from_secs(30),
            sent: Arc::default(),
        }
    }
}

pub struct Requests {
    crew: Crew,
    client: Arc<Client>,
}

impl Requests {
    pub fn new(proxies: Proxies, trust: Trust) -> Self {
        let crew: Crew = Arc::new(Executor::new());
        let client = Client::new(crew.clone(), trust, ProxyTable::new(&proxies));

        Self { crew, client }
    }

    pub fn get(&self, request: &Request, stop: &Stop) -> Result<Answer, AskError> {
        if stop.is_stopped() {
            return Err(AskError::Stopped);
        }

        let client = self.client.clone();
        let request = request.clone();
        let stop = stop.clone();

        smol::block_on(self.crew.run(async move {
            let timeout = request.timeout;
            let work = fetch_once(&client, &request);
            let timed = async {
                Timer::after(timeout).await;

                Err(AskError::TimedOut { after: timeout })
            };
            let stopped = async {
                stop.wait().await;

                Err(AskError::Stopped)
            };

            work.or(timed).or(stopped).await
        }))
    }

    pub fn call(&self, call: &Call, stop: &Stop) -> Result<Reply, AskError> {
        if stop.is_stopped() {
            return Err(AskError::Stopped);
        }

        let client = self.client.clone();
        let call = call.clone();
        let stop = stop.clone();

        smol::block_on(self.crew.run(async move {
            let silent = async {
                loop {
                    let before = call.sent.load(Ordering::Relaxed);

                    Timer::after(call.timeout).await;

                    if call.sent.load(Ordering::Relaxed) == before {
                        return Err(AskError::TimedOut {
                            after: call.timeout,
                        });
                    }
                }
            };
            let stopped = async {
                stop.wait().await;

                Err(AskError::Stopped)
            };

            let replied = called_once(&client, &call).or(silent).or(stopped).await;

            client.drop_idle();
            replied
        }))
    }
}

async fn called_once(client: &Client, call: &Call) -> Result<Reply, AskError> {
    let failed = |reason| AskError::Failed(Box::new(reason));
    let given = |name: &str| {
        call.fields
            .iter()
            .any(|(known, _)| known.eq_ignore_ascii_case(name))
    };

    let usual = [
        ("user-agent", AGENT),
        ("accept", "*/*"),
        ("accept-encoding", "identity"),
    ];
    let mut fields: Vec<Field> = usual
        .into_iter()
        .filter(|(name, _)| !given(name))
        .map(|(name, value)| (name.into(), value.to_owned()))
        .collect();

    fields.extend(
        call.fields
            .iter()
            .map(|(name, value)| (name.clone().into(), value.reveal().to_owned())),
    );

    let load = Load {
        method: call.method.name(),
        body: call
            .body
            .clone()
            .map(Bytes::from_owner)
            .or_else(|| (!matches!(call.method, Method::Get)).then(Bytes::new)),
        sent: Arc::clone(&call.sent),
    };
    let arrived = client
        .on_a_new_line(&call.address, &fields, &load)
        .await
        .map_err(failed)?;

    let status = arrived.head.status;
    let body = arrived
        .body
        .collect(call.max_bytes)
        .await
        .map_err(failed)?
        .ok_or(AskError::TooLarge {
            limit: call.max_bytes,
        })?;

    Ok(Reply {
        status,
        fields: arrived.head.into_fields(),
        body,
    })
}

async fn fetch_once(client: &Client, request: &Request) -> Result<Answer, AskError> {
    let ask = Ask {
        address: request.address.clone(),
        range: None,
        if_range: None,
        apart: false,
    };
    let mut manners = Manners::new(request.address.clone(), None, None, false);

    if let Some(agent) = &request.agent {
        manners = manners.with_agent(agent.clone());
    }

    let arrived = client
        .travel(ask, &manners)
        .await
        .map_err(|halt| match halt {
            Halt::Failed { reason, .. } => AskError::Failed(reason),
            Halt::NeedsSignIn { server, realm, .. } => AskError::NeedsSignIn { server, realm },
        })?;
    let status = arrived.head.status;
    let retry_after = arrived
        .head
        .get("retry-after")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let final_address = arrived.address;

    let body = arrived
        .body
        .collect(request.max_bytes)
        .await
        .map_err(|reason| AskError::Failed(Box::new(reason)))?
        .ok_or(AskError::TooLarge {
            limit: request.max_bytes,
        })?;

    Ok(Answer {
        status,
        body,
        retry_after,
        final_address,
    })
}
