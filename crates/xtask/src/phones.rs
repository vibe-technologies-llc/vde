use std::{
    env, fs, io,
    path::{self, Path, PathBuf},
    process::Command,
};

use xtask::{Error, Result};

use crate::run::workspace;

const PHONES: &str = "phones";
const MANIFEST: &str = "phones/Cargo.toml";
const BUILT: &str = "phones/target";
const LIBRARY: &str = "vde_bridge";
const MODULE: &str = "VdeBridge";
const LOWEST_ANDROID: u32 = 29;
const LOWEST_IOS: &str = "17.0";
const ANDROIDS: [Android; 2] = [
    Android {
        target: "aarch64-linux-android",
        linker_set_by: "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
        called_by_android: "arm64-v8a",
    },
    Android {
        target: "x86_64-linux-android",
        linker_set_by: "CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER",
        called_by_android: "x86_64",
    },
];
const ANDROID_LINK: [&str; 4] = [
    "-C",
    "link-arg=-Wl,--no-undefined",
    "-C",
    "link-arg=-Wl,-z,max-page-size=16384",
];
const IPHONES: [&str; 2] = ["aarch64-apple-ios", "aarch64-apple-ios-sim"];

struct Android {
    target: &'static str,
    linker_set_by: &'static str,
    called_by_android: &'static str,
}

#[derive(Clone, Copy)]
enum Tongue {
    Kotlin,
    Swift,
}

impl Tongue {
    const fn name(self) -> &'static str {
        match self {
            Self::Kotlin => "kotlin",
            Self::Swift => "swift",
        }
    }
}

pub fn built_for_android() -> Result<()> {
    goes_to_the_workspace()?;

    let linkers = linkers_of(&newest_ndk(&android_sdk()?)?)?;
    let out = Path::new(BUILT).join("android");

    let mut build = library_for(&ANDROIDS.map(|android| android.target));

    build.env("CARGO_ENCODED_RUSTFLAGS", ANDROID_LINK.join("\u{1f}"));

    for android in &ANDROIDS {
        build.env(
            android.linker_set_by,
            linkers.join(format!("{}{LOWEST_ANDROID}-clang", android.target)),
        );
    }

    done("the library for Android", "cargo", &mut build)?;
    emptied(&out)?;

    let library = format!("lib{LIBRARY}.so");

    for android in &ANDROIDS {
        let folder = out.join("jniLibs").join(android.called_by_android);

        laid(&built(android.target, &library), &folder, &library)?;
    }

    bound(Tongue::Kotlin, &out.join("kotlin"))?;
    println!("laid in {}", out.display());
    Ok(())
}

pub fn built_android_app() -> Result<()> {
    built_for_android()?;

    let sdk = android_sdk()?;
    let project = Path::new(PHONES).join("android");
    let gradlew = project.join("gradlew");

    done(
        "the Android app tests, lint and APK",
        "gradlew",
        Command::new(path::absolute(&gradlew).map_err(|source| Error::Read {
            path: gradlew,
            source,
        })?)
        .current_dir(&project)
        .env("ANDROID_HOME", &sdk)
        .args([
            "testDebugUnitTest",
            "lintDebug",
            "assembleDebug",
            "-PvdeSkipBridgeBuild=true",
        ]),
    )?;
    println!(
        "laid in {}",
        project
            .join("app/build/outputs/apk/debug/app-debug.apk")
            .display()
    );
    Ok(())
}

pub fn built_for_iphones() -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(Error::NeedsAMac);
    }

    goes_to_the_workspace()?;

    let out = Path::new(BUILT).join("ios");
    let framework = out.join(format!("{MODULE}FFI.xcframework"));
    let headers = out.join("headers");
    let swift = out.join("swift");

    done(
        "the library for iPhones",
        "cargo",
        library_for(&IPHONES)
            .env("CARGO_ENCODED_RUSTFLAGS", "")
            .env("IPHONEOS_DEPLOYMENT_TARGET", LOWEST_IOS),
    )?;
    emptied(&out)?;
    bound(Tongue::Swift, &swift)?;

    let header = format!("{MODULE}FFI.h");
    let map = format!("{MODULE}FFI.modulemap");
    let of_the_module = headers.join(format!("{MODULE}FFI"));

    laid(&swift.join(&header), &of_the_module, &header)?;
    laid(&swift.join(&map), &of_the_module, "module.modulemap")?;

    for moved in [header, map] {
        let path = swift.join(moved);

        fs::remove_file(&path).map_err(|source| Error::Write { path, source })?;
    }

    let mut framed = Command::new("xcodebuild");

    framed.arg("-create-xcframework");

    for target in IPHONES {
        framed
            .arg("-library")
            .arg(built(target, &format!("lib{LIBRARY}.a")))
            .arg("-headers")
            .arg(&headers);
    }

    done(
        "the framework for iPhones",
        "xcodebuild",
        framed.arg("-output").arg(&framework),
    )?;
    println!("laid in {}", out.display());
    Ok(())
}

fn goes_to_the_workspace() -> Result<()> {
    let path = workspace();

    env::set_current_dir(&path).map_err(|source| Error::Read { path, source })
}

fn library_for(targets: &[&str]) -> Command {
    let mut build = Command::new("cargo");

    build
        .args(["build", "--manifest-path", MANIFEST])
        .args(["--package", "bridge", "--lib", "--release", "--locked"])
        .args(["--target-dir", BUILT]);

    for target in targets {
        build.args(["--target", target]);
    }

    build
}

fn built(target: &str, library: &str) -> PathBuf {
    Path::new(BUILT).join(target).join("release").join(library)
}

fn bound(tongue: Tongue, out: &Path) -> Result<()> {
    let absolute = |path: &Path| {
        path::absolute(path).map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })
    };

    let debug = absolute(&Path::new(BUILT).join("debug"))?;
    let library = debug.join(format!(
        "{}{LIBRARY}{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    ));

    done(
        "a library to read the bindings from",
        "cargo",
        Command::new("cargo")
            .args(["build", "--manifest-path", MANIFEST])
            .args(["--package", "bridge", "--package", "uniffi-bindgen"])
            .args(["--locked", "--target-dir", BUILT]),
    )?;
    done(
        "the bindings",
        "uniffi-bindgen",
        Command::new(debug.join("uniffi-bindgen"))
            .current_dir(PHONES)
            .arg("generate")
            .arg(&library)
            .args(["--no-format", "--language", tongue.name(), "--out-dir"])
            .arg(absolute(out)?),
    )
}

fn done(step: &'static str, program: &'static str, command: &mut Command) -> Result<()> {
    println!("== {step}");

    let status = command
        .status()
        .map_err(|source| Error::Spawn { program, source })?;

    if status.success() {
        Ok(())
    } else {
        Err(Error::StepFailed {
            step,
            code: status.code(),
        })
    }
}

fn emptied(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => Err(Error::Write {
            path: folder.to_path_buf(),
            source,
        }),
        _ => Ok(()),
    }
}

fn laid(file: &Path, folder: &Path, name: &str) -> Result<()> {
    let path = folder.join(name);

    fs::create_dir_all(folder)
        .and_then(|()| fs::copy(file, &path))
        .map(|_| ())
        .map_err(|source| Error::Write { path, source })
}

fn android_sdk() -> Result<PathBuf> {
    let usual = || env::home_dir().map(|home| home.join("Android/Sdk"));

    env::var_os("ANDROID_HOME")
        .filter(|named| !named.is_empty())
        .map(PathBuf::from)
        .or_else(usual)
        .filter(|sdk| sdk.is_dir())
        .ok_or(Error::NoAndroidSdk)
}

fn newest_ndk(sdk: &Path) -> Result<PathBuf> {
    let folder = sdk.join("ndk");
    let missing = || Error::NoNdk {
        sdk: sdk.to_path_buf(),
    };

    fs::read_dir(&folder)
        .map_err(|_| missing())?
        .filter_map(|entry| {
            let entry = entry.ok()?;

            Some((version(entry.file_name().to_str()?)?, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
        .ok_or_else(missing)
}

fn version(name: &str) -> Option<Vec<u64>> {
    name.split('.').map(|part| part.parse().ok()).collect()
}

fn linkers_of(ndk: &Path) -> Result<PathBuf> {
    let host = match env::consts::OS {
        "macos" => "darwin-x86_64",
        _ => "linux-x86_64",
    };
    let folder = ndk.join("toolchains/llvm/prebuilt").join(host).join("bin");

    match fs::metadata(&folder) {
        Ok(_) => Ok(folder),
        Err(source) => Err(Error::Read {
            path: folder,
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use xtask::Error;

    use super::newest_ndk;

    #[test]
    fn the_newest_ndk_is_taken_by_its_numbers_and_not_by_its_letters() {
        let sdk = env::temp_dir().join(format!("vde-xtask-sdk-{}", process::id()));

        for name in ["9.1.2", "30.0.16248370", "28.2.13676358", "notes"] {
            fs::create_dir_all(sdk.join("ndk").join(name)).unwrap();
        }

        let newest = newest_ndk(&sdk);

        fs::remove_dir_all(&sdk).unwrap();

        assert!(newest.unwrap().ends_with("ndk/30.0.16248370"));
        assert!(matches!(newest_ndk(&sdk), Err(Error::NoNdk { .. })));
    }
}
