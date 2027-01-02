# VDE

A desktop environment for Linux: its own Wayland compositor, display manager, session, shell, toolkit
and applications, drawn with Vulkan and written in Rust.

> **VDE is young.** It can be picked in the login screen of another desktop and lived in: windows, several desktops
> and screens, a panel with a start menu, a clock and a calendar, sound, networks, Bluetooth and the emblems of programs,
> notifications, search, a clipboard that remembers, pictures and films of the screen for other programs, a lock that a finger or a security key opens too,
> a file manager, a text editor, a calculator, the weather and settings, and programs that speak only X11 open too. It has a login screen of its own, which begins other desktops as well and lets a second person sign in beside the first.
> Little of it has been seen on other machines than one with an AMD GPU.
> [`docs/ROADMAP.md`](docs/ROADMAP.md) says what is open.

- **One crash is one crash.** Every part of the shell is a process of its own under a small supervisor.
  A panel that crashes comes back alone; the compositor can be replaced while the display stays open.
- **Colours that are right.** Every screen is corrected by what its EDID says of it.
- **Frames that are on time.** Each screen has its own clock, and variable refresh where it is offered.
- **Wayland first.** No wlroots, no Smithay, no toolkit of others. X11 is a process of its own that runs only while a
  program needs it.

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) says how it is built and why.
[`docs/DESIGN.md`](docs/DESIGN.md) says how it looks, moves and speaks.
[`docs/LANGUAGES.md`](docs/LANGUAGES.md) says how its English is written down, and how another language is added.

## Build

VDE needs a current stable Rust, [`slangc`](https://shader-slang.org) to compile its shaders (Arch has it as
`shader-slang`) and a Vulkan 1.3 driver. Where `slangc` is not on the path, `SLANGC` names it.

```sh
cargo build
cargo run -p vde-compositor -- doctor
```

`doctor` says what this machine offers: its GPUs, its screens with their colours and refresh, and its
input devices. Run in a desktop or on a console of your own.

## Try it

```sh
cargo xtask nested
cargo xtask nested vde-files /usr
cargo xtask nested --screens 2 --size 1920x1080 kwrite
```

shows VDE in a window of the Wayland desktop you are in, within a second once it is built, and opens a program in it if you
name one. It is for trying what was changed: it has a home folder and a message bus of its own, reads a copy of your
`settings.toml`, and reaches neither the sound, the network nor the power of this machine. `--stretches` lets the size of the
window be changed, and `--at-home` gives it your own home folder. Ctrl+Alt+Backspace or closing the window ends it.

```sh
cargo xtask vm
cargo xtask vm kwrite
cargo xtask vm /vde/programs/vde-files /usr
```

shows VDE in a window of the desktop you are in, and opens a program in it if you name one: a virtual machine
that draws with this machine's own AMD GPU. It needs QEMU with its SDL window and `virtio-gpu-gl`, `virtiofsd`
and KVM. The machine reads the files of this one as you do, writes none of them, and has no network.
Ctrl+Alt+Backspace or closing the window ends it. OpenGL goes through Vulkan in there, since the driver for it
cannot name its layouts of memory in a virtual machine.

To have it as a desktop beside the one you have, picked in the login screen:

```sh
cd packaging
makepkg -si
```

makes a package of it for Arch Linux and installs that. `pacman -R vde` takes all of it away again. Elsewhere
`cargo xtask pack /some/folder` builds everything for good and lays it into that folder as a system wants it.
There `setcap 'all=i cap_sys_nice+p' /usr/lib/vde/vde-compositor`, as root and after each update, lets the desktop go before other programs on a busy
machine, as the package does by itself. `vde-compositor doctor` says whether it may.
What a session says of itself is in the journal or the log of the login screen.

The login screen of VDE comes with it and is off until you turn it on. It takes the place of the one you have:

```sh
sudo systemctl enable --force vde-dm.service
```

It is there from the next start of the computer. To go back, enable the one you had in the same way, such as `sddm.service`. Should it ever fail,
Ctrl+Alt+F1 has a plain login. `cargo xtask vm-login` shows it in the virtual machine, where the password is `vde`.

`vde-session`, started from a console of your own, lights the real screens. Ctrl+Alt+F1 to F12 go to another
console, and Ctrl+Alt+Backspace ends it.

To see how quickly it answers and whether it keeps the pace of the screen, start it with a file to write that down in:

```sh
VDE_MEASURES=~/vde-measures.tsv vde-session
```

For every ten seconds in which a screen showed something there is one line for it: tab-separated, under a header, with times
in microseconds. `latency_*` is from a key, a click or a touch to the picture that showed what came of it, `cost_*` the time
a picture took to draw, both as the least, the middle, the 95th of a hundred and the most; `missed` counts the beats of the
screen that a picture came too late for. The file is made anew each time.

The keyboard is that of the machine's console, and a screen is scaled by how dense it is, unless
`~/.config/vde/settings.toml` says otherwise. `cargo xtask vm` reads that file too.
`doctor` names the screens; the one of the virtual machine is `Virtual-1`.

```toml
[keyboard]
layout = "it"

[screens.DP-1]
scale = 1.5

[pointer]
speed = -0.5

[touchpad]
clicks = "by-place"

[panel]
edge = "bottom"
buttons = "icons"
stacked = true
pinned = ["vde-files"]
parts = ["start", "windows", "space", "clipboard", "signs", "day", "time"]

[text]
font = "Inter"
size = 1.1

[notifications]
corner = "bottom-right"

[night-light]
on = true
when = "hours"
from = 20
to = 7
warmth = 3400
```

All of it is in `vde-settings` too, and is worn as soon as it is changed.

## The toolkit elsewhere

`vde-toolkit` opens its windows in any Wayland desktop that takes pictures drawn by the GPU, and takes light or dark
from it. `crates/vde-toolkit/examples/gallery.rs` is a whole program that shows every element:

```sh
cargo run -p vde-toolkit --example gallery
```

`vde-widgets` and `vde-wayland` can also be used without it, by a program that draws for itself.

## Check

`cargo xtask check` is the gate before a push. It needs `rust-formatter`, `cargo-nextest` and
`cargo-audit`. `phones/`, which the apps for phones are built on, is a workspace of its own that it checks too, and
`cargo xtask phones-android` builds that for Android. GitHub Actions runs the same steps on every push to `master` and every pull request
(`.github/workflows/ci.yml`). The tests that need a Vulkan driver or a GPU are left out of it. Those that only draw and
read pixels back run on any Vulkan 1.3 driver, lavapipe among them:

```sh
cargo nextest run -p vde-vk -p vde-render -p vde-compositor --run-ignored all ::drawn::
```

Those that also need a GPU with dma-bufs and modifiers run with all of the above:

```sh
cargo nextest run -p vde-vk -p vde-render -p vde-compositor --run-ignored all
```

The ones that give a film to the card's own encoder and take films from its decoders need FFmpeg and GStreamer with its
VA-API plugins besides, and do nothing without them. The decoders' films are made with FFmpeg's `libx264`, `libx265`,
`libvpx-vp9` and `libsvtav1`, and come over GStreamer's `unixfdsink` and `glupload`.

That a shared screen keeps its colours is tried against a `pipewire` daemon, which the test starts in a
folder of its own and leaves the one of the desktop alone:

```sh
cargo nextest run -p vde-stream --run-ignored all
```

The whole way is measured as well: `vde-cast` itself films a compositor that is made up and draws patches of
colour and light, and a viewer reads each picture by what its format says. It needs a Vulkan driver besides,
lavapipe among them:

```sh
cargo nextest run -p vde-cast --run-ignored all
```

On a GPU with dma-bufs and modifiers those films go into dma-bufs too, and a program of its own, started by the test, reads
them back in every layout of one plane that the card offers, once more under the validation layers where they are installed.
Without such a card that part does nothing.

`cargo xtask vm-test` runs a whole session in the virtual machine, without a window, in seconds: it kills every
part in turn, opens windows and kills their programs, types and clicks in one, switches the console and
leaves by the keyboard. Before that it holds the colours a card's planes show to those that are drawn. It is no part of the gate either.

`cargo xtask vm-try steps.txt pictures` uses the desktop in that machine without a window: it presses, points, types and keeps pictures as the lines of
`steps.txt` say (`hold alt`, `tap tab 2`, `picture list`, `release alt`), or as they are written to it where the file is `-`.

`cargo xtask drives-test` does the same for what changes drives, on drives that are made up. No drive of this machine is touched.
`cargo xtask traffic-test` does the same for what counts the network of apps, over a network that is made up.

## Licence

AGPL-3.0-or-later. The signs are those of [Phosphor](https://phosphoricons.com), under the MIT licence that lies
beside them in `crates/vde-widgets/assets/phosphor`.
