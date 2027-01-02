use std::{
    io::{self, Write},
    sync::mpsc::channel,
};

use rustix::process::{Signal, set_parent_process_death_signal};
use vde_greet::FingerNews;
use vde_status::{Fprint, Scan, Slip, Touched, Wink};

use crate::error::{Error, Result};

pub fn are_read_for(person: &str) -> Result<()> {
    set_parent_process_death_signal(Some(Signal::KILL)).map_err(|errno| Error::Unbound {
        source: errno.into(),
    })?;

    told_to(
        &Fprint::of_the_system().for_the_person(person),
        &mut io::stdout(),
    )
}

fn told_to(door: &Fprint, asker: &mut impl Write) -> Result<()> {
    let (tells, told) = channel();

    let _watching = door.watched(move |wink| {
        if let Wink::Stands(touched) = wink {
            let _ = tells.send(news_of(touched));
        }
    });

    for news in told {
        asker
            .write_all(&[news.letter()])
            .and_then(|()| asker.flush())
            .map_err(|source| Error::AskerIsGone { source })?;

        if matches!(news, FingerNews::Matched | FingerNews::GivenUp) {
            break;
        }
    }

    Ok(())
}

const fn news_of(touched: Touched) -> FingerNews {
    match touched {
        Touched::Silent => FingerNews::Silent,
        Touched::Listening(Scan::Press) => FingerNews::Press,
        Touched::Listening(Scan::Swipe) => FingerNews::Swipe,
        Touched::Slipped(Slip::Unread) => FingerNews::Unread,
        Touched::Slipped(Slip::TooShort) => FingerNews::TooShort,
        Touched::Slipped(Slip::NotCentred) => FingerNews::NotCentred,
        Touched::Slipped(Slip::StillThere) => FingerNews::StillThere,
        Touched::NotThatOne => FingerNews::NotThatOne,
        Touched::GivenUp => FingerNews::GivenUp,
        Touched::Matched => FingerNews::Matched,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{self, Read, Write},
        os::unix::net::UnixStream,
        thread,
    };

    use vde_status::StandIn;

    use super::told_to;

    fn heard(asker: &mut UnixStream) -> char {
        let mut letter = [0];

        asker.read_exact(&mut letter).unwrap();
        char::from(letter[0])
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn what_the_reader_sees_of_the_person_who_was_named_is_told_in_letters_until_it_matches() {
        let fprintd = StandIn::new("seats-fingers");
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let door = fprintd.door().for_the_person("ada");

        let reading = thread::spawn(move || told_to(&door, &mut io::BufWriter::new(ours)));

        assert_eq!(heard(&mut theirs), 'p');

        fprintd.touches("verify-no-match");

        assert_eq!(heard(&mut theirs), 'n');

        fprintd.touches("verify-match");

        assert_eq!(heard(&mut theirs), 'm');

        reading.join().unwrap().unwrap();

        assert!(fprintd.calls().contains(&"Claim(ada)".to_owned()));
        assert_eq!(theirs.read(&mut [0]).unwrap(), 0);
        assert!(theirs.write_all(&[0]).is_err());
    }
}
