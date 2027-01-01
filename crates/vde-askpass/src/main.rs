mod caller;
mod error;
mod mark;
mod memory;
mod prompt;
#[cfg(test)]
mod stand_in;
mod trial;
mod words;

use std::{
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_core::Secret;
use vde_secrets_client::Client;
use vde_work::{Asked, Missed, WantsAnAnswer};
use zeroize::Zeroizing;

use crate::{
    caller::{Caller, Trusted},
    error::{Error, Result},
    mark::{Mark, Source},
    memory::{Entry, Kept},
    prompt::{Hint, Prompt, Reply},
    trial::{REPEATS_WHAT_IT_HEARS, Trial},
};

struct Memory {
    client: Client,
    entry: Entry,
    mark: Mark,
    trial: Option<Trial>,
}

#[derive(Debug)]
enum Recalled {
    Value(Secret),
    Nothing(Option<Missed>),
}

impl Memory {
    fn of(prompt: &Prompt, trusted: &Trusted) -> Option<Self> {
        let entry = Entry::of(&prompt.question, trusted.tool, trusted.folder.as_deref())?;
        let runtime_folder = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())?;
        let client = Client::here().inspect_err(not_asked).ok()?;

        Self::at(client, entry, &runtime_folder, trusted)
    }

    fn at(client: Client, entry: Entry, runtime_folder: &Path, trusted: &Trusted) -> Option<Self> {
        let mark = Mark::by(runtime_folder, trusted.process, &entry)
            .inspect_err(not_noted)
            .ok()?;

        Some(Self {
            client,
            entry,
            mark,
            trial: Trial::of(trusted),
        })
    }

    fn is_known_to_be_wrong(&self, value: &Secret) -> bool {
        let Some((trial, key)) = self.trial.as_ref().zip(self.entry.key()) else {
            return false;
        };

        trial.opens(key, value).map_or_else(
            |error| {
                eprintln!("vde-askpass: the passphrase was not tried: {error}");
                true
            },
            |opens| !opens,
        )
    }

    fn recalled(&self, is_retry: bool) -> Recalled {
        if let Some(source) = self.mark.before() {
            self.forgets();
            return Recalled::Nothing(Some(source.missed()));
        }

        if is_retry {
            return Recalled::Nothing(None);
        }

        match self.entry.remembered(&self.client) {
            Ok(Kept::Value(value)) if self.is_known_to_be_wrong(&value) => {
                self.forgets();
                Recalled::Nothing(Some(Missed::Remembered))
            }

            Ok(Kept::Value(value)) => match self.mark.is_answered_by(Source::Memory) {
                Ok(()) => Recalled::Value(value),

                Err(error) => {
                    not_noted(&error);
                    Recalled::Nothing(None)
                }
            },

            Ok(Kept::OfAnotherKey) => {
                self.forgets();
                Recalled::Nothing(Some(Missed::KeyChanged))
            }

            Ok(Kept::Nothing) => Recalled::Nothing(None),

            Err(error) => {
                not_asked(&error);
                Recalled::Nothing(None)
            }
        }
    }

    fn typed(&self, value: &Secret, is_remembered: bool) {
        if is_remembered
            && !value.is_empty()
            && !self.is_known_to_be_wrong(value)
            && let Err(error) = self.entry.keeps(&self.client, value)
        {
            eprintln!("vde-askpass: it is not remembered: {error}");
        }

        if let Err(error) = self.mark.is_answered_by(Source::Person) {
            not_noted(&error);
        }
    }

    fn forgets(&self) {
        if let Err(error) = self.entry.forgets(&self.client) {
            eprintln!("vde-askpass: what was remembered stays kept: {error}");
        }
    }
}

fn not_asked(error: &vde_secrets_client::Error) {
    eprintln!("vde-askpass: the keyring was not asked: {error}");
}

fn not_noted(error: &io::Error) {
    eprintln!("vde-askpass: what was asked is not noted, so nothing comes from memory: {error}");
}

fn main() -> ExitCode {
    vde_config::speak();

    match done() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => vde_core::outcome("vde-askpass", Err::<(), _>(error)),
    }
}

fn done() -> Result<bool> {
    const AS_A_HELPER_OF_GIT: &str = "credential";

    let mut words = env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned());

    let question = words.next().ok_or(Error::NoQuestion)?;

    if env::var_os(REPEATS_WHAT_IT_HEARS).is_some() {
        repeats_what_it_hears()?;
        return Ok(true);
    }

    if question == AS_A_HELPER_OF_GIT
        && let Some(operation) = words.next()
    {
        hears_git(&operation)?;
        return Ok(true);
    }

    answers(&question)
}

fn answers(question: &str) -> Result<bool> {
    let hint = Hint::said(env::var("SSH_ASKPASS_PROMPT").ok().as_deref());
    let prompt = prompt::read(question, hint);
    let caller = Caller::of_this_process();

    let memory = caller
        .trusted
        .as_ref()
        .and_then(|trusted| Memory::of(&prompt, trusted));

    keeps_to_itself();

    let mut missed = prompt.is_retry.then_some(Missed::Typed);

    match memory
        .as_ref()
        .map(|memory| memory.recalled(prompt.is_retry))
    {
        Some(Recalled::Value(value)) => {
            says(value.reveal())?;
            return Ok(true);
        }

        Some(Recalled::Nothing(why)) => missed = why.or(missed),
        None => {}
    }

    let wants = WantsAnAnswer {
        asker: caller.asker,
        question: prompt::shown(&prompt.question),
        can_be_remembered: memory.is_some(),
        missed,
    };
    let Some(answered) = wants
        .put(&Asked::default())
        .map_err(|source| Error::NotShown { source })?
    else {
        return Ok(false);
    };

    if let Some(memory) = &memory {
        memory.typed(&answered.said, answered.is_remembered);
    }

    match prompt.reply {
        Reply::Typed => says(answered.said.reveal())?,
        Reply::Yes => says("yes")?,
        Reply::Nothing => {}
    }

    Ok(true)
}

fn repeats_what_it_hears() -> Result<()> {
    const MOST: usize = 4 << 10;

    let mut heard = Zeroizing::new(String::with_capacity(MOST));

    keeps_to_itself();
    io::stdin()
        .lock()
        .take(MOST as u64)
        .read_to_string(&mut heard)
        .map_err(|source| Error::NotHeard { source })?;
    says(heard.lines().next().unwrap_or_default())
}

fn hears_git(operation: &str) -> Result<()> {
    const MOST: usize = 64 << 10;

    let mut told = Zeroizing::new(String::with_capacity(MOST));

    io::stdin()
        .lock()
        .take(MOST as u64)
        .read_to_string(&mut told)
        .map_err(|source| Error::NotHeard { source })?;

    if operation != "erase" {
        return Ok(());
    }

    let client = Client::here().map_err(|source| Error::NotForgotten { source })?;

    keeps_to_itself();
    memory::forgets_a_rejected_login(&client, &told)
        .map_err(|source| Error::NotForgotten { source })
}

fn keeps_to_itself() {
    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-askpass: other programs may look into it: {errno}");
    }
}

fn says(answer: &str) -> Result<()> {
    let mut out = io::stdout().lock();

    out.write_all(answer.as_bytes())
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush())
        .map_err(|source| Error::NotSaid { source })
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, Permissions},
        os::unix::{fs::PermissionsExt, net::UnixStream},
        path::PathBuf,
        process,
    };

    use vde_core::Secret;
    use vde_secrets_client::Client;
    use vde_work::Missed;
    use zbus::{Connection, Guid, block_on, connection::Builder};

    use super::{Memory, Recalled};
    use crate::{
        caller::{Process, Tool, Trusted},
        memory::{Entry, forgets_a_rejected_login},
        prompt::{self, Hint},
        stand_in::{Shelf, Stored, keeps},
        trial::Trial,
    };

    struct Desk {
        shelf: Shelf,
        folder: PathBuf,
        bus: Connection,
        service: Connection,
    }

    impl Desk {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-askpass-{name}-{}", process::id()));
            let shelf = Shelf::default();
            let (ours, theirs) = UnixStream::pair().unwrap();

            let served = shelf.served(Builder::unix_stream(ours).server(Guid::generate()).p2p());
            let (service, bus) = block_on(async {
                let client = Builder::unix_stream(theirs).p2p().build();
                let (service, bus) = futures_of_both(served.build(), client).await;

                (service.unwrap(), bus.unwrap())
            });

            fs::create_dir_all(&folder).unwrap();

            Self {
                shelf,
                folder,
                bus,
                service,
            }
        }

        fn asked(&self, question: &str, tool: Tool, process: i32) -> Memory {
            let prompt = prompt::read(question, Hint::Answer);
            let trusted = Trusted {
                tool,
                process: Process {
                    id: process,
                    began: 1,
                },
                folder: Some(self.folder.clone()),
            };

            let entry = Entry::of(&prompt.question, tool, trusted.folder.as_deref()).unwrap();
            let client = Client::over(self.bus.clone()).unwrap();

            Memory::at(client, entry, &self.folder, &trusted).unwrap()
        }

        fn signing(&self, question: &str, process: i32) -> Memory {
            let keygen = self.folder.join("keygen");

            fs::write(
                &keygen,
                "#!/bin/sh\nread -r said\n[ \"$said\" = \"$(cat \"$3\")\" ]\n",
            )
            .unwrap();
            fs::set_permissions(&keygen, Permissions::from_mode(0o755)).unwrap();

            Memory {
                trial: Some(Trial::by(keygen)),
                ..self.asked(question, Tool::SshKeygen, process)
            }
        }

        fn kept(&self) -> Vec<(String, String)> {
            self.shelf
                .all()
                .into_iter()
                .map(|item| (item.label, String::from_utf8(item.value).unwrap()))
                .collect()
        }

        fn key(&self) -> String {
            let key = self.folder.join("id_test");

            fs::write(&key, "a key").unwrap();
            key.display().to_string()
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    async fn futures_of_both<A, B>(
        first: impl Future<Output = A>,
        second: impl Future<Output = B>,
    ) -> (A, B) {
        let mut first = std::pin::pin!(first);
        let mut second = std::pin::pin!(second);
        let (mut one, mut other) = (None, None);

        std::future::poll_fn(|context| {
            if one.is_none()
                && let std::task::Poll::Ready(value) = first.as_mut().poll(context)
            {
                one = Some(value);
            }

            if other.is_none()
                && let std::task::Poll::Ready(value) = second.as_mut().poll(context)
            {
                other = Some(value);
            }

            if one.is_some() && other.is_some() {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;

        (
            one.expect("the first is done"),
            other.expect("and the second"),
        )
    }

    fn value(recalled: Recalled) -> String {
        match recalled {
            Recalled::Value(value) => value.reveal().to_owned(),
            Recalled::Nothing(why) => panic!("nothing is recalled: {why:?}"),
        }
    }

    fn nothing(recalled: Recalled) -> Option<Missed> {
        match recalled {
            Recalled::Value(_) => panic!("something is recalled"),
            Recalled::Nothing(why) => why,
        }
    }

    #[test]
    fn what_was_typed_and_to_be_remembered_answers_the_next_process_that_asks() {
        let desk = Desk::new("remembered");
        let question = format!("Enter passphrase for key '{}': ", desk.key());

        let first = desk.asked(&question, Tool::Ssh, 1);

        assert_eq!(nothing(first.recalled(false)), None);

        first.typed(&Secret::of("forgotten at once"), false);

        assert_eq!(desk.kept(), []);

        first.typed(&Secret::of("pass phrase ö"), true);

        assert_eq!(
            desk.kept(),
            [("SSH key id_test".to_owned(), "pass phrase ö".to_owned())]
        );
        assert_eq!(
            value(desk.asked(&question, Tool::Ssh, 2).recalled(false)),
            "pass phrase ö"
        );
        assert_eq!(
            value(desk.asked(&question, Tool::Ssh, 3).recalled(false)),
            "pass phrase ö"
        );
    }

    #[test]
    fn a_passphrase_to_sign_with_is_kept_and_given_only_once_it_is_known_to_open_the_key() {
        let desk = Desk::new("signing");
        let key = desk.key();
        let question = format!("Enter passphrase for \"{key}\": ");

        desk.signing(&question, 1)
            .typed(&Secret::of("mistyped"), true);

        assert_eq!(desk.kept(), []);

        desk.signing(&question, 2).typed(&Secret::of("a key"), true);

        assert_eq!(value(desk.signing(&question, 3).recalled(false)), "a key");
        assert_eq!(
            value(desk.asked(&question, Tool::Ssh, 4).recalled(false)),
            "a key"
        );

        desk.asked(&question, Tool::Ssh, 5)
            .typed(&Secret::of("wrong for ssh"), true);

        assert_eq!(
            nothing(desk.signing(&question, 6).recalled(false)),
            Some(Missed::Remembered)
        );
        assert_eq!(desk.kept(), []);
    }

    #[test]
    fn a_question_that_comes_back_from_the_same_process_is_never_answered_from_memory_again() {
        let desk = Desk::new("wrong");
        let question = "ada@files.example's password: ";

        desk.asked(question, Tool::Ssh, 1)
            .typed(&Secret::of("old"), true);

        let asking = desk.asked(question, Tool::Ssh, 2);

        assert_eq!(value(asking.recalled(false)), "old");

        let again = desk.asked(question, Tool::Ssh, 2);

        assert_eq!(nothing(again.recalled(false)), Some(Missed::Remembered));
        assert_eq!(desk.kept(), []);

        again.typed(&Secret::of("new"), true);

        assert_eq!(
            desk.kept(),
            [(
                "SSH password of ada on files.example".to_owned(),
                "new".to_owned()
            )]
        );
        assert_eq!(
            nothing(desk.asked(question, Tool::Ssh, 2).recalled(false)),
            Some(Missed::Typed)
        );
        assert_eq!(desk.kept(), []);
    }

    #[test]
    fn a_retry_that_ssh_add_tells_of_is_not_answered_from_memory() {
        let desk = Desk::new("retry");
        let key = desk.key();

        desk.asked(&format!("Enter passphrase for {key}: "), Tool::Ssh, 1)
            .typed(&Secret::of("kept"), true);

        let retry = desk.asked(
            &format!("Bad passphrase, try again for {key}: "),
            Tool::Ssh,
            2,
        );

        assert_eq!(nothing(retry.recalled(true)), None);
    }

    #[test]
    fn what_was_remembered_for_a_key_that_has_changed_is_forgotten() {
        let desk = Desk::new("changed");
        let key = desk.key();
        let question = format!("Enter passphrase for {key}: ");

        desk.asked(&question, Tool::Ssh, 1)
            .typed(&Secret::of("of the old key"), true);
        fs::write(&key, "another key altogether").unwrap();

        assert_eq!(
            nothing(desk.asked(&question, Tool::Ssh, 2).recalled(false)),
            Some(Missed::KeyChanged)
        );
        assert_eq!(desk.kept(), []);
    }

    #[test]
    fn what_another_tool_keeps_for_a_key_is_read_and_left_to_it_when_ours_is_kept() {
        let desk = Desk::new("others");
        let key = desk.key();
        let question = format!("Enter passphrase for {key}: ");
        let theirs = Stored {
            label: "Unlock password for: ada".to_owned(),
            attributes: [
                ("unique".to_owned(), format!("ssh-store:{key}")),
                (
                    "xdg:schema".to_owned(),
                    "org.freedesktop.Secret.Generic".to_owned(),
                ),
            ]
            .into(),
            value: b"theirs".to_vec(),
        };

        block_on(keeps(
            &desk.shelf,
            desk.service.object_server(),
            theirs,
            false,
        ));

        assert_eq!(
            value(desk.asked(&question, Tool::Ssh, 1).recalled(false)),
            "theirs"
        );
        assert_eq!(
            nothing(desk.asked(&question, Tool::Ssh, 1).recalled(false)),
            Some(Missed::Remembered)
        );
        assert_eq!(desk.shelf.all().len(), 1);

        desk.asked(&question, Tool::Ssh, 2)
            .typed(&Secret::of("ours"), true);

        assert_eq!(desk.shelf.all().len(), 2);
        assert_eq!(
            value(desk.asked(&question, Tool::Ssh, 3).recalled(false)),
            "ours"
        );
    }

    #[test]
    fn a_login_that_git_says_was_rejected_is_forgotten_with_its_name_and_no_other() {
        let desk = Desk::new("rejected");
        let remembers = |question: &str, value: &str| {
            desk.asked(question, Tool::GitRemote, 1)
                .typed(&Secret::of(value), true);
        };

        remembers("Username for 'https://git.example': ", "ada");
        remembers("Password for 'https://ada@git.example': ", "token");
        remembers("Password for 'https://ada@other.example': ", "another");

        let client = Client::over(desk.bus.clone()).unwrap();

        forgets_a_rejected_login(
            &client,
            "protocol=https\nhost=git.example\nusername=ada\npassword=token\n",
        )
        .unwrap();

        assert_eq!(
            desk.kept(),
            [(
                "git password for other.example".to_owned(),
                "another".to_owned()
            )]
        );
    }
}
