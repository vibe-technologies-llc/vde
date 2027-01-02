use zbus::DBusError as _;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal<'a> {
    pub kind: String,
    pub said: &'a str,
}

impl<'a> Refusal<'a> {
    pub(crate) fn of(error: &'a zbus::Error) -> Option<Self> {
        let (name, said) = match error {
            zbus::Error::MethodError(name, said, _) => (name.as_str().to_owned(), said.as_deref()),
            zbus::Error::FDO(error) => (error.name().as_str().to_owned(), error.description()),
            _ => return None,
        };
        let kind = name.rsplit('.').next().unwrap_or_default().to_owned();

        Some(Self {
            kind,
            said: said.unwrap_or_default().trim(),
        })
    }

    pub(crate) fn is_of_an_absent_service(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "NameHasNoOwner" | "NoReply" | "ServiceUnknown"
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use zbus::{Message, fdo, names::OwnedErrorName};

    use super::Refusal;

    pub(crate) fn refused(name: &str, said: &str) -> zbus::Error {
        let about = Message::method_call("/", "Refused").build(&()).unwrap();
        let name = OwnedErrorName::try_from(name.to_owned()).unwrap();

        let error = zbus::Error::MethodError(name, Some(said.to_owned()), about);

        zbus::Error::from(fdo::Error::from(error))
    }

    #[test]
    fn a_refusal_is_read_alike_whoever_names_it() {
        for (name, kind) in [
            ("org.bluez.Error.Failed", "Failed"),
            ("org.freedesktop.DBus.Error.AccessDenied", "AccessDenied"),
        ] {
            assert_eq!(
                Refusal::of(&refused(name, " no ")),
                Some(Refusal {
                    kind: kind.to_owned(),
                    said: "no"
                })
            );
        }

        assert_eq!(Refusal::of(&zbus::Error::InvalidReply), None);
    }
}
