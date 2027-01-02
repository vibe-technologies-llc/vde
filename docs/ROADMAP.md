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

- Finished, on its way to `master`: the keyring (an older file put back is noticed, its memory is kept out of swap, whether it asks lies in the sealed file), security keys and fingers at the
  login screen and for polkit, keys looked after in Settings, other desktops asking for the login screen over the bus, a region of the screen shared, the clipboard for control from afar, the
  network of each program, partitions moved, drives that erase themselves, parts of apps that glide, and one pass over how all apps and the shell look.
- Begun: displays arranged and then applied, start menu and panels in screenshots, recording and sharing stopped apart, a word where a program cannot start, `vde-pdf` (reading), the color picker,
  the keyboard on the screen and the pointer without a mouse, progress while files are deleted, and for `vde-terminal` sent files and screen readers; windows that no longer
  answer, a desktop that stands when memory for its pictures runs out, the edge between sidebar and page, and the Task Manager laid out anew. Settings → VPN and the engine of `vde-backup` were left to who was
  further along. How fast a drive writes is measured in what is finished above, for Disks too.
- Finished elsewhere, on its way to `master`: the engine of `vde-backup` (`vde-keeping`: pieces, seal, packs, thinning, checking, getting back, with its format written down), which is now tried by somebody who doubts it and has no
  window.
- Begun elsewhere: the line between phone and computer (`vde-tether`) and then both phone apps; windows, Alt+Tab, snapping, desktops and the panel tried in a virtual machine and mended; the window
  of `vde-weather`; how good a film looks measured by VMAF (`vde-seeing`); what `vde-fonts` has to know of fonts, without its window.
- Begun on a third computer: printers: a crate that speaks with CUPS, and then their page in Settings;
  aria2's JSON-RPC in `vde-fetch`; people who are not in `/etc/passwd` offered as administrators and shown in Settings → People;
  the DHT over IPv6 and torrents of version 2 in `vde-fetching`; "New tab on …" in the menus of a tab and of the "+" of `vde-terminal`. Programs of Wine told apart in the keyring is already finished
  (`Runtime::Wine` in `vde-kin`, on its way with the keyring above): please leave it.

## 1. What goes wrong today

Found by reading the code, not by running it: each begins with a test that shows it.

### Logging in, the keyring and what is asked


### Settings


### Editor, calculator and toolkit

- [S] A page of `vde-tasks` with its graphs takes 0.6 ms to lay out where other programs take 0.01 to 0.1 ms, as `Curve::at` and `Stroke::through` work every graph out again for each picture.
- [S] A drag is told to `update` for every move the mouse sends, and the page is laid out for each, which a mouse of 8000 Hz makes too much on a deep page: 0.1 to 0.25 ms a move. Fewer moves would be other messages to programs, so it has to be settled first whether a program may miss the ones between two pictures.
- [S] A field of one line with 1500 letters and more takes 1.6 ms for a key, as the whole line is shaped again.

## 2. What programs may do

Security comes first here. Each protocol is offered to everybody, to programs outside a sandbox or to nobody but VDE's own, and what gives power over others only to
the programs the person allowed it.
A program without a sandbox runs as the person and can do what the person can, so what it is refused keeps honest programs in bounds and is no wall;
the settings say so. For one in a sandbox it is a wall.

- [L] `vde-consent`: a region of a screen is shared, as a third tab beside Screens and Windows, dragged on the picture of the screen. Left out, as a stream hands an app the whole picture it was taken into: a crop beside
  it (`SPA_META_VideoCrop`) would give away the rest. It wants a source of its own in the compositor that draws only the part into the buffer, as `ToCast` knows screens and windows alone, and with it the passes, the sizes that are
  offered, what is remembered of a share and where a remote pointer lands.
- [S] Permissions seen to work with a panel, a dock and an automation tool of others, and which of them are so bound to a program that it is no use without them that they are
  asked for in one go.
- [S] `vendor/wayland-backend` given up for the published one once that hears each program for a share as well (issue 994 of `wayland-rs`).
- [S] The keyring: a program that nobody was asked about yet reads the names and attributes of all entries, as `libsecret` loads them before it asks to
  unlock. One that is refused still learns that an entry is there while all is locked, and from the answer when it keeps one of the same attributes.
- [S] Programs of Wine are told apart in the keyring: they all run the loader of Wine, so each reads unasked what another kept. `runtime.rs` of `vde-kin` has to name them by the `.exe` they were given, as it does for Electron and `dotnet`.
- [S] The compositor gives a program in mounts of its own no name of one outside either (`lasting_name_of` in `vde-kin`), for what it was allowed.
- [S] An older file of the keyring put back is noticed: a counter in what is sealed, the last one seen kept elsewhere, and a word to the person where the file of the day before had to be used.
- [S] Memory of the keyring is kept out of swap, and what a `plain` session sends is wiped in the buffers of D-Bus.
- [S] Whether the keyring asks at all is kept in its sealed file and not in the settings, which any program with the home folder can write.

## 3. A window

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
- [M] The questions of polkit answered by a security key, and the lock and those questions by a smart card.
- [S] The lock's security key tried with real keys: of several makers, with a PIN, with a finger on the key and with neither, plugged in while
  locked and across a sleep, and added and removed in Settings. Only a key written in the tests has answered.
- [S] The fingerprint reader tried on real hardware: the lock, the question of polkit with `pam_fprintd`, adding and removing fingers, and a sleep.
- [S] Films coded by the processor, for cards that code no H.264: a game or a film that fills the screen on a computer with two cores. A desktop at
  work on one (Ryzen 3 3200U, 1920 × 1080) took 8 % of one core.
- [S] Films larger than the graphics card codes in H.264, often 4096 × 2176, in HEVC or AV1. They are made smaller now.
- [S] Films of the screen tried on Intel and NVIDIA cards, at 4K, with real microphones, and opened by the programs people send them to.
- [S] Control from afar tried with RustDesk, KDE Connect and other programs people use, on a real desktop.
- [S] The pointer and the keys sent to another computer tried with Deskflow and Input Leap, over a real `xdg-desktop-portal` and two computers.
- [S] A pointer that tells places and not movement, such as that of a virtual machine, passes no barrier, so nothing is sent from such a computer.
- [M] What is copied carried along to the other computer and back, by the Clipboard portal, for input capture and control from afar.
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
- [M] Settings: passkeys and security keys: what is kept, taken away one by one, the PIN of a key set and changed, a key emptied, and fingers added.
- [M] People who are not in `/etc/passwd`, such as those of `systemd-homed` or a company, are offered as administrators.
- [S] Pictures and films across screens tried on real screens of different scales, with one turned, which `grim` pictures too, and with a gap between them.
- [S] The first day of the week chosen apart from the region of dates, which Linux has no setting of its own for.
- [S] A tunnel read from an OpenVPN file (`.ovpn`) tried with the plugin and real servers, with the files of the common providers. A file that
  lists its servers in `<connection>` blocks is refused.
- [S] One's own password changed without AccountsService, which would mean driving `passwd` by the words of whatever PAM asks.
- [S] Settings → People: those who have never logged in here and are not in `/etc/passwd`, such as people of `systemd-homed` or of a company.
- [M] Settings: printers.
- [S] System security: lockdown tried on real machines: with SELinux or AppArmor enforcing, asked through polkit, with an initramfs, and with a driver of NVIDIA from DKMS. Only a virtual machine without these has started with it.
- [S] System security: shadow stacks for programs, by `glibc.cpu.x86_shstk` in `/etc/tunables.conf` where glibc reads one (to be found out: since which version, and what `ldconfig` has to do after), shown for
  the programs that run by `x86_Thread_features` in `/proc`. Whether one that is not built for it goes on without it or fails to load a library is tried first. Programs built without it are named.
- [L] System security: what only the kernel's command line sets, such as lockdown from the first moment, `init_on_free`, `slab_nomerge`, `module.sig_enforce`, IOMMU and the mitigations of the processor. The
  loader is recognised (systemd-boot, GRUB, Limine, rEFInd, a unified kernel image), changed by its own means, and the entry that started this time stays to go back to. Where the loader is
  not known, the words to add are shown to be copied and nothing is written.
- [S] The codec of a Bluetooth device tried with real headphones: changed, refused, from music to a call and back, taken back, and connected anew. No device was
  there when it was built.
- [M] AirPods and the headphones like them tried with real ones, as none were there when they were built: that BlueZ hands the line over, left and right are not swapped, each model offers
  only its modes, AirPods Max tell their battery, and a phone may take them over. Then music that pauses when a bud is taken out, what a press does, their name, and going over from another device.

## 7. Logging in

- [M] Logging in with a security key or a finger, by VDE itself. The keyring still opens, or asks for the password once.
- [M] People whose password `unix_chkpwd` cannot check, such as those of `sssd`, `winbind` or Kerberos, log in and unlock, which takes PAM for them or
  a way of our own to ask what knows it.
- [S] People of `systemd-homed` and of a directory tried on real machines: listed or typed, the home unlocked at login and locked again at logout, the screen
  unlocked, and a password that has run out.
- [S] A password that has run out changed at the login screen, tried on a real system with shadow's `passwd` and `pam_pwquality`.
- [S] The keyring opens by itself after a password was changed at the login screen, where it asks for the old one once now.
- [S] Other desktops, and tools such as `dm-tool`, ask `vde-dm` for the login screen over `org.freedesktop.DisplayManager`, and "Switch person"
  is offered under LightDM and SDDM by asking them.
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
- [M] `vde-files`: shares over NFS. Looked into, and nothing of it tried. Without root a program sends from a port above 1024, which a Linux server
  refuses unless the export says `insecure` (`secure` is what holds, exports(5)), TrueNAS unless "Allow non-root mount" is on, FreeBSD unless
  `mountd` was begun with `-n`, and Synology unless a box of the rule is ticked, which seems not to be by itself. A client of our own would so be
  turned away by most servers as they are set up. There are some in pure Rust: `nfs3_client` (NFSv3, can run on `smol`, Unlicense) and `nfs-rs`
  (v3 and v4, Tokio, Apache-2.0), and either would want a side of FUSE as `vde-afar` has. Shorter is the way of the shares there are:
  `vde-helper` has the kernel mount them, which sends from a reserved port, makes the mount call of NFSv3 itself and speaks v4. Ours to do is
  then to find the computers (`_nfs._tcp` over mDNS) and to list what they export, by `EXPORT` of MOUNT for v3 and by reading the root of the
  server for v4. A server goes by the numbers of who asks (`AUTH_SYS`), so what may not be written has to be said plainly.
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
- [S] `vde-space`: smooth spring angle transitions when zooming into a ring wedge or when batches arrive mid-scan, and curved labels along outer Ring 2 arcs.
- [S] `vde-disks`: partitions moved to another place, and a drive erased by its own command.
- [S] `vde-drives`: how fast a drive writes, measured in a file on it. A stick for Windows whose setup is packed as one piece larger than 4 GiB (`.esd`).
- [L] `vde-tasks`: the network of each program. Nothing read without root gives an honest number, so none is shown. The kernel counts the bytes of each TCP socket
  (`sock_diag`, `tcp_info`, readable by anybody, and tied to one's own processes by their open files, which takes some milliseconds) and none of UDP, so QUIC, calls
  and games would read as nothing, and the count of a connection goes with it when it closes. cgroups count no network, and systemd's `IPAccounting` is for services of
  the system alone, not for the person's units, where programs are. It takes a helper that runs as root while it is looked at, with what that costs to be allowed: programs
  in the kernel at each program's cgroup that count (eBPF, which `aya` loads without C) or a packet socket that reads the head of every packet. To be decided first.
- [S] `vde-tasks`: ending and pausing what is another's and turning services of the system tried in a real session, with polkit asking and being said no to.
- [S] `vde-view`: gain maps tried against photos that phones wrote, Apple's above all, whose curve is taken from what others measured of
  it, as no such photo and no HDR screen were at hand.
- [S] `vde-view` with HDR pictures, gain maps and ten-bit pictures seen on a real HDR screen and on one without, and while the window is
  dragged from one to the other.
- [L] `vde-play`: films and music, played right before anything else. Matrix, range, curve and primaries are as the film says (BT.601, 709, 2020, PQ, HLG), and sensible where it
  says nothing; HDR goes on to a screen that takes it and is rolled off as BT.2390 says on one that does not; where the samples of colour lie, pixels that are not square, turned
  and interlaced films are heeded. Each picture keeps step with the screen and its variable refresh, none is dropped or shown twice without need, sound and picture stay together
  over Bluetooth as well, and a jump lands on the very picture. Subtitles with their looks (SRT, ASS, PGS), several tracks of sound, chapters, speed without a changed pitch, and
  the place it was left at. Checked against known test films and measured, not by eye. Designs to choose from come first.
- [S] How `vde-play` decodes, settled before it is begun: Vulkan Video is there already, but not on every card and for every format, and decoders by the processor for H.264, HEVC,
  VP9 and AV1 hardly exist in pure Rust. The person is asked before a C library is taken in.
- [M] `vde-terminal`: files are sent over the line to the computer a tab is on. From vibeterm `remote.rs` and `transfer.rs`.
- [S] `vde-terminal`: "New tab on …" in the menu of the tab itself and of the "+", which needs a way in `vde-toolkit` for a program to add to them. The menu of the pane and "…" have it.
- [S] `vde-terminal`: pictures tried with the programs that send them (`kitten icat`, `chafa`, `yazi`), in kitty's protocol with and without placeholders. They are
  decoded and drawn, but a picture from a file of another computer is only known by who is in front at that moment, while vibeterm also
  remembers it for a while (`shell.rs`, `may_be_from_elsewhere`).
- [M] `vde-terminal`: what is written told to screen readers, and the lines walked by their keys. A grid is an editor without text to them now.
  `vde-vt` has `ScreenAloud` and `LineAloud`. From vibeterm `aloud.rs`, `app/speaking.rs` and `vibeterm-ui/src/aloud.rs`.
- [L] `vde-fetch`: a download manager that is measurably faster and safer than aria2, with a window that is pleasant to use.
  - Use: what the window still lacks: the list of what runs over the button in the taskbar.
  - Where links come from: an extension for Firefox and Chromium that hands a download over with its cookies, and aria2's JSON-RPC, so that what speaks to
    aria2 works with it.
  - The part that downloads apart from the window and allowed nothing but the network and its folder.
- [M] `vde-fetching`: HTTP/3, FTP and SFTP.
- [M] `vde-fetching`: torrents of version 2, peers over uTP, and the DHT over IPv6.
- [S] `vde-fetching`: HTTPS on processors without AVX2 or ADX.
- [S] `vde-fetching`: measured in the VM over a line that loses packets, and over HTTPS at 10 Gbit/s.
- [M] `vde-camera` tried with real cameras, built in and on USB: what its node tells of sizes, rates and controls, pictures in YUY2, NV12 and MJPEG, a camera
  held by another program, one that is unplugged while it films, and a film heard with sound and picture together.
- [S] `vde-camera`: a film is looked at in the window itself and played by the controls of `vde-play`, once there is one. It is opened in the person's player now.
- [S] `vde-camera`: while it films, the bar goes down to the edge after 3 s without the pointer. The card grows out of its button, and a picture that was taken
  glides into the corner.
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

- [L] `vde-tether`: keys, the code that is scanned, the sealed line, being found, coming back, and files that go on after a break. With the words for what the first apps do: files, links, the
  clipboard, notices with their answers, what plays, battery, ringing. Fuzzed where it reads what came over the line. `phones/bridge` hands it to Kotlin and Swift.
- [L] `phones/android`: the app, in CI with its tests in an emulator: pairing, files and links from the share sheet and back, the clipboard, notices that are mirrored, answered and put away,
  what plays on the computer worked from the phone and the other way round, battery, ringing, a tile, and a line that holds while the phone lies there.
- [L] `phones/ios`: the app, in CI on a Mac with its tests in a simulator: pairing, files and links from the share sheet and back, the clipboard, what plays on the computer, battery, ringing.
  To be looked up before it is built, as it was told from memory: that the phone rings only while the app is open, whether iOS lets a file go on after one left the app, and whether the share sheet may reach the local network.
- [L] `vde-phones`: the part of the session that answers phones and has them known to the rest: Settings → Phones with the code and what each may do, a tile in the panel with the battery, "Send to" in
  Files, files that arrive in Downloads with a notice, and the clipboard.
- [M] `vde-phones`: the notices of an Android phone among those of the computer, with their pictures and answers; put away on one side, they are gone on the other. None while the phone is looked at,
  and none that says it is secret while the screen is locked.
- [M] The notices of an iPhone, over Bluetooth by Apple's ANCS, and what plays on it by AMS. BlueZ carries them, without an app that has to be open.
- [S] What plays on the phone in the panel beside what plays here, and what plays here pausing for a call.
- [M] The phone as a touchpad, a keyboard and a remote for a talk, as precise as a real touchpad, with the scrolling and gestures of one.
- [M] The files of an Android phone as a folder in Files, served over the line as `vde-afar` serves other computers.
- [M] The phone as a camera and a microphone of the computer, over PipeWire, where programs choose it as any other.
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
- [M] Programs left out of a tunnel of WireGuard, or only they within. The rules that block (`blocking.rs` of `vde-status`) go by mark and address and know no program. What a program starts under has
  a cgroup of its own, and only nftables marks a packet by it, which takes root: so this is for `vde-helper`. It has to leave names alone too, as all of them are asked of one resolver.
- [M] Tunnels of WireGuard where no NetworkManager runs: made, given their keys, and blocked for by `vde-helper`, over the netlink of the kernel. The page says now that there is no service.
- [S] A tunnel of WireGuard by QR code held before the camera. From a picture it is read already.
- [S] The block of a tunnel tried for weeks on a real computer: as it sleeps and wakes, from a dock to Wi-Fi, with providers whose servers change their address, with a hotel's sign-in page, and with `systemd-resolved` and without.
  The tests in namespaces know a cable, one peer and a NetworkManager without a resolver of its own.
- [M] `vde-fonts`: every installed font seen with words of one's own, by kind, language and what it can do, and two beside each other. All its letters with their names, found and copied; the axes of a variable one
  and its OpenType features tried live; its licence and who made it. Installed by opening a file, for the person without a password or for everybody, with a word where one is there twice or is broken. Put away for programs
  without being deleted, by a rule of fontconfig. Fonts from the network are not part of it. Settled: a page of lines, each a font with one's own words, which unfolds where it lies to its axes, letters and licence; one is pinned to the top and the others
  scroll past it. Fonts without the letters that were typed stand below the rest and say so.
- [M] `vde-weather`: the window, the panel tile, the lock screen and official warnings, over `vde-sky` (which already finds places, fetches and caches Open-Meteo
  forecasts, air quality and pollen, reckons the moon, converts units and writes the sentences). Settled: places at the side, one line for the next 24 hours with
  the rain below it, then the week and the facts; the tile and the lock screen say it in a sentence, "Dry until 15:45, then rain", for who wants it there. Official
  warnings are not in Open-Meteo; free keyless CAP/GeoJSON sources cover large regions: US NWS (`api.weather.gov/alerts/active`, US only, sends rounded coordinates
  or zone and `User-Agent`, asks for a `User-Agent` header), MeteoAlarm (`api.meteoalarm.org` OGC EDR / GeoJSON and country Atom-CAP feeds, 30+ European countries,
  sends country or rounded coordinates, asks for attribution to EUMETNET/national services), and the WMO SWIC CAP directory / national CAP feeds (such as MET Norway
  `alert.met.no/feed`, sends country/feed request and `User-Agent`, asks for attribution and adherence to each service's terms). None covers the whole world alone,
  so regional routing by country code with clear attribution is needed.
- [M] `vde-scan`: paper made into pictures and PDF. Scanners on the network and on USB without drivers, by eSCL (AirScan) and IPP over USB, which nearly all of the last ten years speak; older ones need SANE,
  which is C, and are told of as not supported. The preview with the frame found by itself, several pages by the feeder or one after another, straightened, cleaned of shadows, empty backs left out, turned and put in order. Letters read from it
  (`ocrs`, pure Rust) so that the PDF can be searched. A phone of section 9 is a scanner too.
- [L] `vde-pdf`: a PDF document read, and the edits people need. Reading comes first: a thousand pages open at once, scrolling keeps the beat of the screen, sharp at any size, found words, the contents at the side,
  two pages, a talk, a page darkened for the night, and the place it was left at. Then: marked, underlined, drawn and written onto, notes, forms filled in, a signature drawn once and put in, pages moved, turned, deleted, taken from other
  files and split off, pictures put in, a password set or taken away, and made smaller. What is blacked out is taken out of the file and not covered. Changed text in place is no part of it, as no program does that well. Edits are added to the file as
  the format means it, so that a signature in it stays good where it can. `hayro` draws pages in pure Rust: measured first against hard files. Files shows previews by it and prints nothing itself. Checks that a signature is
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
- [L] `vde-backup`: backups that somebody really makes and can rely on, with an engine of our own and not a window over Borg or restic. Three questions and it is on: what (the home folder, with what is never worth keeping left out by
  itself), where (a drive, a share, a computer over SSH, S3 and what speaks like it), how long. Then it does its work unseen: as the drive is plugged in, on power and not on a line that is paid for by size, slower while somebody works.
  - The engine: pieces cut by their content (FastCDC), known by BLAKE3, squeezed by zstd and sealed by XChaCha20-Poly1305 under a key from Argon2id, so the place where they lie learns neither names nor sizes of files. What is
    there is never rewritten, so a break at any moment costs the last run at most. Taken from a snapshot where the file system is btrfs, so that a file is never kept half written. Several computers in one place, each of them
    telling the other nothing but shared pieces. What the key is derived from is printed on a sheet, as a forgotten password is the end of it. The format is written down, so that the files can be read without us.
  - Getting back is the point: a folder as it was on any day, scrolled through like time in Files itself, a file looked at before it is taken, and all of a computer onto a new one at the first start.
  - Trust: it reads back a part of what is kept every week and restores a sample, and says when the last good backup was. It is loud when none was made for too long, and silent otherwise. Before anybody
    is offered it, it has been cut off, spoilt and filled up at every point in tests, and measured against restic and Borg.
- [M] `vde-listen`: which song that is, heard from the microphone or from what the computer plays, by a key, the quick settings or the search. Ten seconds at most, drawn as they are heard. Found songs are kept in a list with their
  covers, and open in the player or the browser. What is heard is made into a fingerprint here, and only that is sent, never the sound. It never listens by itself. One's own music is known without the network, by prints of one's own.
- [S] Whom `vde-listen` asks is decided first. Shazam has the songs, and its way is known (`SongRec` speaks it), but it is not offered to others and may end or be forbidden any day. AcoustID is free and open, and
  knows whole recordings rather than ten noisy seconds from a microphone. ACRCloud and AudD do this well for a key and money.
- [L] `vde-play`: a small editor of films inside the player, once that stands: begin and end pulled on a strip of pictures with the sound drawn below, pieces cut out and joined, cropped, turned, another size and another number of pictures a second, the
  sound made quieter, changed or taken away, a still or a GIF. A cut on a key picture copies the film as it is, and one between two codes only the few pictures around it anew, so it takes a second and loses nothing. The file it began
  with is never written over unasked.
- [L] The same editor makes films smaller by what is seen and not by guessed numbers. The person says "looks the same", "small" or "at most 10 MB", and sees the two side by side with what it will weigh. Behind that, pieces from all over the film
  are coded at several rates and sizes and measured against the original by XPSNR (in `vde-seeing`) and VMAF; the smallest that holds the mark, by the average and by the worst scenes, is taken scene by scene, and the
  whole is measured again at the end. What is left is VMAF with its published models (also for 4K and telephones) in `vde-seeing`, GPU paths for both where needed, what either is worth for HDR, the rate search, and
  coding by Vulkan Video in H.264, HEVC and AV1 where the card does, or in AV1 by `rav1e` where quality counts more than time.

## 11. For every body

What is there: a screen reader is begun and told everything the toolkit draws over AT-SPI2 (`vde-aloud`), high contrast, filters for weak colors, a magnifier, a pointer that is found by shaking, sticky, slow and bounce keys, and less
movement. What follows makes it hold in every window by itself, and gives those their tools who cannot use a keyboard, a pointer, their eyes or their ears as others do. What is open about screen readers in single programs stands in section 8. Nothing here
sends what is seen, heard or said to anybody: speech is made and understood on this computer.

### The toolkit sees to it

- [M] A check that no window goes without: a walk over everything `vde-toolkit` can draw and every page of every program, in the tests and so in CI, which fails where something that can be pressed has no name, no role or no way to it by
  the keys, where the focus is not seen, goes in circles or is lost as a dialog closes, where letters have less contrast than `Wear` promises in any theme, where a target is smaller than 24 by 24, where a word is cut off at twice the
  size of text, and where something is told by color alone. What it finds on its first run is mended with it.
- [M] `vde-aloud` tells the rest of what AT-SPI2 knows and the toolkit has: tables with their rows, columns and heads, links, headings and landmarks to jump between, what labels and describes what, errors tied to their field, what changes
  by itself said politely or at once, progress, and lists of which only a part is drawn with their true length. Held against what Orca asks for, by tests that speak as Orca does.
- [S] A looking glass for who builds programs: what is under the pointer, with its name, role, state, place in the order of Tab and its contrast, and all that is wrong with it by the check above, for any program on the desktop that
  speaks AT-SPI2.
- [S] More room between letters and lines for who reads with difficulty, and a heavier line around what has the focus: each a setting beside the size of text and the blur there are, which every program of VDE heeds at once, and told to
  others over the settings portal where it has a word for it. What of these matters is on the page for accessibility as well.

### Tools

- [M] A keyboard on the screen, for a finger, a pen, a pointer or a switch: every layout the computer has, with Ctrl, Alt and the rest, words that are proposed, a size and place of one's own, without covering what is typed into. At the login screen
  and the lock as well.
- [S] The pointer without a mouse: moved by the number block or any keys, and clicked by resting, with a ring that fills, and a small bar for what the next click is: left, right, double, dragging.
- [M] Everything pressed without a pointer: a key puts short letters on all that can be pressed in the window in front, found over AT-SPI2 in any program that speaks it, and typing them presses it.
- [M] The magnifier follows what has the focus too, as it does the pointer and the text that is typed; also as a lens or a part of the screen that stays beside the rest, and with the picture turned to light on dark.
- [L] Worked with one or two switches, a button, a breath or a wink of whatever sends a key: what is on the screen lights up in turn, by groups and then one by one, at the person's pace, over windows, menus and the keyboard on the screen.
- [M] What is chosen or pointed at is read aloud without a screen reader, with the words marked as they are spoken, and a voice that is pleasant. Which engine is settled first: good voices run as small neural networks, which pure Rust can do (`rten`, `candle`),
  under licences that differ from voice to voice; `espeak-ng` is C.
- [L] What the computer plays and what is said to the microphone written along as captions over everything, in a window or on the screen, in any program. The models that understand speech well run here on the graphics card: measured first what that costs beside a
  game or a call, and how late the words come.
- [L] By voice: dictating into any field, with marks and corrections said aloud, and working the desktop by words, with numbers on all that can be pressed. Built on the two above, and heard only while a key is held or the sign in the panel is lit.
- [S] For who hears little: both ears mixed into one, the balance between them, a flash of the screen or the window in place of a sound, and notices that stay until they were seen.
- [M] Tried by people who need it, for days, and with what they use: Orca, a Braille line by `brltty`, switches, trackers of eyes that act as a pointer. What they say decides the order of the rest.
