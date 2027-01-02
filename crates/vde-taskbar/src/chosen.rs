use std::fmt;

use vde_config::Part;

const ITEM: &str = "part:";
const APP: &str = "app:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    Item(Part),
    App(String),
}

impl Chosen {
    pub fn called(key: &str) -> Option<Self> {
        key.strip_prefix(ITEM).map_or_else(
            || key.strip_prefix(APP).map(|app| Self::App(app.to_owned())),
            |item| Part::called(item).map(Self::Item),
        )
    }
}

impl fmt::Display for Chosen {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Item(part) => write!(formatter, "{ITEM}{part}"),
            Self::App(program) => write!(formatter, "{APP}{program}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Part;

    use super::Chosen;

    #[test]
    fn what_is_chosen_is_known_again_by_its_key() {
        let parts = Part::IN_ORDER
            .into_iter()
            .chain([Part::Spacer(3), Part::Separator(2), Part::Own(7)])
            .map(Chosen::Item);

        for chosen in parts.chain([Chosen::App("heron: the browser".to_owned())]) {
            assert_eq!(Chosen::called(&chosen.to_string()), Some(chosen));
        }

        assert_eq!(Chosen::called("part:nothing"), None);
        assert_eq!(Chosen::called("heron"), None);
    }
}
