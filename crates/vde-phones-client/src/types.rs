use std::{fmt, path::PathBuf, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;
use zeroize::Zeroize;

#[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeviceKey(pub [u8; 32]);

#[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct TransferId(pub [u8; 16]);

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    Phone,
    Tablet,
    Computer,
    Laptop,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Power {
    SendFiles,
    OpenLinks,
    SetClipboard,
    ShowNotices,
    ActOnNotices,
    ShowPlaying,
    ControlPlaying,
    ShowBattery,
    Ring,
    Steer,
    PauseForCalls,
    BrowseFiles,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub struct Powers {
    #[serde(default)]
    pub send_files: bool,
    #[serde(default)]
    pub open_links: bool,
    #[serde(default)]
    pub set_clipboard: bool,
    #[serde(default)]
    pub show_notices: bool,
    #[serde(default)]
    pub act_on_notices: bool,
    #[serde(default)]
    pub show_playing: bool,
    #[serde(default)]
    pub control_playing: bool,
    #[serde(default)]
    pub show_battery: bool,
    #[serde(default)]
    pub ring: bool,
    #[serde(default)]
    pub steer: bool,
    #[serde(default)]
    pub pause_for_calls: bool,
    #[serde(default)]
    pub browse_files: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Battery {
    pub percent: u8,
    pub is_charging: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Device {
    pub key: DeviceKey,
    pub name: String,
    pub remote_name: String,
    pub kind: DeviceKind,
    pub system: String,
    pub version: String,
    pub is_near: bool,
    pub has_introduced: bool,
    pub battery: Option<Battery>,
    pub may: Powers,
    pub can: Powers,
    pub allows: Powers,
    pub sends_clipboard: bool,
    #[serde(default)]
    pub last_used_secs: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransferDirection {
    Incoming,
    Outgoing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransferStage {
    Offered,
    Waiting,
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Transfer {
    pub id: TransferId,
    pub device: DeviceKey,
    pub direction: TransferDirection,
    pub stage: TransferStage,
    pub names: Vec<String>,
    pub count: u32,
    pub bytes: u64,
    pub carried: u64,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CodeShown {
    pub text: String,
    pub lives_secs: u64,
    pub remaining_secs: u64,
}

impl Drop for CodeShown {
    fn drop(&mut self) {
        self.text.zeroize();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeEnd {
    Used,
    TooOld,
    WrongTry,
    TakenBack,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct State {
    pub devices: Vec<Device>,
    pub transfers: Vec<Transfer>,
    pub code: Option<CodeShown>,
    pub last_code_ended: Option<CodeEnd>,
    pub store_damaged: bool,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Request {
    State,
    Watch,
    ShowCode,
    EndCode,
    Forget {
        device: DeviceKey,
    },
    SetPowers {
        device: DeviceKey,
        may: Powers,
        sends_clipboard: bool,
    },
    Rename {
        device: DeviceKey,
        name: String,
    },
    Ring {
        device: DeviceKey,
    },
    SendFiles {
        device: DeviceKey,
        paths: Vec<PathBuf>,
    },
    SendLink {
        device: DeviceKey,
        address: String,
    },
    Accept {
        transfer: TransferId,
    },
    Refuse {
        transfer: TransferId,
    },
    Stop {
        transfer: TransferId,
    },
    OpenFiles {
        device: DeviceKey,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Error, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Refusal {
    #[error("that device is not known")]
    UnknownDevice,
    #[error("that device is away")]
    Away,
    #[error("that device does not allow it")]
    NotAllowed,
    #[error("no more devices can be paired")]
    TooManyDevices,
    #[error("nothing was chosen to send")]
    NothingToSend,
    #[error("the chosen file cannot be read")]
    FileUnreadable,
    #[error("that is not an http or https link")]
    InvalidLink,
    #[error("that transfer is no longer active")]
    NoSuchTransfer,
    #[error("not enough free disk space")]
    NoRoom { free: u64, needed: u64 },
    #[error("the service could not start listening")]
    NotListening,
    #[error("too many items are waiting to be sent")]
    TooMuchWaits,
    #[error("that text is too long")]
    TooLong,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Reply {
    State(Box<State>),
    Code(Box<CodeShown>),
    Transfer { transfer: TransferId },
    Done,
    FilesOpened,
    Refused { refusal: Refusal },
    UnsupportedVersion { got: u8, supported: u8 },
    Malformed,
}

impl Powers {
    pub const NONE: Self = Self {
        send_files: false,
        open_links: false,
        set_clipboard: false,
        show_notices: false,
        act_on_notices: false,
        show_playing: false,
        control_playing: false,
        show_battery: false,
        ring: false,
        steer: false,
        pause_for_calls: false,
        browse_files: false,
    };

    pub const ALL: Self = Self {
        send_files: true,
        open_links: true,
        set_clipboard: true,
        show_notices: true,
        act_on_notices: true,
        show_playing: true,
        control_playing: true,
        show_battery: true,
        ring: true,
        steer: true,
        pause_for_calls: true,
        browse_files: true,
    };

    pub const DEFAULT_MAY: Self = Self {
        send_files: true,
        open_links: true,
        set_clipboard: false,
        show_notices: true,
        act_on_notices: true,
        show_playing: true,
        control_playing: true,
        show_battery: true,
        ring: true,
        steer: false,
        pause_for_calls: true,
        browse_files: false,
    };

    pub const fn has(self, power: Power) -> bool {
        match power {
            Power::SendFiles => self.send_files,
            Power::OpenLinks => self.open_links,
            Power::SetClipboard => self.set_clipboard,
            Power::ShowNotices => self.show_notices,
            Power::ActOnNotices => self.act_on_notices,
            Power::ShowPlaying => self.show_playing,
            Power::ControlPlaying => self.control_playing,
            Power::ShowBattery => self.show_battery,
            Power::Ring => self.ring,
            Power::Steer => self.steer,
            Power::PauseForCalls => self.pause_for_calls,
            Power::BrowseFiles => self.browse_files,
        }
    }

    #[must_use]
    pub const fn with(mut self, power: Power, enabled: bool) -> Self {
        match power {
            Power::SendFiles => self.send_files = enabled,
            Power::OpenLinks => self.open_links = enabled,
            Power::SetClipboard => self.set_clipboard = enabled,
            Power::ShowNotices => self.show_notices = enabled,
            Power::ActOnNotices => self.act_on_notices = enabled,
            Power::ShowPlaying => self.show_playing = enabled,
            Power::ControlPlaying => self.control_playing = enabled,
            Power::ShowBattery => self.show_battery = enabled,
            Power::Ring => self.ring = enabled,
            Power::Steer => self.steer = enabled,
            Power::PauseForCalls => self.pause_for_calls = enabled,
            Power::BrowseFiles => self.browse_files = enabled,
        }

        self
    }
}

impl Device {
    pub const fn has_notices(&self) -> bool {
        if self.has_introduced {
            return self.can.show_notices;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_notice_actions(&self) -> bool {
        if self.has_introduced {
            return self.can.act_on_notices;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_battery(&self) -> bool {
        if self.battery.is_some() {
            return true;
        }

        if self.has_introduced {
            return self.can.show_battery;
        }

        matches!(
            self.kind,
            DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Laptop
        )
    }

    pub const fn has_ring(&self) -> bool {
        if self.has_introduced {
            return self.can.ring;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_steer(&self) -> bool {
        if self.has_introduced {
            return self.can.steer;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_playing(&self) -> bool {
        if self.has_introduced {
            return self.can.show_playing;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_control_playing(&self) -> bool {
        if self.has_introduced {
            return self.can.control_playing;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_pause_for_calls(&self) -> bool {
        if self.has_introduced {
            return self.can.pause_for_calls;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }

    pub const fn has_browse_files(&self) -> bool {
        if self.has_introduced {
            return self.can.browse_files;
        }

        matches!(self.kind, DeviceKind::Phone | DeviceKind::Tablet)
    }
}

impl fmt::Debug for CodeShown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CodeShown")
            .field("text", &"…")
            .field("lives_secs", &self.lives_secs)
            .field("remaining_secs", &self.remaining_secs)
            .finish()
    }
}

impl fmt::Display for DeviceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(&self.0, formatter)
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "DeviceKey(")?;
        write_hex(&self.0[..4], formatter)?;
        formatter.write_str("…)")
    }
}

impl FromStr for DeviceKey {
    type Err = InvalidHex;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        read_hex(text).map(Self)
    }
}

impl Serialize for DeviceKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for DeviceKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;

        Self::from_str(&text).map_err(de::Error::custom)
    }
}

impl fmt::Display for TransferId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_hex(&self.0, formatter)
    }
}

impl fmt::Debug for TransferId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "TransferId(")?;
        write_hex(&self.0[..4], formatter)?;
        formatter.write_str("…)")
    }
}

impl FromStr for TransferId {
    type Err = InvalidHex;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        read_hex(text).map(Self)
    }
}

impl Serialize for TransferId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for TransferId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;

        Self::from_str(&text).map_err(de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("invalid hexadecimal identifier")]
pub struct InvalidHex;

fn write_hex(bytes: &[u8], formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    bytes
        .iter()
        .try_for_each(|byte| write!(formatter, "{byte:02x}"))
}

fn read_hex<const LENGTH: usize>(text: &str) -> Result<[u8; LENGTH], InvalidHex> {
    let bytes = text.as_bytes();

    if bytes.len() != LENGTH * 2 {
        return Err(InvalidHex);
    }

    let mut out = [0; LENGTH];

    for (slot, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        let high = nibble(pair[0])?;
        let low = nibble(pair[1])?;

        *slot = (high << 4) | low;
    }

    Ok(out)
}

const fn nibble(byte: u8) -> Result<u8, InvalidHex> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(InvalidHex),
    }
}

#[cfg(test)]
mod tests {
    use super::{Power, Powers};

    #[test]
    fn powers_from_before_steer_and_media_load_cleanly() {
        let older = r#"{"send_files":true,"open_links":true,"set_clipboard":false,"show_notices":true,"act_on_notices":true,"show_battery":true,"ring":true}"#;
        let parsed: Powers = serde_json::from_str(older).unwrap();

        assert!(parsed.send_files);
        assert!(parsed.open_links);
        assert!(!parsed.set_clipboard);
        assert!(parsed.show_notices);
        assert!(parsed.act_on_notices);
        assert!(parsed.show_battery);
        assert!(parsed.ring);
        assert!(!parsed.steer);
        assert!(!parsed.has(Power::Steer));
        assert!(parsed.with(Power::Steer, true).has(Power::Steer));
        assert!(!parsed.browse_files);
        assert!(!parsed.has(Power::BrowseFiles));
        assert!(
            parsed
                .with(Power::BrowseFiles, true)
                .has(Power::BrowseFiles)
        );

        const {
            assert!(Powers::DEFAULT_MAY.show_playing);
            assert!(Powers::DEFAULT_MAY.control_playing);
            assert!(Powers::DEFAULT_MAY.pause_for_calls);
        }
    }
}
