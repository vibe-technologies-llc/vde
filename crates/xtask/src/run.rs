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
    const PACKAGE: &str = "vde-kms";

    println!("== build the tests of the planes");

    let built = Command::new("cargo")
        .args(["test", "--package", PACKAGE, "--lib", "--no-run"])
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|source| Error::Spawn {
            program: "cargo",
            source,
        })?;

    if !built.status.success() {
        return Err(Error::StepFailed {
            step: "build the tests of the planes",
            code: built.status.code(),
        });
    }

    let tests = executable_in(&String::from_utf8_lossy(&built.stdout))
        .ok_or(Error::NoTests { package: PACKAGE })?;
    let path = programs.join("vm-planes");

    fs::copy(tests, &path)
        .map(|_| ())
        .map_err(|source| Error::Write { path, source })
}

fn executable_in(messages: &str) -> Option<PathBuf> {
    const NAMED: &str = "\"executable\":\"";

    messages
        .lines()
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
    fn a_program_cargo_built_is_found_in_what_it_says() {
        let messages = concat!(
            r#"{"reason":"compiler-artifact","executable":null}"#,
            "\n",
            r#"{"reason":"compiler-artifact","executable":"/target/debug/tests","fresh":true}"#,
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
