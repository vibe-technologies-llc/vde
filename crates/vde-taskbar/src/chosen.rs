use vde_config::Part;

const ITEM: &str = "part:";

pub fn key_of(part: Part) -> String {
    format!("{ITEM}{part}")
}

pub fn part_called(key: &str) -> Option<Part> {
    Part::called(key.strip_prefix(ITEM)?)
}

#[cfg(test)]
mod tests {
    use vde_config::Part;

    use super::{key_of, part_called};

    #[test]
    fn an_item_is_known_again_by_its_key() {
        let parts =
            Part::IN_ORDER
                .into_iter()
                .chain([Part::Spacer(3), Part::Separator(2), Part::Own(7)]);

        for part in parts {
            assert_eq!(part_called(&key_of(part)), Some(part));
        }

        assert_eq!(part_called("part:nothing"), None);
        assert_eq!(part_called("heron"), None);
    }
}
