use serde::{Deserialize, Serialize};

use crate::known;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionPart {
    Panel,
    Launcher,
    Wallpaper,
    Notifications,
    Clipboard,
    Keyring,
    DriveHealth,
    Phones,
    X11,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Session {
    #[serde(deserialize_with = "known::each_once")]
    pub without: Vec<SessionPart>,
    pub closes_an_app_for_memory: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            without: Vec::new(),
            closes_an_app_for_memory: true,
        }
    }
}

impl SessionPart {
    pub const ALL: [Self; 9] = [
        Self::Panel,
        Self::Launcher,
        Self::Wallpaper,
        Self::Notifications,
        Self::Clipboard,
        Self::Keyring,
        Self::DriveHealth,
        Self::Phones,
        Self::X11,
    ];
}

impl Session {
    pub fn begins(&self, part: SessionPart) -> bool {
        self.is_needed(part) || !self.without.contains(&part)
    }

    pub fn is_needed(&self, part: SessionPart) -> bool {
        part == SessionPart::Launcher && self.without.contains(&SessionPart::Panel)
    }

    pub fn turn(&mut self, part: SessionPart) {
        if self.without.contains(&part) {
            self.without.retain(|left| *left != part);
        } else {
            self.without.push(part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Session, SessionPart};
    use crate::understood::understood;

    #[test]
    fn a_part_that_is_turned_off_does_not_begin_and_one_way_to_open_apps_always_does() {
        let mut session = Session::default();

        assert!(
            SessionPart::ALL
                .into_iter()
                .all(|part| session.begins(part))
        );

        session.turn(SessionPart::Launcher);

        assert!(!session.begins(SessionPart::Launcher));

        session.turn(SessionPart::Panel);

        assert!(!session.begins(SessionPart::Panel));
        assert!(session.begins(SessionPart::Launcher));
        assert!(session.is_needed(SessionPart::Launcher));

        session.turn(SessionPart::Panel);
        session.turn(SessionPart::Launcher);

        assert_eq!(session, Session::default());
    }

    #[test]
    fn what_can_never_be_turned_off_is_no_part_that_can_be_named() {
        let (settings, skipped) = understood::<crate::Settings>(
            "[session]\nwithout = [\"lock\", \"clipboard\", \"consent\", \"compositor\", 7]\n",
        )
        .unwrap();

        assert_eq!(settings.session.without, [SessionPart::Clipboard]);
        assert_eq!(skipped.len(), 4);

        let (settings, _) =
            understood::<crate::Settings>("[session]\nwithout = \"everything\"\n").unwrap();

        assert_eq!(settings.session, Session::default());
    }
}
