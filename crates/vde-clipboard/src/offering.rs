use std::thread;

use vde_toolkit::config::Clipboard;

use crate::{kept::Heard, kind::MAGNET};

const LOADED: &str = "vde-fetch";

pub fn offers_to_download(heard: &Heard, settings: &Clipboard) {
    let Some(link) = offered(heard, settings) else {
        return;
    };

    thread::spawn(move || {
        if let Err(error) = vde_programs::offer_the_download(&link) {
            eprintln!("vde-clipboard: the download is not offered: {error}");
        }
    });
}

fn offered(heard: &Heard, settings: &Clipboard) -> Option<String> {
    let Heard::Copied(kept) = heard else {
        return None;
    };
    let is_from_there = kept.program.as_deref() == Some(LOADED);

    if !settings.offers_downloads || is_from_there {
        return None;
    }

    kept.what.link().filter(|link| leads_to_a_file(link))
}

fn leads_to_a_file(link: &str) -> bool {
    const ENDINGS: [&str; 43] = [
        "7z", "aac", "apk", "appimage", "avi", "bin", "bz2", "deb", "dmg", "epub", "exe", "flac",
        "flatpak", "gz", "img", "iso", "jar", "m4a", "m4v", "meta4", "metalink", "mkv", "mov",
        "mp3", "mp4", "mpg", "msi", "ogg", "opus", "pdf", "qcow2", "rar", "rpm", "run", "snap",
        "tar", "tgz", "torrent", "wav", "webm", "xz", "zip", "zst",
    ];

    if link.starts_with(MAGNET) {
        return true;
    }

    link.split_once("://")
        .and_then(|(_, rest)| rest.split(['?', '#']).next()?.split_once('/'))
        .and_then(|(_, path)| path.rsplit('/').next()?.rsplit_once('.'))
        .is_some_and(|(name, ending)| {
            !name.is_empty()
                && ENDINGS
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(ending))
        })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_toolkit::{config::Clipboard, wayland::News};

    use super::{leads_to_a_file, offered};
    use crate::{kept::Heard, kind::written_down};

    const ISO: &str = "https://mirror.example/26.12/kestrel.iso";

    fn heard(text: &str, made_in: Option<&str>) -> Heard {
        Heard::of(
            News::Copied(Arc::new(written_down(text))),
            made_in.map(str::to_owned),
        )
    }

    fn wanted() -> Clipboard {
        Clipboard {
            offers_downloads: true,
            ..Clipboard::default()
        }
    }

    #[test]
    fn a_copied_link_is_offered_only_to_who_turned_it_on() {
        assert_eq!(offered(&heard(ISO, None), &Clipboard::default()), None);
        assert_eq!(offered(&heard(ISO, None), &wanted()), Some(ISO.to_owned()));
    }

    #[test]
    fn a_link_copied_out_of_the_list_of_downloads_is_not_offered_again() {
        assert_eq!(offered(&heard(ISO, Some("vde-fetch")), &wanted()), None);
        assert!(offered(&heard(ISO, Some("firefox")), &wanted()).is_some());
    }

    #[test]
    fn a_magnet_link_is_a_link_and_is_kept_as_it_was_written() {
        let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Atlas";

        assert_eq!(
            offered(&heard(magnet, None), &wanted()),
            Some(magnet.to_owned())
        );
    }

    #[test]
    fn only_what_ends_like_a_file_is_taken_for_one() {
        for link in [
            ISO,
            "https://a.example/Film.MKV?token=1#t",
            "http://a.example/b.torrent",
        ] {
            assert!(leads_to_a_file(link), "{link}");
        }

        for link in [
            "https://a.example",
            "https://a.zip",
            "https://a.example/news/today",
            "https://a.example/index.html",
            "https://a.example/search?q=a.zip",
            "https://a.example/.zip",
        ] {
            assert!(!leads_to_a_file(link), "{link}");
        }

        assert_eq!(offered(&heard("see kestrel.iso", None), &wanted()), None);
    }
}
