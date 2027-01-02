# Roadmap

Open work only. An item is cut when it lands, never ticked; what it established goes into
[`ARCHITECTURE.md`](ARCHITECTURE.md), and what it left over becomes an item of its own.

| Complexity | Meaning |
|---|---|
| `S` | one function or file, a test beside it |
| `M` | several modules of one crate, or a design choice inside it |
| `L` | several crates, a new subsystem or open-ended work |

The milestones are in order, and so are the items within each. Where two compete, the one that makes what is
seen answer sooner goes first.

## Being built right now

Look here before an item is begun, and push a line of its own here first, so that nothing is built twice. A line goes as its work lands.

- Chosen by the user and built one after another, so please leave how these look: Settings, the taskbar with every item set up by itself on its page in
  Settings, archives, disks, disk usage, keyring, downloads, weather and the calculator, the start menu, menus and questions, clipboard, emoji picker, lock and login screen, Alt+Tab with the overview, quick settings and notifications, screenshots and recording, the first start, the text editor, the image viewer, the terminal, the camera, fonts (done);
  backup (to come). The window of backup gets its look once it is on `master`: go on with what they do, their look comes after.
- The list "What is kept" below: erasing parts the system uses, replacing for good, the backups, pinned items of the clipboard, and files saved right before a power cut.
- `vde-play`, the player of films and music: look A was chosen, and it is being built with FFmpeg in a process of its own (`vde-decoding`, `vde-playing`, `Element::Film`, `Speaker` in `vde-stream`, `vde-play`).
- The bounds on what a program may hold of the compositor (section 1, "What a program can do to the desktop"): open files sent along, chains of popups and things no `Tally` counts.
- AirPods (section 6): the settings of noise control, AAC by itself where no codec was chosen, and music that pauses when a bud is taken out.

## 1. What goes wrong today

Found by reading the code, not by running it: each begins with a test that shows it.

### What a program can do to the desktop

- [S] A program that sends open files along with requests that take none fills the compositor's table of files: `in_fds` of `vendor/wayland-backend` (`rs/socket.rs`) keeps them all for as long as the program is
  connected, and `Counts::Files` never sees them. Then no program can connect, share memory or draw. More than a few left over end the connection, as in libwayland. Ask the published crate for the same.
- [S] Popups opened each from the one before have no limit but the 4096 surfaces of a program, and `dismiss` (`shell/popup.rs`) looks for each parent of each popup along the whole list: thousands in one chain hold
  the desktop still for seconds. A depth of 32, as subsurfaces have, also in `give_to_a_part`, and popups found by their surface.
- [S] The keymap of a virtual keyboard (`shell/typed.rs`) is read and copied, up to 1 MiB, on the thread that draws before it is asked whether the keyboard was refused, still waits or has sent too many. A file on a
  share that hangs holds the desktop. Ask first, count the keyboards of a program, and take only sealed memory or read elsewhere.
- [S] An offer of the clipboard, of the selection or of a drag that a program got before the lock is still read behind it: `receive` of `wl_data_offer` and `zwp_primary_selection_offer_v1` does not ask
  `is_locked`, as `receive_from_control` does.
- [S] Three things a program may make without end, as no `Tally` counts them: parameters of a dma-buf that is never made (`shell/drawn.rs`), sessions for the pointer's picture (`shell/capture.rs`), each of which is gone
  through whenever the pointer moves, and feedback that waits for a picture (`shell/presented.rs`).
- [S] `vde-x11` takes what an X11 program copied as one property of any size (`FromX11::takes`), up to 32 at once: read it in pieces and give up past a limit.
- [S] What a tray program sends has no limit but that of a D-Bus message (`vde-status/src/emblems.rs`): pictures are copied and multiplied whole before they are made small, and the entries of a menu and the length
  of titles are not counted. `StatusNotifierItemRegistered` is believed from anybody, not only from the watcher.
- [S] Programs without a known name share one question about the screen (`vde-portal/src/seeing.rs`): a yes for one, "once", lets in every other that waits as `?`. Each needs a question of its own.
- [S] `vde-portal` does not ask whether it is the portal that calls in `AddNotification`, `RemoveNotification`, `CreateMonitor` and `Close` of sessions and requests, as it does everywhere else. So a program outside a
  sandbox can post and take away notices in the name of another app, and end what another shares.
- [S] One notice that is slow to read or to be shown holds up those of all apps, as the list in `vde-portal/src/notification.rs` stays locked meanwhile.

### Logging in

- [S] A name typed at the login screen is made part of a path unchecked (`look_of` of `vde-greet`): `/tmp/x` or `../x` has the login screen wear, and keep, the `settings.toml` that somebody laid there. `is_a_name`
  is asked before the name is used, and `look_of` refuses what is more than one name.
- [S] `vde-consent` leaves a security key asked for the person before, when the list of people arrives and another comes first, so a touch then counts as a wrong try for them. It also goes on blinking once an account was not
  found or the directory is silent. `by_key.stops()` is missing in three branches of `hear`.
- [S] A lock that covers the screens in the very moment the computer falls asleep can leave `vde-lock` holding the sleep up until logind loses its patience: `is_covered` is asked outside the lock of `held`.

### What is kept

- [S] `vde-disks` offers to erase parts the system or other people use, if they are mounted below a folder it guards and not at it: `/home/anna`, `/var/lib`, `/usr/local` (`is_of_the_machine` in
  `vde-drives/src/machine.rs`). Only a file that happens to be open there stops it. Homes and all below `/usr`, `/var`, `/etc`, `/nix`, `/opt`, `/srv` and `/root` count too; a drive for games somewhere in a home should stay free.
- [S] Replacing for good, offered where there is no trash as on many shares, deletes what is there before the new one has arrived (`bring` in `vde-work/src/work.rs`), when a file takes the place of a folder or a folder that of a
  file. If the copy then fails, both are missing. Put the old one aside under another name, and delete it once the new one stands.
- [S] `vde-keeping` waits 30 s for its claim and its backup to be listed and then goes on: `retirements_before` reads the retirements without having been seen, and a backup that is not listed is told as done with step 7 of
  `BACKUP-FORMAT.md` left out. Drives list at once, so this comes before any store that lags, such as SFTP, S3 or NFS.
- [S] `vde-keeping`: a backup fails whole if another computer deletes an older one while `parent_of` reads through them. One that is gone is passed over, as `live.rs` and `check.rs` do.
- [S] `vde-keeping`: on links, pipes and devices `trusted.*` attributes come back though nobody asked for privileges: `gives_metadata_without_opening` does not ask `is_a_privilege`.
- [S] A pinned item of the clipboard is renamed into place without being synced, so a power cut can lose it, and its file is named by `DefaultHasher`, which another version of Rust may change: then an item that was let go comes
  back at the next start (`vde-clipboard/src/pinned.rs`). Files with the old names are taken over.
- [S] The editor says a file is saved before its folder was synced (`saved` in `vde-work/src/saving.rs`), so a power cut right after can take a new file away.

### Files, the network and phones

- [M] With a proxy set, torrents go past it: only uTP is switched off (`Swarms::open` in `vde-fetching/src/torrent/mod.rs`), while peers over TCP, the DHT, the search in the local network and trackers over UDP
  tell everybody one's own address. They go through a SOCKS proxy or not at all, and the window says which.
- [M] The terminal decodes pictures itself, those of kitty's protocol, PNG, JPEG and Sixel, from whatever is printed in it, a far computer's output too (`vde-vt-pictures`, `shell.rs`). All its windows are one process, so a
  picture that breaks a decoder or asks for all memory takes them all along. Through `vde-apart`, as everywhere else. One picture may also outgrow `MOST_BYTES_HELD`, as the one just kept is never dropped.
- [S] A server that answers every signed-in request with 401 and `stale=true` is asked again without end (`travel` in `vde-fetching/src/http/client.rs`). Once or twice is enough.
- [S] What a provider of downloads names may not lead into the local network, but a redirect from there may (`real_link` in `vde-fetch/src/providers/errands.rs` looks at the first address only). `Manners` has to
  know it.
- [S] A program in the terminal, in a tab behind too, writes up to 24 MB into the clipboard unasked (OSC 52, and `Copy` of iTerm2). A limit of about 1 MiB, only from the pane in use, and a switch in the settings.
- [S] A single packed file (`.gz`, `.xz`, `.zst`, `.bz2`) is unpacked whole, up to 64 GiB, only to tell its size in the list (`listed_alone` in `vde-packing/src/unpacking.rs`). Past a modest measure the list says that the size is
  not known.
- [S] A phone hides `Android/data` and `Android/obb` from a computer that browses it, but lets it rename `Android`, after which both lie open (`vde-tether/src/sftp`). Nothing above a hidden folder is renamed or deleted, and a
  link that leads into one is refused.
- [S] `phones/android` decodes pictures of notices and covers in full size, so a small PNG of 16384 × 16384 ends the app. Measured first and made smaller while decoding, in one place for all three.
- [S] `phones/android` tells a computer which app stopped playing even if it was not allowed to know what plays: `broadcastPlayingEnded` does not ask, as `broadcastControllerState` does.

### Editor, calculator and toolkit

- [S] The calculator loses the unit of an answer that is too long for its row, in the list and in "Copy with calculation": `5 km in mi = 3.106856`. `fitted_for_room` reckons the number anew and does not put
  `answer.unit` back.
- [S] Where the clock has twice twelve hours, `0:30` typed as a time of day is offered for the afternoon as well (`read_time_of_day` in `vde-dates`): only 1 to 12 have two meanings.
- [S] A long field of one line is cut between two letters that the font moves closer together: with a proportional Japanese font "ト。" stands 0.26 px apart from the
  uncut line, and `a_cut_long_field_places_every_letter_where_shaping_the_whole_line_does` fails where such a font is installed. Cut elsewhere, or bring a font of its own.
- [S] A drag is told to `update` for every move the mouse sends, and the page is laid out for each, which a mouse of 8000 Hz makes too much on a deep page: 0.1 to 0.25 ms a move. Fewer moves would be other messages to programs, so it has to be settled first whether a program may miss the ones between two pictures.

## 2. What programs may do

Security comes first here. Each protocol is offered to everybody, to programs outside a sandbox or to nobody but VDE's own, and what gives power over others only to
the programs the person allowed it.
A program without a sandbox runs as the person and can do what the person can, so what it is refused keeps honest programs in bounds and is no wall;
the settings say so. For one in a sandbox it is a wall.

- [S] Permissions seen to work with a panel, a dock and an automation tool of others, and which of them are so bound to a program that it is no use without them that they are
  asked for in one go.
- [S] `vendor/wayland-backend` given up for the published one once that hears each program for a share as well (issue 994 of `wayland-rs`).

## 3. A window

- [S] The list of Alt+Tab felt on real hardware: how fast a wheel and two fingers on a touchpad lead through it, and the time from the last key to the window in front on a real screen, which
  is 10 to 12 ms in the virtual machine at 75 Hz.
- [S] The prompt of a real `pkexec` clicked past, typed beside and moved by its bar, in a session with polkit, which the virtual machine has not.
- [S] A window thrown to the edge of the screen or beside another by a finger or a pen lands in the tree as it does by the mouse, tried on real hardware.
- [S] Arranged windows tried for days in a real session, with browsers, terminals, games and Wine.
- [M] Steam, real games, Wine and older tools that speak X11 tried for hours in a real session. A small SDL game does all it should.
- [S] Desktops of each screen on their own seen on two real screens, and which one each screen shows kept for the compositor that comes after one that failed.
- [M] A window drawn by one GPU seen on the screens of another with two real cards, AMD with Intel and NVIDIA beside either: that each takes the
  copies the other lends in rows or they go through the processor, in which layouts, how long a copy of a whole screen takes, and that nothing tears.
  Films and shares of either card's screens seen there too, of a window that is moved from the one to the other and of a part across screens of both:
  which way each takes, through memory of the card or shared memory, and that a film goes on without a gap as the way changes.
- [S] Touchpads, touchscreens and pointers that are quicker with haste felt on real hardware, and their numbers set by it.
- [S] Drawing tablets and pen displays of Wacom, Huion and XP-Pen tried on real hardware: tilt, rotation, the airbrush, pads with their rings,
  strips, dials and the lamps of their modes, and how long a stroke takes to be seen.
- [S] A hand that rests on a pen display while the pen is near is not taken for fingers.
- [S] What a program calls the buttons, rings, strips and dials of a pad shown while they are used, and their keys that open settings or help.
- [M] Input methods tried in a real session: fcitx5, ibus, squeekboard and wtype, what programs that do not speak
  `text-input-v3` need to be told by the session, and one that stops answering while it holds the keys.
- [M] Headsets for virtual reality tried for real, with SteamVR and with Monado: that one is offered and lit in all its modes beside the screens, also where these leave
  little bandwidth, that the program goes on after another console was shown, whether SteamVR asks itself or through Xwayland, which is refused, and whether the machine
  rests while only the headset is used. What Steam from Flathub needs, as no sandbox is lent one.
- [S] The stick of a laptop's keyboard, which scrolls while the middle button is held, felt on a real one.
- [S] Tabs dragged out of Files, the editor, Firefox and Chromium tried in a real session, on a scaled screen and on two screens.

## 4. Nothing brings it down

## 5. Right colours, on time

- [S] A photograph in Display P3 seen in `vde-view` on a real wide screen, its window going to half floats and back
  as the picture and the screen change: the software driver has no such buffers to share.
- [S] Colours changed by the planes, seen on a real AMD card beside what the shader draws, on a wide screen and with HDR: that they are the same (the card
  keeps fewer bits of a matrix than it is given), that no frame flashes as a picture comes and goes, and that a
  console or another desktop entered meanwhile does not keep them. Whether light below nothing is cut off there, so that a screen whose corners lie a little inside sRGB can have it
  too, and whether the pointer keeps its colours over such a plane. On Intel, that the chain is as expected and refused.
- [S] Films in YUV (NV12 and P010) taken from real decoders on other makers' cards, with the validation layers of Vulkan on: `mpv` on
  NVIDIA, whose planes come in two files, and on Intel.
- [S] Ten bits a colour without HDR seen on real screens: the night light and HDR on and off, a full-screen game that does not wait for the beat, screens behind a hub and a dock that has no room
  for all, a cable that carries no more than eight bits, and a cable that is only just good enough at the higher clock.
- [S] HDR seen on a real screen: its signal, its white, SDR windows beside HDR ones and the pointer over both.
- [S] A measured ICC profile, `vcgt` and a chosen white seen on real screens and measured there.
- [S] The compositor seen to go before other programs on a busy machine: from the package, whose permission AMD's driver takes for a queue of high priority, and from a build without it
  with `rtkit` installed.
- [S] A picture scaled by the screen's own plane seen on real cards: that a change of size needs no modeset and does not flicker, that the pointer
  keeps its plane over it, that flips at once go on after the first, and how it looks beside the shader's.
- [S] Variable refresh without a flicker as the pace changes, seen on real screens.
- [S] Pictures shown without waiting for the beat, seen with games on real screens. The virtual machine has no such flips.
- [S] The pointer of a virtual machine seen in its window (`cargo xtask vm`, and VMware, VirtualBox and QXL): that it
  lies at the host's pointer with its tip right, also when larger, animated and on a turned screen, with a mouse that is
  grabbed as with a tablet, and that none is left behind or doubled where it is drawn with the rest.
- [S] A program's picture on the plane above the rest seen on AMD, Intel and NVIDIA cards: that it goes there and
  comes back without a flicker or a hole, that `zpos` tells the truth, and which cards take one that is scaled.
- [S] Latency and missed beats measured on real hardware with `VDE_MEASURES`, among them frames in which only the
  pointer's plane moves, and what they say written down.
- [S] The third image seen on a real screen: frames drawn slower than a beat (integrated graphics, or a card held at its lowest clock) come at the
  card's own rate, `VDE_MEASURES` counts next to no missed beats, and nothing jumps as the image comes and goes.
- [S] The overview measured on integrated graphics with large windows: pictures made smaller are mixed in light, which takes about three times as long
  as before (six windows of 4K: 1.6 ms on an RX 9070 XT, 0.6 before).
- [S] The night light seen on real screens: its table on AMD, Intel and NVIDIA cards, with HDR, the pointer's plane and variable refresh, and that a
  console or another desktop gets its own colours back.
- [S] The brightness of screens on a cable tried on many monitors, through docks and hubs, and what one does that says it hears and does not.
- [S] Films drawn into dma-bufs in ten bits, half floats and with alpha (`BGRA`, of windows), seen on Intel and NVIDIA cards, by the tests of
  `vde-render` and `vde-cast` that hold every layout to its pixels on AMD.
- [S] PQ that does not say how bright it gets, measured in the picture itself, seen on real cards and screens: what the pass costs on Intel and NVIDIA
  (`what_measuring_the_light_of_a_picture_costs` in `vde-vk` tells it), how a cut, a slow fall and the first frame at 1000 nits
  look, and a window that goes onto a plane and off it.
- [S] Films seen on a real screen of 144 Hz and more and with variable refresh: as many pictures as were asked for, and the game that is filmed
  loses none by it.
- [S] Films in NV12 and P010 for encoders seen on Intel and NVIDIA cards, and taken by the encoders of FFmpeg. On AMD GStreamer's take them. OBS, GStreamer and
  WebRTC name no matrix or range in what they ask for, so they get RGB until they do: ask them to, rather than let them misread the colours.
- [S] How films in NV12 and P010 lie in memory seen on Intel and NVIDIA cards, with the validation layers on: which layouts go as one picture of two planes and which as
  two over one memory, and that Intel's media driver finds the colour (`filming/parted.rs`). Both ways are right on an RX 9070 XT or lavapipe.
- [S] Programs' pictures whose file lacks the padding a card asks for, tried on NVIDIA cards, where the driver may count it, and on Intel, whose driver refuses them (`memory.rs`, `bytes_read_of`).
- [S] HDR in films tried with OBS and a browser, and written down what each of them takes. What `vde-cast` hands over is measured by a viewer of
  our own (`crates/vde-cast/tests/cast`).

## 6. A shell

- [S] Movement, Flow and Hinge: the rows of menus and leaves after one another, the icon in the taskbar that answers a window put away, and the lock's clock
  that rises.
- [S] What a VPN asks as it is turned on, tried with real servers of OpenVPN and vpnc, a code from them among it.
- [S] A VPN of OpenConnect tried with a real server that signs in on the web. Only what OpenConnect itself opens in a browser works, which is the way of
  AnyConnect: a server that asks for a name and a password in a form of its own, and the web pages of GlobalProtect and others, are still told as not supported.
- [S] A hidden network of WPA3 with keys of 192 bits, and one that is seen, tried with a real one.
- [S] Networks where no NetworkManager runs.
- [M] The lock and the questions of polkit answered by a smart card.
- [S] A question of polkit that takes both a finger and a security key takes the key at once. PAM waits for the finger before it asks for anything, so an answer of
  the key counts only once the reader has given up, which the question says.
- [S] Security keys tried with real ones at the lock, the login screen and the questions of polkit: of several makers, with a PIN, with a finger on the key and with neither, two at once,
  plugged in while locked and across a sleep. In Settings too: added and removed, the PIN set and changed, passkeys and fingers listed and taken away, and one emptied. Only a key written in the
  tests has answered, in a virtual machine through the kernel, udev, `vde-dm` and polkit (`cargo xtask keys-test`).
- [S] The fingerprint reader tried on real hardware: the lock, the login screen, the question of polkit with `pam_fprintd`, adding and removing fingers, and a sleep.
- [S] Films coded by the processor, for cards that code no H.264: a game or a film that fills the screen on a computer with two cores. A desktop at
  work on one (Ryzen 3 3200U, 1920 × 1080) took 8 % of one core.
- [S] Films larger than the graphics card codes in H.264, often 4096 × 2176, in HEVC or AV1. They are made smaller now.
- [S] Films of the screen tried on Intel and NVIDIA cards, at 4K, with real microphones, and opened by the programs people send them to.
- [S] Control from afar tried with RustDesk, KDE Connect and other programs people use, on a real desktop.
- [S] The pointer and the keys sent to another computer tried with Deskflow and Input Leap, over a real `xdg-desktop-portal` and two computers.
- [S] A pointer that tells places and not movement, such as that of a virtual machine, passes no barrier, so nothing is sent from such a computer.
- [S] A wallet of KDE that is sealed with a key of GnuPG cannot be opened, only told of.
- [S] Programs built on Chromium that are begun from a terminal, or that live in a sandbox, are not told of the keyring. They take it from a word of their command line or from
  the name of the desktop, and a session that gave itself out as GNOME for their sake would be taken for it by all others as well.
- [S] What both kinds of `sudo` ask, and a security key that is touched for `ssh`, tried with real ones.
- [L] Passkeys for browsers and programs, those in a sandbox too: making one and signing in with it, asked by VDE in a window that names the program and
  the site. By `credentialsd` and `libwebauthn` of Credentials for Linux if they hold, whose portal is still a proposal: to be decided.
- [M] Passkeys on a security key over USB and NFC: which key to touch, its PIN, how many tries are left, and which account where it holds several.
- [M] Passkeys on a phone nearby, by a QR code and Bluetooth.
- [L] Passkeys kept by the machine itself, sealed by its TPM and given out only after a finger or the password, and those of a password manager offered
  beside them.
- [S] Pictures and films across screens tried on real screens of different scales, with one turned, which `grim` pictures too, and with a gap between them.
- [S] A tunnel read from an OpenVPN file (`.ovpn`) tried with the plugin and real servers, with the files of the common providers. A file that
  lists its servers in `<connection>` blocks is refused.
- [S] One's own password changed without AccountsService, which would mean driving `passwd` by the words of whatever PAM asks.
- [S] Printers tried with real ones: the page in Settings against a live CUPS and the question for the password it leads to, levels of ink, one on a USB cable behind `ipp-usb`, groups of printers, and a CUPS that its socket wakes. Only a pretended printer and written answers were there.
- [S] System security: lockdown tried on real machines: with SELinux or AppArmor enforcing, asked through polkit, with an initramfs, and with a driver of NVIDIA from DKMS. Only a virtual machine without these has started with it.
- [S] System security: shadow stacks for programs, by `glibc.cpu.x86_shstk` in `/etc/tunables.conf` where glibc reads one (to be found out: since which version, and what `ldconfig` has to do after), shown for
  the programs that run by `x86_Thread_features` in `/proc`. Whether one that is not built for it goes on without it or fails to load a library is tried first. Programs built without it are named.
- [L] System security: what only the kernel's command line sets, such as lockdown from the first moment, `init_on_free`, `slab_nomerge`, `module.sig_enforce`, IOMMU and the mitigations of the processor. The
  loader is recognised (systemd-boot, GRUB, Limine, rEFInd, a unified kernel image), changed by its own means, and the entry that started this time stays to go back to. Where the loader is
  not known, the words to add are shown to be copied and nothing is written.
- [S] The color picker tried on real screens: one whose colors reach past sRGB with a picture of Display P3 on it, one in HDR, and two of different scales that the arrows go across.
- [S] The codec of a Bluetooth device tried with real headphones: changed, refused, from music to a call and back, taken back, and connected anew. No device was
  there when it was built.
- [M] AirPods and the headphones like them tried with real ones, as none were there when they were built: that BlueZ hands the line over, left and right are not swapped, each model offers
  only its modes, AirPods Max tell their battery, and a phone may take them over. Then music that pauses when a bud is taken out, what a press does, their name, and going over from another device.
- [S] "Other app…" on the page which app opens which type of file, for an app that does not say it opens the type. The chooser of Files has it, tied to Files (`opening` in `vde-files/src/view.rs`), and would have to be lifted out first.

### Gamepads, mice and macros

Asked for by the user. None of it needs a program of a maker, a driver of its own or the network.

- [S] `vde-pads` and its page in Settings tried with real gamepads, Xbox, PlayStation, Nintendo and 8BitDo, by cable and over Bluetooth, and its test through `uinput` run where `/dev/uinput` is open: how far what is set reaches SDL, Wine and
  Steam, and that a range set by the kernel is the old one again after the session.
- [S] `vde-mice` tried with real mice of Logitech: by cable, over Bluetooth and behind each of the three receivers. What is set lies in the mouse only until it is switched off, and a mouse switched on again
  behind a receiver that stayed plugged in brings no event of `hidraw`, so its DPI is not put back then: find what tells of it without the helper staying open.
- [S] Mice of other makers tried with real ones (Razer, SteelSeries, Glorious and its siblings, Roccat): that each answers as the tables say, and that what its own memory keeps is written once. Corsair is left out until how its mice are spoken to is written down.
- [S] Macros tried live, with a real mouse, keyboard and gamepad: in a game under Wine and through X11, a chord held while it plays, and how the 50 ms of a repeating round feel.

## 7. Logging in

- [M] People whose password `unix_chkpwd` cannot check, such as those of `sssd`, `winbind` or Kerberos, log in and unlock, which takes PAM for them or
  a way of our own to ask what knows it.
- [S] People of `systemd-homed` and of a directory tried on real machines: offered as administrators, shown in Settings, listed or typed at the login screen, the home unlocked at login and locked again at logout, the screen
  unlocked, and a password that has run out.
- [S] A password that has run out changed at the login screen, tried on a real system with shadow's `passwd` and `pam_pwquality`.
- [S] "Switch person" is offered under LightDM and SDDM by asking them over `org.freedesktop.DisplayManager`, as `vde-dm` is asked by others.
- [S] What the kernel says on the console is still seen between the login screen and the desktop where the machine lets it speak there. Keeping it off takes
  `KD_GRAPHICS`, which is an `ioctl` that only `vde-vk` may make and that somebody has to take back after a crash.
- [S] The handover between the login screen and the desktop watched on a real machine: that neither text nor cursor is seen, with `quiet` and without.
- [S] Orca's own keys do not work at the login screen, where no key is told to anyone, and a missing Orca is only written there, which
  nobody hears.

## 8. Applications

- [S] `vde-editor`: a line of more than 128 KiB with Arabic, Hebrew or joined emoji that is not wrapped is written letter by letter into cells.
- [S] `vde-files`: previews of films and PDF documents that no other program made one of, which needs decoders of our own.
- [S] `vde-picture`: the raw files of cameras tried against ones that cameras wrote, as CR2, CR3, NEF, ARW, DNG, RAF, ORF, RW2 and PEF
  are read from their descriptions alone, and older ones such as CRW, 3FR and IIQ not at all.
- [S] `vde-files`: the finding of Windows computers tried with real ones. A firewall that lets no answer in hides them, as do answers that come
  over IPv6 from a link-local address alone, which are passed over.
- [S] `vde-files`: shares over NFS tried with real servers: TrueNAS, Synology and FreeBSD, over v4 and v3, by IPv6, one that goes away while it is open, and folders of another number.
  The NFS of Linux over v4.2 is mounted, read and let go by `cargo xtask nfs-test` in a virtual machine. Exports with a space in their path are left out.
- [S] Screen readers: the editor, the settings below their list, the side lists of Settings and Files, questions and the overview tried with Orca
  itself, as the login screen, the start menu, Files, the window switcher, the clipboard and the lock were.
- [S] Screen readers: Orca is told the keys of a password that nothing says is one, such as at the prompt of a terminal, in a program of X11
  or in one that does not tell its field over `text-input`.
- [S] Screen readers: what the pointer is on is not named over `org.freedesktop.a11y.PointerLocator` in a window of X11, and only by its
  process elsewhere, so Orca cannot tell which of several windows of one program is meant. Reading under the pointer was not tried with Orca
  itself.
- [S] Screen readers: the places of the letters in a field of a `Book`, in what a program paints itself (`voiced`) and in letters typed onto a
  drawing, which lie where their whole field does.
- [S] `vde-shot`: a mark that was made is chosen by the page keys and moved or sized by the arrows, but its colour and the rest are only reached
  with Tab, and a freehand line is drawn in straight pieces by the keys. Neither was tried with a screen reader.
- [S] Screen readers: a number of settings shown from a `Book` cannot be set by the screen reader, as a slider elsewhere can, and what a book draws at
  the head of a page is not told.
- [S] `vde-packing`: RAR read once a sound pure Rust reader with a free licence exists.
- [S] `vde-packing`: what the `zip` crate works out of a password for the old ZIP lock, and what it and `sevenz-rust2` leave on the stack, is wiped from
  memory once those crates do it.
- [S] `vde-space`: parts that glide when batches arrive mid-scan or something goes to the trash, and the folders chosen before kept for the next start.
- [S] `vde-disks`: a drive erased by its own command tried on real ones. Only NVMe Format was tried, on a made-up drive: QEMU knows neither ATA Secure Erase nor Sanitize. What a drive that
  ATA left locked after a power cut needs (UDisks sets a password before it erases) is not offered here.
- [S] `vde-disks`: a partition moved on the drive the system runs from, which takes the kernel being told of one partition alone (`BLKPG`) while others are in use, and one within an extended partition.
- [S] `vde-drives`: a stick with two partitions, for a Windows whose setup is one piece larger than 4 GiB (`.esd`), tried with a real disc on a real computer.
- [S] `vde-tasks`: the network of each app tried in a real session with polkit, over a real card and a VPN, and of services of the system, which are in other slices and show "–".
- [S] `vde-tasks`: ending and pausing what is another's, turning services of the system, leaving the efficiency mode and logging out oneself and another tried in a real session, with polkit asking and being said no to.
- [S] `vde-view`: gain maps tried against photos that phones wrote, Apple's above all, whose curve is taken from what others measured of
  it, as no such photo and no HDR screen were at hand.
- [S] `vde-view` with HDR pictures, gain maps and ten-bit pictures seen on a real HDR screen and on one without, and while the window is
  dragged from one to the other.
- [L] `vde-play`: films and music, played right before anything else. Matrix, range, curve and primaries are as the film says (BT.601, 709, 2020, PQ, HLG), and sensible where it
  says nothing; HDR goes on to a screen that takes it and is rolled off as BT.2390 says on one that does not; where the samples of colour lie, pixels that are not square, turned
  and interlaced films are heeded. Each picture keeps step with the screen and its variable refresh, none is dropped or shown twice without need, sound and picture stay together
  over Bluetooth as well, and a jump lands on the very picture. Subtitles with their looks (SRT, ASS, PGS), several tracks of sound, chapters, speed without a changed pitch, and
  the place it was left at. Checked against known test films and measured, not by eye. Designs to choose from come first.
- [S] How `vde-play` decodes: with FFmpeg, as settled by the user, as decoders by the processor for H.264, HEVC, VP9 and AV1 hardly exist in pure Rust. It runs in a process
  of its own that is allowed nothing but the film it is handed, and Vulkan Video is used where the card has it.
- [S] `vde-terminal`: pictures tried with the programs that send them (`kitten icat`, `chafa`, `yazi`), in kitty's protocol with and without placeholders. They are
  decoded and drawn, but a picture from a file of another computer is only known by who is in front at that moment, while vibeterm also
  remembers it for a while (`shell.rs`, `may_be_from_elsewhere`).
- [L] `vde-fetch`: a download manager that is measurably faster and safer than aria2, with a window that is pleasant to use.
  - Use: what the window still lacks: the list of what runs over the button in the taskbar.
  - A provider file tried for weeks with a real account: how links run out, how often it may be asked, and torrents of many files.
  - A key of an uploader without a keyring: today it ends with the settings window, so an upload then only says that it is missing.
  - Where links come from: an extension for Firefox and Chromium that hands a download over with its cookies.
  - The part that downloads apart from the window and allowed nothing but the network and its folder.
- [M] `vde-fetching`: HTTP/3.
- [S] `vde-fetching`: HTTPS on processors without AVX2 or ADX.
- [S] `vde-fetching`: measured in the VM over a line that loses packets, and over HTTPS at 10 Gbit/s.
- [M] `vde-camera` tried with real cameras, built in and on USB: what its node tells of sizes, rates and controls, pictures in YUY2, NV12 and MJPEG, a camera
  held by another program, one that is unplugged while it films, and a film heard with sound and picture together.
- [S] `vde-camera`: a film is looked at in the window itself and played by the controls of `vde-play`, once there is one. It is opened in the person's player now.
- [S] `vde-camera`: a picture that was taken glides into the corner.
- [S] `vde-calculator`: amounts of money turned into other currencies, once rates can be had without asking the network.
- [S] `vde-calculator` kept on top of other windows by Ctrl+T, which needs a way for a program to ask that for a window of its own.
- [M] `vde-toolkit`: a dialog that is a window of its own and stays while the window behind it is used, which needs a second surface drawn from
  one program's state.

## 9. A phone beside the computer

What KDE Connect does, done so that it can be relied on. It is a protocol of our own with apps of our own: theirs is found by shouting into the network, falls apart when
either side sleeps or changes its network, and breaks off a file at the first hiccup. Settled, and what every part below is measured by:

- **The phone calls and the computer answers**, at one port and nowhere else, as an iPhone may not wait for anybody. The computer is found over mDNS, by the addresses it had before and
  by one that was typed, so it works between two networks of a house and through a VPN. What it announces tells strangers neither its name nor whose it is.
- **Paired by a picture**: the computer shows a code to scan, in which its key and a secret for this one time lie, so nobody in between can take part. There is no asking by a stranger to
  be let in, and so no such question to press by mistake. Afterwards each knows the other by its key alone, and either side forgets the other for good.
- **Everything is sealed by Noise** with crates in pure Rust, files too. A phone that was paired may do what was ticked for it and nothing else, and what it sends is
  bounded and checked as if a stranger had sent it.
- **Back within a second** after a sleep, another Wi-Fi or a restart of either side, without anybody doing anything. A file goes on where it broke off and is checked as a whole. It is as
  quick as the network, and a large one holds up no key, click or notice.
- **The line is written once**, in Rust (`vde-tether`, which holds no window and no D-Bus), for the computer and for both apps. What is seen is native: Kotlin with Compose and Material on Android,
  Swift with SwiftUI on iOS. Both lie in `phones/` in a workspace of their own, as the bindings between the languages need `unsafe`, which the crates of VDE forbid.
- **What a phone does not allow is said**, in the app and here. Android lets no app read the clipboard from behind, so it is sent by a tile, a button in the notice or the share sheet. iOS lets no
  app see the notices of others, nor stay connected from behind: its notices come over Bluetooth, as a watch gets them, and the rest works while the app or its share sheet is open.
- **The apps are one page about the computer**, the same idea on both: whether it is there and its battery, then send, clipboard and ring, what plays, what was copied there and the latest files. A permission is asked for
  with its reason as it is first needed and not before, and what is refused is said where it is missed, with the way to the system's settings. That holds first for the local network, which both systems ask about and without which nothing works.
- **What is sent while the computer is away waits** and goes by itself once it is back, for a week; then it is said that it was not sent. It can be taken back until then. A code to scan holds for five minutes, and "New code" makes another.
- No account, no server of anybody, and nothing that counts who uses it.

In the order they are built:

- [S] `phones/android` on real phones: pairing by the camera, notices, media, ringing and the tile on phones of several makers, a line that holds while the phone lies there, and the first run of its job in CI.
  So far it is tried in an emulator. A key to sign what is given out is made by whoever gives it out, and the build takes it from the surroundings.
- [S] The line of `vde-tether` on real phones and a real Wi-Fi: how quick a file is on a phone's own processor and what it costs the battery (a gigabit is the aim), how soon it is back after a change of
  Wi-Fi and after a night asleep, and whether the computer is found over mDNS on phones of several makers. So far it is measured on one desktop, over the loopback.
- [L] `phones/ios`: the app, in CI on a Mac with its tests in a simulator: pairing, files and links from the share sheet and back, the clipboard, what plays on the computer, battery, ringing.
  To be looked up before it is built, as it was told from memory: that the phone rings only while the app is open, whether iOS lets a file go on after one left the app, and whether the share sheet may reach the local network.
  First `cargo xtask phones-ios`, which was written without a Mac: that it builds the framework, and that Xcode takes it.
- [S] The line of `vde-tether` on a real Windows: the first run of its job in CI, the question of the firewall, whether the computer is found with a VPN or several cards, and a folder that OneDrive keeps, whose
  folders it may mark as links, which are then refused. So far it is tried under Wine.
- [L] `phones/windows`: the app, one page about the computer as on the phones: paired by a code that is typed or pasted, as a PC has no camera to scan with, files and links both ways with an entry "Send to" in the Explorer, text of the
  clipboard, notices of what arrived, a sign beside the clock, begun with the session if wanted, and an installer. Settled: one narrow
  column of 440 × 680 on Mica, with the transfers and the settings behind a back arrow, and Rust with WinUI 3 through Microsoft's `windows-reactor`, which calls the line of `vde-tether` without UniFFI. That crate is a preview, so its
  version is pinned; 0.101.0 has the sign beside the clock, Mica, dropped files and names for screen readers, and its example builds here for `x86_64-pc-windows-gnu`, but was not run on Windows. C# with WinUI 3 is what is left if it
  proves too rough. To mind: a value WinUI refuses ends the process (microsoft/windows-rs#5551), and files dropped along with text come without the text (#5619). First a small one with the window, the sign and the pairing, tried on a
  real Windows. To be looked up before the installer: whether the terms of the Windows App Runtime let it be shipped beside AGPL code, or whether it is only installed from Microsoft.
- [S] `vde-phones` tried with a real phone and with a PC: pairing, files both ways, and a firewall that keeps port 23833 shut. So far it is tried over the loopback with the phone's own side of `vde-tether`.
- [S] The notices of an Android phone tried with a real phone: with pictures, answered, put away on either side, secret ones at the lock, and none that is new while the phone is looked at.
- [S] What plays on either side and the pause for a call tried with a real phone: covers, seeking, volume, two players at once, and a call by the phone as well as one by an app. So far it is tried over the loopback.
- [M] The notices of an iPhone, over Bluetooth by Apple's ANCS, and what plays on it by AMS. BlueZ carries them, without an app that has to be open.
- [M] The phone as a camera and a microphone of the computer, over PipeWire, where programs choose it as any other.
  The computer's half is begun and unfinished on the branch `sprint/phone-camera` of the third computer, where `docs/PHONE_CAMERA.md` says what stands and what is missing: above all the Android app.
- [S] Messages by SMS read and answered from the computer, and who calls. Google's store lets few apps read SMS, so it may have to be left out of the one that is published there.
- [S] Both apps tried for weeks on real phones of several makers, as those kill what runs from behind each in its own way, and what they need written down.
- [S] Both apps given out: a key for Android's packages, an Apple developer account for iPhones and the stores, which the person has to get. Until then CI makes an APK that can be installed, and proves that the app
  for iOS builds and passes its tests.

## 10. More applications

Each is a program of its own like those of section 8, begins with designs to choose from where none is settled below, and is small by itself: what one does well is not done again in another. Everything that
reads a file of a stranger does so in a process that may open nothing (`vde-apart`). None asks the network for anything before the person wanted what takes it, and the page says whom it asks.
The small ones come first, as they are of use soonest.

- [S] A color picked from the screen by the person: programs can ask for it over the portal now, and nothing offers it to who sits there. From the search, a key and the quick settings: a glass that
  enlarges what is under the pointer, moved by the arrows one pixel at a time, and the average of 3 by 3 or 5 by 5 by the wheel. Settled: the color is copied as it is picked, and no window opens but a bar where it was picked, which says so and
  goes at a click elsewhere. It unfolds to the color as hex, RGB, HSL, OKLCH and for CSS, each copied by a click, the contrast with another and what WCAG says of it, and the last ones picked. It is the color the program painted, not what
  the night light, HDR or the screen's profile made of it. One outside sRGB is told as such, and a window that hides from screenshots gives none and is named.
- [S] Names that `nss-resolve` asks of `systemd-resolved` over its socket go the way of all others, whatever was chosen for a program; Settings says so. A hook of the kernel that sees which socket is opened
  would send them to the plain servers, which are held already: found out first whether `cgroup/connect_unix` can read the path, or only the hooks for security modules (`lsm_cgroup`).
- [S] Programs beside or within a tunnel tried for weeks on a real computer: with browsers, games, Flatpak and programs that hand over to one that runs, as the computer sleeps, and as the tunnel drops.
- [M] Tunnels of WireGuard where no NetworkManager runs: made, given their keys, and blocked for by `vde-helper`, over the netlink of the kernel. The page says now that there is no service.
- [S] A tunnel of WireGuard read by a real camera: how far away and how dim a code on a phone may be, a camera that must focus first, and the question of the portal for Settings.
- [S] The block of a tunnel tried for weeks on a real computer: as it sleeps and wakes, from a dock to Wi-Fi, with providers whose servers change their address, with a hotel's sign-in page, and with `systemd-resolved` and without.
  The tests in namespaces know a cable, one peer and a NetworkManager without a resolver of its own.
- [M] `vde-weather`: the panel tile, the weather in the taskbar and on the lock screen. The window is there, with the official warnings, and keeps its places and units
  in `[weather]` of the settings. Settled: the tile and the lock screen say it in a sentence, "Dry until 15:45, then rain", for who wants it there; a warning takes the place of the sentence.
  All three are off at first. The lock screen never asks the network and never names the place, and the panel does not ask either: it starts `vde-weather --renews`, a run without a window that fills the cache of `vde-sky` as `RefreshPolicy` allows, only while
  one of the three is on. A forecast older than 6 hours says nothing.
- [M] `vde-scan`: paper made into pictures and PDF. Scanners on the network and on USB without drivers, by eSCL (AirScan) and IPP over USB, which nearly all of the last ten years speak; older ones need SANE,
  which is C, and are told of as not supported. The preview with the frame found by itself, several pages by the feeder or one after another, straightened, cleaned of shadows, empty backs left out, turned and put in order. Letters read from it
  (`ocrs`, pure Rust) so that the PDF can be searched. A phone of section 9 is a scanner too.
- [L] `vde-pdf`: the edits people need, and what is left of reading. Reading is there; to it belong still a talk (one page at a time over the whole screen), the pages called as the document calls them, and
  the letters of Chinese, Japanese and Korean where a file brings none. Then: marked, underlined, drawn and written onto, notes, forms filled in, a signature drawn once and put in, pages moved, turned, deleted, taken from other
  files and split off, pictures put in, a password set or taken away, and made smaller. What is blacked out is taken out of the file and not covered. Changed text in place is no part of it, as no program does that well. Edits are added to the file as
  the format means it, so that a signature in it stays good where it can. Files shows previews by `vde-paged` and prints nothing itself. Checks that a signature is
  genuine and by whom are an item of their own later.
- [L] `vde-containers`: a window over `vde-holds`, which sees and steers Podman and Docker already, once designs were chosen from. What runs and what it costs,
  with lines over time; begun, stopped, paused, made anew with a newer image, deleted; the log as it comes, searched; a shell inside in `vde-terminal`; ports
  that open in the browser; images, volumes and networks, and what can be thrown away with how much that frees. Podman without root is what it offers first,
  and it says that a socket is root in all but name before it asks for it; it never adds anybody to the group by itself. Still to be built under it: the files
  inside a container looked at; Compose files shown as one thing, begun and edited with what would change; building an image. Kubernetes is no part of it.
  `vde-holds` has been run against a Podman only: Docker is held to its published interface and has not been tried.
- [L] `vde-machines`: virtual machines as easy as GNOME Boxes means to be, over QEMU and KVM directly, without libvirt. A system chosen from a list or a file, fetched and checked, set up with sensible sizes, and begun in
  a minute. Its picture comes as memory of the graphics card over QEMU's D-Bus display, so that the compositor shows it uncopied, with the pointer on its plane, sizes that follow the window, several screens, and 3D by virtio-gpu (Venus). Sound, the
  clipboard, files dragged in and folders shared by virtiofs, USB devices handed over, TPM and Secure Boot for Windows 11 with its virtio drivers put in. Saved states as a tree to go back to, paused with the computer, copied, imported from VirtualBox and
  VMware. QEMU runs confined as a stranger's program, as it holds one.
- [L] `vde-backup`: the window, store backends and session integration over `vde-keeping` (designs to choose from come first). Three questions to turn it on (what, where, how long), printable recovery key sheet, and unseen runs triggered on drive plug-in, on power and off metered connections, throttled while somebody works. Remaining pieces:
  - Remote `Store` implementations for SSH/SFTP and S3-compatible object stores (local drives are in `vde-keeping`).
  - Mounted shares (NFS, SMB, SSHFS) tried with two computers at once: `LocalStore` should do there, but none was tried, and NFS remembers each folder apart (`BACKUP-FORMAT.md`, what is left open).
  - Before anybody's only copy lies in it: some weeks of daily runs of real folders onto real drives beside another backup, restored whole and compared, with the drive pulled out now and then.
  - How far a run is, and stopping one, asked of `Repository`, and which key slots there are, for a list of passwords and sheets.
  - The newest backup remembered on the computer, so that a store put back to an older state is noticed.
  - An index need not be loaded whole for each run: a store of 10 million pieces takes about 500 MB of memory.
  - Browsing past days as a folder in Files over FUSE (using `vde-keeping`'s directory listing and range reads), previewing a file before restoring, and restoring a whole computer onto a new one at first start.
  - Scheduled rotating checks and sample restores in the session, showing when the last good backup was and alerting when none succeeded for too long.
  - Measure `vde-keeping` alongside `restic` once `restic` is available on a test machine (measured against Borg already).
- [M] `vde-listen`: which song that is, heard from the microphone or from what the computer plays, by a key, the quick settings or the search. Ten seconds at most, drawn as they are heard. Found songs are kept in a list with their
  covers, and open in the player or the browser. What is heard is made into a fingerprint here, and only that is sent, never the sound. It never listens by itself. One's own music is known without the network, by prints of one's own.
- [S] Whom `vde-listen` asks is decided first. Shazam has the songs, and its way is known (`SongRec` speaks it), but it is not offered to others and may end or be forbidden any day. AcoustID is free and open, and
  knows whole recordings rather than ten noisy seconds from a microphone. ACRCloud and AudD do this well for a key and money.
- [L] `vde-play`: a small editor of films inside the player, once that stands: begin and end pulled on a strip of pictures with the sound drawn below, pieces cut out and joined, cropped, turned, another size and another number of pictures a second, the
  sound made quieter, changed or taken away, a still or a GIF. A cut on a key picture copies the film as it is, and one between two codes only the few pictures around it anew, so it takes a second and loses nothing. The file it began
  with is never written over unasked.
- [L] The same editor makes films smaller by what is seen and not by guessed numbers. The person says "looks the same", "small" or "at most 10 MB", and sees the two side by side with what it will weigh. Behind that, pieces from all over the film
  are coded at several rates and sizes and measured against the original by XPSNR and VMAF (both in `vde-seeing`); the smallest that holds the mark, by the average and by the worst scenes, is taken scene by scene, and the
  whole is measured again at the end. What is left is GPU paths for XPSNR and VMAF where needed, VMAF's `v1` models (which need its banding, colour and newer motion features), what either is worth for HDR, the rate search, and
  coding by Vulkan Video in H.264, HEVC and AV1 where the card does, or in AV1 by `rav1e` where quality counts more than time.

## 11. For every body

What is there: a screen reader is begun and told everything the toolkit draws over AT-SPI2 (`vde-aloud`), high contrast, filters for weak colors, a magnifier, a pointer that is found by shaking, sticky, slow and bounce keys, and less
movement. What follows makes it hold in every window by itself, and gives those their tools who cannot use a keyboard, a pointer, their eyes or their ears as others do. What is open about screen readers in single programs stands in section 8. Nothing here
sends what is seen, heard or said to anybody: speech is made and understood on this computer.

### The toolkit sees to it

- [S] A looking glass for who builds programs: what is under the pointer, with its name, role, state, place in the order of Tab and its contrast, and all that is wrong with it by the check of every window (`Offscreen::check`), for any program on the desktop that
  speaks AT-SPI2.

### Tools

- [S] The on-screen keyboard, mouse keys and clicking by resting tried with a touchscreen, a pen and with programs over X11.
- [S] Pressing by letters tried in a real session with GTK 3 and 4, Qt, Chromium, Firefox, LibreOffice and programs in a sandbox, whose line to the accessibility bus is carried by another process.
- [S] The magnifier that follows the focus, tried in a live session with GTK 3 and 4, Qt, Chromium and Firefox, and for programs in a sandbox, whose line to the accessibility bus is carried by another process and which are so not followed.
- [L] Worked with one or two switches, a button, a breath or a wink of whatever sends a key: what is on the screen lights up in turn, by groups and then one by one, at the person's pace, over windows, menus and the keyboard on the screen.
- [M] What is chosen or pointed at is read aloud without a screen reader, with the words marked as they are spoken, and a voice that is pleasant. Which engine is settled first: good voices run as small neural networks, which pure Rust can do (`rten`, `candle`),
  under licences that differ from voice to voice; `espeak-ng` is C.
- [L] What the computer plays and what is said to the microphone written along as captions over everything, in a window or on the screen, in any program. The models that understand speech well run here on the graphics card: measured first what that costs beside a
  game or a call, and how late the words come.
- [L] By voice: dictating into any field, with marks and corrections said aloud, and working the desktop by words, with numbers on all that can be pressed. Built on the two above, and heard only while a key is held or the sign in the panel is lit.
- [M] Tried by people who need it, for days, and with what they use: Orca, a Braille line by `brltty`, switches, trackers of eyes that act as a pointer. What they say decides the order of the rest.
