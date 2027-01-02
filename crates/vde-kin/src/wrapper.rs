use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
};

use crate::naming::{RUNS_AS_NODE, whole};

const ARGUMENTS: [&str; 3] = ["@", "*", "argv"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub is_known: bool,
    hands_the_arguments_on: bool,
    is_a_list: bool,
    is_quoted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HandsOn {
    Nowhere,
    AtItsEnd(Vec<Word>),
    OnTheWay(Vec<Vec<Word>>),
}

#[derive(Debug)]
struct Script<'a> {
    letters: Vec<char>,
    next: usize,
    at: &'a Path,
    known: HashMap<String, Option<String>>,
    ends_of_texts: Vec<String>,
    is_cut_off: bool,
}

impl Word {
    pub fn said(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            is_known: true,
            hands_the_arguments_on: false,
            is_a_list: false,
            is_quoted: false,
        }
    }

    pub fn hands_the_arguments_on(&self) -> bool {
        self.hands_the_arguments_on
    }

    pub fn is_a_whole_list(&self) -> bool {
        self.is_a_list && self.text.is_empty()
    }

    fn takes(&mut self, value: Option<String>) {
        match value {
            Some(value) => self.text.push_str(&value),
            None => self.is_known = false,
        }
    }

    pub fn is_an_assignment(&self) -> bool {
        self.text
            .split_once('=')
            .is_some_and(|(name, _)| is_a_name(name))
    }

    pub fn is_all_the_arguments(&self) -> bool {
        self.hands_the_arguments_on && self.text.is_empty()
    }

    fn is_plainly(&self, said: &str) -> bool {
        !self.is_quoted && self.text == said
    }
}

impl<'a> Script<'a> {
    fn of(text: &str, at: &'a Path) -> Self {
        Self {
            letters: text.chars().collect(),
            next: 0,
            at,
            known: HashMap::new(),
            ends_of_texts: Vec::new(),
            is_cut_off: false,
        }
    }

    fn peek(&self) -> Option<char> {
        self.letters.get(self.next).copied()
    }

    fn takes(&mut self) -> Option<char> {
        let letter = self.peek()?;

        self.next += 1;
        Some(letter)
    }

    fn takes_if(&mut self, wanted: char) -> bool {
        let is_there = self.peek() == Some(wanted);

        self.next += usize::from(is_there);
        is_there
    }

    fn takes_to(&mut self, end: char) -> String {
        let taken = self.takes_while(|letter| letter != end);

        self.is_cut_off |= !self.takes_if(end);
        taken
    }

    fn takes_while(&mut self, wanted: impl Fn(char) -> bool) -> String {
        let mut taken = String::new();

        while let Some(letter) = self.peek().filter(|letter| wanted(*letter)) {
            taken.push(letter);
            self.next += 1;
        }

        taken
    }

    fn command(&mut self) -> Option<Vec<Word>> {
        self.peek()?;

        let mut words: Vec<Word> = Vec::new();

        while let Some(letter) = self.peek() {
            match letter {
                '\n' => {
                    self.next += 1;
                    self.skips_the_texts();
                    break;
                }

                ';' | '&' | '|' | '(' | ')' => {
                    self.next += 1;
                    break;
                }

                '#' => {
                    self.takes_while(|letter| letter != '\n');
                }

                '<' | '>' => self.redirects(&mut words),

                '\\' if self.letters.get(self.next + 1) == Some(&'\n') => self.next += 2,

                _ if letter.is_whitespace() => self.next += 1,
                _ => words.push(self.word()),
            }
        }

        Some(words)
    }

    fn redirects(&mut self, words: &mut Vec<Word>) {
        let is_of_a_number = self.next > 0
            && self.letters[self.next - 1].is_ascii_digit()
            && words.last().is_some_and(|word| {
                word.text.len() == 1 && word.text.starts_with(|digit: char| digit.is_ascii_digit())
            });

        if is_of_a_number {
            words.pop();
        }

        let sign = self.takes_while(|letter| matches!(letter, '<' | '>' | '&' | '|'));
        let brings_a_text = sign == "<<";

        if brings_a_text {
            self.takes_if('-');
        }

        self.takes_while(|letter| letter == ' ' || letter == '\t');

        if self.takes_if('(') {
            self.within('(', ')');
            return;
        }

        if matches!(self.peek(), Some('<' | '>')) {
            self.redirects(&mut Vec::new());
            return;
        }

        let to = self.word();

        if brings_a_text {
            self.ends_of_texts.push(to.text);
        }
    }

    fn skips_the_texts(&mut self) {
        for end in std::mem::take(&mut self.ends_of_texts) {
            while self.peek().is_some() {
                let line = self.takes_while(|letter| letter != '\n');

                self.next += 1;

                if line.trim_start_matches('\t') == end {
                    break;
                }
            }
        }
    }

    fn word(&mut self) -> Word {
        let mut word = Word::said("");

        while let Some(letter) = self.peek() {
            match letter {
                _ if letter.is_whitespace() => break,
                ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,

                '\'' => {
                    self.next += 1;
                    word.is_quoted = true;
                    word.text.push_str(&self.takes_to('\''));
                }

                '"' => {
                    self.next += 1;
                    word.is_quoted = true;
                    self.quoted(&mut word);
                }

                '\\' => {
                    self.next += 1;

                    if let Some(letter) = self.takes().filter(|letter| *letter != '\n') {
                        word.text.push(letter);
                    }
                }

                '$' | '`' => self.expands(&mut word),

                '~' if word.text.is_empty() => {
                    self.next += 1;
                    word.takes(home());
                }

                _ => {
                    self.next += 1;
                    word.text.push(letter);
                }
            }
        }

        word
    }

    fn quoted(&mut self, word: &mut Word) {
        while let Some(letter) = self.peek() {
            match letter {
                '"' => {
                    self.next += 1;
                    return;
                }

                '\\' => {
                    self.next += 1;

                    match self.takes() {
                        Some('\n') | None => {}
                        Some(letter @ ('"' | '$' | '\\' | '`')) => word.text.push(letter),

                        Some(letter) => {
                            word.text.push('\\');
                            word.text.push(letter);
                        }
                    }
                }

                '$' | '`' => self.expands(word),

                _ => {
                    self.next += 1;
                    word.text.push(letter);
                }
            }
        }

        self.is_cut_off = true;
    }

    fn expands(&mut self, word: &mut Word) {
        const TOLD_BY_THE_SHELL: &str = "@*#?!$-";

        if self.takes_if('`') {
            let asked = self.takes_to('`');

            word.takes(self.place_told_by(&asked));
            return;
        }

        self.next += 1;

        match self.peek() {
            Some('(') => {
                self.next += 1;

                let asked = self.within('(', ')');

                word.takes(self.place_told_by(&asked));
            }

            Some('{') => {
                self.next += 1;

                let asked = self.within('{', '}');

                self.is_told(&asked, word);
            }

            Some(letter) if letter.is_ascii_alphabetic() || letter == '_' => {
                let name =
                    self.takes_while(|letter| letter.is_ascii_alphanumeric() || letter == '_');

                self.is_told(&name, word);
            }

            Some(letter) if letter.is_ascii_digit() || TOLD_BY_THE_SHELL.contains(letter) => {
                self.next += 1;
                self.is_told(&letter.to_string(), word);
            }

            _ => word.text.push('$'),
        }
    }

    fn within(&mut self, opens: char, closes: char) -> String {
        let mut inner = String::new();
        let mut depth = 1;
        let mut quote = None;

        while let Some(letter) = self.takes() {
            match quote {
                _ if letter == '\\' => {
                    inner.push(letter);
                    inner.extend(self.takes());
                    continue;
                }

                Some(open) if open == letter => quote = None,
                Some(_) => {}
                None if letter == '\'' || letter == '"' && opens == '{' => quote = Some(letter),
                None if letter == opens => depth += 1,
                None if letter == closes => depth -= 1,
                None => {}
            }

            if depth == 0 {
                return inner;
            }

            inner.push(letter);
        }

        self.is_cut_off = true;
        inner
    }

    fn is_told(&self, asked: &str, word: &mut Word) {
        if ARGUMENTS.contains(&asked) || asked.contains("$@") || asked.contains("$*") {
            word.hands_the_arguments_on = true;
            word.is_known = false;
        } else if asked.ends_with("[@]") {
            word.is_a_list = true;
            word.is_known = false;
        } else {
            word.takes(self.value_of(asked));
        }
    }

    fn value_of(&self, asked: &str) -> Option<String> {
        const ITS_FOLDER: [&str; 2] = ["0%/*", "BASH_SOURCE%/*"];
        const ITSELF: [&str; 3] = ["0", "BASH_SOURCE", "BASH_SOURCE[0]"];

        if ITS_FOLDER.contains(&asked) {
            return self.at.parent().map(written);
        }

        if ITSELF.contains(&asked) {
            return Some(written(self.at));
        }

        if is_a_name(asked) {
            return match self.known.get(asked) {
                Some(value) => value.clone(),
                None if asked == "HOME" => home(),
                None => None,
            };
        }

        let (name, usual) = asked.split_once('-')?;
        let name = name.trim_end_matches(':');

        if !is_a_name(name) {
            return None;
        }

        match self.known.get(name) {
            Some(value) => value.clone(),
            None => self.expanded(usual),
        }
    }

    fn expanded(&self, text: &str) -> Option<String> {
        let mut script = Script {
            known: self.known.clone(),
            ..Script::of(text, self.at)
        };

        let word = script.word();

        Some(word)
            .filter(|word| word.is_known && !script.is_cut_off && script.peek().is_none())
            .map(|word| word.text)
    }

    fn place_told_by(&self, asked: &str) -> Option<String> {
        const SAY_NOTHING: [&str; 12] = [
            "cd",
            "pwd",
            "&&",
            ";",
            "--",
            "-e",
            "-f",
            "-m",
            "CDPATH=",
            ">/dev/null",
            "2>/dev/null",
            "2>&1",
        ];

        let plain = asked
            .replace("$(", " ")
            .replace(['(', ')', '"', '`', '\''], " ");
        let mut place = None;
        let mut beyond = String::new();
        let mut is_followed = false;
        let mut folders_up = 0;

        for word in plain.split_whitespace() {
            match word {
                "dirname" => folders_up += 1,
                "readlink" | "realpath" | "-P" => is_followed = true,
                _ if SAY_NOTHING.contains(&word) => {}
                _ if word.starts_with('/') && place.is_some() => beyond.push_str(word),

                _ if word.starts_with('$') && place.is_none() => {
                    place = Some(PathBuf::from(self.expanded(word)?));
                }

                _ => return None,
            }
        }

        let mut place = place?;

        if is_followed {
            place = fs::canonicalize(place).ok()?;
        }

        for _ in 0..folders_up {
            place.pop();
        }

        Some(written(&whole(&PathBuf::from(format!(
            "{}{beyond}",
            place.display()
        )))))
    }

    fn remembers(&mut self, words: &[Word]) -> bool {
        const DECLARE: [&str; 5] = ["export", "readonly", "local", "declare", "typeset"];

        let declares = words
            .first()
            .is_some_and(|first| DECLARE.contains(&first.text.as_str()));
        let assigned = &words[usize::from(declares)..];

        if !declares && !assigned.iter().all(Word::is_an_assignment) {
            return false;
        }

        for word in assigned {
            let Some((name, value)) = word.text.split_once('=') else {
                continue;
            };
            let value = word.is_known.then(|| value.to_owned());

            let is_another = self.known.get(name).is_some_and(|before| *before != value);

            self.known
                .insert(name.to_owned(), value.filter(|_| !is_another));
        }

        true
    }
}

pub fn words_in(command: &str) -> Vec<Word> {
    let mut script = Script::of(command, Path::new(""));

    script.command().unwrap_or_default()
}

pub fn handed_on_by(text: &str, at: &Path) -> HandsOn {
    const LEAD_TO_A_COMMAND: [&str; 9] = [
        "then", "else", "do", "if", "elif", "while", "!", "{", "time",
    ];
    const LEAVES: &str = "exit";

    let mut script = Script::of(text, at);
    let mut on_the_way = Vec::new();
    let mut at_its_end = None;

    while let Some(words) = script.command() {
        let led_to = words
            .iter()
            .position(|word| !LEAD_TO_A_COMMAND.iter().any(|lead| word.is_plainly(lead)))
            .unwrap_or(words.len());
        let words = &words[led_to..];
        let is_over =
            at_its_end.is_some() && words.first().is_some_and(|first| first.is_plainly(LEAVES));

        if words.is_empty() || is_over {
            continue;
        }

        at_its_end = None;

        if script.remembers(words) {
            continue;
        }

        let begun = words
            .iter()
            .position(|word| !word.is_an_assignment())
            .unwrap_or_default();
        let (environment, words) = words.split_at(begun);
        let told_it_is_node = environment
            .iter()
            .any(|word| word.text.starts_with(RUNS_AS_NODE))
            || script
                .known
                .contains_key(RUNS_AS_NODE.trim_end_matches('='));
        let begun_so = |words: &[Word]| {
            told_it_is_node
                .then(|| Word::said(&format!("{RUNS_AS_NODE}1")))
                .into_iter()
                .chain(words.iter().cloned())
                .collect::<Vec<_>>()
        };

        if words.first().is_some_and(|first| first.is_plainly("exec")) {
            let taken_over = without_the_options_of_exec(&words[1..]);

            if !taken_over.is_empty() {
                on_the_way.push(begun_so(taken_over));
                at_its_end = Some(begun_so(taken_over));
            }
        } else if words.iter().any(|word| word.hands_the_arguments_on) {
            at_its_end = Some(begun_so(words));
        }
    }

    if script.is_cut_off {
        return HandsOn::Nowhere;
    }

    match at_its_end {
        Some(words) => HandsOn::AtItsEnd(words),
        None if on_the_way.is_empty() => HandsOn::Nowhere,
        None => HandsOn::OnTheWay(on_the_way),
    }
}

fn without_the_options_of_exec(mut words: &[Word]) -> &[Word] {
    const TAKES_A_NAME: &str = "-a";

    while let Some((first, rest)) = words.split_first() {
        if first.is_plainly(TAKES_A_NAME) {
            words = rest.get(1..).unwrap_or_default();
        } else if first.text.starts_with('-') {
            words = rest;
        } else {
            break;
        }
    }

    words
}

fn is_a_name(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

fn home() -> Option<String> {
    env::home_dir().map(|home| written(&home))
}

fn written(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{HandsOn, Word, handed_on_by};

    const AT: &str = "/opt/tool/bin/tool";

    fn told(words: &[Word]) -> Vec<String> {
        words
            .iter()
            .take_while(|word| word.is_known)
            .map(|word| word.text.clone())
            .collect()
    }

    fn at_its_end(text: &str) -> Vec<String> {
        match handed_on_by(text, Path::new(AT)) {
            HandsOn::AtItsEnd(words) => told(&words),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn what_a_script_hands_on_to_is_found_as_wrappers_are_written() {
        for (text, words) in [
            ("exec /usr/bin/x \"$@\"\n", vec!["/usr/bin/x"]),
            (
                "exec electron43 /usr/lib/h/app.asar \"$@\"",
                vec!["electron43", "/usr/lib/h/app.asar"],
            ),
            (
                "exec env APPDIR=/opt/t /opt/t/AppRun \"$@\"\n",
                vec!["env", "APPDIR=/opt/t", "/opt/t/AppRun"],
            ),
            (
                "prefix=/usr\nexec ${prefix}/share/p/p.py \"$@\"\n",
                vec!["/usr/share/p/p.py"],
            ),
            (
                "HERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\n",
                Vec::new(),
            ),
            (
                "HERE=\"$(dirname \"$0\")\"\nexport HERE\nexec < /dev/null\nexec > >(exec cat)\nexec 2> >(exec cat >&2)\nexec \"$HERE/helium\" \"${FLAGS[@]}\" \"$@\"\n",
                vec!["/opt/tool/bin/helium"],
            ),
            (
                "D=$(cd \"$(dirname \"$0\")/..\" && pwd)\nexec \"$D/lib/run\"",
                vec!["/opt/tool/lib/run"],
            ),
            ("exec \"${0%/*}/real\" $*", vec!["/opt/tool/bin/real"]),
            (
                "exec \"${TOOL_HOME:-/opt/t}/run\" ${1+\"$@\"}",
                vec!["/opt/t/run"],
            ),
            (
                "# it's here\ncat <<'END'\nisn't it\nexec no\nEND\npython3 /usr/share/t/main.py \"$@\"\nexit $?\n",
                vec!["python3", "/usr/share/t/main.py"],
            ),
            (
                "A=b exec -a tool /usr/lib/t \\\n  --fast\n",
                vec!["/usr/lib/t", "--fast"],
            ),
        ] {
            if words.is_empty() {
                assert_eq!(handed_on_by(text, Path::new(AT)), HandsOn::Nowhere);
            } else {
                assert_eq!(at_its_end(text), words, "{text}");
            }
        }
    }

    #[test]
    fn a_script_that_may_hand_on_in_more_than_one_way_tells_them_all() {
        let text = "if [ -x /a ]; then\n  exec /a \"$@\"\nelse\n  exec /b \"$@\"\nfi\n";

        let HandsOn::OnTheWay(ways) = handed_on_by(text, Path::new(AT)) else {
            panic!("it hands on at its end");
        };
        let ways: Vec<Vec<String>> = ways.iter().map(|words| told(words)).collect();

        assert_eq!(ways, [["/a"], ["/b"]]);
    }

    #[test]
    fn what_cannot_be_known_before_it_runs_is_not_guessed() {
        for text in [
            "exec \"$@\"",
            "exec $SOMETHING \"$@\"",
            "exec \"$(find-it)\" \"$@\"",
            "A=/a\nA=/b\nexec $A \"$@\"",
        ] {
            assert_eq!(at_its_end(text), Vec::<String>::new(), "{text}");
        }

        for text in ["echo done\n", "print()\n", "", "exec 2>/dev/null\ntrue\n"] {
            assert_eq!(
                handed_on_by(text, Path::new(AT)),
                HandsOn::Nowhere,
                "{text}"
            );
        }
    }

    #[test]
    fn a_text_that_ends_in_the_middle_is_read_to_its_end() {
        for text in [
            "exec \"", "exec '", "exec $(", "exec ${", "exec `", "cat <<", "a \\", "$", ">",
            "exec >(",
        ] {
            let _ = handed_on_by(text, Path::new(AT));
        }

        assert_eq!(
            handed_on_by("grep \"$@\" \"", Path::new(AT)),
            HandsOn::Nowhere
        );
    }

    #[test]
    fn a_dollar_before_a_closing_quote_is_only_a_dollar() {
        let text = "grep -v \"^$\" /etc/list\nexec /usr/bin/x \"$@\"\n";

        assert_eq!(at_its_end(text), ["/usr/bin/x"]);
    }
}
