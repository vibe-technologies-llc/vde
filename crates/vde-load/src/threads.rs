use std::{collections::HashMap, fs, path::PathBuf};

use crate::{
    error::{Error, Result},
    machine::{share, ticks_in},
    process::{Stat, State, Who},
    reader::short_text_of,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub number: u32,
    pub name: String,
    pub state: State,
    pub processor: Option<f32>,
}

#[derive(Debug)]
pub struct Threads {
    who: Who,
    proc: PathBuf,
    text: Vec<u8>,
    whole: Option<u64>,
    ticks: HashMap<(u32, u64), u64>,
}

impl Threads {
    pub fn of(who: Who) -> Self {
        Self::below(PathBuf::from("/proc"), who)
    }

    fn below(proc: PathBuf, who: Who) -> Self {
        Self {
            who,
            proc,
            text: Vec::new(),
            whole: None,
            ticks: HashMap::new(),
        }
    }

    pub fn read(&mut self) -> Result<Vec<Thread>> {
        const MOST: usize = 4096;

        let gone = Error::Gone { pid: self.who.pid };
        let folder = self.proc.join(self.who.pid.to_string());
        let is_the_same = short_text_of(&folder.join("stat"), &mut self.text)
            .and_then(|told| Stat::told_by(&told))
            .is_some_and(|stat| stat.began == self.who.began);
        let tasks = folder.join("task");

        if !is_the_same {
            return Err(gone);
        }

        let Ok(entries) = fs::read_dir(&tasks) else {
            return Err(gone);
        };

        let whole = short_text_of(&self.proc.join("stat"), &mut self.text)
            .map_or(0, |told| ticks_in(&told).0.all);
        let since = self
            .whole
            .replace(whole)
            .map(|before| whole.saturating_sub(before));
        let before = std::mem::take(&mut self.ticks);
        let mut threads: Vec<Thread> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            .take(MOST)
            .filter_map(|number| {
                let at = tasks.join(number.to_string()).join("stat");
                let stat = Stat::told_by(&short_text_of(&at, &mut self.text)?)?;

                self.ticks.insert((number, stat.began), stat.ticks);

                let processor = since.map(|since| {
                    let had = before.get(&(number, stat.began)).copied();

                    share(stat.ticks.saturating_sub(had.unwrap_or_default()), since)
                });

                Some(Thread {
                    number,
                    name: stat.name,
                    state: stat.state,
                    processor,
                })
            })
            .collect();

        threads.sort_unstable_by_key(|thread| thread.number);
        Ok(threads)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, sync::mpsc::channel, thread};

    use super::{Thread, Threads};
    use crate::{
        error::Error,
        process::{Stat, State, Who},
    };

    struct Made(PathBuf);

    impl Made {
        fn new() -> Self {
            let root = env::temp_dir().join(format!("vde-load-threads-{}", process::id()));

            let _ = fs::remove_dir_all(&root);

            fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn puts(&self, at: &str, text: &str) {
            let path = self.0.join(at);

            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        fn has_a_thread(&self, number: u32, name: &str, letter: &str, ticks: u64) {
            let told = format!(
                "{number} ({name}) {letter} 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 2 0 {} 0 0\n",
                number * 10
            );

            self.puts(&format!("5/task/{number}/stat"), &told);

            if number == 5 {
                self.puts("5/stat", &told);
            }
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_threads_of_a_process_are_told_with_their_share_since_the_last_look() {
        let made = Made::new();
        let mut threads = Threads::below(made.0.clone(), Who { pid: 5, began: 50 });
        let told = |number, name: &str, state, processor| Thread {
            number,
            name: name.to_owned(),
            state,
            processor,
        };

        made.puts("stat", "cpu 1000 0 0 0\n");
        made.has_a_thread(5, "main", "S", 100);
        made.has_a_thread(7, "worker", "R", 400);

        assert_eq!(
            threads.read().unwrap(),
            [
                told(5, "main", State::Rests, None),
                told(7, "worker", State::Runs, None),
            ]
        );

        made.puts("stat", "cpu 1200 0 0 0\n");
        made.has_a_thread(7, "worker", "D", 450);
        made.has_a_thread(9, "newcomer", "R", 20);

        assert_eq!(
            threads.read().unwrap(),
            [
                told(5, "main", State::Rests, Some(0.0)),
                told(7, "worker", State::WaitsForADisk, Some(0.25)),
                told(9, "newcomer", State::Runs, Some(0.1)),
            ]
        );
    }

    #[test]
    fn a_number_that_was_given_to_another_process_tells_no_threads() {
        let other = Who {
            pid: process::id(),
            began: 1,
        };

        assert!(matches!(
            Threads::of(other).read(),
            Err(Error::Gone { pid }) if pid == process::id()
        ));
    }

    #[test]
    fn a_thread_of_this_very_process_is_found_by_its_name() {
        let pid = process::id();
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();

        let who = Who {
            pid,
            began: Stat::told_by(&stat).unwrap().began,
        };
        let (ends, ended) = channel::<()>();
        let (begins, begun) = channel();

        let named = thread::Builder::new()
            .name("a-thread-of-ours".to_owned())
            .spawn(move || {
                begins.send(()).unwrap();

                let _ = ended.recv();
            })
            .unwrap();

        begun.recv().unwrap();

        let threads = Threads::of(who).read().unwrap();

        assert!(
            threads
                .iter()
                .any(|thread| thread.name == "a-thread-of-our"),
            "{threads:?}"
        );

        drop(ends);
        named.join().unwrap();
    }
}
