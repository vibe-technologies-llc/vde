use crate::{bluetooth::Peer, refusal::Refusal, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdapterFault {
    #[error("{}", words::bluetooth_unreached())]
    Unreached,
    #[error("{}", words::bluetooth_blocked())]
    Blocked,
    #[error("{}", words::bluetooth_not_turned_on())]
    NotTurnedOn,
    #[error("{}", words::bluetooth_not_turned_off())]
    NotTurnedOff,
    #[error("{}", words::bluetooth_not_searched())]
    NotSearched,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PeerFault {
    #[error("{}", words::peer_out_of_reach(name))]
    OutOfReach { name: String },
    #[error("{}", words::peer_refused(name))]
    Refused { name: String },
    #[error("{}", words::peer_hung_up(name))]
    HungUp { name: String },
    #[error("{}", words::peer_interrupted(name))]
    Interrupted { name: String },
    #[error("{}", words::peer_lost_its_key(name))]
    LostItsKey { name: String },
    #[error("{}", words::peer_busy(name))]
    Busy { name: String },
    #[error("{}", words::peer_too_many(name))]
    TooMany { name: String },
    #[error("{}", words::peer_of_no_use(name))]
    OfNoUse { name: String },
    #[error("{}", words::peer_not_supported(name))]
    NotSupported { name: String },
    #[error("{}", words::peer_not_understood(name))]
    NotUnderstood { name: String },
    #[error("{}", words::peer_adapter_failed(name))]
    AdapterFailed { name: String },
    #[error("{}", words::peer_needs_bluetooth(name))]
    BluetoothIsOff { name: String },
    #[error("{}", words::peer_not_connected(name))]
    NotConnected { name: String },
    #[error("{}", words::pairing_failed(name))]
    PairingFailed { name: String },
    #[error("{}", words::pairing_rejected(name))]
    PairingRejected { name: String },
    #[error("{}", words::pairing_canceled(name))]
    PairingCanceled { name: String },
    #[error("{}", words::pairing_timed_out(name))]
    PairingTimedOut { name: String },
    #[error("{}", words::peer_not_paired(name))]
    NotPaired { name: String },
    #[error("{}", words::peer_not_disconnected(name))]
    NotDisconnected { name: String },
    #[error("{}", words::peer_not_forgotten(name))]
    NotForgotten { name: String },
    #[error("{}", words::listening_mode_not_set(name))]
    ListeningModeNotSet { name: String },
    #[error("{}", words::headphone_setting_not_set(name))]
    SettingNotSet { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Pair,
    Connect,
}

impl AdapterFault {
    pub(super) fn of_turning(error: &zbus::Error, is_on: bool) -> Option<Self> {
        let Some(refusal) = Refusal::of(error) else {
            return Some(Self::Unreached);
        };

        match refusal.kind.as_str() {
            _ if refusal.is_of_an_absent_service() => Some(Self::Unreached),
            "Busy" | "InProgress" => None,
            _ if is_blocked(error) => Some(Self::Blocked),
            _ if is_on => Some(Self::NotTurnedOn),
            _ => Some(Self::NotTurnedOff),
        }
    }

    pub(super) fn of_searching(error: &zbus::Error) -> Option<Self> {
        let Some(refusal) = Refusal::of(error) else {
            return Some(Self::Unreached);
        };

        match refusal.kind.as_str() {
            _ if refusal.is_of_an_absent_service() => Some(Self::Unreached),
            "AlreadyExists" | "InProgress" | "NotReady" => None,
            _ => Some(Self::NotSearched),
        }
    }
}

impl PeerFault {
    pub(super) fn of_joining(error: &zbus::Error, step: Step, name: &str) -> Option<Self> {
        let name = name.to_owned();
        let in_general = |name| match step {
            Step::Pair => Self::NotPaired { name },
            Step::Connect => Self::NotConnected { name },
        };
        let Some(refusal) = Refusal::of(error) else {
            return Some(in_general(name));
        };

        Some(match refusal.kind.as_str() {
            "AlreadyConnected" | "AlreadyExists" | "Canceled" | "InProgress" => return None,

            "ConnectionAttemptFailed" | "DoesNotExist" | "NotAvailable" | "UnknownObject" => {
                Self::OutOfReach { name }
            }

            "AuthenticationFailed" => Self::PairingFailed { name },
            "AuthenticationRejected" => Self::PairingRejected { name },
            "AuthenticationCanceled" => Self::PairingCanceled { name },
            "AuthenticationTimeout" => Self::PairingTimedOut { name },
            "NotReady" => Self::BluetoothIsOff { name },
            "NotSupported" => Self::NotSupported { name },
            "ProfileUnavailable" => Self::OfNoUse { name },

            _ => match code_of(&refusal) {
                "already-connected"
                | "canceled"
                | "Operation already in progress"
                | "Operation canceled"
                | "Transport endpoint is already connected" => return None,

                "page-timeout" | "timeout" | "Connection timed out" | "Host is down" => {
                    Self::OutOfReach { name }
                }

                "refused" | "Connection refused" => Self::Refused { name },

                "abort-by-remote" | "aborted-by-remote" | "Connection reset by peer" => {
                    Self::HungUp { name }
                }

                "abort-by-local" | "aborted-by-local" | "Software caused connection abort" => {
                    Self::Interrupted { name }
                }

                "key-missing" => Self::LostItsKey { name },
                "busy" | "Device or resource busy" => Self::Busy { name },
                "concurrent-connection-limit" => Self::TooMany { name },
                "profile-unavailable" => Self::OfNoUse { name },
                "not-supported" => Self::NotSupported { name },
                "adapter-not-powered" => Self::BluetoothIsOff { name },

                "gatt-browsing"
                | "link-layer-protocol-error"
                | "lmp-protocol-error"
                | "sdp-search" => Self::NotUnderstood { name },

                "bad-socket" | "create-socket" | "invalid-argument" | "invalid-arguments"
                | "memory-allocation" | "Input/output error" => Self::AdapterFailed { name },

                _ => in_general(name),
            },
        })
    }

    pub(super) fn of_leaving(error: &zbus::Error, name: &str) -> Option<Self> {
        let is_apart = Refusal::of(error).is_some_and(|refusal| {
            matches!(
                refusal.kind.as_str(),
                "DoesNotExist" | "InProgress" | "NotConnected" | "NotReady" | "UnknownObject"
            )
        });

        (!is_apart).then(|| Self::NotDisconnected {
            name: name.to_owned(),
        })
    }

    pub(super) fn of_forgetting(error: &zbus::Error, name: &str) -> Option<Self> {
        let is_gone = Refusal::of(error).is_some_and(|refusal| {
            matches!(refusal.kind.as_str(), "DoesNotExist" | "UnknownObject")
        });

        (!is_gone).then(|| Self::NotForgotten {
            name: name.to_owned(),
        })
    }

    pub const fn is_of_pairing(&self) -> bool {
        matches!(
            self,
            Self::PairingFailed { .. }
                | Self::PairingRejected { .. }
                | Self::PairingCanceled { .. }
                | Self::PairingTimedOut { .. }
                | Self::NotPaired { .. }
        )
    }

    pub const fn is_over(&self, peer: &Peer) -> bool {
        match self {
            Self::NotDisconnected { .. }
            | Self::ListeningModeNotSet { .. }
            | Self::SettingNotSet { .. } => !peer.is_joined,
            Self::NotForgotten { .. } => !peer.is_known,
            _ => peer.is_joined,
        }
    }
}

fn code_of<'a>(refusal: &Refusal<'a>) -> &'a str {
    ["br-connection-", "le-connection-"]
        .into_iter()
        .find_map(|radio| refusal.said.strip_prefix(radio))
        .unwrap_or(refusal.said)
}

pub(super) fn is_blocked(error: &zbus::Error) -> bool {
    Refusal::of(error)
        .is_some_and(|refusal| refusal.kind == "Blocked" || refusal.said.contains("rfkill"))
}

pub(super) fn is_paired_already(error: &zbus::Error) -> bool {
    Refusal::of(error).is_some_and(|refusal| refusal.kind == "AlreadyExists")
}

#[cfg(test)]
mod tests {
    use super::{AdapterFault, PeerFault, Step};
    use crate::{
        bluetooth::{Peer, Sort},
        refusal,
    };

    const NAME: &str = "WH-1000XM4";

    fn refused(name: &str, said: &str) -> zbus::Error {
        refusal::tests::refused(&format!("org.bluez.Error.{name}"), said)
    }

    fn told(name: &str, said: &str, step: Step) -> Option<String> {
        PeerFault::of_joining(&refused(name, said), step, NAME).map(|fault| fault.to_string())
    }

    #[test]
    fn every_code_of_a_connection_that_failed_is_told_in_plain_words() {
        let out_of_reach = "Could not connect to WH-1000XM4. Make sure it is turned on and nearby, then try again.";
        let refused = "WH-1000XM4 rejected the connection. If it is connected to another device, disconnect it there and try again.";
        let hung_up = "WH-1000XM4 ended the connection. If it is connected to another device, disconnect it there and try again.";
        let interrupted = "The connection to WH-1000XM4 was interrupted. Try again.";
        let lost_its_key =
            "WH-1000XM4 no longer recognizes this computer. Forget it here, then pair it again.";
        let too_many = "Too many Bluetooth devices are connected. Disconnect one, then connect to WH-1000XM4 again.";
        let of_no_use =
            "Could not connect to WH-1000XM4. It has no features that this computer can use.";
        let not_supported = "Could not connect to WH-1000XM4. This computer does not support it.";
        let not_understood =
            "Could not connect to WH-1000XM4. Turn it off and on again, then try again.";
        let adapter_failed =
            "Could not connect to WH-1000XM4. Turn Bluetooth off and on again, then try again.";
        let is_off = "Bluetooth is off. Turn it on to connect to WH-1000XM4.";
        let in_general = "Could not connect to WH-1000XM4. Try again.";

        for (said, expected) in [
            ("br-connection-page-timeout", out_of_reach),
            ("br-connection-timeout", out_of_reach),
            ("le-connection-timeout", out_of_reach),
            ("Host is down", out_of_reach),
            ("br-connection-refused", refused),
            ("le-connection-refused", refused),
            ("br-connection-aborted-by-remote", hung_up),
            ("le-connection-abort-by-remote", hung_up),
            ("br-connection-aborted-by-local", interrupted),
            ("le-connection-abort-by-local", interrupted),
            ("Software caused connection abort", interrupted),
            ("br-connection-key-missing", lost_its_key),
            ("le-connection-key-missing", lost_its_key),
            (
                "br-connection-busy",
                "WH-1000XM4 is busy. Wait a moment, then try again.",
            ),
            ("br-connection-concurrent-connection-limit", too_many),
            ("le-connection-concurrent-connection-limit", too_many),
            ("br-connection-profile-unavailable", of_no_use),
            ("br-connection-not-supported", not_supported),
            ("le-connection-not-supported", not_supported),
            ("br-connection-sdp-search", not_understood),
            ("br-connection-lmp-protocol-error", not_understood),
            ("le-connection-link-layer-protocol-error", not_understood),
            ("le-connection-gatt-browsing", not_understood),
            ("br-connection-create-socket", adapter_failed),
            ("le-connection-create-socket", adapter_failed),
            ("br-connection-bad-socket", adapter_failed),
            ("br-connection-memory-allocation", adapter_failed),
            ("br-connection-invalid-argument", adapter_failed),
            ("le-connection-invalid-arguments", adapter_failed),
            ("br-connection-adapter-not-powered", is_off),
            ("le-connection-adapter-not-powered", is_off),
            ("br-connection-unknown", in_general),
            ("le-connection-unknown", in_general),
            ("br-connection-never-heard-of", in_general),
            ("", in_general),
        ] {
            assert_eq!(
                told("Failed", said, Step::Connect).as_deref(),
                Some(expected),
                "{said}"
            );
        }

        for (name, said, expected) in [
            ("NotReady", "Resource Not Ready", is_off),
            ("NotAvailable", "", out_of_reach),
            ("NotSupported", "Operation is not supported", not_supported),
            (
                "BREDR.ProfileUnavailable",
                "No more profiles to connect to",
                of_no_use,
            ),
            (
                "InvalidArguments",
                "br-connection-invalid-argument",
                adapter_failed,
            ),
        ] {
            assert_eq!(
                told(name, said, Step::Connect).as_deref(),
                Some(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn every_way_a_pairing_fails_is_told_in_plain_words() {
        for (name, expected) in [
            (
                "AuthenticationFailed",
                "Could not pair with WH-1000XM4. Make sure the PIN or number is correct, then try again.",
            ),
            (
                "AuthenticationRejected",
                "WH-1000XM4 rejected the pairing. Make sure it is in pairing mode, then try again.",
            ),
            (
                "AuthenticationCanceled",
                "Pairing with WH-1000XM4 was canceled. Make sure it is nearby and in pairing mode, then try again.",
            ),
            (
                "AuthenticationTimeout",
                "WH-1000XM4 did not respond in time. Make sure it is in pairing mode, then try again.",
            ),
            (
                "ConnectionAttemptFailed",
                "Could not connect to WH-1000XM4. Make sure it is turned on and nearby, then try again.",
            ),
            (
                "Failed",
                "Could not pair with WH-1000XM4. Make sure it is in pairing mode, then try again.",
            ),
        ] {
            assert_eq!(
                told(name, "Never shown", Step::Pair).as_deref(),
                Some(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn what_is_no_fault_is_not_told() {
        for (name, said) in [
            ("AlreadyConnected", "Already Connected"),
            ("AlreadyExists", "Already Paired"),
            ("Canceled", ""),
            ("InProgress", "br-connection-busy"),
            ("Failed", "br-connection-already-connected"),
            ("Failed", "le-connection-already-connected"),
            ("Failed", "br-connection-canceled"),
            ("Failed", "Operation already in progress"),
        ] {
            assert_eq!(told(name, said, Step::Connect), None, "{name} {said}");
        }

        assert_eq!(
            PeerFault::of_leaving(&refused("NotConnected", "Not Connected"), NAME),
            None
        );
        assert_eq!(
            PeerFault::of_forgetting(&refused("DoesNotExist", "Does Not Exist"), NAME),
            None
        );
        assert_eq!(AdapterFault::of_turning(&refused("Busy", ""), true), None);
        assert_eq!(AdapterFault::of_searching(&refused("InProgress", "")), None);
    }

    #[test]
    fn what_fails_in_the_adapter_or_after_connecting_is_told_without_its_code() {
        let failed = refused("Failed", "Input/output error");
        let blocked = refused("Blocked", "Blocked through rfkill");
        let absent = refusal::tests::refused("org.freedesktop.DBus.Error.ServiceUnknown", "");

        for (fault, expected) in [
            (
                AdapterFault::of_turning(&failed, true),
                "Could not turn on Bluetooth. Try again.",
            ),
            (
                AdapterFault::of_turning(&failed, false),
                "Could not turn off Bluetooth. Try again.",
            ),
            (
                AdapterFault::of_turning(&blocked, true),
                "Bluetooth is turned off by a hardware switch or key on this computer.",
            ),
            (
                AdapterFault::of_turning(&zbus::Error::InvalidReply, true),
                "Bluetooth is not available",
            ),
            (
                AdapterFault::of_turning(&absent, true),
                "Bluetooth is not available",
            ),
            (
                AdapterFault::of_searching(&failed),
                "Could not search for devices. Turn Bluetooth off and on again.",
            ),
        ] {
            assert_eq!(fault.unwrap().to_string(), expected);
        }

        for (fault, expected) in [
            (
                PeerFault::of_leaving(&failed, NAME),
                "Could not disconnect from WH-1000XM4. Try again.",
            ),
            (
                PeerFault::of_forgetting(&failed, NAME),
                "Could not forget WH-1000XM4. Try again.",
            ),
        ] {
            assert_eq!(fault.unwrap().to_string(), expected);
        }
    }

    #[test]
    fn a_fault_is_over_once_what_was_wanted_has_come() {
        let name = || NAME.to_owned();
        let mut peer = Peer::unknown(NAME, Sort::Headphones, "AC:12:2F:6B:00:01");
        let of_joining = PeerFault::AdapterFailed { name: name() };
        let of_leaving = PeerFault::NotDisconnected { name: name() };
        let of_forgetting = PeerFault::NotForgotten { name: name() };

        assert!(!of_joining.is_over(&peer) && of_leaving.is_over(&peer));

        peer.is_joined = true;

        assert!(of_joining.is_over(&peer) && !of_leaving.is_over(&peer));
        assert!(!of_forgetting.is_over(&peer));
    }
}
