use std::{
    fmt,
    sync::Arc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Told = Arc<dyn Fn(Duration) -> i64 + Send + Sync>;

#[doc(hidden)]
#[derive(Clone, Default)]
pub struct Clock(Option<Told>);

impl Clock {
    pub fn told_by(told: impl Fn(Duration) -> i64 + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(told)))
    }

    pub fn standing_at(ns: i64) -> Self {
        Self::told_by(move |_| ns)
    }

    pub(crate) fn now(&self) -> i64 {
        self.0
            .as_ref()
            .map_or_else(now_ns, |told| told(Duration::ZERO))
    }

    pub(crate) fn rests(&self, pause: Duration) {
        match &self.0 {
            Some(told) => {
                told(pause);
            }

            None => thread::sleep(pause),
        }
    }
}

impl fmt::Debug for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Clock")
    }
}

pub fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_nanos()).ok())
        .unwrap_or(0)
}
