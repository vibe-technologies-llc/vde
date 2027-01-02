use std::io::{Read, Write};

use serde::{Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use crate::error::{Error, Result};

pub const LONGEST: usize = 64 * 1024;
const LENGTH: usize = size_of::<u32>();

#[derive(Debug)]
pub struct Wire<S>(S);

impl<S: Read + Write> Wire<S> {
    pub const fn over(stream: S) -> Self {
        Self(stream)
    }

    pub const fn stream(&self) -> &S {
        &self.0
    }

    pub fn say(&mut self, message: &impl Serialize) -> Result<()> {
        let mut said = Zeroizing::new(vec![0; LENGTH + LONGEST]);

        let long = postcard::to_slice(message, &mut said[LENGTH..])
            .map_err(|source| Error::Garbled { source })?
            .len();

        said[..LENGTH].copy_from_slice(&(long as u32).to_le_bytes());

        self.0
            .write_all(&said[..LENGTH + long])
            .and_then(|()| self.0.flush())
            .map_err(|source| Error::Broken { source })
    }

    pub fn hear<M: DeserializeOwned>(&mut self) -> Result<M> {
        let mut length = [0; LENGTH];

        self.0
            .read_exact(&mut length)
            .map_err(|source| Error::Broken { source })?;

        let long = u32::from_le_bytes(length) as usize;

        if long > LONGEST {
            return Err(Error::TooLong { long });
        }

        let mut heard = Zeroizing::new(vec![0; long]);

        self.0
            .read_exact(&mut heard)
            .map_err(|source| Error::Broken { source })?;

        postcard::from_bytes(&heard).map_err(|source| Error::Garbled { source })
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Write, os::unix::net::UnixStream, time::Duration};

    use vde_core::Secret;

    use super::{LONGEST, Wire};
    use crate::{
        error::Error,
        message::{Desktop, Guest, Refusal, Reply, Request, Welcome, WithoutAPassword},
    };

    #[test]
    fn what_is_said_at_one_end_is_heard_at_the_other() {
        let (ours, theirs) = UnixStream::pair().unwrap();

        let (mut ours, mut theirs) = (Wire::over(ours), Wire::over(theirs));
        let welcome = Welcome {
            desktops: vec![Desktop {
                id: "plasma".to_owned(),
                name: "Plasma".to_owned(),
                speaks_x11: false,
            }],
            ..Welcome::default()
        };
        let refused = Reply::Refused(Refusal::Wrong {
            again_in: Duration::from_millis(500),
        });

        ours.say(&welcome).unwrap();
        ours.say(&refused).unwrap();
        theirs
            .say(&Request::Answer(Secret::of("pässword")))
            .unwrap();

        assert_eq!(theirs.hear::<Welcome>().unwrap(), welcome);
        assert_eq!(theirs.hear::<Reply>().unwrap(), refused);

        let Request::Answer(typed) = ours.hear().unwrap() else {
            panic!("something else was heard");
        };

        assert_eq!(typed.reveal(), "pässword");
    }

    #[test]
    fn a_crowd_is_cut_to_what_one_message_holds_and_then_a_name_can_be_typed() {
        let (ours, theirs) = UnixStream::pair().unwrap();

        let (mut ours, mut theirs) = (Wire::over(ours), Wire::over(theirs));
        let crowd = |many: usize| Welcome {
            people: (0..many)
                .map(|number| Guest {
                    name: format!("person{number}"),
                    called: "ä".repeat(300),
                    picture: None,
                    desktop: Some("vde".to_owned()),
                    is_signed_in: false,
                    without_a_password: WithoutAPassword::default(),
                })
                .collect(),
            ..Welcome::default()
        };
        let few = crowd(3).that_fits();

        assert_eq!(few.people.len(), 3);
        assert!(!few.takes_a_name);
        assert_eq!(few.people[0].called, format!("{}…", "ä".repeat(80)));

        ours.say(&crowd(5000).that_fits()).unwrap();

        let heard = theirs.hear::<Welcome>().unwrap();

        assert!((300..5000).contains(&heard.people.len()));
        assert_eq!(heard.people[0].name, "person0");
        assert!(heard.takes_a_name);
    }

    #[test]
    fn nobody_is_made_to_wait_for_more_than_a_message_may_be() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let mut ours = Wire::over(ours);

        theirs.write_all(&u32::MAX.to_le_bytes()).unwrap();

        assert!(matches!(
            ours.hear::<Request>(),
            Err(Error::TooLong { long }) if long > LONGEST
        ));
    }

    #[test]
    fn what_is_no_message_is_refused() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let mut ours = Wire::over(ours);

        theirs.write_all(&3_u32.to_le_bytes()).unwrap();
        theirs.write_all(&[200, 1, 2]).unwrap();

        assert!(matches!(ours.hear::<Request>(), Err(Error::Garbled { .. })));
    }
}
