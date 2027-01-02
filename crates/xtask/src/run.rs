use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use xtask::{Error, Result, Tool};

use crate::task::Step;

pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn all(steps: &[Step]) -> Result<()> {
    for tool in steps.iter().filter_map(|step| step.needs) {
        installed(tool)?;
    }

    for step in steps {
        println!("== {}", step.name);

        let status = Command::new(step.program)
            .args(step.args)
            .current_dir(workspace())
            .status()
            .map_err(|source| Error::Spawn {
                program: step.program,
                source,
            })?;

        if !status.success() {
            return Err(Error::StepFailed {
                step: step.name,
                code: status.code(),
            });
        }
    }

    Ok(())
}

pub fn lay_the_pointers(programs: &Path, icons: &Path) -> Result<()> {
    const PROGRAM: &str = "vde-pointers";

    let status = Command::new(programs.join(PROGRAM))
        .arg(icons.join("VDE"))
        .status()
        .map_err(|source| Error::Spawn {
            program: PROGRAM,
            source,
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(Error::StepFailed {
            step: PROGRAM,
            code: status.code(),
        })
    }
}

pub fn lay_the_tests_of_the_planes(programs: &Path) -> Result<()> {
    laid_beside(programs, "vm-planes", "vde-kms", &["--lib"])
}

pub fn laid_beside(
    programs: &Path,
    called: &'static str,
    package: &'static str,
    which: &[&str],
) -> Result<()> {
    println!("== build the tests of {package}");

    let built = Command::new("cargo")
        .args(["test", "--package", package, "--no-run"])
        .args(which)
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| Error::Spawn {
            program: "cargo",
            source,
        })?;

    if !built.status.success() {
        return Err(Error::StepFailed {
            step: "build tests for the virtual machine",
            code: built.status.code(),
        });
    }

    let tests =
        executable_in(&String::from_utf8_lossy(&built.stdout)).ok_or(Error::NoTests { package })?;
    let path = programs.join(called);

    fs::copy(tests, &path)
        .map(|_| ())
        .map_err(|source| Error::Write { path, source })
}

fn executable_in(messages: &str) -> Option<PathBuf> {
    const NAMED: &str = "\"executable\":\"";
    const BUILT_AS_TESTS: &str = "\"test\":true},\"features\"";

    messages
        .lines()
        .filter(|message| message.contains(BUILT_AS_TESTS))
        .filter_map(|message| message.split_once(NAMED)?.1.split_once('"'))
        .map(|(path, _)| PathBuf::from(path))
        .next_back()
}

fn installed(tool: Tool) -> Result<()> {
    let (program, args): (_, &[&str]) = match tool {
        Tool::Formatter => ("rust-formatter", &["--version"]),
        Tool::Audit => ("cargo", &["audit", "--version"]),
        Tool::Nextest => ("cargo", &["nextest", "--version"]),
        Tool::Qemu => ("qemu-system-x86_64", &["--version"]),
        Tool::Virtiofsd => ("virtiofsd", &["--version"]),
    };

    let answered = Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    match answered {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(Error::ToolMissing { tool }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Err(Error::ToolMissing { tool }),
        Err(source) => Err(Error::Spawn { program, source }),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::executable_in;

    #[test]
    fn the_tests_cargo_built_are_found_in_what_it_says_and_no_program_beside_them() {
        let messages = concat!(
            r#"{"reason":"compiler-artifact","executable":null}"#,
            "\n",
            r#"{"profile":{"test":true},"features":[],"executable":"/target/debug/tests"}"#,
            "\n",
            r#"{"profile":{"test":false},"features":[],"executable":"/target/debug/program"}"#,
            "\n",
            r#"{"reason":"build-finished","success":true}"#,
        );

        assert_eq!(
            executable_in(messages).as_deref(),
            Some(Path::new("/target/debug/tests"))
        );
        assert_eq!(executable_in(r#"{"executable":null}"#), None);
    }
}
