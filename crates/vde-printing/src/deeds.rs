use crate::{
    choices::{Choices, Chosen, Colour, For, Paper, Quality, Sides, Subject, Tray, Worded},
    client::Printing,
    description,
    error::{About, Error},
    found::Address,
    ipp::{Group, Named, Operation, Said},
    limits,
    own::{Own, quoted},
    printers::{COLLECTION, IS_A_CLASS, is_a_name, pieces},
    test_page, text,
};

const IDLE: i32 = 3;
const DRIVERLESS: &str = "everywhere";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPrinter {
    pub name: String,
    pub called: String,
    pub place: String,
    pub address: Address,
}

struct Known {
    name: String,
    is_several: bool,
}

impl Known {
    fn address(&self) -> String {
        let folder = if self.is_several {
            "classes"
        } else {
            "printers"
        };

        format!("ipp://localhost/{folder}/{}", text::encoded(&self.name))
    }
}

pub fn fitting_name(called: &str, taken: &[String]) -> String {
    let is_free = |name: &String| !taken.iter().any(|one| one.eq_ignore_ascii_case(name));

    let mut plain = String::new();

    for letter in called.chars() {
        if plain.len() >= limits::PRINTER_NAME / 2 {
            break;
        }

        if letter.is_alphanumeric() {
            plain.push(letter);
        } else if !plain.is_empty() && !plain.ends_with('_') {
            plain.push('_');
        }
    }

    let plain = match plain.trim_end_matches('_') {
        "" => "Printer".to_owned(),
        plain => plain.to_owned(),
    };

    if is_free(&plain) {
        return plain;
    }

    let mut number = 2_u32;

    loop {
        let name = format!("{plain}_{number}");

        if is_free(&name) {
            return name;
        }

        number += 1;
    }
}

fn is_plain_word(word: &str) -> bool {
    !word.is_empty()
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

fn collected(all: &[(String, String)]) -> String {
    let words: Vec<String> = all
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();

    format!("{{{}}}", words.join(" "))
}

fn written(
    own: &mut Own,
    printer: &str,
    choices: &Choices,
    subject: Subject,
    chosen: Option<&Chosen>,
) {
    let word = chosen.map(Chosen::word);

    let simply = |name: &'static str| word.iter().map(|word| (name, word.clone())).collect();
    let media = |is_gone: &dyn Fn(&str) -> bool, first: Option<&String>| {
        let all: Vec<String> = first
            .cloned()
            .into_iter()
            .chain(
                pieces(own, printer)
                    .into_iter()
                    .filter(|piece| !piece.is_empty() && !is_gone(piece)),
            )
            .collect();

        (!all.is_empty()).then(|| (Paper::WORD, quoted(&all.join(","))))
    };
    let collection = |is_gone: &dyn Fn(&str) -> bool, more: Option<(String, String)>| {
        let all: Vec<(String, String)> = own
            .members(printer, COLLECTION)
            .into_iter()
            .filter(|(name, _)| !is_gone(name))
            .chain(more)
            .collect();

        (!all.is_empty()).then(|| (COLLECTION, collected(&all)))
    };

    let (gone, added): (&[&str], Vec<(&str, String)>) = match subject {
        Subject::Sides => (&[Sides::WORD, "Duplex"], simply(Sides::WORD)),
        Subject::Colour => (&[Colour::WORD, "ColorModel"], simply(Colour::WORD)),
        Subject::Quality => (&[Quality::WORD, "cupsPrintQuality"], simply(Quality::WORD)),

        Subject::Paper => {
            let is_a_paper = |piece: &str| {
                let is_offered = choices
                    .paper
                    .offered
                    .iter()
                    .any(|paper| paper.is_called(piece));

                is_offered || Paper::read(piece).is_some()
            };
            let is_a_size = |name: &str| matches!(name, "media-size" | "media-size-name");

            (
                &[Paper::WORD, COLLECTION, "PageSize", "PageRegion"],
                media(&is_a_paper, word.as_ref())
                    .into_iter()
                    .chain(collection(&is_a_size, None))
                    .collect(),
            )
        }

        Subject::Tray => {
            let is_a_tray = |piece: &str| {
                choices
                    .tray
                    .offered
                    .iter()
                    .any(|tray| tray.is_called(piece))
            };
            let is_the_source = |name: &str| name == Tray::WORD;
            let source = word
                .as_ref()
                .map(|word| (Tray::WORD.to_owned(), word.clone()));

            (
                &[Paper::WORD, COLLECTION, "InputSlot"],
                media(&is_a_tray, None)
                    .into_iter()
                    .chain(collection(&is_the_source, source))
                    .collect(),
            )
        }
    };

    own.set(printer, gone, &added);
}

impl Printing {
    fn known(&self, name: &str) -> Result<Known, Error> {
        let request = self
            .request(Operation::GetPrinters, None)
            .asking_for(&["printer-name", "printer-type"]);

        self.ask_for_many(request)?
            .iter()
            .flat_map(|answer| answer.each(Group::Printer))
            .find_map(|printer| {
                let known = printer
                    .text("printer-name")
                    .filter(|known| is_a_name(known) && known.eq_ignore_ascii_case(name))?;

                Some(Known {
                    name: known,
                    is_several: printer
                        .integer("printer-type")
                        .is_some_and(|kind| kind & IS_A_CLASS != 0),
                })
            })
            .ok_or_else(|| Error::NoSuchPrinter {
                name: name.to_owned(),
            })
    }

    fn steer(&self, name: &str, operation: Operation) -> Result<(), Error> {
        let known = self.known(name)?;
        let request = self.request(operation, Some(("printer-uri", &known.address())));

        self.ask(request, About::Printer(name)).map(drop)
    }

    fn change(
        &self,
        name: &str,
        (what, value): (&str, Said<'_>),
        description: impl FnOnce(&Known) -> Result<Vec<u8>, Error>,
    ) -> Result<(), Error> {
        let known = self.known(name)?;
        let operation = if known.is_several {
            Operation::AddModifyClass
        } else {
            Operation::AddModifyPrinter
        };

        let request = self
            .request(operation, Some(("printer-uri", &known.address())))
            .begin(Group::Printer)
            .with(what, value);

        self.ask_with(
            request,
            &description(&known)?,
            About::Printer(name),
            self.place.patience,
        )
        .map(drop)
    }

    fn description_with(&self, known: &Known, chosen: &Chosen) -> Result<Vec<u8>, Error> {
        if known.is_several {
            return Ok(Vec::new());
        }

        let path = format!("/printers/{}.ppd", text::encoded(&known.name));
        let description = self.file(&path)?.unwrap_or_default();

        Ok(description::with_the_default(&description, chosen).unwrap_or_default())
    }

    pub fn add(&self, new: &NewPrinter) -> Result<(), Error> {
        if !is_a_name(&new.name) {
            return Err(Error::NotAName {
                name: new.name.clone(),
            });
        }

        if !new.address.speaks_ipp() {
            return Err(Error::NotAnAddress {
                address: new.address.to_string(),
            });
        }

        match self.known(&new.name) {
            Err(Error::NoSuchPrinter { .. }) => {}
            Err(error) => return Err(error),

            Ok(_) => {
                return Err(Error::NameTaken {
                    name: new.name.clone(),
                });
            }
        }

        let known = Known {
            name: new.name.clone(),
            is_several: false,
        };
        let request = self
            .request(
                Operation::AddModifyPrinter,
                Some(("printer-uri", &known.address())),
            )
            .begin(Group::Printer)
            .with("device-uri", Said::Uri(new.address.as_str()))
            .with("ppd-name", Said::Name(DRIVERLESS))
            .with("printer-info", Said::Text(&new.called))
            .with("printer-location", Said::Text(&new.place))
            .with("printer-is-shared", Said::Boolean(false))
            .with("printer-is-accepting-jobs", Said::Boolean(true))
            .with("printer-state", Said::Enum(IDLE));

        self.ask_with(
            request,
            &[],
            About::Printer(&new.name),
            self.place.patience_with_a_printer,
        )
        .map(drop)
    }

    pub fn remove(&self, name: &str) -> Result<(), Error> {
        let known = self.known(name)?;
        let operation = if known.is_several {
            Operation::DeleteClass
        } else {
            Operation::DeletePrinter
        };

        let request = self.request(operation, Some(("printer-uri", &known.address())));

        self.ask(request, About::Printer(name))?;

        let was_my_own = self
            .kept()
            .mine
            .default_printer()
            .is_some_and(|own| own.eq_ignore_ascii_case(name));

        if was_my_own {
            self.forget_my_default()?;
        }

        Ok(())
    }

    pub fn rename(&self, name: &str, called: &str) -> Result<(), Error> {
        self.change(name, ("printer-info", Said::Text(called)), |_| {
            Ok(Vec::new())
        })
    }

    pub fn pause(&self, name: &str) -> Result<(), Error> {
        self.steer(name, Operation::PausePrinter)
    }

    pub fn resume(&self, name: &str) -> Result<(), Error> {
        self.steer(name, Operation::ResumePrinter)
    }

    pub fn take_jobs(&self, name: &str, takes: bool) -> Result<(), Error> {
        self.steer(
            name,
            if takes {
                Operation::AcceptJobs
            } else {
                Operation::RejectJobs
            },
        )
    }

    pub fn make_default(&self, name: &str, whose: For) -> Result<(), Error> {
        match whose {
            For::Everyone => self.steer(name, Operation::SetDefault),

            For::Me => {
                let known = self.known(name)?;

                self.keep_mine(|own| own.make_default(&known.name))
            }
        }
    }

    pub fn forget_my_default(&self) -> Result<(), Error> {
        self.keep_mine(Own::forget_default)
    }

    pub fn choose(&self, name: &str, chosen: &Chosen, whose: For) -> Result<(), Error> {
        let printer = self.printer(name)?;
        let word = chosen.word();

        if !printer.choices.offer(chosen) || !is_plain_word(&word) {
            return Err(Error::NotAChoice { word });
        }

        if whose == For::Me {
            return self.keep_mine(|own| {
                written(own, name, &printer.choices, chosen.subject(), Some(chosen));
            });
        }

        let source = format!("{{{}={word}}}", Tray::WORD);
        let change = match chosen {
            Chosen::Paper(_) => ("media-default", Said::Keyword(&word)),
            Chosen::Sides(_) => ("sides-default", Said::Keyword(&word)),
            Chosen::Colour(_) => ("print-color-mode-default", Said::Keyword(&word)),
            Chosen::Quality(one) => ("print-quality-default", Said::Enum(one.number())),
            Chosen::Tray(_) => ("media-col-default", Said::Name(&source)),
        };

        self.change(name, change, |known| self.description_with(known, chosen))
    }

    pub fn forget_my_choice(&self, name: &str, subject: Subject) -> Result<(), Error> {
        let printer = self.printer(name)?;

        self.keep_mine(|own| written(own, name, &printer.choices, subject, None))
    }

    fn keep_mine(&self, change: impl FnOnce(&mut Own)) -> Result<(), Error> {
        let path = self.place.own_options.as_ref().ok_or(Error::NoHome)?;

        let before = Own::at(path)?;
        let mut after = before.clone();

        change(&mut after);

        if after == before {
            Ok(())
        } else {
            after.keep(path)
        }
    }

    pub fn print_test_page(&self, name: &str, document: &str) -> Result<u32, Error> {
        let printer = self.printer(name)?;
        let choices = &printer.choices;
        let known = Known {
            name: printer.name.clone(),
            is_several: printer.is_several,
        };

        let paper = choices
            .paper
            .chosen()
            .or(choices.paper_loaded.first())
            .map_or(test_page::A4, |paper| (paper.width, paper.height));
        let tray = choices.tray.mine.as_ref().map(Tray::word);

        let mut request = self
            .request(Operation::PrintJob, Some(("printer-uri", &known.address())))
            .with("job-name", Said::Name(document))
            .with("document-format", Said::Mime("application/pdf"))
            .begin(Group::Job);

        if let Some(paper) = &choices.paper.mine {
            request = request.with(Paper::WORD, Said::Keyword(&paper.word));
        }

        if let Some(sides) = choices.sides.mine {
            request = request.with(Sides::WORD, Said::Keyword(sides.word()));
        }

        if let Some(colour) = choices.colour.mine {
            request = request.with(Colour::WORD, Said::Keyword(colour.word()));
        }

        if let Some(quality) = choices.quality.mine {
            request = request.with(Quality::WORD, Said::Enum(quality.number()));
        }

        if let Some(tray) = &tray {
            request = request.with(COLLECTION, Said::Source(tray));
        }

        let answer = self.ask_with(
            request,
            &test_page::drawn(paper),
            About::Printer(name),
            self.place.patience,
        )?;

        answer
            .first(Group::Job)
            .count("job-id")
            .ok_or(Error::NotUnderstood(crate::error::Garbled::Shape))
    }
}

#[cfg(test)]
mod tests {
    use super::{fitting_name, written};
    use crate::{
        choices::{Choice, Choices, Chosen, Paper, Subject, Tray, Worded},
        own::Own,
    };

    fn a4() -> Paper {
        Paper::read("iso_a4_210x297mm").unwrap()
    }

    fn choices() -> Choices {
        Choices {
            paper: Choice {
                offered: vec![a4()],
                ..Choice::default()
            },
            tray: Choice {
                offered: vec![Tray::Main, Tray::Numbered(2)],
                ..Choice::default()
            },
            ..Choices::default()
        }
    }

    fn after(before: &str, subject: Subject, chosen: Option<Chosen>) -> String {
        let mut own = Own::read(before.as_bytes());

        written(&mut own, "Office", &choices(), subject, chosen.as_ref());

        String::from_utf8(own.bytes()).unwrap()
    }

    #[test]
    fn paper_and_tray_written_as_one_word_are_changed_apart() {
        let before = "Dest Office media=Letter,Tray2\n";

        assert_eq!(
            after(
                "Dest Office media=A4,Tray2,glossy\n",
                Subject::Paper,
                Some(Chosen::Paper(a4()))
            ),
            "Dest Office media=iso_a4_210x297mm,Tray2,glossy\n"
        );
        assert_eq!(
            after(before, Subject::Tray, Some(Chosen::Tray(Tray::Main))),
            "Dest Office media=Letter media-col={media-source=main}\n"
        );
        assert_eq!(
            after(before, Subject::Tray, None),
            "Dest Office media=Letter\n"
        );
    }

    #[test]
    fn what_else_a_collection_says_of_the_paper_is_kept() {
        let before = "Dest Office media-col={media-size={x-dimension=1 y-dimension=2} media-type=\"very glossy\"}\n";

        assert_eq!(
            after(before, Subject::Paper, Some(Chosen::Paper(a4()))),
            "Dest Office media=iso_a4_210x297mm media-col={media-type=\"very glossy\"}\n"
        );
        assert_eq!(
            after(
                "Dest Office media-col={media-source=main}\n",
                Subject::Tray,
                None
            ),
            ""
        );
    }

    #[test]
    fn a_name_is_made_that_cups_takes_and_nobody_has() {
        let taken = ["Study_Printer".to_owned(), "study_printer_2".to_owned()];

        assert_eq!(fitting_name("Study Printer", &[]), "Study_Printer");
        assert_eq!(fitting_name("Study Printer", &taken), "Study_Printer_3");
        assert_eq!(fitting_name("  HP (2nd floor) ", &[]), "HP_2nd_floor");
        assert_eq!(fitting_name("#?/", &[]), "Printer");
        assert!(fitting_name(&"ż".repeat(400), &[]).len() < 127);
    }
}
