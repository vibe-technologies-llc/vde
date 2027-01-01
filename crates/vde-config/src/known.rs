use serde::{
    Deserialize, Deserializer,
    de::{IntoDeserializer, value},
};

pub fn each_once<'de, D, Known>(deserializer: D) -> Result<Vec<Known>, D::Error>
where
    D: Deserializer<'de>,
    Known: for<'name> Deserialize<'name> + PartialEq,
{
    let mut known: Vec<Known> = Vec::new();

    for name in Vec::<String>::deserialize(deserializer)? {
        let told: Result<Known, value::Error> = Known::deserialize(name.into_deserializer());

        if let Ok(one) = told
            && !known.contains(&one)
        {
            known.push(one);
        }
    }

    Ok(known)
}
