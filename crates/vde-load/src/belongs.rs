#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Belongs {
    Program {
        id: String,
        group: String,
    },
    Service(String),
    System(String),
    #[default]
    Loose,
}

impl Belongs {
    pub fn of_a_group(path: &str) -> Self {
        Self::told_by(&format!("0::{path}"))
    }

    pub(crate) fn told_by(groups: &str) -> Self {
        let Some(path) = groups.lines().find_map(|line| line.strip_prefix("0::")) else {
            return Self::Loose;
        };
        let units: Vec<&str> = path.split('/').filter(|unit| !unit.is_empty()).collect();
        let is_of_a_person = units
            .iter()
            .any(|unit| unit.starts_with("user@") && unit.ends_with(".service"));

        for (at, unit) in units.iter().enumerate().rev() {
            if let Some(id) = program_in(unit) {
                return Self::Program {
                    id,
                    group: format!("/{}", units[..=at].join("/")),
                };
            }

            let is_the_manager = unit.starts_with("user@") || *unit == "init.scope";

            if unit.ends_with(".service") && !is_the_manager {
                let unit = unescaped(unit);

                return if is_of_a_person {
                    Self::Service(unit)
                } else {
                    Self::System(unit)
                };
            }
        }

        Self::Loose
    }
}

fn program_in(unit: &str) -> Option<String> {
    let told = unit.strip_prefix("app-")?;
    let named = if let Some(scope) = told.strip_suffix(".scope") {
        scope.rsplit_once('-')?.0
    } else {
        let service = told.strip_suffix(".service")?;

        service.split_once('@').map_or(service, |(named, _)| named)
    };
    let id = named.split_once('-').map_or(named, |(_, id)| id);

    (!id.is_empty()).then(|| unescaped(id))
}

fn unescaped(unit: &str) -> String {
    let mut bytes = Vec::with_capacity(unit.len());
    let mut rest = unit.as_bytes();

    while let Some((&first, after)) = rest.split_first() {
        let escaped = after
            .strip_prefix(b"x")
            .filter(|_| first == b'\\')
            .and_then(|after| after.split_at_checked(2))
            .and_then(|(digits, after)| {
                let digits = str::from_utf8(digits).ok()?;

                Some((u8::from_str_radix(digits, 16).ok()?, after))
            });

        let (byte, after) = escaped.unwrap_or((first, after));

        bytes.push(byte);
        rest = after;
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::Belongs;

    fn program(id: &str, group: &str) -> Belongs {
        Belongs::Program {
            id: id.to_owned(),
            group: group.to_owned(),
        }
    }

    #[test]
    fn a_program_is_known_by_the_scope_or_the_service_it_was_begun_in() {
        const OF_THE_PERSON: &str = "/user.slice/user-1000.slice/user@1000.service/app.slice";

        for (unit, id) in [
            (r"app-VDE-vde\x2dfiles-1f3a.scope", "vde-files"),
            (
                "app-flatpak-org.example.Mail-4711.scope",
                "org.example.Mail",
            ),
            ("app-org.example.Terminal-99.scope", "org.example.Terminal"),
            (
                r"app-org.example.Sync@autostart.service",
                "org.example.Sync",
            ),
            ("app-gnome-org.example.Notes@2.service", "org.example.Notes"),
        ] {
            let group = format!("{OF_THE_PERSON}/{unit}");

            assert_eq!(
                Belongs::told_by(&format!("1:net_cls:/\n0::{group}\n")),
                program(id, &group)
            );
            assert_eq!(
                Belongs::told_by(&format!("0::{group}/tab.slice/one\n")),
                program(id, &group)
            );
        }
    }

    #[test]
    fn a_service_of_the_person_is_told_from_one_of_the_system_and_from_what_is_in_none() {
        for (groups, belongs) in [
            (
                "0::/user.slice/user-1000.slice/user@1000.service/session.slice/pipewire.service\n",
                Belongs::Service("pipewire.service".to_owned()),
            ),
            (
                "0::/system.slice/NetworkManager.service\n",
                Belongs::System("NetworkManager.service".to_owned()),
            ),
            (
                "0::/user.slice/user-1000.slice/user@1000.service/init.scope\n",
                Belongs::Loose,
            ),
            (
                "0::/user.slice/user-1000.slice/session-2.scope\n",
                Belongs::Loose,
            ),
            ("0::/\n", Belongs::Loose),
            ("", Belongs::Loose),
        ] {
            assert_eq!(Belongs::told_by(groups), belongs, "{groups}");
        }
    }
}
