use serde::{Deserialize, Deserializer};

pub fn each_once<'de, D, Known>(deserializer: D) -> Result<Vec<Known>, D::Error>
where
    D: Deserializer<'de>,
    Known: Deserialize<'de> + PartialEq,
{
    let mut known: Vec<Known> = Vec::new();

    for one in Vec::<Known>::deserialize(deserializer)? {
        if !known.contains(&one) {
            known.push(one);
        }
    }

    Ok(known)
}
