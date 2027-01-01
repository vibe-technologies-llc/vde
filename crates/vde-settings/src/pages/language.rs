use vde_words::Language;

use crate::{sheet::Sheet, words};

pub fn fill(sheet: &mut Sheet) {
    if !Language::CAN_BE_CHOSEN {
        return;
    }

    let languages = [(words::language_as_the_system().to_owned(), None)]
        .into_iter()
        .chain(
            Language::OFFERED
                .into_iter()
                .map(|language| (language.own_name().to_owned(), Some(language))),
        )
        .collect();
    let spoken = sheet.drops(
        words::language_of_vde(),
        words::language_about(),
        languages,
        |settings| &mut settings.language,
    );

    sheet.group("", vec![spoken]);
}
