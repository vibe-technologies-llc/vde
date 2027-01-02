use std::sync::Arc;

use parking_lot::Mutex;
use rustls::{
    CertificateError, ClientConfig, RootCertStore,
    client::Resumption,
    pki_types::{CertificateDer, pem::PemObject},
};

use crate::{Distrust, Garbled, Reason, Trust};

const BUNDLES: [&str; 6] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
    "/var/lib/ca-certificates/ca-bundle.pem",
];

pub(super) struct Truster {
    trust: Trust,
    made: Mutex<Option<Arc<ClientConfig>>>,
    made_plain: Mutex<Option<Arc<ClientConfig>>>,
}

impl Truster {
    pub(super) fn new(trust: Trust) -> Self {
        Self {
            trust,
            made: Mutex::new(None),
            made_plain: Mutex::new(None),
        }
    }

    pub(super) fn config(&self, host: &str) -> Result<Arc<ClientConfig>, Reason> {
        self.build_config(host, &self.made, vec![b"h2".to_vec(), b"http/1.1".to_vec()])
    }

    pub(crate) fn config_without_alpn(&self, host: &str) -> Result<Arc<ClientConfig>, Reason> {
        self.build_config(host, &self.made_plain, Vec::new())
    }

    fn build_config(
        &self,
        host: &str,
        slot: &Mutex<Option<Arc<ClientConfig>>>,
        alpn: Vec<Vec<u8>>,
    ) -> Result<Arc<ClientConfig>, Reason> {
        if !processor_fits() {
            return Err(Reason::ProcessorTooOld);
        }

        let mut made = slot.lock();

        if let Some(config) = &*made {
            return Ok(config.clone());
        }

        let refused = |why| Reason::NotTrusted {
            host: host.to_owned(),
            why,
        };
        let roots = self.roots();

        if roots.is_empty() {
            return Err(refused(Distrust::NoRoots));
        }

        let mut config =
            ClientConfig::builder_with_provider(Arc::new(rustls_graviola::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| refused(Distrust::NoCommonWay))?
                .with_root_certificates(roots)
                .with_no_client_auth();

        config.alpn_protocols = alpn;
        config.resumption = Resumption::in_memory_sessions(64);

        let config = Arc::new(config);

        *made = Some(config.clone());

        Ok(config)
    }

    fn roots(&self) -> RootCertStore {
        let mut store = RootCertStore::empty();

        match &self.trust {
            Trust::System => {
                let named = std::env::var_os("SSL_CERT_FILE").map(std::path::PathBuf::from);
                let bundle = named
                    .into_iter()
                    .chain(BUNDLES.iter().map(std::path::PathBuf::from))
                    .find_map(|path| std::fs::read(path).ok())
                    .unwrap_or_default();

                store.add_parsable_certificates(
                    CertificateDer::pem_slice_iter(&bundle).filter_map(Result::ok),
                );
            }

            Trust::These(certificates) => {
                store.add_parsable_certificates(
                    certificates.iter().cloned().map(CertificateDer::from),
                );
            }
        }

        store
    }
}

pub(crate) fn why_not(host: &str, trouble: &rustls::Error) -> Reason {
    let why = match trouble {
        rustls::Error::InvalidCertificate(certificate) => match certificate {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                Distrust::Expired
            }

            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
                Distrust::NotValidYet
            }

            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                Distrust::OtherName
            }

            CertificateError::UnknownIssuer => Distrust::UnknownIssuer,
            CertificateError::Revoked => Distrust::Revoked,
            _ => Distrust::Broken,
        },

        rustls::Error::PeerIncompatible(_) | rustls::Error::AlertReceived(_) => {
            Distrust::NoCommonWay
        }

        _ => {
            return Reason::Garbled {
                host: host.to_owned(),
                what: Garbled::Encryption,
            };
        }
    };

    Reason::NotTrusted {
        host: host.to_owned(),
        why,
    }
}

#[cfg(target_arch = "x86_64")]
fn processor_fits() -> bool {
    std::is_x86_feature_detected!("aes")
        && std::is_x86_feature_detected!("ssse3")
        && std::is_x86_feature_detected!("avx")
        && std::is_x86_feature_detected!("avx2")
        && std::is_x86_feature_detected!("adx")
        && std::is_x86_feature_detected!("bmi1")
        && std::is_x86_feature_detected!("bmi2")
        && std::is_x86_feature_detected!("pclmulqdq")
}

#[cfg(target_arch = "aarch64")]
fn processor_fits() -> bool {
    std::arch::is_aarch64_feature_detected!("aes")
        && std::arch::is_aarch64_feature_detected!("sha2")
        && std::arch::is_aarch64_feature_detected!("pmull")
        && std::arch::is_aarch64_feature_detected!("neon")
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const fn processor_fits() -> bool {
    false
}
