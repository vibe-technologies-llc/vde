use std::{fmt, io, path::PathBuf};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no task named; `cargo xtask help` lists them")]
    NoTask,
    #[error("`{word}` is not a task; `cargo xtask help` lists them")]
    UnknownTask { word: String },
    #[error("`{word}` is one word too many; xtask runs one task at a time")]
    WordTooMany { word: String },
    #[error("`{word}` is no wish for a window; `cargo xtask help` lists them")]
    UnknownWish { word: String },
    #[error("`{word}` needs a word after it")]
    NothingSaid { word: String },
    #[error("no Wayland desktop is there to open a window on")]
    NoDesktop,
    #[error("{tool} is not installed; {}", .tool.remedy())]
    ToolMissing { tool: Tool },
    #[error("could not start `{program}`")]
    Spawn {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("the step `{step}` failed (exit code {code:?})")]
    StepFailed {
        step: &'static str,
        code: Option<i32>,
    },
    #[error("could not read {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not write {}", path.display())]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("no Android SDK is there; name its folder in ANDROID_HOME")]
    NoAndroidSdk,
    #[error("no NDK is in {}; install one with the SDK manager", sdk.display())]
    NoNdk { sdk: PathBuf },
    #[error("only a Mac with Xcode can build for iPhones")]
    NeedsAMac,
    #[error("could not tell where the programs were built")]
    NoPrograms,
    #[error("cargo did not say where it built the tests of {package}")]
    NoTests { package: &'static str },
    #[error("there is no kernel at {}; start the computer anew after an update", path.display())]
    NoKernel { path: PathBuf },
    #[error("a virtual machine cannot be told of {}, whose path has a space in it", path.display())]
    Whitespace { path: PathBuf },
    #[error("could not press keys in the virtual machine")]
    Keys {
        #[source]
        source: io::Error,
    },
    #[error("could not plug a headset into the virtual machine")]
    Headset {
        #[source]
        source: io::Error,
    },
    #[error("in the virtual machine this did not come true: {check}")]
    CheckFailed { check: String },
    #[error("the virtual machine stopped before its checks were done; {} may say why", boot_log.display())]
    MachineStopped { boot_log: PathBuf },
    #[error("no scenario named; `cargo xtask help` says how one is written")]
    NoScenario,
    #[error("line {line} of the scenario is not understood: {text}")]
    UnknownAct { line: usize, text: String },
    #[error("line {line} of the scenario could not be done")]
    ActFailed {
        line: usize,
        #[source]
        source: io::Error,
    },
    #[error("line {line} of emoji-test.txt cannot be read")]
    EmojiLine { line: usize },
    #[error("{name} wears a tone, but no emoji without one is listed before it")]
    NoEmojiWithoutTone { name: String },
    #[error("the tones of {text} are not put on by one pattern")]
    TonesWithoutPattern { text: String },
    #[error("{text} has no English name")]
    NoEnglishName { text: String },
    #[error("en.ftl does not say {message}")]
    NoMessage { message: String },
    #[error("could not read the words of the emoji")]
    Words {
        #[source]
        source: Box<vde_words_build::Error>,
    },
    #[error("{} is not a manifest cargo would read", path.display())]
    Manifest {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Formatter,
    Audit,
    Nextest,
    Qemu,
    Virtiofsd,
}

impl Tool {
    pub const fn remedy(self) -> &'static str {
        match self {
            Self::Formatter => "put rust-formatter on PATH",
            Self::Audit => "run `cargo install cargo-audit --locked`",
            Self::Nextest => "run `cargo install cargo-nextest --locked`",
            Self::Qemu => "install QEMU for x86_64 with its SDL window and virtio-gpu-gl",
            Self::Virtiofsd => "install virtiofsd",
        }
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Formatter => "rust-formatter",
            Self::Audit => "cargo-audit",
            Self::Nextest => "cargo-nextest",
            Self::Qemu => "QEMU",
            Self::Virtiofsd => "virtiofsd",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
