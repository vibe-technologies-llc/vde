use std::{
    env, io,
    process::{Child, ChildStdin, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_config::Ease;

const PROGRAM: &str = "vde-hands";

#[derive(Debug, Default)]
struct Kept {
    is_wanted: bool,
    is_kept: bool,
    holds: Option<ChildStdin>,
}

#[derive(Clone, Debug)]
struct Tool {
    begins: fn(&'static str) -> io::Result<Child>,
    what: &'static str,
    kept: Arc<Mutex<Kept>>,
}

#[derive(Debug)]
pub struct Tools {
    keyboard: Tool,
    clicks: Tool,
}

impl Default for Tools {
    fn default() -> Self {
        Self::begun_by(begun)
    }
}

impl Tools {
    fn begun_by(begins: fn(&'static str) -> io::Result<Child>) -> Self {
        let tool = |what| Tool {
            begins,
            what,
            kept: Arc::default(),
        };

        Self {
            keyboard: tool("keyboard"),
            clicks: tool("clicks"),
        }
    }

    pub fn settled(&self, ease: &Ease) {
        self.keyboard.is_wanted(ease.types_on_the_screen);
        self.clicks.is_wanted(ease.clicks_by_resting);
    }
}

impl Tool {
    fn is_wanted(&self, is_wanted: bool) {
        let mut kept = self.kept.lock();

        kept.is_wanted = is_wanted;

        if !is_wanted {
            kept.holds = None;
        } else if !kept.is_kept {
            kept.is_kept = true;

            let tool = self.clone();

            thread::spawn(move || tool.keeps());
        }
    }

    fn keeps(&self) {
        const LONG_ENOUGH: Duration = Duration::from_secs(30);
        const BEFORE_ANOTHER: Duration = Duration::from_millis(300);
        const MOST_TIMES: u32 = 6;

        let mut times = 0;

        while self.goes_on(times < MOST_TIMES) {
            let began = Instant::now();

            self.runs();
            times = if began.elapsed() > LONG_ENOUGH {
                0
            } else {
                times + 1
            };
            thread::sleep(BEFORE_ANOTHER * times);
        }
    }

    fn goes_on(&self, may: bool) -> bool {
        let mut kept = self.kept.lock();

        if kept.is_wanted && !may {
            eprintln!("vde-portal: {PROGRAM} {} ends again and again", self.what);
        }

        kept.is_kept = kept.is_wanted && may;
        kept.is_kept
    }

    fn runs(&self) {
        let begun = (self.begins)(self.what);

        let mut child = match begun {
            Ok(child) => child,

            Err(error) => {
                eprintln!("vde-portal: {PROGRAM} {} did not start: {error}", self.what);
                return;
            }
        };

        {
            let mut kept = self.kept.lock();

            kept.holds = child.stdin.take().filter(|_| kept.is_wanted);
        }

        let _ = child.wait();
    }
}

fn begun(what: &'static str) -> io::Result<Child> {
    Command::new(env::current_exe()?.with_file_name(PROGRAM))
        .arg(what)
        .stdin(Stdio::piped())
        .spawn()
}

#[cfg(test)]
mod tests {
    use std::{
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use vde_config::Ease;

    use super::Tools;

    fn until(what: &str, is_so: impl Fn() -> bool) {
        let began = Instant::now();

        while !is_so() {
            assert!(began.elapsed() < Duration::from_secs(10), "{what}");

            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_tool_runs_only_while_it_is_turned_on_and_leaves_with_who_began_it() {
        let tools = Tools::begun_by(|_| {
            Command::new("cat")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
        });
        let on = Ease {
            types_on_the_screen: true,
            ..Ease::default()
        };
        let runs = || tools.keyboard.kept.lock().holds.is_some();

        tools.settled(&Ease::default());

        assert!(!tools.keyboard.kept.lock().is_kept);

        tools.settled(&on);
        until("it does not begin", runs);

        assert!(!tools.clicks.kept.lock().is_kept);

        tools.settled(&Ease::default());
        until("it does not end", || !tools.keyboard.kept.lock().is_kept);
    }

    #[test]
    fn a_tool_that_ended_by_itself_is_there_again() {
        let tools = Tools::begun_by(|_| {
            Command::new("true")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
        });

        tools.settled(&Ease {
            clicks_by_resting: true,
            ..Ease::default()
        });
        until("it is given up at once", || {
            tools.clicks.kept.lock().is_kept
        });
        tools.settled(&Ease::default());
        until("it is kept after all", || !tools.clicks.kept.lock().is_kept);
    }
}
