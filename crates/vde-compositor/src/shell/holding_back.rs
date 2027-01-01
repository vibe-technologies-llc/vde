use super::Shell;

impl Shell {
    pub(super) fn is_out_of_reach(&self) -> bool {
        self.is_locked() || self.is_asleep()
    }

    pub(super) fn is_a_question_asked(&self) -> bool {
        let hides_its_keys = self
            .parts
            .iter()
            .any(|part| part.is_shown && part.hides_its_keys);

        hides_its_keys || self.is_asking()
    }

    pub(super) fn is_a_secret_typed(&self) -> bool {
        let hides_its_keys = self.typed_into().is_some_and(|typed_into| {
            let root = self.root_of(typed_into);

            self.parts
                .iter()
                .any(|part| part.surface == root && part.hides_its_keys)
        });

        hides_its_keys || self.is_a_secret_field_written_into()
    }

    pub(super) fn is_shut_to_remotes(&self) -> bool {
        self.is_out_of_reach() || self.are_all_screens_at_rest() || self.is_a_question_asked()
    }
}
