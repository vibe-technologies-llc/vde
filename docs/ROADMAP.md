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

### What costs work, or stops the desktop

- [S] `vde-work`: what an administrator threw away and takes back by Undo is put where it was by following links, as root, so who owns a folder on the way sends it anywhere. It goes
  the way that restoring from the Bin goes already (`put_where_it_was` in place of `Bin::put_back`, `work.rs`, `undo`).
- [S] `vde-compositor`: every buffer of a single pixel holds a file of its own that is counted for nobody, so one program, in a sandbox too, uses up all files of the compositor. A pixel needs no file
  (`shell/shm.rs`, `of_one`).
- [S] `vde-compositor`: a pointer that a program draws stands still on a screen where only the pointer moves, as the program is never told that its picture was shown
  (`monitor.rs`, `was_shown`, which returns before it answers).
- [S] `vde-kin`: who a program is gets read from `.flatpak-info` in the root the program sees, whatever lies there and however long it is. A pipe in its place stops the compositor as the program
  connects. Opened without waiting and without following a link, a plain file alone, and only so much of it (`naming.rs`, `of_a_process`).
- [S] `vde-drives`: of a Btrfs that lies on several drives only the mounted one is known as the machine's, and the others are offered to be erased. All that `/sys/fs/btrfs` names count
  (`machine.rs`). Whether UDisks refuses to format or delete them is not known.
- [S] `vde-session`: a pipe that another person leaves at `/tmp/.X0-lock` keeps every session from starting. It is opened without waiting and without following a link, and what is no plain file counts as held
  (`x11_door.rs`, `is_still_held`).
- [S] `vde-secrets`: while the keyring is locked, how large an entry is gets looked at only once it is open, so any program on the bus has gigabytes held for it. Looked at before it waits
  (`safe.rs`, `keeps`).
- [S] `vde-camera`: two photos taken quickly one after the other may get the same name, and one replaces the other without a word. Each is written beside under a name of its own and never
  put over another (`takes.rs`, `keep_photo`).
- [S] `vde-x11`: a program that asks for what was copied in the name of the root window makes the window manager deaf to all windows. The root is refused (`selections.rs`).
- [M] `vde-portal`: a program that loses control from afar in the settings keeps the session it has, and what it films, until it is ended by hand. It ends at once, as input capture does
  (`controlling.rs`).
- [S] `vde-notifications`: a program whose process cannot be found out counts as one outside a sandbox, and may replace and take away the notifications of others. It may do neither
  (`service.rs`, `Notify` and `CloseNotification`). Whether a program in a Flatpak can bring that about was not tried.
- [S] `vde-secrets`: many small entries that are changed to larger ones pass the 16 MiB a keyring may hold. What makes it larger is refused there, and what makes it smaller is not (`safe.rs`, `changes`).
- [S] `vde-kms`: one layout that a plane does not take throws away all it does take, so that hardly any program's picture is shown as it is. The others stay, as they do for the plane above
  (`card.rs`, `taken_as_they_are_by`).
- [S] `vde-drives`: a stick for Windows is emptied before it is known whether files larger than 4 GiB can be split. Known first (`starting.rs`, `fill_from_a_disc`).
- [S] `vde-files`: two drives of the same name are one at the side, and hiding it hides both. What was hidden and put in order before stays so (`side.rs`, `key_of_a_drive`).
- [S] `vde-files`: a dialog to open or save, once its view is changed, makes the rows of every window of Files 20 high, and with the usual settings its own rows are not made lower at all
  (`files.rs`, `MOST_IN_A_DIALOG`).
- [S] `vde-archive`: one entry that is unpacked by itself is weighed by all that is ticked, and "Unpack to…" asks for the room of another drive than the chosen one (`app/working.rs`). Where there is no
  room, the size of the whole archive is told in place of what was asked for (`worker/working.rs`).

### The compositor and its parts

- [S] Screens that a program made dark stay so as somebody types or moves the pointer, though the architecture says that lights them, and also once the program may no longer do it. `wlopm --off` ends at
  once and its screens stay dark by intent, so only real input or the permission taken back lights them (`shell/idle.rs`).
- [S] A program that names the edge of its panel before it says where the panel lies is thrown out. It is looked at once all is said, and an edge that does not exist is refused (`shell/layer.rs`).
- [S] A program with a valid token brings its window to the front behind the lock. While locked, the window only asks to be seen (`shell/manners.rs`).
- [S] A window whose place is kept and that is given a name of more than 256 bytes loses its place (`shell/kept_sessions.rs`, `rename`).
- [S] The places held for windows that do not come back stay until something else wakes the compositor (`shell/returning.rs`, `keeps_the_windows_next`).
- [S] Another launcher asked for while the first is on its way is not opened (`shell/launcher.rs`).
- [S] An input device that cannot be given back to logind ends the compositor. It is written down, and the device counts as given back (`vde-seat`, `control.rs`).
- [S] `vde-input`: with three layouts, one that does not exist moves to the next in place of doing nothing (`keys.rs`, `use_the_layout`).
- [S] Small ones in one go: what was copied is set to a source that is gone once the question is answered (`shell/clipboard.rs`), a frame of `wlr-screencopy` that failed is offered again
  (`shell/screencopy.rs`), after 500 programs every use counts as new (`shell/offering.rs`), a program whose process is not told counts as the person's own (`wayland.rs`, `who_is`), and a reader that
  takes nothing holds a thread of `vde-shot` (`vde-wayland`, `keeping.rs`).

### Logging in, the keyring and what is asked

- [S] `vde-secrets`: any program may say which keyring is the usual one, where later passwords are kept (`service.rs`, `SetAlias`).
- [S] `vde-secrets`: a question that the program took back is written down as a no of the person (`host.rs`, `are_allowed`).
- [S] `vde-secrets`: a full keyring refuses an entry that replaces one and makes it no larger, as both are counted (`safe.rs`, `keeps`).
- [S] `vde-dm`: on a computer with around a thousand people, what the login screen is told is too long and it is turned away. Names are cut and the list ends before that, and a name can be typed
  (`door.rs`).
- [S] `vde-work`: shares are mounted over one another, and as many as a program likes, without a question. A taken place is refused, and each person has only so many (`share.rs`).

### The shell

- [S] `vde-status`: the signs of programs in the panel have no limit, and those under a name that nobody owns are never taken away (`emblems.rs`).
- [S] `vde-notifications`: any program shows cards as if the volume had changed, through Do not disturb and for programs that were silenced. Only parts of VDE may (`service.rs`, `cards.rs`).
- [S] Any program on the bus can say that a button of a notification was pressed or that it was closed. Who says so is held against who owns the name, as a filter of `zbus` is not enough
  (`vde-status/src/tidings.rs`, `vde-shot/src/kept.rs` and `waiting.rs`).
- [S] `vde-notifications`: 200 made-up names fill the list of programs for good, and no later one can be silenced (`vde-config`, `notifiers.rs`).
- [S] `vde-clipboard`: a pinned entry is gone until the next start once another is changed into the same (`kept.rs`).
- [S] `vde-clipboard`: a picture of one pixel by a thousand takes 110 MiB for a moment to be made small (`kind.rs`, `thumbnail_of`).
- [S] `vde-clipboard`: with no window to write into, an emoji copied after others were gathered by Ctrl+Enter is replaced by those as the picker closes (`picker.rs`, `copy_and_leave`).
- [S] `vde-programs`: a desktop file with `--file=%f` or a quoted `%f` starts its program with words that were taken apart (`command.rs`).
- [S] `vde-programs`: what starts by itself and what was opened lately is written in place, so a crash leaves half of it, and for a moment others may read it (`beginning.rs`, `recent_files.rs`).
- [S] `vde-portal`: a program that keeps the screen lit and lets go again and again leaves a task behind each time, may hold as many as it likes, and where it goes at the wrong moment the screen stays lit
  for good. One task for each program, known before it is waited for (`awake.rs`).

### Settings

- [S] `vde-config`: one unknown name in the lists of the start menu, quick settings or Files makes the whole settings file unreadable, and a name that is there twice is shown twice, against what the
  architecture says. An empty list stays empty, as that can be chosen (`menus.rs`).
- [S] A new password or a new person that is canceled while the password is worked out is sent all the same (`pages/people.rs`).
- [S] Where the question whether new screens are kept cannot be opened, they stay until the next start. They are taken back at once (`second_screen.rs`).
- [S] A setting that could not be written is still shown as set, and what another program wrote meanwhile is not read (`main.rs`, `kept`).
- [S] A WireGuard tunnel without addresses loses its name servers without a word (`pages/networks/tunnel.rs`).
- [S] A tunnel that is gone a moment late closes the one that was opened since, with all that was typed (`pages/networks.rs`, `Asked::Removed`).
- [S] The password of a Wi-Fi is measured in letters and without an upper end in quick settings, and in bytes in the settings (`vde-connections`, `network.rs`).
- [S] `vde-settings --window` and `--setting` do nothing unless `--page` comes first (`main.rs`).

### Files, archives and drives

- [M] `vde-files`: every window that is closed leaves its threads behind, and one that watches folders, for as long as Files runs (`files.rs`, `vde-work/src/watch.rs`).
- [S] `vde-work`: a folder that is deleted and made again under the same name is not watched any more (`watch.rs`).
- [S] `vde-files`: the bookmarks are written in place, so a full drive or a crash loses them (`places.rs`).
- [S] `vde-files`: where a drive lies inside another, the way to a folder begins at whichever comes first and not at the nearest (`view.rs`, `crumbs`).
- [M] `vde-archive`: what cannot be undone is forgotten, and the archive is offered to be thrown away again (`app/changing.rs`).
- [S] `vde-archive`: of two entries of the same name the last is unpacked but the first is shown, which can hide that it is a program or how large it is (`tree.rs`).
- [S] `vde-archive`: a made-up size makes the saved share wrong, and ends a debug build (`view/facts.rs`).
- [S] `vde-archive`: a name of 252 bytes and more that is there already cannot be unpacked. It is made shorter, as elsewhere (`worker/placing.rs`).
- [S] `vde-packing`: a made-up archive passes the limits on entries (ZIP) and on what is said before one (tar), and a single packed file is measured without end. Only the process that reads it pays, until it
  is stopped (`zipped.rs`, `tar.rs`, `unpacking.rs`).
- [S] `vde-afar`: another computer that sends a byte now and then holds a request for ever. Each has an end too, far enough away for slow lines (`line.rs`).
- [S] `vde-drives`: an image that got shorter while it was written counts as checked and right (`image.rs`, `is_the_same`).
- [S] `vde-drives`: a damaged image of Windows is noticed only after the first part of it was written (`wim.rs`).
- [S] `vde-drives`: any refusal of a repair before a file system is made smaller is passed over, where only "cannot be repaired here" may be (`deed.rs`, `put_in_order`).

### Editor, calculator and toolkit

- [S] `vde-document`: a letter with more than 4 KiB of marks on it makes empty rows, and what follows it is not seen (`rows.rs`).
- [S] `vde-editor`: a file read again once it is gone empties its tab, until Undo. The text stays, and the tab says that the file is gone (`disk.rs`, `app.rs`).
- [S] `vde-editor`: after "Save and close" met a dialog that was open already, the next plain Save closes the tab (`app.rs`, `closes_once_saved`).
- [M] `vde-syntax`: lines of nothing but `[`, `/[` or ` _a` are searched to their end for each letter, 30 to 75 ms for 16 KiB, on the thread that draws (`markdown.rs`, `specials.rs`).
- [L] `vde-calculator`: its keys go by the end of the sum and write at the cursor, so in the middle they make `0x10x2` or `()3`. The toolkit tells what stands before the cursor (`app.rs`, `writes_a_digit`).
- [S] `vde-toolkit`: in a menu on a screen of another scale than its window's, scrolling sideways goes too far or not far enough, and a screen reader is told wrong places (`face/pointing.rs`, `face/heard.rs`).
- [S] `vde-toolkit`: text carried inside a field of a popup leaves the pointer of copying behind (`raised.rs`).
- [S] `vde-toolkit`: in Arabic, Alt+Left moves a dialog to the right (`face/dialog.rs`).
- [S] `vde-toolkit`: a popup that turns out to have nothing to show counts as open, such as the previews of windows that closed meanwhile (`face/rising.rs`).
- [S] `vde-widgets`: the third answer of a question is told to a screen reader as the no (`aloud.rs`).
- [S] `vde-text`: a control character of two bytes moves the cursor and what is chosen behind it by one (`fonts.rs`).
- [S] The Arabic of the editor for a hundred and more, and percent signs in the Arabic of `vde-tasks` and the Arabic and Polish of `vde-toolkit`, as `LANGUAGES.md` has them.

### Pictures and films

- [S] `vde-picture`: a PNG in HDR with fewer than eight bits cannot be cropped, as its reader fails (`cutting/of_png.rs`).
- [S] `vde-view`: a picture that is dropped on the window while another is cropped loses what the crop has to tell (`viewer.rs`).
- [S] `vde-camera`: "Open" on a photo starts the program for films (`app.rs`, `opens_the_take`).
- [S] `vde-camera`: a source that makes its memory smaller while it is read ends the program. A file that can be sealed and is not sealed against it is refused, and a dma-buf, which has no seals, is not
  (`vde-stream`, `sink.rs`).
- [S] `vde-stream`: sizes and rates from PipeWire near the end of 32 bits run over (`source.rs`, `sink.rs`, `camera.rs`).
- [S] `vde-filming`: after the writer was held up, silence for the whole time is made at once, only to be thrown away (`sound.rs`).
- [S] `vde-vk`: a card that draws and codes films in one family of queues, or that lacks `shaderStorageImageExtendedFormats`, is opened against the rules of Vulkan. No such card was seen (`device.rs`).
- [S] `vde-vk`: a program's picture whose memory is a little smaller than the card asks for is taken. Whether that can ever be read past its end is found out on real cards first (`memory.rs`, `imported`).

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
- [S] `vde-notifications` knows a sandbox on the bus only if it is Flatpak's. One of another maker replaces and takes away the notifications of others
  by their number.
- [S] Permissions seen to work with a panel, a dock and an automation tool of others, and which of them are so bound to a program that it is no use without them that they are
  asked for in one go.
- [S] A program run by an interpreter is named by what its own words say, which it can change. Named by what the kernel knows instead, where there is a way.
- [S] A pass for one capture: the part that starts `vde-shot` or `vde-cast` has the compositor let it in for the screen or the window that was chosen, once, instead of
  every helper of a part seeing everything.
- [S] Who chose to be asked: typing, an input method and a lock held until the answer too, so that the first try counts (`shell/wanting.rs`).
- [S] When a program last used the camera, the microphone or the location, under Security. `xdg-desktop-portal` tells of no use, and keeps the time of the
  last place as time since the start, which means nothing after the next one. What PipeWire says of who records may tell it for the first two.
- [S] A program chosen under Security whose desktop file starts a script that hands on in another way than `exec` of a whole path is named as the script, and so
  what is said of it does not hold; it is then listed again under its own name once it asks.
- [S] `vde-shot`: the window that marks a picture, opened from the notice, is no child of a part any more and counts as an ordinary program, so it cannot copy where the clipboard at
  any time is offered to nobody.
- [S] A program that sends requests without a pause holds the compositor for as long as it does, since `wayland-backend` hears one program out before the next. Each
  heard for a share of a turn instead.
- [S] `vde-files` closes itself to inspection once a password field is shown and connects to the keyring after that, so the password of a share is
  kept by `?` and asked about when it is read. It connects while it can still be told (`shares.rs`).
- [S] The keyring: a program that nobody was asked about yet reads the names and attributes of all entries, as `libsecret` loads them before it asks to
  unlock. One that is refused still learns that an entry is there while all is locked, and from the answer when it keeps one of the same attributes.
- [M] The keyring reviewed for its security by somebody who did not write it, before anyone relies on it: the file, the keys, who is let in and what is asked.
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

## 4. Nothing brings it down

- [S] The order of windows on top of one another kept for a program that finds them where they were, and a window of `vde-toolkit` followed on after the
  compositor was started again, which is found where it was before that.

## 5. Right colours, on time

- [S] A photograph in Display P3 seen in `vde-view` on a real wide screen, its window going to half floats and back
  as the picture and the screen change: the software driver has no such buffers to share.
- [S] Films in YUV (NV12 and P010) taken from real decoders: `mpv` on NVIDIA, whose planes come in two files, and on Intel, with the validation layers of Vulkan on, and VP9 and AV1
  anywhere. On AMD what GStreamer decodes from H.264 and HEVC was right to one step, tried by hand, and no test holds it.
- [M] The correction made by plane and CRTC hardware where there is any, compared with the shader's. It takes a real
  card to compare.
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
- [S] VDE in windows of another desktop: while a program holds the pointer, its movement is neither turned nor scaled as the screen in the window is.
- [S] The brightness of screens on a cable tried on many monitors, through docks and hubs, and what one does that says it hears and does not.
- [S] Films drawn into dma-bufs in ten bits, half floats and with alpha (`BGRA`, of windows), seen on Intel and NVIDIA cards and all the way through `vde-cast`, read by another process. On
  AMD every layout is held to its pixels by tests.
- [S] PQ that does not say how bright it gets, measured in the picture itself, seen on real cards and screens: what the pass costs on AMD, Intel and
  NVIDIA, how a cut, a slow fall and the first frame at 1000 nits look, and a window that goes onto a plane and off it.
- [S] Films seen on a real screen of 144 Hz and more and with variable refresh: as many pictures as were asked for, and the game that is filmed
  loses none by it.
- [S] Films in NV12 and P010 for encoders seen on Intel and NVIDIA cards, and taken by the encoders of FFmpeg. On AMD GStreamer's take them. OBS, GStreamer and
  WebRTC name no matrix or range in what they ask for, so they get RGB until they do: ask them to, rather than let them misread the colours.
- [M] A film's two planes lie in one memory, though RADV asks for one of its own for each (`VUID-vkBindImageMemory-image-01445`). It is right on an RX 9070 XT, but nothing promises that: one picture of
  two planes, or two files (`filming/parted.rs`).
- [S] HDR in films tried with OBS and a browser, and written down what each of them takes. What `vde-cast` hands over is measured by a viewer of
  our own (`crates/vde-cast/tests/cast`).

## 6. A shell

- [S] `vde-files`: many small files to or from a share are still copied one after the other. Several at once would likely be much sooner, which wants
  measuring against a real one first.
- [S] Movement, Flow and Hinge: the rows of menus and leaves after one another, the icon in the taskbar that answers a window put away, and the lock's clock
  that rises.
- [S] What a VPN asks as it is turned on, tried with real servers of OpenVPN and vpnc, a code from them among it.
- [S] A VPN of OpenConnect signs in on a page of the web, which nothing of VDE shows, so it cannot be turned on.
- [S] A password of a VPN that is set to be kept by the person's own agent kept in the keyring, as it is asked for each time now.
- [S] A hidden network of WPA3 with keys of 192 bits cannot be joined, as nothing says beforehand that it is one. None of this was tried with a real
  one.
- [S] Networks where no NetworkManager runs.
- [S] The pointer captured apart from the screen, for programs that lay it over the picture themselves.
- [M] The questions of polkit answered by a security key, and the lock and those questions by a smart card.
- [S] The lock's security key tried with real keys: of several makers, with a PIN, with a finger on the key and with neither, plugged in while
  locked and across a sleep, and added and removed in Settings. Only a key written in the tests has answered.
- [S] Of two security keys that were added and are plugged in at once, the lock asks only the first it finds.
- [S] The fingerprint reader tried on real hardware: the lock, the question of polkit with `pam_fprintd`, adding and removing fingers, and a sleep.
- [S] Films coded by the processor, for cards that code no H.264: a game or a film that fills the screen on a computer with two cores. A desktop at
  work on one (Ryzen 3 3200U, 1920 × 1080) took 8 % of one core.
- [S] Films larger than the graphics card codes in H.264, often 4096 × 2176, in HEVC or AV1. They are made smaller now.
- [S] Films of the screen tried on Intel and NVIDIA cards, at 4K, with real microphones, and opened by the programs people send them to.
- [S] Control from afar tried with RustDesk, KDE Connect and other programs people use, on a real desktop.
- [S] The pointer and the keys sent to another computer tried with Deskflow and Input Leap, over a real `xdg-desktop-portal` and two computers.
- [S] A pointer that tells places and not movement, such as that of a virtual machine, passes no barrier, so nothing is sent from such a computer.
- [M] What is copied carried along to the other computer and back, by the Clipboard portal, for input capture and control from afar.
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
- [M] People who are not in `/etc/passwd`, such as those of `systemd-homed` or a company, are offered as administrators.
- [S] `vde-shot`: with or without the pointer, chosen in the tool before anything is taken, once the pointer can be captured apart from the screen.
- [S] Pictures and films across screens tried on real screens of different scales, with one turned and with a gap between them.
- [S] The language chosen for VDE handed to the other programs of the session too.
- [S] The first day of the week chosen apart from the region of dates, which Linux has no setting of its own for.
- [S] An icon of the panel carried by a finger, to put it behind the arrow, and VDE's own signs carried as programs' icons are.
- [S] A part of the panel taken off by carrying it off the panel, while it is being arranged.
- [S] A tunnel read from an OpenVPN file (`.ovpn`) tried with the plugin and real servers, with the files of the common providers. A file that
  lists its servers in `<connection>` blocks is refused.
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
- [S] The paper plane of an answer, `Icon::Send`, points the other way where the language is written from right to left.
- [S] The codec of a Bluetooth device tried with real headphones: changed, refused, from music to a call and back, taken back, and connected anew. No device was
  there when it was built.
- [L] AirPods and the headphones like them at home in VDE, in place of LibrePods: how full each bud and the case are, noise cancelling, transparency and
  adaptive modes, music that pauses when a bud is taken out, what a press does, their name, and going over from another device. It
  lies in quick settings and on the page of Bluetooth, not in a program of its own, and what a model cannot do is not shown. Their protocol
  over L2CAP is spoken by a crate of ours, without root and without a patched Bluetooth daemon.

## 7. Logging in

- [M] Logging in with a security key or a finger, by VDE itself. The keyring still opens, or asks for the password once.
- [M] People whose password `unix_chkpwd` cannot check, such as those of `sssd`, `winbind` or Kerberos, log in and unlock, which takes PAM for them or
  a way of our own to ask what knows it.
- [S] People of `systemd-homed` and of a directory tried on real machines: listed or typed, the home unlocked at login and locked again at logout, the screen
  unlocked, and a password that has run out.
- [S] A password that has run out changed at the login screen, tried on a real system with shadow's `passwd` and `pam_pwquality`.
- [S] The keyring opens by itself after a password was changed at the login screen, where it asks for the old one once now.
- [S] A session left by Ctrl+Alt+F1 to F12 locks itself, as one left by "Switch person" does, so that nobody can switch back into it.
- [S] Other desktops, and tools such as `dm-tool`, ask `vde-dm` for the login screen over `org.freedesktop.DisplayManager`, and "Switch person"
  is offered under LightDM and SDDM by asking them.
- [S] The login screen in the colours and with the picture of who logged in last.
- [S] What the kernel says on the console is still seen between the login screen and the desktop where the machine lets it speak there. Keeping it off takes
  `KD_GRAPHICS`, which is an `ioctl` that only `vde-vk` may make and that somebody has to take back after a crash.
- [S] The handover between the login screen and the desktop watched on a real machine: that neither text nor cursor is seen, with `quiet` and without.
- [S] Orca's own keys do not work at the login screen, where no key is told to anyone, and a missing Orca is only written there, which
  nobody hears.

## 8. Applications

- [S] `vde-editor`: a line of more than 8 KiB that is not wrapped is written letter by letter into cells, so that Arabic in it is not
  joined, nothing in it goes from right to left, and an emoji of several people leaves the room of all its parts.
- [S] `vde-editor`: a Markdown heading with Arabic, Hebrew or other letters of their own widths is not written bold.
- [S] `vde-editor`: every row that is set is worked out again for each key. In a debug build that was 5 ms where every line in sight had
  Arabic, Hebrew or joined emoji (2.8 ms before they were shaped), and 15 ms near the start of a very long wrapped line of Arabic, where
  each key moves the letters of every row. Rows kept while they do not change, and put together from words shaped once, would cost less.
- [S] `vde-editor`: colours past the first 16 KiB of a line, and what such a line opens carried to the lines below.
- [S] `vde-files`: the one Bin still lacks what lies in the bins of shares and FUSE drives, and in that of a subvolume that is not mounted by
  itself, and a search below it looks into the bin of the home folder alone.
- [S] `vde-files`: previews of films and PDF documents that no other program made one of, which needs decoders of our own.
- [S] `vde-picture`: the raw files of cameras tried against ones that cameras wrote, as CR2, CR3, NEF, ARW, DNG, RAF, ORF, RW2 and PEF
  are read from their descriptions alone, and older ones such as CRW, 3FR and IIQ not at all.
- [S] `vde-keyring`: a saved copy brought back over a file that cannot be read, which the keeper refuses now, and such a file told of
  before a password is tried.
- [S] `vde-keyring`: the keys that programs in a sandbox were given for their own files, listed and forgotten.
- [S] `vde-keyring`: rows that glide when they are searched or removed, and an entry that grows open while those below it make room.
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
- [S] `vde-files`: a folder of a share of the network is not watched for what somebody else changes there, as that of another computer over
  SSH now is.
- [S] Screen readers: the editor, the settings below their list, the side lists of Settings and Files, questions and the overview tried with Orca
  itself, as the login screen, the start menu, Files, the window switcher, the clipboard and the lock were.
- [S] Screen readers: Orca is told the keys of a password that nothing says is one, such as at the prompt of a terminal, in a program of X11
  or in one that does not tell its field over `text-input`.
- [S] Screen readers: what the pointer is on is not named over `org.freedesktop.a11y.PointerLocator` in a window of X11, and only by its
  process elsewhere, so Orca cannot tell which of several windows of one program is meant. Reading under the pointer was not tried with Orca
  itself.
- [S] Screen readers: the places of the letters in a field of a `Book`, in what a program paints itself (`voiced`) and in letters typed onto a
  drawing, which lie where their whole field does.
- [S] `vde-shot`: choosing and sizing a part, and putting and moving marks, by the keys and told to screen readers. It is written for one screen
  in `f4c531a2` of the branch `spoken` and has to be made anew for a part that reaches across screens (`screens.rs`).
- [S] Screen readers: a number of settings shown from a `Book` cannot be set by the screen reader, as a slider elsewhere can, and what a book draws at
  the head of a page is not told.
- [S] `vde-files`: what is written in PDF documents found by the search, which reads plain text, office documents and e-books.
- [S] `vde-work`: what an administrator deletes, throws away or gives other rights or another owner is reached through no link of another person
  either, as what is put somewhere is.
- [S] `vde-packing`: the files of a plain tar are copied by the program out of the archive, at the place its reader names, rather than through the
  reader, which takes half as long again on one core.
- [S] `vde-packing`: RAR read once a sound pure Rust reader with a free licence exists.
- [S] `vde-packing`: an edited ZIP archive keeps every entry of a name that is in it twice.
- [S] `vde-packing`: an edited tar archive keeps its global headers, which are dropped now.
- [S] `vde-packing`: what the `zip` crate works out of a password for the old ZIP lock, and what it and `sevenz-rust2` leave on the stack, is wiped from
  memory once those crates do it.
- [S] `vde-archive`: searching and sorting a very large listing, and reading the settings and the default folder at the start, are done off the thread that draws.
- [S] `vde-archive`: what was unpacked for a drag or for opening one file is removed too where the window closes while it is unpacked or the program is killed.
- [S] `vde-space`: smooth spring angle transitions when zooming into a ring wedge or when batches arrive mid-scan, and curved labels along outer Ring 2 arcs.
- [S] `vde-disks`: partitions moved to another place, a drive erased by its own command, the thorough self-test offered beside the short one, and the
  numbers of a drive kept over the months, so that one that gets worse is told of.
- [S] `vde-drives`: how fast a drive writes, measured in a file on it. A stick for Windows whose setup is packed as one piece larger than 4 GiB (`.esd`).
- [L] `vde-tasks`: the network of each program. Nothing read without root gives an honest number, so none is shown. The kernel counts the bytes of each TCP socket
  (`sock_diag`, `tcp_info`, readable by anybody, and tied to one's own processes by their open files, which takes some milliseconds) and none of UDP, so QUIC, calls
  and games would read as nothing, and the count of a connection goes with it when it closes. cgroups count no network, and systemd's `IPAccounting` is for services of
  the system alone, not for the person's units, where programs are. It takes a helper that runs as root while it is looked at, with what that costs to be allowed: programs
  in the kernel at each program's cgroup that count (eBPF, which `aya` loads without C) or a packet socket that reads the head of every packet. To be decided first.
- [S] `vde-tasks`: ending and pausing what is another's and turning services of the system tried in a real session, with polkit asking and being said no to.
- [S] `vde-tasks`: the priority of another's process changed with the administrator's password, and the services of other people's sessions.
- [S] `vde-view`: gain maps tried against photos that phones wrote, Apple's above all, whose curve is taken from what others measured of
  it, as no such photo and no HDR screen were at hand.
- [S] `vde-view`: deep pictures that are still brought to eight bits: see-through ones, which need a format of their own, as ten bits
  a channel leave two for clearness, and animated PNGs in PQ or HLG (taken to reach 1000 nits), whose frames are laid over one another
  in eight bits.
- [S] `vde-view`: a JPEG with a gain map that is cropped keeps its base picture alone, so the new file has no light past white.
- [S] `vde-view` with HDR pictures, gain maps and ten-bit pictures seen on a real HDR screen and on one without, and while the window is
  dragged from one to the other.
- [L] `vde-play`: films and music, played right before anything else. Matrix, range, curve and primaries are as the film says (BT.601, 709, 2020, PQ, HLG), and sensible where it
  says nothing; HDR goes on to a screen that takes it and is rolled off as BT.2390 says on one that does not; where the samples of colour lie, pixels that are not square, turned
  and interlaced films are heeded. Each picture keeps step with the screen and its variable refresh, none is dropped or shown twice without need, sound and picture stay together
  over Bluetooth as well, and a jump lands on the very picture. Subtitles with their looks (SRT, ASS, PGS), several tracks of sound, chapters, speed without a changed pitch, and
  the place it was left at. Checked against known test films and measured, not by eye. Designs to choose from come first.
- [S] How `vde-play` decodes, settled before it is begun: Vulkan Video is there already, but not on every card and for every format, and decoders by the processor for H.264, HEVC,
  VP9 and AV1 hardly exist in pure Rust. The person is asked before a C library is taken in.
- [M] `vde-camera` tried with real cameras, built in and on USB: what its node tells of sizes, rates and controls, pictures in YUY2, NV12 and MJPEG, a camera
  held by another program, one that is unplugged while it films, and a film heard with sound and picture together.
- [S] `vde-camera`: a film is looked at in the window itself and played by the controls of `vde-play`, once there is one. It is opened in the person's player now.
- [S] `vde-camera`: while it films, the bar goes down to the edge after 3 s without the pointer. The card grows out of its button, and a picture that was taken
  glides into the corner.
- [S] `vde-calculator`: amounts of money turned into other currencies, once rates can be had without asking the network.
- [S] `vde-calculator` kept on top of other windows by Ctrl+T, which needs a way for a program to ask that for a window of its own.
- [S] `vde-files`: Properties told of the version of programs that RPM or Snap installed, and of what an AppImage says inside itself.
- [M] `vde-toolkit`: a dialog that is a window of its own and stays while the window behind it is used, which needs a second surface drawn from
  one program's state.
