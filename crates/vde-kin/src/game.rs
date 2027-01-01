use std::fs;

pub fn was_begun_as_a_game(process: u32) -> bool {
    fs::read(format!("/proc/{process}/environ")).is_ok_and(|told| is_told_of_a_game(&told))
}

fn is_told_of_a_game(told: &[u8]) -> bool {
    const SAID_BY_LAUNCHERS: [&[u8]; 5] = [
        b"SteamAppId",
        b"SteamGameId",
        b"UMU_ID",
        b"HEROIC_APP_NAME",
        b"LUTRIS_GAME_UUID",
    ];

    told.split(|byte| *byte == 0).any(|line| {
        let mut parts = line.splitn(2, |byte| *byte == b'=');

        let is_known = parts
            .next()
            .is_some_and(|name| SAID_BY_LAUNCHERS.contains(&name));

        is_known
            && parts
                .next()
                .is_some_and(|value| !matches!(value, b"" | b"0"))
    })
}

#[cfg(test)]
mod tests {
    use super::is_told_of_a_game;

    #[test]
    fn what_a_launcher_of_games_began_is_a_game_and_the_launcher_is_none() {
        assert!(is_told_of_a_game(b"LANG=C\0SteamAppId=730\0HOME=/"));
        assert!(is_told_of_a_game(b"LUTRIS_GAME_UUID=1-2\0"));

        assert!(!is_told_of_a_game(b"SteamUser=somebody\0SteamAppId=0\0"));
        assert!(!is_told_of_a_game(b"SteamAppId=\0MySteamAppId=730"));
        assert!(!is_told_of_a_game(b""));
    }
}
