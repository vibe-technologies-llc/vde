use std::{
    env, io,
    os::unix::process::CommandExt,
    process::Command,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
};

use vde_programs::Mimes;
use vde_status::{Heeded, Tidings};
use vde_toolkit::Started;

use crate::{
    behind::PROGRAM,
    fetches::{host_of, name_in},
    opening::TOKEN,
    words,
};

const DOWNLOAD: &str = "download";

enum Heard {
    Another(String),
    Heeded(String, Heeded),
}

pub fn offers(link: String) {
    const OFFERS: &str = "vde-fetch-offers";

    let (says, heard) = channel();

    match Started::as_the_only(OFFERS, &link) {
        Ok(Started::Already) => return,

        Ok(Started::Alone(alone)) => {
            let says = says.clone();

            alone.hears(move |again| says.send(Heard::Another(again.said)).is_ok());
        }

        Err(error) => {
            eprintln!("{PROGRAM}: nobody knows whether a link is offered already: {error}");
        }
    }

    let mimes = Arc::new(Mimes::load());
    let mut open = 1;

    shows(link, &mimes, &says);

    while open > 0
        && let Ok(heard) = heard.recv()
    {
        match heard {
            Heard::Another(link) => {
                open += 1;
                shows(link, &mimes, &says);
            }

            Heard::Heeded(link, heeded) => {
                open -= 1;

                if let Heeded::Pressed { token } | Heeded::Answered { token, .. } = heeded
                    && let Err(error) = begins(&link, token)
                {
                    eprintln!("{PROGRAM}: the window did not open: {error}");
                }
            }
        }
    }
}

fn shows(link: String, mimes: &Mimes, says: &Sender<Heard>) {
    let says = says.clone();
    let answers = vec![(DOWNLOAD, words::download().to_owned())];

    tidings_of(&link, mimes).told_with_answers(PROGRAM, answers, move |heeded| {
        let _ = says.send(Heard::Heeded(link, heeded));
    });
}

fn tidings_of(link: &str, mimes: &Mimes) -> Tidings {
    let (title, host) = (name_in(link), host_of(link));
    let icon = mimes
        .of_a_name(&title)
        .and_then(|kind| mimes.icons_of(kind).into_iter().next());

    Tidings {
        program: words::app_name().to_owned(),
        icon: icon.unwrap_or_else(|| PROGRAM.to_owned()),
        title,
        body: if host.is_empty() {
            words::torrent().to_owned()
        } else {
            host.to_owned()
        },
        does: words::download().to_owned(),
        ..Tidings::default()
    }
}

fn begins(link: &str, token: Option<String>) -> io::Result<()> {
    let mut window = Command::new(env::current_exe()?)
        .arg(link)
        .env_remove(TOKEN)
        .envs(token.map(|token| (TOKEN, token)))
        .process_group(0)
        .spawn()?;

    thread::spawn(move || window.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use vde_programs::Mimes;

    use super::tidings_of;

    #[test]
    fn what_is_offered_is_told_by_its_name_and_where_it_comes_from() {
        let mimes = Mimes::default();
        let file = tidings_of("https://mirror.example/26.12/kestrel%20live.iso", &mimes);
        let magnet = tidings_of("magnet:?xt=urn:btih:00&dn=Open+Harbour%20Atlas", &mimes);

        assert_eq!(
            (file.title.as_str(), file.body.as_str()),
            ("kestrel live.iso", "mirror.example")
        );
        assert_eq!(
            (magnet.title.as_str(), magnet.body.as_str()),
            ("Open Harbour Atlas", "Torrent")
        );
    }
}
