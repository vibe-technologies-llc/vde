use std::fmt;

use thiserror::Error;
use vde_tether::PublicKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("that is not an id")]
pub struct NotAnId;

macro_rules! ids {
    ($($id:ident $of:ty),* $(,)?) => {
        $(
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub struct $id(pub(crate) $of);

            uniffi::custom_type!($id, String, {
                lower: |id| id.to_string(),
                try_lift: |written| Ok(Self::read(&written)?),
            });

            impl $id {
                pub fn read(written: &str) -> Result<Self, NotAnId> {
                    unspelled(written).map(|bytes| Self(<$of>::new(bytes))).ok_or(NotAnId)
                }
            }

            impl fmt::Display for $id {
                fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    self.0
                        .bytes()
                        .iter()
                        .try_for_each(|byte| write!(formatter, "{byte:02x}"))
                }
            }

            impl From<$of> for $id {
                fn from(id: $of) -> Self {
                    Self(id)
                }
            }

            impl From<$id> for $of {
                fn from(id: $id) -> Self {
                    id.0
                }
            }
        )*
    };
}

ids! {
    ComputerId PublicKey,
    PictureId vde_tether::PictureId,
    TransferId vde_tether::TransferId,
}

fn unspelled<const LENGTH: usize>(written: &str) -> Option<[u8; LENGTH]> {
    let (pairs, []) = written.as_bytes().as_chunks::<2>() else {
        return None;
    };
    let mut bytes = [0; LENGTH];

    if pairs.len() != LENGTH {
        return None;
    }

    for (byte, pair) in bytes.iter_mut().zip(pairs) {
        let [high, low] = pair.map(|letter| char::from(letter).to_digit(16));

        *byte = (high? << 4 | low?) as u8;
    }

    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{NotAnId, TransferId};

    #[test]
    fn an_id_is_read_back_as_it_was_written_and_nothing_else_is_one() {
        let id = TransferId(vde_tether::TransferId::new([0xa7; 16]));
        let written = id.to_string();

        assert_eq!(TransferId::read(&written), Ok(id));

        for wrong in [
            "",
            "a7",
            &written[1..],
            &format!("{written}a7"),
            "żółwżółwżółwżółwżółwżółw",
        ] {
            assert_eq!(TransferId::read(wrong), Err(NotAnId), "{wrong}");
        }
    }
}
