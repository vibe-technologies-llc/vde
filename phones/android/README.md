# VDE for Android

The Android app pairs with a computer running VDE over `vde-tether` via `phones/bridge`.

## Prerequisites

- Stable Rust with targets `aarch64-linux-android` and `x86_64-linux-android`
- Java 21
- Android SDK (`ANDROID_HOME` or `~/Android/Sdk`) with platform `android-37.2`, build-tools and an NDK

## Build and test

Build the Rust bridge, run the JVM unit tests, run Android lint and assemble the debug APK:

```sh
cargo xtask phones-android-app
```

Build the shrunk release APK (R8, unsigned by default):

```sh
cd phones/android
./gradlew assembleRelease
```

To sign the release APK with the debug key for local or CI verification:

```sh
cd phones/android
./gradlew assembleRelease -PvdeSignReleaseWithDebug=true
```

Check Gradle formatting:

```sh
java-formatter --check phones/android
```

## Emulator tests against `a-computer`

Start a headless emulator with an `x86_64` system image and run the instrumented suite against `phones/a-computer`:

```sh
phones/android/scripts/run-emulator-tests.sh
```
