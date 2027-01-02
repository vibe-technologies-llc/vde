use thiserror::Error;

pub(crate) const HEADER_LEN: usize = 20;
pub(crate) const VERSION: u8 = 1;
pub(crate) const MAX_PACKET_SIZE: usize = 2048;
pub(crate) const MAX_EXTENSIONS: usize = 8;
pub(crate) const MAX_SACK_BYTES: usize = 64;
pub(crate) const EXT_NONE: u8 = 0;
pub(crate) const EXT_SACK: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Data = 0,
    Fin = 1,
    State = 2,
    Reset = 3,
    Syn = 4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Packet {
    pub(crate) kind: Kind,
    pub(crate) connection_id: u16,
    pub(crate) timestamp_us: u32,
    pub(crate) timestamp_diff_us: u32,
    pub(crate) wnd_size: u32,
    pub(crate) seq_nr: u16,
    pub(crate) ack_nr: u16,
    pub(crate) sack: Vec<u8>,
    pub(crate) payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub(crate) enum PacketError {
    #[error("packet shorter than header")]
    TooShort,
    #[error("packet larger than maximum size")]
    TooLong,
    #[error("unsupported uTP version {0}")]
    UnsupportedVersion(u8),
    #[error("unknown packet kind {0}")]
    UnknownKind(u8),
    #[error("truncated extension header or body")]
    TruncatedExtension,
    #[error("too many extensions")]
    TooManyExtensions,
    #[error("malformed selective acknowledgement")]
    MalformedSack,
    #[error("data packet has empty payload")]
    EmptyData,
    #[error("control packet carries unexpected payload")]
    UnexpectedPayload,
}

impl Packet {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, PacketError> {
        if bytes.len() < HEADER_LEN {
            return Err(PacketError::TooShort);
        }

        if bytes.len() > MAX_PACKET_SIZE {
            return Err(PacketError::TooLong);
        }

        let version = bytes[0] & 0x0f;

        if version != VERSION {
            return Err(PacketError::UnsupportedVersion(version));
        }

        let kind = match bytes[0] >> 4 {
            0 => Kind::Data,
            1 => Kind::Fin,
            2 => Kind::State,
            3 => Kind::Reset,
            4 => Kind::Syn,
            other => return Err(PacketError::UnknownKind(other)),
        };

        let mut ext = bytes[1];
        let connection_id = u16::from_be_bytes([bytes[2], bytes[3]]);
        let timestamp_us = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let timestamp_diff_us = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let wnd_size = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let seq_nr = u16::from_be_bytes([bytes[16], bytes[17]]);
        let ack_nr = u16::from_be_bytes([bytes[18], bytes[19]]);

        let mut pos = HEADER_LEN;
        let mut ext_count = 0;
        let mut sack = Vec::new();

        while ext != EXT_NONE {
            if ext_count >= MAX_EXTENSIONS {
                return Err(PacketError::TooManyExtensions);
            }

            if pos + 2 > bytes.len() {
                return Err(PacketError::TruncatedExtension);
            }

            let next_ext = bytes[pos];
            let len = usize::from(bytes[pos + 1]);

            pos += 2;

            if pos + len > bytes.len() {
                return Err(PacketError::TruncatedExtension);
            }

            if ext == EXT_SACK {
                if len == 0 || !len.is_multiple_of(4) || len > MAX_SACK_BYTES || !sack.is_empty() {
                    return Err(PacketError::MalformedSack);
                }

                sack.extend_from_slice(&bytes[pos..pos + len]);
            }

            pos += len;
            ext = next_ext;
            ext_count += 1;
        }

        let payload = bytes[pos..].to_vec();

        match kind {
            Kind::Data if payload.is_empty() => return Err(PacketError::EmptyData),

            Kind::Syn | Kind::State | Kind::Reset | Kind::Fin if !payload.is_empty() => {
                return Err(PacketError::UnexpectedPayload);
            }

            _ => {}
        }

        Ok(Self {
            kind,
            connection_id,
            timestamp_us,
            timestamp_diff_us,
            wnd_size,
            seq_nr,
            ack_nr,
            sack,
            payload,
        })
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let sack_ext_len = if self.sack.is_empty() {
            0
        } else {
            2 + self.sack.len()
        };
        let mut out = Vec::with_capacity(HEADER_LEN + sack_ext_len + self.payload.len());

        out.push(((self.kind as u8) << 4) | VERSION);
        out.push(if self.sack.is_empty() {
            EXT_NONE
        } else {
            EXT_SACK
        });
        out.extend_from_slice(&self.connection_id.to_be_bytes());
        out.extend_from_slice(&self.timestamp_us.to_be_bytes());
        out.extend_from_slice(&self.timestamp_diff_us.to_be_bytes());
        out.extend_from_slice(&self.wnd_size.to_be_bytes());
        out.extend_from_slice(&self.seq_nr.to_be_bytes());
        out.extend_from_slice(&self.ack_nr.to_be_bytes());

        if !self.sack.is_empty() {
            out.push(EXT_NONE);
            out.push(self.sack.len() as u8);
            out.extend_from_slice(&self.sack);
        }

        out.extend_from_slice(&self.payload);
        out
    }

    pub(crate) fn encoded_len(&self) -> usize {
        let sack_ext_len = if self.sack.is_empty() {
            0
        } else {
            2 + self.sack.len()
        };

        HEADER_LEN + sack_ext_len + self.payload.len()
    }
}
