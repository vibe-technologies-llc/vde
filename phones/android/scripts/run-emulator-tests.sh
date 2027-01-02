#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../../.." && pwd)"
ANDROID_DIR="$ROOT_DIR/phones/android"
SDK_DIR="${ANDROID_HOME:-$HOME/Android/Sdk}"
ADB="$SDK_DIR/platform-tools/adb"
EMULATOR="$SDK_DIR/emulator/emulator"
AVDMANAGER="$SDK_DIR/cmdline-tools/latest/bin/avdmanager"
WORK_DIR="${VDE_EMULATOR_WORK_DIR:-$(mktemp -d -t vde-android-emu-XXXXXX)}"
AVD_NAME="vde_test_avd"
EMU_PORT=5554
SERIAL="emulator-$EMU_PORT"
HARNESS_PORT=23834
SYS_IMAGE="${VDE_ANDROID_SYSTEM_IMAGE:-system-images;android-37.2;google_apis;x86_64}"

export ANDROID_HOME="$SDK_DIR"
export ANDROID_AVD_HOME="$WORK_DIR/avd"
export ANDROID_USER_HOME="$WORK_DIR/android-user"

mkdir -p "$ANDROID_AVD_HOME" "$ANDROID_USER_HOME" "$WORK_DIR/harness"

EMU_PID=""
HARNESS_PID=""

cleanup() {
    set +e
    if [ -n "$HARNESS_PID" ]; then
        kill "$HARNESS_PID" 2>/dev/null
        wait "$HARNESS_PID" 2>/dev/null
    fi
    if [ -n "$EMU_PID" ]; then
        "$ADB" -s "$SERIAL" emu kill 2>/dev/null
        wait "$EMU_PID" 2>/dev/null
    fi
    if [ "${VDE_KEEP_WORK_DIR:-0}" != "1" ]; then
        rm -rf "$WORK_DIR"
    fi
}
trap cleanup EXIT

if [ ! -x "$ROOT_DIR/phones/target/debug/a-computer" ]; then
    CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-5}" cargo build --manifest-path "$ROOT_DIR/phones/Cargo.toml" -p a-computer --locked
fi

if [ ! -d "$ROOT_DIR/phones/target/android/jniLibs" ]; then
    CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-5}" cargo xtask phones-android
fi

(
    cd "$ANDROID_DIR"
    ./gradlew assembleDebug assembleDebugAndroidTest -PvdeSkipBridgeBuild=true
)

echo "no" | "$AVDMANAGER" create avd --force --name "$AVD_NAME" --package "$SYS_IMAGE" --device pixel_7
cat >> "$ANDROID_AVD_HOME/$AVD_NAME.avd/config.ini" <<EOF
disk.dataPartition.size=4096M
hw.ramSize=3072
EOF

export QT_QPA_PLATFORM=offscreen
"$EMULATOR" \
    -avd "$AVD_NAME" \
    -port "$EMU_PORT" \
    -no-window \
    -no-audio \
    -no-boot-anim \
    -no-snapshot \
    -no-metrics \
    -gpu guest \
    -wipe-data > "$WORK_DIR/emulator.log" 2>&1 &
EMU_PID=$!

tell_what_went_wrong() {
    echo "== emulator" >&2
    tail -n 60 "$WORK_DIR/emulator.log" >&2
    echo "== crashes" >&2
    timeout 20 "$ADB" -s "$SERIAL" logcat -b crash -d -t 200 >&2 || true
    echo "== errors" >&2
    timeout 20 "$ADB" -s "$SERIAL" logcat -d -t 200 '*:E' >&2 || true
}

is_ready() {
    local booted service

    booted=$(timeout 10 "$ADB" -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') || return 1
    [ "$booted" = "1" ] || return 1

    for service in settings package activity input notification; do
        timeout 10 "$ADB" -s "$SERIAL" shell service check "$service" 2>/dev/null | grep -q ": found" || return 1
    done
}

wait_until_it_stays_ready() {
    local times_ready=0

    for _ in $(seq 1 180); do
        if is_ready; then
            times_ready=$((times_ready + 1))
        else
            times_ready=0
        fi

        if [ "$times_ready" -ge 5 ]; then
            return 0
        fi

        sleep 2
    done

    return 1
}

trap 'tell_what_went_wrong' ERR

"$ADB" -s "$SERIAL" wait-for-device

if ! wait_until_it_stays_ready; then
    echo "emulator failed to boot" >&2
    tell_what_went_wrong
    exit 1
fi

"$ADB" -s "$SERIAL" shell settings put global window_animation_scale 0
"$ADB" -s "$SERIAL" shell settings put global transition_animation_scale 0
"$ADB" -s "$SERIAL" shell settings put global animator_duration_scale 0
"$ADB" -s "$SERIAL" shell input keyevent 82

"$ADB" -s "$SERIAL" install -r -g "$ANDROID_DIR/app/build/outputs/apk/debug/app-debug.apk"
"$ADB" -s "$SERIAL" install -r -g "$ANDROID_DIR/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk"
"$ADB" -s "$SERIAL" shell pm grant org.vde.phone android.permission.POST_NOTIFICATIONS || true
"$ADB" -s "$SERIAL" shell pm grant org.vde.phone android.permission.ACCESS_LOCAL_NETWORK || true
"$ADB" -s "$SERIAL" shell cmd notification allow_listener org.vde.phone/org.vde.phone.service.VdeNotificationListenerService || true

python3 "$ANDROID_DIR/scripts/computer_harness.py" \
    "$ROOT_DIR/phones/target/debug/a-computer" \
    "$HARNESS_PORT" \
    "$WORK_DIR/harness" > "$WORK_DIR/harness.log" 2>&1 &
HARNESS_PID=$!

for _ in $(seq 1 30); do
    if grep -q "harness ready" "$WORK_DIR/harness.log" 2>/dev/null; then
        break
    fi
    sleep 0.5
done

run_inst() {
    local target="$1"
    local out
    out=$("$ADB" -s "$SERIAL" shell am instrument -w -e class "$target" org.vde.phone.test/androidx.test.runner.AndroidJUnitRunner)
    echo "$out"
    if ! echo "$out" | grep -q "OK ("; then
        echo "instrumented test failed: $target" >&2
        tell_what_went_wrong
        exit 1
    fi
}

run_inst "org.vde.phone.EndToEndComputerTest"
run_inst "org.vde.phone.SecurityReviewTest"
run_inst "org.vde.phone.UnsentAfterKillTest#phase1PairGoAwayAndQueueUnsentLinkAndFile"
"$ADB" -s "$SERIAL" shell am force-stop org.vde.phone
sleep 2
run_inst "org.vde.phone.UnsentAfterKillTest#phase2AfterAppKilledVerifyQueuedItemsDelivered"
