use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use parking_lot::Mutex;
use vde_core::Picture;
use vde_programs::{Dress, Entry, Shelf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub entry: Option<Entry>,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Program(String, Box<Known>),
    Drawing(Drawing, Option<Picture>),
    All(Vec<Known>),
    TaskManagers(Vec<Entry>),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Drawing {
    pub name: String,
    pub folder: Option<PathBuf>,
}

#[derive(Debug)]
enum Ask {
    Program(String),
    Drawing(Drawing),
    All,
}

#[derive(Clone, Debug, Default)]
pub struct Memory(Arc<Mutex<Remembered>>);

#[derive(Clone, Debug, Default)]
struct Remembered {
    dress: Dress,
    known: HashMap<String, Known>,
    drawings: HashMap<Drawing, Option<Picture>>,
}

#[derive(Debug)]
pub struct Faces {
    memory: Memory,
    known: HashMap<String, Known>,
    drawings: HashMap<Drawing, Option<Picture>>,
    awaited: HashSet<String>,
    former: Former,
    asks: Sender<Ask>,
}

#[derive(Debug, Default)]
struct Former {
    known: HashMap<String, Known>,
    drawings: HashMap<Drawing, Option<Picture>>,
}

impl Known {
    pub fn name(&self) -> Option<&str> {
        Some(self.entry.as_ref()?.name.as_str())
    }
}

impl Memory {
    fn of(&self, dress: &Dress) -> Remembered {
        let mut remembered = self.0.lock();

        if remembered.dress != *dress {
            *remembered = Remembered {
                dress: dress.clone(),
                ..Remembered::default()
            };
        }

        remembered.clone()
    }
}

impl Faces {
    pub fn found_by(
        dress: Dress,
        memory: Memory,
        told: impl Fn(Found) -> bool + Send + 'static,
    ) -> Self {
        let (asks, asked) = channel();
        let Remembered {
            known, drawings, ..
        } = memory.of(&dress);

        thread::spawn(move || look_up(&asked, &dress, told));

        Self {
            memory,
            known,
            drawings,
            awaited: HashSet::new(),
            former: Former::default(),
            asks,
        }
    }

    #[must_use]
    pub fn shown_until_found(self, former: Option<Self>) -> Self {
        let former = former.map_or_else(Former::default, |former| {
            let mut known = former.former.known;
            let mut drawings = former.former.drawings;

            known.extend(
                former
                    .known
                    .into_iter()
                    .filter(|(program, _)| !former.awaited.contains(program)),
            );
            drawings.extend(
                former
                    .drawings
                    .into_iter()
                    .filter(|(_, picture)| picture.is_some()),
            );

            Former { known, drawings }
        });

        Self { former, ..self }
    }

    pub fn of(&self, program: &str) -> Option<&Known> {
        let known = self
            .known
            .get(program)
            .filter(|_| !self.is_awaited(program));

        known
            .or_else(|| self.former.known.get(program))
            .or_else(|| self.known.get(program))
    }

    pub fn is_awaited(&self, program: &str) -> bool {
        self.awaited.contains(program)
    }

    pub fn id_of<'a>(&'a self, program: &'a str) -> &'a str {
        self.of(program)
            .and_then(|known| known.entry.as_ref())
            .map_or(program, |entry| entry.id.as_str())
    }

    pub fn look_for<'a>(&mut self, programs: impl IntoIterator<Item = &'a str>) {
        for program in programs {
            if !program.is_empty() && !self.known.contains_key(program) {
                self.known.insert(program.to_owned(), Known::default());

                if self.asks.send(Ask::Program(program.to_owned())).is_ok() {
                    self.awaited.insert(program.to_owned());
                }
            }
        }
    }

    pub fn look_for_drawings(&mut self, drawings: impl IntoIterator<Item = Drawing>) {
        for drawing in drawings {
            if !self.drawings.contains_key(&drawing) {
                self.drawings.insert(drawing.clone(), None);

                let _ = self.asks.send(Ask::Drawing(drawing));
            }
        }
    }

    pub fn drawn(&self, drawing: &Drawing) -> Option<Picture> {
        let drawn = self.drawings.get(drawing).and_then(Option::as_ref);

        drawn
            .or_else(|| self.former.drawings.get(drawing)?.as_ref())
            .cloned()
    }

    pub fn learn_a_drawing(&mut self, drawing: Drawing, picture: Option<Picture>) {
        self.memory
            .0
            .lock()
            .drawings
            .insert(drawing.clone(), picture.clone());
        self.former.drawings.remove(&drawing);
        self.drawings.insert(drawing, picture);
    }

    pub fn look_for_all(&self) {
        let _ = self.asks.send(Ask::All);
    }

    pub fn learn(&mut self, program: String, known: Known) {
        self.memory
            .0
            .lock()
            .known
            .insert(program.clone(), known.clone());
        self.awaited.remove(&program);
        self.former.known.remove(&program);
        self.known.insert(program, known);
    }
}

fn look_up(asked: &Receiver<Ask>, dress: &Dress, told: impl Fn(Found) -> bool) {
    const ON_THE_BAR: [u32; 6] = [16, 20, 24, 32, 48, 64];
    const IN_A_MENU: [u32; 2] = [20, 64];

    let mut shelf = Shelf::default();
    let mut programs: Vec<Entry> = Vec::new();

    for ask in asked {
        let is_asked_for_all = matches!(ask, Ask::All);
        let found = match ask {
            Ask::Program(program) => {
                let entry = vde_programs::of_a_window(&programs, &program)
                    .cloned()
                    .or_else(|| vde_programs::of_an_id(&program))
                    .or_else(|| {
                        programs = vde_programs::all();
                        vde_programs::of_a_window(&programs, &program).cloned()
                    });
                let icon = entry
                    .as_ref()
                    .and_then(|entry| entry.icon.as_deref())
                    .unwrap_or(&program);
                let picture = shelf.icons(dress).drawn_for(None, icon, &ON_THE_BAR);

                Found::Program(program, Box::new(Known { entry, picture }))
            }

            Ask::Drawing(drawing) => {
                let picture = shelf.icons(dress).drawn_for(
                    drawing.folder.as_deref(),
                    &drawing.name,
                    &ON_THE_BAR,
                );

                Found::Drawing(drawing, picture)
            }

            Ask::All => {
                programs = vde_programs::all();

                let icons = shelf.icons(dress);

                Found::All(
                    programs
                        .iter()
                        .map(|entry| Known {
                            picture: entry
                                .icon
                                .as_deref()
                                .and_then(|icon| icons.drawn_for(None, icon, &IN_A_MENU)),
                            entry: Some(entry.clone()),
                        })
                        .collect(),
                )
            }
        };

        if !told(found)
            || is_asked_for_all
                && !told(Found::TaskManagers(vde_programs::task_managers(&programs)))
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_core::{Picture, Pixels, Size};

    use super::{Drawing, Dress, Faces, Found, Known, Memory};

    #[test]
    fn a_program_is_looked_up_once() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let (sender, told) = channel();
        let memory = Memory::default();

        let mut faces = Faces::found_by(Dress::default(), memory.clone(), move |found| {
            sender.send(found).is_ok()
        });

        faces.look_for(["no.such.program", "", "no.such.program"]);

        assert!(faces.is_awaited("no.such.program"));

        let Found::Program(program, known) = told.recv_timeout(PATIENCE).unwrap() else {
            panic!("one program was asked for");
        };

        assert_eq!(
            (program.as_str(), &*known),
            ("no.such.program", &Known::default())
        );

        faces.learn(program, *known);
        faces.look_for(["no.such.program"]);

        assert!(!faces.is_awaited("no.such.program"));
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err());
        assert_eq!(faces.id_of("no.such.program"), "no.such.program");

        let after = |dress| Faces::found_by(dress, memory.clone(), |_| true);
        let light = Dress {
            is_on_dark: !Dress::default().is_on_dark,
            ..Dress::default()
        };

        assert!(after(Dress::default()).of("no.such.program").is_some());
        assert!(after(light).of("no.such.program").is_none());
    }

    #[test]
    fn what_was_found_for_another_look_is_shown_until_it_is_found_anew() {
        const PROGRAM: &str = "no.such.program";

        let picture = || {
            Picture::from(Pixels {
                size: Size {
                    width: 1,
                    height: 1,
                },
                bytes: vec![0; 4],
            })
        };
        let (old, new) = (picture(), picture());
        let known = |picture: &Picture| Known {
            entry: None,
            picture: Some(picture.clone()),
        };
        let sign = Drawing {
            name: "sign".to_owned(),
            folder: None,
        };
        let faces = || Faces::found_by(Dress::default(), Memory::default(), |_| true);
        let mut dark = faces();

        dark.learn(PROGRAM.to_owned(), known(&old));
        dark.learn_a_drawing(sign.clone(), Some(old.clone()));

        let mut light = faces().shown_until_found(Some(dark));

        light.look_for([PROGRAM]);
        light.look_for_drawings([sign.clone()]);

        assert_eq!(light.of(PROGRAM), Some(&known(&old)));
        assert_eq!(light.drawn(&sign), Some(old));

        light.learn(PROGRAM.to_owned(), known(&new));
        light.learn_a_drawing(sign.clone(), None);

        assert_eq!(light.of(PROGRAM), Some(&known(&new)));
        assert_eq!(light.drawn(&sign), None);
    }
}
