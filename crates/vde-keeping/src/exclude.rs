use std::{
    fmt,
    os::{fd::OwnedFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
};

use rustix::fs::{AtFlags, statat};

use crate::{
    error::{Error, Result},
    glob::Glob,
    ids::StoreId,
    sealed::{decoded_config, is_a_config},
    source::beginning_of,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum BuiltInRule {
    Cache,
    AppCache,
    NodeModules,
    Target,
    Trash,
    BuildCache,
    SystemMount,
    BackupStore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExclusionReason {
    CacheDirTag,
    BuiltIn(BuiltInRule),
    UserRule { pattern: String },
    OtherFilesystem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExcludedEntry {
    pub path: PathBuf,
    pub reason: ExclusionReason,
}

#[derive(Clone, Debug)]
struct UserPattern {
    raw: String,
    glob: Glob,
    is_taken_back: bool,
    is_for_folders: bool,
    is_of_the_whole_path: bool,
}

#[derive(Clone, Debug)]
pub struct Exclusions {
    use_built_in: bool,
    respect_cachedir_tag: bool,
    user_rules: Vec<UserPattern>,
}

pub struct Candidate<'a> {
    pub path: &'a Path,
    pub is_in_a_hidden_folder: bool,
    pub above: &'a OwnedFd,
    pub folder: Option<&'a OwnedFd>,
    pub store_id: StoreId,
}

impl BuiltInRule {
    pub const fn description(self) -> &'static str {
        match self {
            Self::Cache => "cache directory (.cache)",
            Self::AppCache => "application cache directory",
            Self::NodeModules => "JavaScript dependencies (node_modules)",
            Self::Target => "build output directory (target)",
            Self::Trash => "trash directory",
            Self::BuildCache => "language build or test cache",
            Self::SystemMount => "virtual or filesystem-internal directory",
            Self::BackupStore => "store of backups",
        }
    }
}

impl fmt::Display for BuiltInRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

impl fmt::Display for ExclusionReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CacheDirTag => f.write_str("directory carries CACHEDIR.TAG"),
            Self::BuiltIn(rule) => write!(f, "built-in rule: {rule}"),
            Self::UserRule { pattern } => write!(f, "user rule: {pattern}"),
            Self::OtherFilesystem => f.write_str("on another filesystem"),
        }
    }
}

impl Default for Exclusions {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl Exclusions {
    pub const fn with_defaults() -> Self {
        Self {
            use_built_in: true,
            respect_cachedir_tag: true,
            user_rules: Vec::new(),
        }
    }

    pub const fn none() -> Self {
        Self {
            use_built_in: false,
            respect_cachedir_tag: false,
            user_rules: Vec::new(),
        }
    }

    pub const fn with_built_in(mut self, enabled: bool) -> Self {
        self.use_built_in = enabled;
        self
    }

    pub const fn with_cachedir_tag(mut self, enabled: bool) -> Self {
        self.respect_cachedir_tag = enabled;
        self
    }

    pub fn add_pattern(&mut self, pattern: &str) -> Result<()> {
        self.user_rules.push(UserPattern::parse(pattern)?);
        Ok(())
    }

    pub(crate) fn leaves_out(&self, candidate: &Candidate<'_>) -> Option<ExclusionReason> {
        let path = candidate.path.as_os_str().as_bytes();
        let name = candidate
            .path
            .file_name()
            .map_or(path, std::ffi::OsStr::as_bytes);

        let mut reason = candidate
            .folder
            .and_then(|folder| self.by_what_it_holds(candidate, folder, name));

        if reason == Some(ExclusionReason::BuiltIn(BuiltInRule::BackupStore)) {
            return reason;
        }

        for rule in &self.user_rules {
            if rule.is_for_folders && candidate.folder.is_none() {
                continue;
            }

            let text = if rule.is_of_the_whole_path {
                path
            } else {
                name
            };

            if rule.glob.matches(text) {
                reason = (!rule.is_taken_back).then(|| ExclusionReason::UserRule {
                    pattern: rule.raw.clone(),
                });
            }
        }

        reason
    }

    fn by_what_it_holds(
        &self,
        candidate: &Candidate<'_>,
        folder: &OwnedFd,
        name: &[u8],
    ) -> Option<ExclusionReason> {
        const CONFIG: usize = 64;

        if let Some(config) = beginning_of(folder, "config", CONFIG)
            && is_a_config(&config)
            && (self.use_built_in
                || decoded_config(&config).is_ok_and(|id| id == candidate.store_id))
        {
            return Some(ExclusionReason::BuiltIn(BuiltInRule::BackupStore));
        }

        if self.use_built_in
            && let Some(rule) = built_in(candidate, name)
        {
            return Some(ExclusionReason::BuiltIn(rule));
        }

        (self.respect_cachedir_tag && is_tagged_as_a_cache(folder))
            .then_some(ExclusionReason::CacheDirTag)
    }
}

impl UserPattern {
    fn parse(raw: &str) -> Result<Self> {
        let invalid = || Error::InvalidPattern {
            pattern: raw.to_owned(),
        };

        let trimmed = raw.trim();
        let (is_taken_back, rest) = trimmed
            .strip_prefix('!')
            .map_or((false, trimmed), |rest| (true, rest));
        let (is_for_folders, rest) = rest
            .strip_suffix('/')
            .map_or((false, rest), |rest| (true, rest));
        let (is_anchored, rest) = rest
            .strip_prefix('/')
            .map_or((false, rest), |rest| (true, rest));

        if rest.is_empty() {
            return Err(invalid());
        }

        Ok(Self {
            raw: trimmed.to_owned(),
            glob: Glob::parse(rest.as_bytes()).ok_or_else(invalid)?,
            is_taken_back,
            is_for_folders,
            is_of_the_whole_path: is_anchored || rest.contains('/'),
        })
    }
}

fn built_in(candidate: &Candidate<'_>, name: &[u8]) -> Option<BuiltInRule> {
    let path = candidate.path.as_os_str().as_bytes();

    match name {
        b".cache" => Some(BuiltInRule::Cache),

        b"Cache" | b"Code Cache" | b"GPUCache" | b"ShaderCache" | b"DawnCache"
        | b"GrShaderCache"
            if candidate.is_in_a_hidden_folder =>
        {
            Some(BuiltInRule::AppCache)
        }

        b"node_modules" => Some(BuiltInRule::NodeModules),
        b"target" if is_built_into(candidate) => Some(BuiltInRule::Target),
        b"Trash" if path.ends_with(b".local/share/Trash") => Some(BuiltInRule::Trash),

        b"__pycache__" | b".pytest_cache" | b".mypy_cache" | b".ruff_cache" => {
            Some(BuiltInRule::BuildCache)
        }

        b".gvfs" | b"lost+found" => Some(BuiltInRule::SystemMount),
        _ if name.starts_with(b".Trash-") => Some(BuiltInRule::Trash),
        _ => None,
    }
}

fn is_built_into(candidate: &Candidate<'_>) -> bool {
    candidate.folder.is_some_and(is_tagged_as_a_cache)
        || ["Cargo.toml", "pom.xml", "build.sbt"]
            .iter()
            .any(|name| statat(candidate.above, *name, AtFlags::SYMLINK_NOFOLLOW).is_ok())
}

fn is_tagged_as_a_cache(folder: &OwnedFd) -> bool {
    const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

    beginning_of(folder, "CACHEDIR.TAG", SIGNATURE.len()).is_some_and(|start| start == SIGNATURE)
}
