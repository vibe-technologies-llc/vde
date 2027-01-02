use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::io::Errno;
use vde_shares::Unreached;

use crate::sftp::{Answer, Sftp};

const RETRY_COOLDOWN: Duration = Duration::from_secs(1);

#[derive(Clone, Debug)]
pub enum DialFailure {
    GiveUp(Unreached),
    RetryLater { why: Unreached, errno: Errno },
    Forgotten,
}

pub trait Dials: Send + Sync + 'static {
    fn dials(&self) -> Result<Sftp, DialFailure>;
}

struct Now {
    sftp: Arc<Sftp>,
    is_given_up: bool,
    retry_at: Option<Instant>,
    last_errno: Errno,
}

pub struct Link {
    now: Mutex<Now>,
    dials: Box<dyn Dials>,
}

impl Link {
    pub fn new(sftp: Sftp, dials: impl Dials) -> Self {
        Self {
            now: Mutex::new(Now {
                sftp: Arc::new(sftp),
                is_given_up: false,
                retry_at: None,
                last_errno: Errno::NOTCONN,
            }),
            dials: Box::new(dials),
        }
    }

    pub fn hangs_up(&self) {
        if let Some(now) = self.now.try_lock() {
            now.sftp.cut();
        }
    }

    pub fn sftp(&self) -> Answer<Arc<Sftp>> {
        let mut now = self.now.lock();

        if !now.sftp.is_cut() {
            return Ok(Arc::clone(&now.sftp));
        }

        if now.is_given_up {
            return Err(now.last_errno);
        }

        if now.retry_at.is_some_and(|at| Instant::now() < at) {
            return Err(now.last_errno);
        }

        match self.dials.dials() {
            Ok(sftp) => {
                now.sftp = Arc::new(sftp);
                now.retry_at = None;
                now.last_errno = Errno::NOTCONN;
                Ok(Arc::clone(&now.sftp))
            }

            Err(DialFailure::GiveUp(why)) => {
                eprintln!("vde-afar: the line is not made again by itself: {why}");
                now.is_given_up = true;
                now.last_errno = Errno::NOTCONN;
                Err(Errno::NOTCONN)
            }

            Err(DialFailure::RetryLater { why, errno }) => {
                eprintln!("vde-afar: the phone line is not ready: {why}");
                now.retry_at = Some(Instant::now() + RETRY_COOLDOWN);
                now.last_errno = errno;
                Err(errno)
            }

            Err(DialFailure::Forgotten) => {
                now.is_given_up = true;
                now.last_errno = Errno::NOTCONN;
                Err(Errno::NOTCONN)
            }
        }
    }
}
