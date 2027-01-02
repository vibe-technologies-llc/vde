use std::fmt;

use snow::TransportState;
use thiserror::Error;

pub const LENGTH: usize = 2;
pub const TAG: usize = 16;
pub const LONGEST_RECORD: usize = u16::MAX as usize;
pub const MOST_IN_A_RECORD: usize = LONGEST_RECORD - TAG;

const RECORDS_OF_A_KEY: u64 = 1 << 16;

pub struct Sealed {
    state: TransportState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Broken {
    #[error("a record was changed, came twice or came out of its turn")]
    NotTheirs,
    #[error("a record is longer than one may be")]
    TooLong,
}

impl Sealed {
    pub(crate) const fn new(state: TransportState) -> Self {
        Self { state }
    }

    pub fn seal(&mut self, plain: &[u8], out: &mut Vec<u8>) -> Result<(), Broken> {
        if plain.len() > MOST_IN_A_RECORD {
            return Err(Broken::TooLong);
        }

        let begins = out.len();
        let length = plain.len() + TAG;

        out.resize(begins + LENGTH + length, 0);
        out[begins..begins + LENGTH].copy_from_slice(&(length as u16).to_be_bytes());
        self.state
            .write_message(plain, &mut out[begins + LENGTH..])
            .map_err(|_| Broken::TooLong)?;

        if self.state.sending_nonce().is_multiple_of(RECORDS_OF_A_KEY) {
            self.state.rekey_outgoing();
        }

        Ok(())
    }

    pub fn open<'a>(
        &mut self,
        record: &[u8],
        plain: &'a mut [u8; LONGEST_RECORD],
    ) -> Result<&'a [u8], Broken> {
        let length = self
            .state
            .read_message(record, plain)
            .map_err(|_| Broken::NotTheirs)?;

        if self
            .state
            .receiving_nonce()
            .is_multiple_of(RECORDS_OF_A_KEY)
        {
            self.state.rekey_incoming();
        }

        Ok(&plain[..length])
    }
}

impl fmt::Debug for Sealed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Sealed(…)")
    }
}

pub fn first_record(bytes: &[u8]) -> Option<(&[u8], usize)> {
    let (length, rest) = bytes.split_first_chunk::<LENGTH>()?;
    let length = usize::from(u16::from_be_bytes(*length));

    rest.get(..length).map(|record| (record, LENGTH + length))
}

#[cfg(test)]
mod tests {
    use super::{Broken, LENGTH, LONGEST_RECORD, MOST_IN_A_RECORD, Sealed, first_record};
    use crate::shake::tests::line;

    fn sealed(from: &mut Sealed, plain: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();

        from.seal(plain, &mut out).unwrap();
        out
    }

    #[test]
    fn what_one_side_seals_the_other_opens_in_both_directions() {
        let (mut phone, mut computer) = line();
        let mut plain = [0; LONGEST_RECORD];

        for length in [0, 1, 1000, MOST_IN_A_RECORD] {
            let said = vec![7; length];

            let to_computer = sealed(&mut phone, &said);
            let to_phone = sealed(&mut computer, &said);

            let (record, whole) = first_record(&to_computer).unwrap();

            assert_eq!(whole, to_computer.len());
            assert_eq!(computer.open(record, &mut plain), Ok(&said[..]));
            assert_eq!(phone.open(&to_phone[LENGTH..], &mut plain), Ok(&said[..]));
        }

        assert_eq!(
            phone.seal(&vec![0; MOST_IN_A_RECORD + 1], &mut Vec::new()),
            Err(Broken::TooLong)
        );
    }

    #[test]
    fn a_record_that_comes_twice_out_of_turn_or_from_its_own_sender_is_refused() {
        let mut plain = [0; LONGEST_RECORD];

        let (mut phone, mut computer) = line();
        let first = sealed(&mut phone, b"first");

        assert!(computer.open(&first[LENGTH..], &mut plain).is_ok());
        assert_eq!(
            computer.open(&first[LENGTH..], &mut plain),
            Err(Broken::NotTheirs)
        );

        let (mut phone, mut computer) = line();

        sealed(&mut phone, b"first");

        let second = sealed(&mut phone, b"second");

        assert_eq!(
            computer.open(&second[LENGTH..], &mut plain),
            Err(Broken::NotTheirs)
        );

        let (mut phone, _) = line();
        let own = sealed(&mut phone, b"own");

        assert_eq!(
            phone.open(&own[LENGTH..], &mut plain),
            Err(Broken::NotTheirs)
        );
    }

    #[test]
    fn every_byte_that_is_spoilt_or_missing_is_noticed() {
        let mut plain = [0; LONGEST_RECORD];

        for at in 0..b"said".len() + 16 {
            let (mut phone, mut computer) = line();
            let mut record = sealed(&mut phone, b"said");

            record[LENGTH + at] ^= 1;

            assert_eq!(
                computer.open(&record[LENGTH..], &mut plain),
                Err(Broken::NotTheirs)
            );

            let (mut phone, mut computer) = line();
            let record = sealed(&mut phone, b"said");

            assert_eq!(
                computer.open(&record[LENGTH..LENGTH + at], &mut plain),
                Err(Broken::NotTheirs)
            );
        }
    }

    #[test]
    fn the_key_changes_on_both_sides_at_once() {
        let (mut phone, mut computer) = line();
        let mut plain = [0; LONGEST_RECORD];
        let mut record = Vec::new();

        for count in 0..super::RECORDS_OF_A_KEY * 2 + 3 {
            record.clear();
            phone.seal(&count.to_le_bytes(), &mut record).unwrap();

            assert_eq!(
                computer.open(&record[LENGTH..], &mut plain),
                Ok(&count.to_le_bytes()[..])
            );
        }
    }

    #[test]
    fn a_record_is_cut_from_the_stream_only_once_it_is_whole() {
        assert_eq!(first_record(&[]), None);
        assert_eq!(first_record(&[0]), None);
        assert_eq!(first_record(&[0, 2, 9]), None);
        assert_eq!(first_record(&[0, 2, 9, 9, 7]), Some((&[9, 9][..], 4)));
        assert_eq!(first_record(&[0, 0]), Some((&[][..], 2)));
    }
}
