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

## 1. What goes wrong today

Found by reading the code, not by running it: each begins with a test that shows it.

- [M] `vde-disks`: the partitions below LVM and RAID, and those of ZFS, are not known to hold the system that runs, so formatting and removing them is offered, and only the kernel or UDisks may
  still refuse. What holds a mounted system or its swap is followed down through `/sys/class/block/*/holders` and what UDisks says, and its disk with it (`disk.rs`, `is_of_the_machine`).
- [S] A film made smaller for its viewer (`film.slang`) mixes its texels before they are decoded, so fine detail comes out too dark in it.
- [S] `vde-files`: something that cannot be put into the bin is judged by the folder that is looked at and not by where it lies. While a share is shown, a file of this computer that needs
  the administrator is offered to be deleted for good, and the other way round (`doing.rs`).
- [S] `vde-files`: of two copies begun one right after the other that both find files of the same names, the second is dropped without a word while the first is asked about. It waits its turn.
- [S] `vde-files`: an address such as `smb://box/share/a%2f..%2f..%2fetc` leaves the share and opens a folder of this computer, as it is cut at `/` before its letters are read and not after
  (`vde-shares`, `address.rs`). `computer.rs` does it rightly.
- [S] `vde-files`: numbering from a number beyond 2^64, or right below, stops the program or starts again at 0, as it is not checked (`renaming.rs`).
- [S] `vde-disks`: a drive opened as the machine starts lies in `/mnt` under its name, unchecked: `..` leads out of `/mnt`, and two that are called alike, as Windows calls all its own "Basic data
  partition", get one folder between them. Nothing without a UUID is written either (`begins.rs`).
- [S] `vde-disks`: a drive saved with gaps takes the place of the earlier, whole picture of it at once. The new one stays beside it until the person has said so, and a drive that gives nothing any
  more is given up instead of being filled with zeros to its end (`image.rs`).
- [S] `vde-view`: a picture cropped in place goes to the bin before the new one stands. If that fails the old one is brought back, a file that came there meanwhile is not written over,
  what was begun is taken away, and owner and extended attributes are kept, as turning does (`cropping.rs`, `turning/replacing.rs`).
- [S] A made-up ZIP that gives its number of entries as 1 and its place as "elsewhere" passes the limit on entries, as only the number is looked at (`vde-packing`, `zipped.rs`). A WIM that
  gives the size of its table has up to that much memory set aside, of gigabytes (`vde-drives`, `wim.rs`).
- [M] The media controls: players are asked one after the other, each for up to four seconds, so one that hangs holds up what is shown and every press of play and pause. They are asked at
  once, no more of them than are shown, one that did not answer is left for a while, and a press waits for none (`vde-status`, `playing.rs`).
- [S] The icons of programs in the panel: one that does not answer a press within two seconds is taken for good for one that has only a menu. Only an answer that it knows no `Activate`
  says so (`vde-status`, `emblems.rs`).
- [M] The icons of programs in the panel: a program that hangs holds up the icons and menus of all others, as all are asked in turn on one thread, and a picture far larger than an icon is
  kept as it is and copied over and over, where it should be made small once.
- [S] A notification whose text is hundreds of thousands of `<` holds up the notifications for seconds, since each looks through all that follows and only then is the text cut. Cut first.
- [S] A notification with a picture on a drive that does not answer holds up all others for two seconds or more, and each leaves a thread behind until the picture is given up. It is
  shown, and its picture put in when it comes, by a few threads and no more.
- [S] `vde-clipboard`: a copied file is put into the list only once its small picture is made, so one on a slow drive, or a large film, holds up all that is copied after it. In the list at once,
  the picture later (`kind.rs`, `files_of`).
- [S] `vde-clipboard`: "Undo" after clearing the list gives the old copy back even where a password was copied in between, which is then gone from the clipboard (`kept.rs`, `put_back`).
- [S] A screen reader can press the buttons and tabs of the title bar while a question or a menu lies over the window, which the pointer cannot, and so close a tab behind the question
  (`face/heard.rs`, `Does::Part` and `Does::Tab`). They are said to be out of reach then.
- [S] A link opened by a program whose `Exec` has words after `%u`, as all of Flatpak do (`@@u %u @@`), is put at the end instead of where `%u` stands (`vde-programs`, `visit`).
- [S] What VDE keeps in files of its own is written anew with the usual permissions, so settings a person closed to others are open again after the next change (`vde-config`, `replaced`).

## 2. What programs may do

Security comes first here. Each protocol is offered to everybody, to programs outside a sandbox or to nobody but VDE's own, and what gives power over others only to
the programs the person allowed it.
A program without a sandbox runs as the person and can do what the person can, so what it is refused keeps honest programs in bounds and is no wall;
the settings say so. For one in a sandbox it is a wall.

- [S] Notifying, hanging up a wallpaper, running unseen and hearing keys everywhere are said for each program in one place with its other permissions, where each is
  asked for or set on its own now.
- [S] A window rule that hides a dialog from pictures and films of the screen does nothing, as only the rule of the window it belongs to is looked at. Either of them hides it
  (`shell/ruling.rs`, `is_kept_from_captures`).
- [M] A program that is refused all keys, holding the pointer or keeping the screen lit after it had them keeps what it holds and may ask for more until it ends. What it holds is taken back and a new
  request is refused, as with every other permission (`shell/inhibiting.rs`, `pointers.rs`, `idle.rs`, `offering.rs`).
- [S] Super+Escape gives the shortcuts back to the desktop, until any program asks for all keys, even for a window behind: then a window that has them by a rule has them again. Only what
  the window in front asks for counts, and one behind is not told that it has them (`shell/inhibiting.rs`).
- [S] The window that learns a shortcut, and so is given the keys of volume, brightness and pictures too, is known by the name it gives itself, `vde-settings`, which any program can. It is known by who
  it is instead (`shell/inhibiting.rs`, `learns_a_key`).
- [S] What one program may hold in the compositor is bounded for surfaces and files alone. Doors for sandboxes, icons not yet given to a window (32 MiB each), the steps of a region and open
  sessions are bounded too, and a frame of `wlr-screencopy` is copied into once, as its protocol has it (`tally.rs`).
- [S] The keyring: programs that cannot be told, such as `python -c`, all go by the name `?`, so each reads and changes what the others kept, and "always" said to one is said to all.
  `?` is nobody: it is asked about each time, and always is not offered (`vde-vault`, `content.rs`; `vde-secrets`, `askers.rs`).
- [S] `vde-portal`: beginning with the session is set for whoever asks on the bus, with any command, though nobody is asked. Only the portal may, as with pictures (`background.rs`).
- [S] `vde-portal`: "Allow" on a notice about a refused permission is believed from anyone who says on the bus that it was pressed, and so is "Open" for a drive. Who sent it is looked
  at, as `notification.rs` does (`refusals.rs`, `plugged.rs`). A hold that keeps the screen lit is let go of only by who has it (`awake.rs`).
- [S] The portal is known by the name of its file and by its being root's, which a program in a mount namespace of its own can give to `python`. Its folder and namespace are looked at too, as
  `kin.rs` does, tried with the units of several distributions (`vde-kin`, `is_the_portal`).
- [S] The keyring: names and attributes of all entries, such as who logs in where, are read by every program on the bus and called out at each change, even by one that is refused all. They are not
  called out, and a program that is refused is told nothing. What `libsecret` needs to find an entry is tried first.
- [S] The keyring: any program renames a keyring or removes an empty one without a question, and one alone can fill all 200 places.
- [S] `vde-keyring` can be looked into by the person's other programs for as long as the keeper does not answer, as it opens itself to be known and closes only after an answer. It closes
  whatever comes of it (`keeper.rs`).
- [S] A wallpaper that a program offers is copied whatever it is. Only a file, and of no more than a picture may have, and other questions do not wait for the copy (`vde-portal`, `wall.rs`).
- [S] A program in a sandbox can write over and take away the notifications of others by their number, since nobody looks at whose they are. It gets only its own; a program outside one goes on
  as now, as `notify-send -r` comes under a new name each time. Names of senders are kept without bound and the list read anew for each new one, once 200 are known.
- [S] Permissions seen to work with a panel, a dock and an automation tool of others, and which of them are so bound to a program that it is no use without them that they are
  asked for in one go.
- [S] A program run by an interpreter is named by what its own words say, which it can change. Named by what the kernel knows instead, where there is a way.
- [S] A pass for one capture: the part that starts `vde-shot` or `vde-cast` has the compositor let it in for the screen or the window that was chosen, once, instead of
  every helper of a part seeing everything.
- [M] The question for a permission, for who chose to be asked, by VDE itself: which program, what for, and whether once, until it ends or for good. Nothing lies over it, it takes no click in
  the moment it appears, no is what Escape says, and a program that asks again and again is refused without asking.
- [M] Settings: a program chosen and given or refused a permission before it asks, and when each last used one. The permissions that `xdg-desktop-portal` keeps in its
  `PermissionStore`, such as the camera, the microphone and the place, are among them.
- [S] `vde-shot`: the window that marks a picture, opened from the notice, is no child of a part any more and counts as an ordinary program, so it cannot copy where the clipboard at
  any time is offered to nobody.
- [S] A program that sends requests without a pause holds the compositor for as long as it does, since `wayland-backend` hears one program out before the next. Each
  heard for a share of a turn instead.
- [M] The keyring reviewed for its security by somebody who did not write it, before anyone relies on it: the file, the keys, who is let in and what is asked.
- [M] What is still decoded in the program itself given to `vde_picture::outside` too: icons, the picture that `vde-shot` opens to mark, the faces that the panel
  and the settings show, the pictures of a question for a permission, and songs, sounds and archives, which are read by other decoders.
- [S] What the parts of the shell, the greeter and the services are started with is cut to what each needs, in their systemd units.

## 3. A window

- [S] An X11 program that draws its pointer with Xlib alone and was started with `XCURSOR_SIZE`, which a chosen pointer size sets for every program, draws
  it small on a scaled screen.
- [S] Each screen's own scale told to X11 programs that understand one for each output, which now all draw for the densest.
- [S] An X11 program that grabs the keys with a window that places itself, as some old viewers cover a screen with one, keeps the desktop's shortcuts.
- [S] A line between arranged windows stops where one of them can be no smaller, which is cut now, and pictures that are late keep to the side that does not move.
- [S] A window thrown to the edge of the screen or beside another by a finger or a pen lands in the tree as it does by the mouse, tried on real hardware.
- [S] A maximized window that lies behind arranged ones is not seen through their gaps and through those that are paler.
- [S] An arranged window without a title bar says on itself that its program does not answer, which only the panel tells.
- [S] The compositor comes before other work of the machine (realtime or a lower nice value), as frames are late while all cores are busy, such as during a build.
- [S] Arranged windows tried for days in a real session, with browsers, terminals, games and Wine.
- [M] Steam, real games, Wine and older tools that speak X11 tried for hours in a real session. A small SDL game does all it should.
- [S] Desktops of each screen on their own seen on two real screens, and which one each screen shows kept for the compositor that comes after one that failed.
- [M] A picture drawn by one GPU shown on the screens of another, where it is left out for now.
- [S] Touchpads, touchscreens and pointers that are quicker with haste felt on real hardware, and their numbers set by it.
- [S] Drawing tablets and pen displays of Wacom, Huion and XP-Pen tried on real hardware: tilt, rotation, the airbrush, pads with their rings,
  strips, dials and the lamps of their modes, and how long a stroke takes to be seen.
- [S] Settings: how hard a pen presses before it counts and how pressure grows from there, and what each of its buttons does.
- [S] Settings: the screen a tablet or a pen display belongs to, the part of the tablet that is used, and its proportions kept, which are stretched
  over all screens now.
- [S] A hand that rests on a pen display while the pen is near is not taken for fingers.
- [S] What a program calls the buttons, rings, strips and dials of a pad shown while they are used, and their keys that open settings or help.
- [S] Pads with a mode on the left and another on the right, of which only the first is followed now.
- [M] Input methods tried in a real session: fcitx5, ibus, squeekboard and wtype, what programs that do not speak
  `text-input-v3` need to be told by the session, and one that stops answering while it holds the keys.
- [S] Files made, moved and deleted for the administrator by folders that are held open, as they are read already, so that
  nobody swaps a folder of theirs for a link while that goes on.
- [M] A headset for virtual reality lent to a program by `drm-lease-v1`.
- [S] The stick of a laptop's keyboard, which scrolls while the middle button is held, felt on a real one.
- [S] The screen a touchscreen belongs to chosen in the settings, where it is not the built-in one.
- [S] Fingers that rest on a touchpad told to programs, which stop a page that coasts by it.
- [S] The pointer's plane used in virtual machines too, which want to know where its tip is.
- [S] Pictures taken over `wlr-screencopy-v1` of a screen that is turned, given the way the screen itself lies.
- [S] Pictures and links dragged out of a browser, which names no file, kept by Files where they are dropped.
- [S] `vde-toolkit`: a tab pulled off its window by a finger, which stays where it was now, as a finger cannot start that drag.
- [S] Tabs dragged out of Files, the editor, Firefox and Chromium tried in a real session, on a scaled screen and on two screens.
- [M] `vde-toolkit`: trees, dates, colours, boxes to tick, a spinner and panes with a line to drag, as elements of their own.

## 4. Nothing brings it down

- [S] The order of windows on top of one another kept for a program that finds them where they were, and a window of `vde-toolkit` followed on after the
  compositor was started again, which is found where it was before that.

## 5. Right colours, on time

- [S] A photograph in Display P3 seen in `vde-view` on a real wide screen, its window going to half floats and back
  as the picture and the screen change: the software driver has no such buffers to share.
- [S] Films in YUV (NV12 and P010) taken from real decoders: `mpv` on NVIDIA, whose planes come in two files, and on Mesa
  and Intel, with the validation layers of Vulkan on.
- [M] The correction made by plane and CRTC hardware where there is any, compared with the shader's. It takes a real
  card to compare.
- [S] HDR seen on a real screen: its signal, its white, SDR windows beside HDR ones and the pointer over both.
- [S] A measured ICC profile, `vcgt` and a chosen white seen on real screens and measured there.
- [S] The compositor seen to go before other programs on a busy machine: with `rtkit` installed, and with a card that grants a queue of high priority.
  AMD's driver grants it only with `CAP_SYS_NICE`.
- [S] A picture scaled by the screen's own plane seen on real cards: that a change of size needs no modeset and does not flicker, that the pointer
  keeps its plane over it, that flips at once go on after the first, and how it looks beside the shader's.
- [S] Variable refresh without a flicker as the pace changes, seen on real screens.
- [S] Pictures shown without waiting for the beat, seen with games on real screens. The virtual machine has no such flips.
- [S] A program's picture on the plane above the rest seen on AMD, Intel and NVIDIA cards: that it goes there and
  comes back without a flicker or a hole, that `zpos` tells the truth, and which cards take one that is scaled.
- [S] Latency and missed beats measured on real hardware with `VDE_MEASURES`, among them frames in which only the
  pointer's plane moves, and what they say written down.
- [M] SDR drawn in ten bits where the screen and the card take it, so the night light and a measured profile, which lie in a table behind the picture,
  leave no bands. It has eight now.
- [M] A picture drawn in part is not always the same as one drawn whole where something is blurred: single pixels are one level off. What a blur
  spoils reaches 2 pixels too little (`Blur::spoiled_by`), and at least one more cause is left (84 of 48,000 made-up pictures).
- [S] The third image seen on a real screen: frames drawn slower than a beat (integrated graphics, or a card held at its lowest clock) come at the
  card's own rate, `VDE_MEASURES` counts next to no missed beats, and nothing jumps as the image comes and goes.
- [S] The overview measured on integrated graphics with large windows: pictures made smaller are mixed in light, which takes about three times as long
  as before (six windows of 4K: 1.6 ms on an RX 9070 XT, 0.6 before).
- [S] The night light seen on real screens: its table on AMD, Intel and NVIDIA cards, with HDR, the pointer's plane and variable refresh, and that a
  console or another desktop gets its own colours back.
- [S] VDE in windows of another desktop: while a program holds the pointer, its movement is neither turned nor scaled as the screen in the window is.
- [S] The brightness of screens on a cable tried on many monitors, through docks and hubs, and what one does that says it hears and does not.
- [S] Films drawn into dma-bufs in ten bits, half floats and with alpha (`BGRA`, of windows), seen on real cards: the software driver has no
  modifiers, so only films read back into shared memory are tested by their pixels.
- [S] PQ that does not say how bright it gets, measured in the picture itself, seen on real cards and screens: what the pass costs on AMD, Intel and
  NVIDIA, how a cut, a slow fall and the first frame at 1000 nits look, and a window that goes onto a plane and off it.
- [S] Films seen on a real screen of 144 Hz and more and with variable refresh: as many pictures as were asked for, and the game that is filmed
  loses none by it.
- [S] Films in NV12 and P010 for encoders seen on real cards, both planes and their modifiers, and taken by a real encoder. OBS, GStreamer and
  WebRTC name no matrix or range in what they ask for, so they get RGB until they do: ask them to, rather than let them misread the colours.
- [S] HDR in films tried with OBS and a browser, and written down what each of them takes. What `vde-cast` hands over is measured by a viewer of
  our own (`crates/vde-cast/tests/cast`).

## 6. A shell

- [S] What `vde-files` goes on with behind a closed window loses its place in "Undo", and something cut that was brought that way stays in the clipboard.
- [S] Many small files are copied one after the other. From a drive that has not read them yet, a few at once would be a good deal sooner.
- [S] Settings → Window rules: the list scrolls along while a rule is dragged beyond what is seen of it. Alt with Up and Down moves it there already.
- [S] Settings → Window rules: when the settings are started by hand from a terminal and by no part of the shell, they are not told which windows are open,
  and the page says nothing about it: "Open now" is missing and "Pick a window" picks nothing.
- [S] Movement, Flow and Hinge: the rows of menus and leaves after one another, the icon in the taskbar that answers a window put away, and the lock's clock
  that rises.
- [S] The picker of emoji: a tone of its own for each of two people, which `vde-emoji` knows and only both together are given now, and signs that count how often one is used.
- [S] The picker of emoji opens by the window that is typed into where the text cursor is not known, as in programs of X11. It opens at the pointer now.
- [S] `vde-clipboard`: a picture of the screen is said to come from the window that was typed into when it was copied, and should be said to
  come from `vde-shot`.
- [S] `vde-clipboard`: what is edited is written in the letters of the interface rather than in those of one width of the editor.
- [S] The time of notifications stands still behind a lock of another program too, which does not tell logind that it locked.
- [S] A VPN that asks for a password or a code as it is turned on, which needs an agent for the secrets of NetworkManager. It is told now that it could not be
  turned on.
- [S] A saved network with an account whose password changed, asked for the new one where it has to be forgotten and joined again now.
- [S] Networks of WPA3 for accounts with keys of 192 bits, which are told as not supported.
- [S] Networks where no NetworkManager runs.
- [S] The pointer captured apart from the screen, for programs that lay it over the picture themselves.
- [M] The lock and the questions of polkit answered with a finger, a card or a security key (FIDO2) instead of a password, which always works too.
- [M] Films of the screen on graphics cards that code no H.264 themselves, by the processor, which are not made at all now.
- [S] Films larger than the graphics card codes in H.264, often 4096 × 2176, in HEVC or AV1. They are made smaller now.
- [S] Films of the screen tried on Intel and NVIDIA cards, at 4K, with real microphones, and opened by the programs people send them to.
- [M] A screen that is shared also controlled from afar, by the portal for it and `libei`.
- [S] Which parts the session starts, from the settings.
- [S] A sound of a notification in Opus, as a program in a sandbox may hand one over, or of more than two channels is not played.
- [S] A wallet of KDE that is sealed with a key of GnuPG cannot be opened, only told of.
- [S] The keyring told by hand that a program moved to another place, whose entries it is asked about now.
- [S] Programs built on Chromium that are begun from a terminal, or that live in a sandbox, are not told of the keyring.
- [S] OpenSSH's own `ssh-agent` begun by the session where none runs, for who forwards an agent or adds keys by hand. A passphrase that is
  remembered makes it unneeded for most, and a distribution's `ssh-agent.socket` does it where it is turned on.
- [S] The passphrase of a key that signs commits, which `ssh-keygen` asks for, is typed each time and never remembered.
- [S] What both kinds of `sudo` ask, and a security key that is touched for `ssh`, tried with real ones.
- [L] Passkeys for browsers and programs, those in a sandbox too: making one and signing in with it, asked by VDE in a window that names the program and
  the site. By `credentialsd` and `libwebauthn` of Credentials for Linux if they hold, whose portal is still a proposal: to be decided.
- [M] Passkeys on a security key over USB and NFC: which key to touch, its PIN, how many tries are left, and which account where it holds several.
- [M] Passkeys on a phone nearby, by a QR code and Bluetooth.
- [L] Passkeys kept by the machine itself, sealed by its TPM and given out only after a finger or the password, and those of a password manager offered
  beside them.
- [M] Settings: passkeys and security keys: what is kept, taken away one by one, the PIN of a key set and changed, a key emptied, and fingers added.
- [M] People who are not in `/etc/passwd`, such as those of `systemd-homed` or a company, unlock the session and are offered as administrators.
- [S] `vde-shot`: with or without the pointer, chosen in the tool before anything is taken, once the pointer can be captured apart from the screen.
- [S] The language chosen for VDE handed to the other programs of the session too.
- [S] The first day of the week chosen apart from the region of dates, which Linux has no setting of its own for.
- [S] An icon of the panel carried by a finger, to put it behind the arrow, and VDE's own signs carried as programs' icons are.
- [S] A part of the panel taken off by carrying it off the panel, while it is being arranged.
- [M] Settings: an OpenVPN file (`.ovpn`) read. NetworkManager's plugin imports one only as a library inside the program that asks, never over D-Bus,
  so VDE would read the file itself into what that plugin keeps.
- [S] Settings → Network: a saved WireGuard tunnel opened and changed, and a second fixed address of a network, which is kept but not shown.
- [S] Settings → People: logging in by oneself, once `vde-dm` can do it.
- [S] One's own password changed without AccountsService, which would mean driving `passwd` by the words of whatever PAM asks.
- [S] Settings → People: those who have never logged in here and are not in `/etc/passwd`, such as people of `systemd-homed` or of a company.
- [M] Settings: printers.
- [M] Settings → System security, a page beside Security: how the machine itself is guarded, read without a password. Kernel lockdown, Secure Boot, signed modules, the security
  modules that run, shadow stacks (`shstk`) and IBT, what the kernel says of each weakness of the processor, IOMMU, memory emptied as it is given out or back, and the `sysctl`
  values below. Each says what holds now, what will hold after a restart, and where the kernel or the processor cannot do it, why. The items below make what is shown there changeable.
- [M] System security, the way it is changed: an errand of its own in `vde-helper` with its own action of polkit. It takes the name of a known setting and one of its known values, never a
  path or a text, writes only files that are VDE's own, whole or not at all, and one press gives everything back as the distribution had it. Where a file of the administrator's says
  otherwise and wins, the page names that file and leaves it alone. A setting that can keep the machine from starting or programs from running says so before.
- [M] System security: `sysctl` values, in a file of VDE's in `/etc/sysctl.d`, that hold at once and after a restart: who may trace whom (`kernel.yama.ptrace_scope`), addresses and messages of the
  kernel hidden (`kptr_restrict`, `dmesg_restrict`), BPF and `perf` for the administrator alone, `kexec`, SysRq, links and pipes in shared folders guarded (`fs.protected_*`), core dumps of privileged
  programs, and of the network redirects, source routes, `rp_filter` and SYN cookies. What cannot be taken back before a restart is said to be so, and what sandboxes of browsers and
  Flatpak need (user namespaces) is not switched off without that warning.
- [M] System security: kernel lockdown (integrity or confidentiality) whatever makes the initramfs and whatever starts the kernel: an early unit of systemd writes `/sys/kernel/security/lockdown`, so
  neither `mkinitcpio`, `dracut` nor a boot loader is touched. It can only be raised while the machine runs, and lowered by a restart. What starts before the unit is not held by it, which the
  page says. Before it is turned on the page names what stops: hibernation, and modules without a signature, those loaded now by name. Lockdown set on the kernel's command line is shown as that.
- [S] System security: shadow stacks for programs, by `glibc.cpu.x86_shstk` in `/etc/tunables.conf` where glibc reads one (to be found out: since which version, and what `ldconfig` has to do after), shown for
  the programs that run by `x86_Thread_features` in `/proc`. Whether one that is not built for it goes on without it or fails to load a library is tried first. Programs built without it are named.
- [L] System security: what only the kernel's command line sets, such as lockdown from the first moment, `init_on_free`, `slab_nomerge`, `module.sig_enforce`, IOMMU and the mitigations of the processor. The
  loader is recognised (systemd-boot, GRUB, Limine, rEFInd, a unified kernel image), changed by its own means, and the entry that started this time stays to go back to. Where the loader is
  not known, the words to add are shown to be copied and nothing is written.
- [S] Which of Shift, Ctrl, Alt and Super stick is shown on the screen, for who turned that on. It is only felt now.
- [S] The Arabic, German and Polish of VDE read and mended by people who speak them, as a machine wrote them.
- [S] Arabic looked at on a real screen in every program of VDE, with the pointer, a finger, popups and a change of language while they run: the turning is
  known from tests alone.
- [S] Text written on a picture in `vde-shot` goes by whole letters and by what is seen from right to left, as fields of the toolkit do.
- [S] The buttons beside a copy in `vde-clipboard` are walked through with Left where they are laid out from right to left, and the paper plane of an answer, `Icon::Send`, points the other way there.
- [S] What `vde-helper` says of a failure is told in the language of the person who asked, as it is written in English now.
- [S] The codec of a Bluetooth device tried with real headphones: changed, refused, from music to a call and back, taken back, and connected anew. No device was
  there when it was built.
- [S] Settings → Sound: a device that takes all ten rates has the last of them cut off in a narrow window, since a row of choices goes on one line only.
- [L] AirPods and the headphones like them at home in VDE, in place of LibrePods: how full each bud and the case are, noise cancelling, transparency and
  adaptive modes, music that pauses when a bud is taken out, what a press does, their name, and going over from another device. It
  lies in quick settings and on the page of Bluetooth, not in a program of its own, and what a model cannot do is not shown. Their protocol
  over L2CAP is spoken by a crate of ours, without root and without a patched Bluetooth daemon.

## 7. Logging in

- [S] A session that cannot be locked, as its account has run out or is not in `/etc/passwd`, says so where the person sees it, and not only in the journal.
- [M] Logging in with a security key or a finger, by VDE itself. The keyring still opens, or asks for the password once.
- [M] People who are not in `/etc/passwd`, those of a directory or of systemd-homed.
- [S] A password that has run out changed at the login screen.
- [M] Another person logs in while the session of the first one stays open, and one goes from one to the other.
- [S] One person logged in without a password when the machine starts, for who wants that.
- [S] The login screen in the colours and with the picture of who logged in last.
- [S] Nothing of the console is seen between the login screen and the desktop.
- [M] A screen reader at the login screen. Its session starts the compositor and `vde-greeter` alone: it needs a key that begins a screen
  reader, speech and sound for the account `vde-greeter`. The screen would then be read and, as the lock, worked by keys alone.

## 8. Applications

- [M] `vde-editor`: text from right to left and scripts that join their letters. The many-lines element writes letter after letter into
  cells now, leaves the room of all its parts behind an emoji of several people, and lets ✌ lie over what follows once it has a tone.
- [S] `vde-editor`: colours past the first 16 KiB of a line, and what such a line opens carried to the lines below.
- [S] `vde-files`: the one Bin still lacks what lies in the bins of shares and FUSE drives, and in that of a subvolume that is not mounted by
  itself, and a search below it looks into the bin of the home folder alone.
- [S] `vde-files`: previews of films and PDF documents that no other program made one of, which needs decoders of our own.
- [S] `vde-picture`: the raw files of cameras tried against ones that cameras wrote, as CR2, CR3, NEF, ARW, DNG, RAF, ORF, RW2 and PEF
  are read from their descriptions alone, and older ones such as CRW, 3FR and IIQ not at all.
- [S] `vde-picture`: the picture a raw file carries in Adobe RGB, which is said by EXIF alone, shown in its own colours.
- [S] `vde-files` and `vde-view`: what a camera wrote told of its raw files too, such as lens and exposure.
- [S] `vde-keyring`: a saved copy brought back over a file that cannot be read, which the keeper refuses now, and such a file told of
  before a password is tried.
- [S] `vde-keyring`: the keys that programs in a sandbox were given for their own files, listed and forgotten.
- [S] `vde-keyring`: rows that glide when they are searched or removed, and an entry that grows open while those below it make room.
- [S] `vde-files`: Windows computers found on the network, which do not tell of themselves over mDNS.
- [M] `vde-files`: shares over NFS.
- [S] `vde-files`: a folder of another computer over SSH is not watched, so what somebody else changes there shows only once
  it is read again.
- [S] Screen readers: tried with Orca itself. What `vde-aloud` says was only read by a stand-in in the tests.
- [M] Screen readers: the compositor offers no `org.freedesktop.a11y.KeyboardMonitor`, so Orca's own keys do nothing and what is typed is not
  echoed by key.
- [M] Screen readers: what the compositor draws itself is not told: the title bars of windows that draw none, with their buttons, the window
  switcher and the overview. It can tell them over `vde-aloud`, one window of its own for each, as they are shown and gone.
- [S] Screen readers: a switch and a key that begin the screen reader, which is started by hand now.
- [S] Screen readers: text by the rows it is wrapped into and the place of each letter. A line is a line as written, and every letter lies
  where its whole field does.
- [S] Screen readers: what only a pointer does: picking a colour of one's own, arranging screens, choosing the area of a picture of the
  screen, drawing on a picture and dragging files.
- [S] Screen readers: settings shown from a `Book` tell only what is chosen in them, not the page.
- [S] `vde-files`: what is written in PDF documents found by the search, which reads plain text, office documents and e-books.
- [S] `vde-work`: archives an administrator unpacks are read by a process without root, and what an administrator puts into a folder of another
  person refuses that person's links on the way there.
- [L] `vde-archive`: a program that looks into archives by `vde-packing`, as Ark does, with files dragged out without unpacking the rest.
- [S] `vde-packing`: RAR read, tar archives that hold files with holes (as `bsdtar` writes them) unpacked, ZIP entries squeezed by LZMA, xz or
  zstd read where they are locked too, and archives made with a password.
- [M] `vde-space`: what fills a drive or a folder, as Filelight does: rings or blocks to go down into, counted while they are seen, and what
  is found opened in `vde-files` or put in the bin.
- [S] `vde-disks`: partitions moved to another place, a drive erased by its own command, the thorough self-test offered beside the short one, and the
  numbers of a drive kept over the months, so that one that gets worse is told of.
- [S] `vde-drives`: how fast a drive writes, measured in a file on it. A stick for Windows whose setup is packed as one piece larger than 4 GiB (`.esd`).
- [M] `vde-tasks`: the network of each program, which the kernel tells nobody but root, so a helper has to count it.
- [M] `vde-tasks`: processes and services of the system and of others ended and turned with the administrator's password, by way of `vde-helper`.
- [S] `vde-tasks`: the threads of a process, the log of a service within the window instead of in a terminal, and a window narrower than 720.
- [M] `vde-view`: JPEGs with a gain map, as phones take them, show their light. On an sRGB screen they look exactly as their base picture, and in between the map counts in part, so
  who reads the file has to know how much light the screen has, and reads again when that changes.
- [S] `vde-view`: deep pictures that are still brought to eight bits: see-through ones, those with a grey profile or one of tables, animated PNGs in PQ or HLG (taken to reach 1000 nits), and what is
  cropped out of a PNG in PQ or HLG, which is written in sRGB.
- [S] `vde-view` with HDR and ten-bit pictures seen on a real HDR screen and on one without, and while the window is dragged from one to the other.
- [S] `vde-view`: an animated PNG turned, and a GIF with a block of plain text, which are refused now.
- [S] `vde-view`: a JPEG cropped without loss holds nothing at all of what was cut away, which takes the last block at the right and below
  being made anew where it reaches past the edge.
- [L] `vde-play`: films and music, played right before anything else. Matrix, range, curve and primaries are as the film says (BT.601, 709, 2020, PQ, HLG), and sensible where it
  says nothing; HDR goes on to a screen that takes it and is rolled off as BT.2390 says on one that does not; where the samples of colour lie, pixels that are not square, turned
  and interlaced films are heeded. Each picture keeps step with the screen and its variable refresh, none is dropped or shown twice without need, sound and picture stay together
  over Bluetooth as well, and a jump lands on the very picture. Subtitles with their looks (SRT, ASS, PGS), several tracks of sound, chapters, speed without a changed pitch, and
  the place it was left at. Checked against known test films and measured, not by eye. Designs to choose from come first.
- [S] How `vde-play` decodes, settled before it is begun: Vulkan Video is there already, but not on every card and for every format, and decoders by the processor for H.264, HEVC,
  VP9 and AV1 hardly exist in pure Rust. The person is asked before a C library is taken in.
- [M] `vde-camera`: pictures and films from a webcam over the camera portal and PipeWire: which camera, its size and rate, a timer, the picture mirrored
  or not, light and focus where the camera has them, and a microphone chosen for films.
- [M] `vde-calculator`: sums typed as they are written, with what was reckoned before kept, a scientific and a programmer's side, units and currencies. What
  is typed is reckoned by `vde-sums`, which knows units and no currencies.
- [S] `vde-sums`: an answer is grouped as its language groups numbers, with a space in Polish, and not always by the mark that
  does not mark the decimals.
- [S] `vde-files`: Properties told of the version of programs that RPM or Snap installed, and of what an AppImage says inside itself.
- [M] `vde-toolkit`: a dialog that is moved by its bar, or is a window of its own that stays while the window behind it is used.
