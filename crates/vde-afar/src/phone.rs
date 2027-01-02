use std::{io::BufReader, net::Shutdown, os::unix::net::UnixStream, sync::Arc, time::Duration};

use rustix::io::Errno;
use vde_phones_client::{Client, DeviceKey, Error as ClientError, Refusal};
use vde_shares::Unreached;

use crate::{
    link::{DialFailure, Dials},
    sftp::Sftp,
};

pub const PHONE_PATIENCE: Duration = Duration::from_secs(6);

pub struct PhoneDialer {
    client: Client,
    device: DeviceKey,
    label: String,
    on_forgotten: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl PhoneDialer {
    pub fn new(
        client: Client,
        device: DeviceKey,
        label: String,
        on_forgotten: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        Self {
            client,
            device,
            label,
            on_forgotten,
        }
    }

    pub fn open(&self) -> Result<Sftp, Unreached> {
        let stream = self
            .client
            .open_files(self.device)
            .map_err(|error| map_client_error(&self.label, error))?;

        sftp_over_unix(stream).map_err(|_| Unreached::PhoneAway {
            host: self.label.clone(),
        })
    }
}

impl Dials for PhoneDialer {
    fn dials(&self) -> Result<Sftp, DialFailure> {
        match self.client.open_files(self.device) {
            Ok(stream) => sftp_over_unix(stream).map_err(|_| DialFailure::RetryLater {
                why: Unreached::PhoneAway {
                    host: self.label.clone(),
                },
                errno: Errno::NOTCONN,
            }),

            Err(ClientError::Refused(Refusal::UnknownDevice)) => {
                if let Some(on_forgotten) = &self.on_forgotten {
                    on_forgotten();
                }

                Err(DialFailure::Forgotten)
            }

            Err(ClientError::Refused(Refusal::NotAllowed)) => Err(DialFailure::RetryLater {
                why: Unreached::PhoneNotAllowed {
                    host: self.label.clone(),
                },
                errno: Errno::ACCESS,
            }),

            Err(error) => Err(DialFailure::RetryLater {
                why: map_client_error(&self.label, error),
                errno: Errno::NOTCONN,
            }),
        }
    }
}

pub fn sftp_over_unix(stream: UnixStream) -> std::io::Result<Sftp> {
    let reader = stream.try_clone()?;
    let closer = stream.try_clone()?;
    let buffered = BufReader::with_capacity(128 << 10, reader);

    Sftp::over_with_patience(
        buffered,
        stream,
        move || {
            let _ = closer.shutdown(Shutdown::Both);
        },
        PHONE_PATIENCE,
    )
}

fn map_client_error(label: &str, error: ClientError) -> Unreached {
    let host = label.to_owned();

    match error {
        ClientError::Refused(Refusal::NotAllowed) => Unreached::PhoneNotAllowed { host },
        ClientError::Refused(Refusal::UnknownDevice) => Unreached::PhoneUnknown { host },
        ClientError::Refused(Refusal::Away)
        | ClientError::NobodyHome { .. }
        | ClientError::LineBroke { .. } => Unreached::PhoneAway { host },
        _ => Unreached::NotReached { host },
    }
}
