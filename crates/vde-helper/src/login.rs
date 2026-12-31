use vde_password::{lets_log_in_by_themselves, person_named};

#[derive(Debug, thiserror::Error)]
pub enum Unchanged {
    #[error("nobody here is called {name}")]
    Nobody { name: String },
    #[error(transparent)]
    Password(#[from] vde_password::Error),
}

pub fn by_itself(name: Option<String>) -> Result<(), Unchanged> {
    let person = name
        .map(|name| person_named(&name)?.ok_or(Unchanged::Nobody { name }))
        .transpose()?;

    lets_log_in_by_themselves(person.as_ref())?;
    Ok(())
}
