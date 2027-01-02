pub(crate) fn program_of(told: Option<&str>, id: &[u8; 20]) -> String {
    const LONGEST: usize = 40;

    told.map(without_its_version)
        .filter(|name| !name.is_empty())
        .or_else(|| by_its_letters(id).map(str::to_owned))
        .unwrap_or_default()
        .chars()
        .take(LONGEST)
        .collect()
}

fn without_its_version(told: &str) -> String {
    let is_a_version = |word: &str| {
        word.trim_start_matches(['v', '('])
            .starts_with(|first: char| first.is_ascii_digit())
    };

    told.split('/')
        .next()
        .unwrap_or_default()
        .split(|letter: char| letter.is_whitespace() || letter.is_control())
        .filter(|word| !word.is_empty())
        .take_while(|word| !is_a_version(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn by_its_letters(id: &[u8; 20]) -> Option<&'static str> {
    const KNOWN: [(&[u8; 2], &str); 15] = [
        (b"AZ", "Vuze"),
        (b"A2", "aria2"),
        (b"BC", "BitComet"),
        (b"BT", "BitTorrent"),
        (b"BI", "BiglyBT"),
        (b"DE", "Deluge"),
        (b"KT", "KTorrent"),
        (b"LT", "libtorrent"),
        (b"lt", "rTorrent"),
        (b"TR", "Transmission"),
        (b"UM", "µTorrent"),
        (b"UT", "µTorrent"),
        (b"VF", "Downloads"),
        (b"WW", "WebTorrent"),
        (b"qB", "qBittorrent"),
    ];

    if id[0] != b'-' {
        return None;
    }

    KNOWN
        .into_iter()
        .find(|(letters, _)| letters[..] == id[1..3])
        .map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::program_of;

    #[test]
    fn a_peer_is_told_by_the_name_of_its_program_without_the_version() {
        let nobody = [0; 20];

        for (told, name) in [
            ("qBittorrent/5.1.0", "qBittorrent"),
            ("Transmission 4.0.6", "Transmission"),
            ("µTorrent 3.5.5", "µTorrent"),
            ("Free Download Manager v6", "Free Download Manager"),
            ("Deluge\u{7}\n 2.1", "Deluge"),
        ] {
            assert_eq!(program_of(Some(told), &nobody), name);
        }

        assert_eq!(program_of(Some(&"a".repeat(900)), &nobody).len(), 40);
    }

    #[test]
    fn a_peer_that_tells_no_name_is_known_by_its_id() {
        assert_eq!(program_of(None, b"-TR4060-abcdefghijkl"), "Transmission");
        assert_eq!(
            program_of(Some("5.0"), b"-qB5100-abcdefghijkl"),
            "qBittorrent"
        );
        assert_eq!(program_of(None, b"abcdefghijklmnopqrst"), "");
    }
}
